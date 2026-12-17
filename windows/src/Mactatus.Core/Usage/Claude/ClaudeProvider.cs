// 비공식: Claude Code OAuth 사용량 API와 `claude -p /usage` 출력.
// macOS 27.0.1 · Claude Code 2.1.294에서 확인한 형식을 그대로 쓴다. Windows에서는 아직 확인하지 못했다.
// Windows의 로그인 정보 위치(%USERPROFILE%\.claude\.credentials.json)는 Claude Code 문서·외부 보고를 근거로 했다.
namespace Mactatus.Core.Usage.Claude;

/// <summary>
/// Claude Code 사용량.
/// 1) 로그인 정보 파일의 토큰으로 사용량 API 조회
/// 2) 토큰이 만료됐으면 <c>claude -p /usage</c>(모델 요청 없음)로 읽는다 — 이때 Claude Code가 토큰도 갱신한다.
/// 토큰은 직접 갱신하지 않는다(Claude Code가 refresh token을 교체하므로 로그인이 풀릴 수 있음).
/// </summary>
public sealed class ClaudeProvider(Func<bool> allowCli) : IUsageProvider
{
    private static readonly Uri UsageUrl = new("https://api.anthropic.com/api/oauth/usage");

    private readonly ClaudeLocalUsage localUsage = new();
    private readonly SemaphoreSlim gate = new(1, 1);
    private DateTimeOffset? lastCliRun;

    public ProviderId Id => ProviderId.Claude;

    public async Task<UsageSnapshot> FetchAsync(CancellationToken cancellation)
    {
        await gate.WaitAsync(cancellation).ConfigureAwait(false);
        try
        {
            return await FetchCoreAsync(cancellation).ConfigureAwait(false);
        }
        finally
        {
            gate.Release();
        }
    }

    private async Task<UsageSnapshot> FetchCoreAsync(CancellationToken cancellation)
    {
        var oauth = ClaudeCredentials.Read();
        UsageSnapshot? cliSnapshot = null;

        if (oauth.IsExpired)
        {
            cliSnapshot = await RunCliUsageAsync(oauth.Plan, cancellation).ConfigureAwait(false);
            oauth = ClaudeCredentials.TryRead() ?? oauth;
        }

        if (!oauth.IsExpired)
        {
            var response = await Http.SendAsync(UsageUrl, headers: new Dictionary<string, string>
            {
                ["Authorization"] = $"Bearer {oauth.AccessToken}",
                ["anthropic-beta"] = "oauth-2025-04-20",
                ["Accept"] = "application/json",
            }, cancellation: cancellation).ConfigureAwait(false);
            switch (response.Status)
            {
                case 200:
                    var snapshot = ClaudeUsageParser.Snapshot(response.Body, oauth.Plan, DateTimeOffset.Now);
                    return snapshot.AddingNotes(localUsage.TodayNotes(DateTimeOffset.Now));
                case 401 or 403:
                    cliSnapshot ??= await RunCliUsageAsync(oauth.Plan, cancellation).ConfigureAwait(false);
                    break;
                default:
                    throw UsageIssue.Failed($"Claude 사용량 API 오류(HTTP {response.Status})");
            }
        }

        if (cliSnapshot is null)
            throw UsageIssue.NeedsAction("Claude Code 로그인이 만료됐어요. 터미널에서 claude를 한 번 실행해 주세요.");
        return cliSnapshot.AddingNotes(localUsage.TodayNotes(DateTimeOffset.Now));
    }

    /// <summary><c>claude -p /usage</c>는 30분에 한 번까지만 실행한다.</summary>
    private async Task<UsageSnapshot?> RunCliUsageAsync(string? plan, CancellationToken cancellation)
    {
        if (!allowCli())
            throw UsageIssue.NeedsAction("Claude Code 토큰이 만료됐어요. 터미널에서 claude를 한 번 실행하거나, 설정에서 자동 갱신을 켜 주세요.");
        if (lastCliRun is { } last && DateTimeOffset.Now - last < TimeSpan.FromMinutes(30)) return null;
        lastCliRun = DateTimeOffset.Now;
        return await ClaudeCli.UsageAsync(plan, cancellation).ConfigureAwait(false);
    }
}

/// <summary>Claude Code 로그인 정보(토큰은 메모리에서만 쓴다. ToString에 넣지 않는다).</summary>
internal sealed class ClaudeOAuth(string accessToken, DateTimeOffset expiresAt, string? subscriptionType)
{
    public string AccessToken { get; } = accessToken;
    public DateTimeOffset ExpiresAt { get; } = expiresAt;
    public bool IsExpired => ExpiresAt - DateTimeOffset.Now < TimeSpan.FromSeconds(60);
    public string? Plan => UsageFormat.PlanName(subscriptionType);
    public override string ToString() => $"ClaudeOAuth(expires {ExpiresAt:u})";
}

internal static class ClaudeCredentials
{
    /// <summary>CLAUDE_CONFIG_DIR 또는 %USERPROFILE%\.claude</summary>
    public static string ConfigDirectory =>
        Environment.GetEnvironmentVariable("CLAUDE_CONFIG_DIR") is { Length: > 0 } custom
            ? custom
            : Path.Combine(UserPaths.Home, ".claude");

    public static ClaudeOAuth Read() =>
        TryRead() ?? throw UsageIssue.NotConfigured("Claude Code에 로그인돼 있지 않아요.");

    /// <summary><c>.credentials.json</c>의 <c>claudeAiOauth</c>(읽기만 한다).</summary>
    public static ClaudeOAuth? TryRead()
    {
        var data = SharedFile.ReadAllBytes(Path.Combine(ConfigDirectory, ".credentials.json"));
        return data is null ? null : Parse(data);
    }

    public static ClaudeOAuth? Parse(ReadOnlySpan<byte> data)
    {
        if (Json.Object(data)?["claudeAiOauth"] is not System.Text.Json.Nodes.JsonObject oauth
            || Json.String(oauth["accessToken"]) is not { Length: > 0 } token
            || Json.Double(oauth["expiresAt"]) is not { } expires) return null;
        return new ClaudeOAuth(token, DateTimeOffset.UnixEpoch.AddMilliseconds(expires), Json.String(oauth["subscriptionType"]));
    }
}

internal static class ClaudeCli
{
    public static async Task<UsageSnapshot> UsageAsync(string? plan, CancellationToken cancellation)
    {
        var claude = CommandRunner.FindExecutable("claude",
            [Path.Combine(UserPaths.Home, ".local", "bin"), Path.Combine(UserPaths.RoamingAppData, "npm")])
            ?? throw UsageIssue.NotConfigured("claude 명령을 찾지 못했어요.");
        var workDirectory = Path.Combine(UserPaths.MactatusLocal, "ClaudeProbe");
        try
        {
            Directory.CreateDirectory(workDirectory);
            // 훅을 끈 설정 파일. 상대 경로로 넘겨 cmd 따옴표 처리를 피한다
            await File.WriteAllTextAsync(Path.Combine(workDirectory, "settings.json"), """{"disableAllHooks":true}""", cancellation)
                .ConfigureAwait(false);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            throw UsageIssue.Failed("claude를 실행할 작업 폴더를 만들지 못했어요.");
        }
        var result = await CommandRunner.RunAsync(
            claude,
            ["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--strict-mcp-config", "--settings", "settings.json"],
            TimeSpan.FromSeconds(60),
            workDirectory,
            cancellation).ConfigureAwait(false);
        if (result.ExitCode != 0 || Json.Object(result.Stdout) is not { } root || Json.String(root["result"]) is not { } text)
            throw UsageIssue.Failed(result.TimedOut ? "claude /usage 응답이 너무 늦어요." : "claude /usage 실행에 실패했어요.");
        return ClaudeUsageParser.SnapshotFromCliText(text, plan, DateTimeOffset.Now);
    }
}
