// 비공식: Gemini Code Assist(cloudcode-pa) 할당량 API. macOS 27.0.1에서 확인한 방식을 그대로 쓴다.
// Windows의 Gemini CLI 파일 위치(%USERPROFILE%\.gemini, npm 전역 설치 폴더)는 아직 확인하지 못했다.
// Antigravity 로컬 서버를 찾고 묻는 부분은 AntigravityQuota.cs.
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Mactatus.Core.Usage.Gemini;

/// <summary>
/// Gemini 사용량.
/// 1) Gemini CLI 할당량(<c>retrieveUserQuota</c>)을 먼저 시도
/// 2) 지원 종료(UNSUPPORTED_CLIENT, 403 SUBSCRIPTION_REQUIRED)거나 Gemini CLI가 없으면 Antigravity로 전환
/// </summary>
public sealed class GeminiProvider : IUsageProvider
{
    private readonly SemaphoreSlim gate = new(1, 1);

    /// <summary>Gemini CLI가 지원 종료로 확인되면 12시간 동안 다시 묻지 않는다.</summary>
    private DateTimeOffset? cliUnsupportedUntil;

    public ProviderId Id => ProviderId.Gemini;

    public async Task<UsageSnapshot> FetchAsync(CancellationToken cancellation)
    {
        await gate.WaitAsync(cancellation).ConfigureAwait(false);
        try
        {
            if ((cliUnsupportedUntil ?? DateTimeOffset.MinValue) < DateTimeOffset.Now)
            {
                try
                {
                    return await GeminiCliQuota.FetchAsync(cancellation).ConfigureAwait(false);
                }
                catch (UsageIssue issue)
                {
                    // 지원 종료면 12시간 동안 건너뛰고, 그 밖의 실패도 Antigravity로 넘어간다
                    if (issue.Kind == IssueKind.Unsupported) cliUnsupportedUntil = DateTimeOffset.Now.AddHours(12);
                }
            }
            var snapshot = await AntigravityQuota.FetchAsync(cancellation).ConfigureAwait(false);
            return cliUnsupportedUntil is null
                ? snapshot
                : snapshot.AddingNotes(["Gemini CLI 무료 등급이 종료돼 Antigravity 기준으로 보여줘요"]);
        }
        finally
        {
            gate.Release();
        }
    }
}

internal static partial class GeminiCliQuota
{
    private const string Base = "https://cloudcode-pa.googleapis.com/v1internal";
    private static readonly Uri TokenUrl = new("https://oauth2.googleapis.com/token");

    /// <summary>OAuth 클라이언트(설치된 Gemini CLI에 들어 있는 공개 값). 한 번 찾으면 기억한다.</summary>
    private static (string Id, string Secret)? cachedClient;

    public static string Home => Path.Combine(UserPaths.Home, ".gemini");

    public static async Task<UsageSnapshot> FetchAsync(CancellationToken cancellation)
    {
        if (SharedFile.ReadAllBytes(Path.Combine(Home, "oauth_creds.json")) is not { } credsData
            || Json.Object(credsData) is not { } creds
            || Json.String(creds["access_token"]) is not { Length: > 0 } token)
        {
            throw UsageIssue.NotConfigured("Gemini CLI에 로그인돼 있지 않아요.");
        }
        if (SharedFile.ReadAllBytes(Path.Combine(Home, "settings.json")) is { } settingsData && Json.Object(settingsData) is { } settings)
        {
            var auth = Json.String(Json.Get(settings, "security", "auth", "selectedType")) ?? Json.String(settings["selectedAuthType"]);
            if (auth is not null && auth != "oauth-personal") throw UsageIssue.NotConfigured("Gemini CLI가 API 키 방식이에요.");
        }
        var expiry = UsageFormat.EpochDate(Json.Double(creds["expiry_date"])) ?? DateTimeOffset.MinValue;
        if (expiry - DateTimeOffset.Now < TimeSpan.FromMinutes(1))
            token = await RefreshAsync(Json.String(creds["refresh_token"]), cancellation).ConfigureAwait(false);

        var headers = new Dictionary<string, string> { ["Authorization"] = $"Bearer {token}" };
        var assist = await Http.SendAsync(new Uri($"{Base}:loadCodeAssist"), HttpMethod.Post, headers,
            json: new JsonObject { ["metadata"] = new JsonObject { ["ideType"] = "GEMINI_CLI", ["pluginType"] = "GEMINI" } },
            cancellation: cancellation).ConfigureAwait(false);
        var assistBody = Json.Object(assist.Body) ?? [];
        if (GeminiQuotaParser.IsUnsupported(assistBody))
            throw UsageIssue.Unsupported("Gemini CLI 개인 무료 등급은 지원이 종료됐어요.");

        var project = Json.String(assistBody["cloudaicompanionProject"])
            ?? Json.String(Json.Get(assistBody, "cloudaicompanionProject", "id"));
        var quota = await Http.SendAsync(new Uri($"{Base}:retrieveUserQuota"), HttpMethod.Post, headers,
            json: project is null ? new JsonObject() : new JsonObject { ["project"] = project },
            cancellation: cancellation).ConfigureAwait(false);
        if (quota.Status == 403) throw UsageIssue.Unsupported("Gemini CLI 할당량을 볼 수 있는 구독이 없어요.");
        if (quota.Status != 200) throw UsageIssue.Failed($"Gemini 할당량 API 오류(HTTP {quota.Status})");
        var tier = Json.String(Json.Get(assistBody, "paidTier", "name")) ?? Json.String(Json.Get(assistBody, "currentTier", "name"));
        return GeminiQuotaParser.FromQuota(quota.Body, tier, DateTimeOffset.Now);
    }

    /// <summary>Google refresh token은 갱신해도 바뀌지 않으므로 메모리에서만 갱신한다(파일에 쓰지 않음).</summary>
    private static async Task<string> RefreshAsync(string? refreshToken, CancellationToken cancellation)
    {
        if (string.IsNullOrEmpty(refreshToken) || CliOAuthClient() is not { } client)
            throw UsageIssue.NeedsAction("Gemini CLI 토큰이 만료됐어요. 터미널에서 gemini를 한 번 실행해 주세요.");
        var response = await Http.SendAsync(TokenUrl, HttpMethod.Post, form: new Dictionary<string, string>
        {
            ["client_id"] = client.Id,
            ["client_secret"] = client.Secret,
            ["refresh_token"] = refreshToken,
            ["grant_type"] = "refresh_token",
        }, cancellation: cancellation).ConfigureAwait(false);
        if (response.Status != 200 || Json.String(Json.Object(response.Body)?["access_token"]) is not { Length: > 0 } token)
            throw UsageIssue.NeedsAction("Gemini CLI 토큰을 갱신하지 못했어요. 터미널에서 gemini를 한 번 실행해 주세요.");
        return token;
    }

    /// <summary>설치된 Gemini CLI 패키지에서 OAuth 클라이언트 ID·시크릿(공개 값)을 읽는다.</summary>
    private static (string Id, string Secret)? CliOAuthClient()
    {
        if (cachedClient is { } cached) return cached;
        foreach (var file in OAuthSourceFiles())
        {
            if (SharedFile.ReadAllText(file) is not { } text) continue;
            if (ParseOAuthClient(text) is { } client)
            {
                cachedClient = client;
                return client;
            }
        }
        return null;
    }

    internal static (string Id, string Secret)? ParseOAuthClient(string text)
    {
        var id = ClientId().Match(text);
        var secret = ClientSecret().Match(text);
        return id.Success && secret.Success ? (id.Groups[1].Value, secret.Groups[1].Value) : null;
    }

    /// <summary>
    /// oauth2.js가 있을 만한 곳. npm 전역 설치는 <c>%APPDATA%\npm\node_modules\@google\gemini-cli</c>,
    /// 다른 설치 방식은 gemini 명령 위치에서 <c>gemini-cli</c> 폴더를 찾아 올라간다.
    /// </summary>
    private static IEnumerable<string> OAuthSourceFiles()
    {
        var packages = new List<string>();
        var npm = Path.Combine(UserPaths.RoamingAppData, "npm");
        packages.Add(Path.Combine(npm, "node_modules", "@google", "gemini-cli"));
        if (CommandRunner.FindExecutable("gemini", [npm]) is { } gemini && Path.GetDirectoryName(gemini) is { } binDirectory)
        {
            packages.Add(Path.Combine(binDirectory, "node_modules", "@google", "gemini-cli"));
            var resolved = ResolveLink(gemini);
            for (var dir = Path.GetDirectoryName(resolved); !string.IsNullOrEmpty(dir); dir = Path.GetDirectoryName(dir))
            {
                if (Path.GetFileName(dir).Equals("gemini-cli", StringComparison.OrdinalIgnoreCase))
                {
                    packages.Add(dir);
                    break;
                }
            }
        }
        foreach (var package in packages.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            yield return Path.Combine(package, "node_modules", "@google", "gemini-cli-core", "dist", "src", "code_assist", "oauth2.js");
            if (Path.GetDirectoryName(package) is { } scope)
                yield return Path.Combine(scope, "gemini-cli-core", "dist", "src", "code_assist", "oauth2.js");
        }
    }

    private static string ResolveLink(string path)
    {
        try
        {
            return File.ResolveLinkTarget(path, returnFinalTarget: true)?.FullName ?? path;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return path;
        }
    }

    [GeneratedRegex("""OAUTH_CLIENT_ID\s*=\s*['"]([^'"]+)""")]
    private static partial Regex ClientId();

    [GeneratedRegex("""OAUTH_CLIENT_SECRET\s*=\s*['"]([^'"]+)""")]
    private static partial Regex ClientSecret();
}
