// 비공식: ChatGPT 백엔드 사용량 API와 `codex app-server` JSON-RPC.
// macOS 27.0.1 · codex 0.159에서 확인한 형식을 그대로 쓴다. Windows에서는 아직 확인하지 못했다.
using System.Diagnostics;
using System.Text;
using System.Text.Json.Nodes;

namespace Mactatus.Core.Usage.Codex;

/// <summary>
/// Codex 사용량.
/// 1) <c>%USERPROFILE%\.codex\auth.json</c> 토큰으로 <c>wham/usage</c> 조회
/// 2) 토큰이 만료됐거나 실패하면 <c>codex app-server</c>의 <c>account/rateLimits/read</c>(Codex가 직접 토큰을 관리)
/// 토큰은 직접 갱신하지 않는다(OpenAI refresh token은 교체되므로 Codex 로그인이 풀릴 수 있음).
/// </summary>
public sealed class CodexProvider : IUsageProvider
{
    private static readonly Uri WhamUrl = new("https://chatgpt.com/backend-api/wham/usage");

    public ProviderId Id => ProviderId.Codex;

    public async Task<UsageSnapshot> FetchAsync(CancellationToken cancellation)
    {
        var auth = CodexAuth.Read();
        UsageIssue? apiIssue = null;
        if (auth is { IsExpired: false })
        {
            try
            {
                var response = await Http.SendAsync(WhamUrl, headers: new Dictionary<string, string>
                {
                    ["Authorization"] = $"Bearer {auth.AccessToken}",
                    ["ChatGPT-Account-Id"] = auth.AccountId ?? "",
                }, cancellation: cancellation).ConfigureAwait(false);
                if (response.Status == 200) return CodexUsageParser.FromWham(response.Body, DateTimeOffset.Now);
            }
            catch (UsageIssue issue)
            {
                apiIssue = issue;
            }
        }
        try
        {
            var result = await CodexAppServer.RateLimitsAsync(TimeSpan.FromSeconds(20), cancellation).ConfigureAwait(false);
            return CodexUsageParser.FromAppServer(result, DateTimeOffset.Now);
        }
        catch (UsageIssue issue)
        {
            if (auth is null) throw UsageIssue.NotConfigured("Codex에 로그인돼 있지 않아요.");
            // 두 경로 모두 실패하면 처음 경로의 이유(대개 네트워크)를 보여준다
            throw apiIssue ?? issue;
        }
    }
}

/// <summary>Codex 로그인 정보(토큰은 메모리에서만 쓴다. ToString에 넣지 않는다).</summary>
internal sealed class CodexAuth(string accessToken, string? accountId, DateTimeOffset? expiresAt)
{
    public string AccessToken { get; } = accessToken;
    public string? AccountId { get; } = accountId;
    public DateTimeOffset? ExpiresAt { get; } = expiresAt;
    public bool IsExpired => ExpiresAt is { } expires && expires - DateTimeOffset.Now < TimeSpan.FromMinutes(5);
    public override string ToString() => "CodexAuth";

    public static string Home =>
        Environment.GetEnvironmentVariable("CODEX_HOME") is { Length: > 0 } custom ? custom : Path.Combine(UserPaths.Home, ".codex");

    /// <summary>파일이 없거나 API 키 로그인이면 null(읽기만 한다).</summary>
    public static CodexAuth? Read() =>
        SharedFile.ReadAllBytes(Path.Combine(Home, "auth.json")) is { } data ? Parse(data) : null;

    public static CodexAuth? Parse(ReadOnlySpan<byte> data)
    {
        if (Json.Object(data)?["tokens"] is not JsonObject tokens || Json.String(tokens["access_token"]) is not { Length: > 0 } access)
            return null;
        return new CodexAuth(access, Json.String(tokens["account_id"]), JwtExpiry(access));
    }

    internal static DateTimeOffset? JwtExpiry(string token)
    {
        var parts = token.Split('.');
        if (parts.Length < 2) return null;
        var payload = parts[1].Replace('-', '+').Replace('_', '/');
        payload += new string('=', (4 - payload.Length % 4) % 4);
        try
        {
            return UsageFormat.EpochDate(Json.Double(Json.Object(Convert.FromBase64String(payload))?["exp"]));
        }
        catch (FormatException)
        {
            return null;
        }
    }
}

internal static class CodexAppServer
{
    /// <summary><c>initialize</c> → <c>account/rateLimits/read</c> 응답의 <c>result</c>.</summary>
    public static async Task<JsonObject> RateLimitsAsync(TimeSpan timeout, CancellationToken cancellation)
    {
        var codex = CommandRunner.FindExecutable("codex", [Path.Combine(UserPaths.RoamingAppData, "npm")])
            ?? throw UsageIssue.NotConfigured("codex를 찾지 못했어요.");
        var start = CommandRunner.StartInfo(codex, ["-s", "read-only", "-a", "never", "app-server"]);
        start.RedirectStandardInput = true;
        start.RedirectStandardOutput = true;
        start.RedirectStandardError = true;
        start.StandardOutputEncoding = Encoding.UTF8;
        // BOM이 붙으면 첫 줄 JSON을 못 읽는다
        start.StandardInputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);

        using var process = new Process { StartInfo = start };
        try
        {
            process.Start();
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            throw UsageIssue.Failed("codex를 실행하지 못했어요.");
        }
        _ = new CommandRunner.PipeCollector(keep: false).ReadAllAsync(process.StandardError.BaseStream);
        try
        {
            async Task Send(JsonObject message)
            {
                await process.StandardInput.WriteAsync(message.ToJsonString() + "\n").ConfigureAwait(false);
                await process.StandardInput.FlushAsync(cancellation).ConfigureAwait(false);
            }
            await Send(new JsonObject
            {
                ["id"] = 1,
                ["method"] = "initialize",
                ["params"] = new JsonObject { ["clientInfo"] = new JsonObject { ["name"] = "mactatus", ["version"] = "0.1.0" } },
            }).ConfigureAwait(false);
            await Send(new JsonObject { ["method"] = "initialized" }).ConfigureAwait(false);
            await Send(new JsonObject { ["id"] = 2, ["method"] = "account/rateLimits/read" }).ConfigureAwait(false);

            var deadline = DateTime.UtcNow + timeout;
            while (deadline - DateTime.UtcNow is var remaining && remaining > TimeSpan.Zero)
            {
                // 파이프 읽기는 취소가 듣지 않을 수 있어 시간 제한과 경주시킨다(끝나면 프로세스를 끝내 읽기를 풀어 준다)
                var read = process.StandardOutput.ReadLineAsync(cancellation).AsTask();
                var finished = await Task.WhenAny(read, Task.Delay(remaining, cancellation)).ConfigureAwait(false);
                if (finished != read)
                {
                    _ = read.ContinueWith(static task => _ = task.Exception, TaskContinuationOptions.OnlyOnFaulted);
                    break;
                }
                if (await read.ConfigureAwait(false) is not { } line) break;
                if (Json.Object(line) is not { } message || Json.Integer(message["id"]) != 2) continue;
                if (message["result"] is JsonObject result) return result;
                var error = Json.String(Json.Get(message, "error", "message")) ?? "알 수 없는 오류";
                throw UsageIssue.Failed($"codex 응답 오류: {error}");
            }
        }
        catch (IOException)
        {
            // codex가 먼저 끝나 파이프가 닫힘
        }
        finally
        {
            CommandRunner.Kill(process);
        }
        cancellation.ThrowIfCancellationRequested();
        throw UsageIssue.Failed("codex가 사용량을 돌려주지 않았어요.");
    }
}
