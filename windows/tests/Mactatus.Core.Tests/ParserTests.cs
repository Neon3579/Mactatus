using System.Text;
using System.Text.Json.Nodes;
using Mactatus.Core.Usage;
using Mactatus.Core.Usage.Claude;
using Mactatus.Core.Usage.Codex;
using Mactatus.Core.Usage.Gemini;

namespace Mactatus.Core.Tests;

/// <summary>macOS 버전(Packages/UsageKit/Tests)과 같은 샘플·기대값.</summary>
internal static class ClaudeParserTests
{
    private static DateTimeOffset Date(string text) => Check.NotNull(UsageFormat.ParseDate(text), text);

    [Test]
    public static void LimitsArray()
    {
        var snapshot = ClaudeUsageParser.Snapshot(Fixtures.Bytes("claude_usage.json"), "Pro", Fixtures.Now);
        Check.Sequence(["5시간", "주간"], snapshot.Windows.Select(w => w.Title));
        Check.Sequence([21.0, 4.0], snapshot.Windows.Select(w => w.UsedPercent));
        var reset = Check.NotNull(snapshot.Windows[0].ResetsAt);
        Check.True(Math.Abs((reset - Date("2026-10-15T05:00:00Z")).TotalSeconds) < 1, "리셋 시각");
        Check.Sequence(["주간 사용 비중: Claude Code 79% · Cowork 21%"], snapshot.Notes);
        Check.Equal("5시간", snapshot.MostConstrained?.Title);
        Check.Equal("Pro", snapshot.Plan);
    }

    [Test]
    public static void LegacyFieldsWhenNoLimits()
    {
        var snapshot = ClaudeUsageParser.Snapshot(Fixtures.Bytes("claude_usage_legacy.json"), null, Fixtures.Now);
        Check.Sequence(["5시간", "주간", "주간 · Opus"], snapshot.Windows.Select(w => w.Title));
        Check.Sequence([63.5, 12.0, 30.0], snapshot.Windows.Select(w => w.UsedPercent));
        Check.Null(snapshot.Windows[2].ResetsAt);
    }

    [Test]
    public static void CliText()
    {
        var snapshot = ClaudeUsageParser.SnapshotFromCliText(Fixtures.Text("claude_cli_usage.txt"), "Pro", Fixtures.Now);
        Check.Sequence(["5시간", "주간"], snapshot.Windows.Select(w => w.Title));
        Check.Sequence([46.0, 8.0], snapshot.Windows.Select(w => w.UsedPercent));
        // Oct 15 2pm Asia/Seoul = 05:00 UTC
        Check.Equal(Date("2026-10-15T05:00:00Z"), snapshot.Windows[0].ResetsAt);
        Check.Equal(Date("2026-10-20T06:00:00Z"), snapshot.Windows[1].ResetsAt);
    }

    [Test]
    public static void CliTextWithWindowsLineEndings()
    {
        var text = Fixtures.Text("claude_cli_usage.txt").ReplaceLineEndings("\r\n");
        var snapshot = ClaudeUsageParser.SnapshotFromCliText(text, null, Fixtures.Now);
        Check.Equal(Date("2026-10-15T05:00:00Z"), snapshot.Windows[0].ResetsAt);
    }

    [Test]
    public static void EmptyResponseFails() =>
        Check.Throws<UsageIssue>(() => ClaudeUsageParser.Snapshot("{}"u8, null, Fixtures.Now));

    [Test]
    public static void CredentialsFile()
    {
        // 지어낸 값
        var oauth = Check.NotNull(ClaudeCredentials.Parse("""
            {"claudeAiOauth": {"accessToken": "sk-test", "refreshToken": "r", "expiresAt": 1794616475000, "subscriptionType": "max"}}
            """u8));
        Check.Equal("Max", oauth.Plan);
        Check.Equal(DateTimeOffset.FromUnixTimeSeconds(1794616475), oauth.ExpiresAt);
        Check.True(!oauth.ToString().Contains("sk-test"), "ToString에 토큰이 없음");
        Check.Null(ClaudeCredentials.Parse("""{"claudeAiOauth": {"expiresAt": 1}}"""u8));
    }

    [Test]
    public static void LocalLogCountsTodayOnceEach()
    {
        var today = new DateTime(2026, 10, 15);
        var stamp = new DateTimeOffset(today.AddHours(10), TimeZoneInfo.Local.GetUtcOffset(today)).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ");
        var old = new DateTimeOffset(today.AddDays(-1).AddHours(10), TimeZoneInfo.Local.GetUtcOffset(today)).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ");
        string Row(string id, string request, string time, int output) => new JsonObject
        {
            ["type"] = "assistant",
            ["timestamp"] = time,
            ["requestId"] = request,
            ["message"] = new JsonObject
            {
                ["id"] = id,
                ["usage"] = new JsonObject
                {
                    ["input_tokens"] = 10,
                    ["cache_creation_input_tokens"] = 5,
                    ["cache_read_input_tokens"] = 100,
                    ["output_tokens"] = output,
                },
            },
        }.ToJsonString();
        var log = string.Join("\n",
            Row("m1", "r1", stamp, 50),
            Row("m1", "r1", stamp, 50), // 같은 메시지가 두 번 기록돼도 한 번만 센다
            Row("m2", "r2", stamp, 7),
            Row("m3", "r3", old, 1000),
            """{"type":"user","timestamp":"x","message":{"content":"usage"}}""",
            "깨진 줄 \"usage\"");
        var (output, input, messages) = ClaudeLocalUsage.Count(Encoding.UTF8.GetBytes(log), today);
        Check.Equal(57L, output, "출력 토큰");
        Check.Equal(2, messages, "응답 수");
        Check.True(input > 0, "입력 토큰");
    }

    /// <summary>로그 뒤에 붙은 줄만 읽고, 아직 다 쓰지 않은 줄은 다음에 센다. 파일이 줄면 처음부터 다시 센다.</summary>
    [Test]
    public static void LocalLogReadsOnlyAppendedLines()
    {
        var stamp = DateTimeOffset.Now.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ");
        static string Row(string id, string stamp, int output, int padding = 0) => new JsonObject
        {
            ["type"] = "assistant",
            ["timestamp"] = stamp,
            ["requestId"] = "r-" + id,
            ["message"] = new JsonObject
            {
                ["id"] = id,
                ["content"] = new string('가', padding),
                ["usage"] = new JsonObject { ["input_tokens"] = 1, ["output_tokens"] = output },
            },
        }.ToJsonString() + "\n";
        var root = Path.Combine(Path.GetTempPath(), "mactatus-claude-" + Guid.NewGuid().ToString("N"));
        var file = Path.Combine(root, "project", "session.jsonl");
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        try
        {
            var usage = new ClaudeLocalUsage(() => [root]);
            string Note() => usage.TodayNotes(DateTimeOffset.Now).SingleOrDefault() ?? "";

            File.WriteAllText(file, Row("m1", stamp, 50));
            Check.True(Note().Contains("응답 1개") && Note().Contains("출력 50 "), Note());

            // 마지막 줄은 아직 쓰는 중(줄바꿈 없음)
            var long3 = Row("m3", stamp, 100, padding: 70_000); // 읽는 조각(64KB)보다 긴 줄
            File.AppendAllText(file, Row("m2", stamp, 7) + long3[..1000]);
            Check.True(Note().Contains("응답 2개") && Note().Contains("출력 57 "), Note());

            File.AppendAllText(file, long3[1000..] + Row("m1", stamp, 50));
            Check.True(Note().Contains("응답 3개") && Note().Contains("출력 157 "), Note());

            File.WriteAllText(file, Row("m4", stamp, 3));
            Check.True(Note().Contains("응답 1개") && Note().Contains("출력 3 "), Note());

            File.Delete(file);
            Check.Equal("", Note(), "지운 파일은 세지 않음");
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }
}

internal static class CodexParserTests
{
    [Test]
    public static void FreePlanHasSingleMonthlyWindow()
    {
        var snapshot = CodexUsageParser.FromWham(Fixtures.Bytes("codex_wham_free.json"), Fixtures.Now);
        Check.Equal("Free", snapshot.Plan);
        Check.Sequence(["30일"], snapshot.Windows.Select(w => w.Title));
        Check.Equal(DateTimeOffset.FromUnixTimeSeconds(1794616475), snapshot.Windows[0].ResetsAt);
        Check.Equal(0, snapshot.Notes.Count, "쿠폰 안내 없음");
    }

    [Test]
    public static void PlusPlanHasSessionAndWeekly()
    {
        var snapshot = CodexUsageParser.FromWham(Fixtures.Bytes("codex_wham_plus.json"), Fixtures.Now);
        Check.Sequence(["5시간", "주간"], snapshot.Windows.Select(w => w.Title));
        Check.Sequence([3.0, 44.0], snapshot.Windows.Select(w => w.UsedPercent));
        Check.Sequence(["한도 즉시 리셋 쿠폰 1개 사용 가능"], snapshot.Notes);
    }

    [Test]
    public static void AppServerResult()
    {
        var result = Check.NotNull(Json.Object(Fixtures.Bytes("codex_appserver_free.json")));
        var snapshot = CodexUsageParser.FromAppServer(result, Fixtures.Now);
        Check.Sequence(["30일"], snapshot.Windows.Select(w => w.Title));
        Check.Equal("Free", snapshot.Plan);
        Check.True(snapshot.Notes.Contains("무료 리셋 쿠폰 2개 보유"), "쿠폰 안내");
    }

    [Test]
    public static void AuthFileAndTokenExpiry()
    {
        // 지어낸 JWT(서명 없음): {"exp": 1794616475}
        var payload = Convert.ToBase64String(Encoding.UTF8.GetBytes("""{"exp":1794616475}""")).TrimEnd('=').Replace('+', '-').Replace('/', '_');
        var token = $"e30.{payload}.sig";
        var file = new JsonObject { ["tokens"] = new JsonObject { ["access_token"] = token, ["account_id"] = "acct" } };
        var auth = Check.NotNull(CodexAuth.Parse(Encoding.UTF8.GetBytes(file.ToJsonString())));
        Check.Equal(DateTimeOffset.FromUnixTimeSeconds(1794616475), auth.ExpiresAt);
        Check.Equal("acct", auth.AccountId);
        Check.Equal("CodexAuth", auth.ToString());
        Check.Null(CodexAuth.Parse("""{"OPENAI_API_KEY": "sk-x"}"""u8));
    }
}

internal static class GeminiParserTests
{
    [Test]
    public static void AntigravitySummary()
    {
        var snapshot = GeminiQuotaParser.FromAntigravitySummary(Fixtures.Bytes("antigravity_summary.json"), "Pro", Fixtures.Now);
        Check.Equal("Antigravity", snapshot.Source);
        Check.Sequence(["Gemini · 주간", "Gemini · 5시간", "Claude·GPT · 주간", "Claude·GPT · 5시간", "Argon · 주간"], snapshot.Windows.Select(w => w.Title));
        Check.Equal(25.0, snapshot.Windows[1].UsedPercent);
        Check.Equal("gemini-5h", snapshot.MostConstrained?.Id);
    }

    [Test]
    public static void AntigravityExhaustedBucketHasNoFraction()
    {
        // proto3 JSON은 0인 값을 빼고 보낸다: 다 쓴 5시간 한도에는 remainingFraction이 없다
        var data = """
            {"response": {"groups": [{"displayName": "Gemini Models", "buckets": [
              {"bucketId": "gemini-5h", "window": "5h", "resetTime": "2026-10-15T05:36:49Z"},
              {"bucketId": "gemini-weekly", "window": "weekly", "remainingFraction": 0.5, "resetTime": "2026-10-22T00:36:49Z"},
              {"bucketId": "gemini-off", "window": "weekly", "disabled": true, "resetTime": "2026-10-22T00:36:49Z"}]}]}}
            """u8;
        var snapshot = GeminiQuotaParser.FromAntigravitySummary(data, null, Fixtures.Now);
        Check.Sequence(["gemini-5h", "gemini-weekly"], snapshot.Windows.Select(w => w.Id));
        Check.Sequence([100.0, 50.0], snapshot.Windows.Select(w => w.UsedPercent));
        Check.Equal("gemini-5h", snapshot.MostConstrained?.Id);
    }

    [Test]
    public static void UnsupportedClientDetected()
    {
        var root = Check.NotNull(Json.Object(Fixtures.Bytes("gemini_load_unsupported.json")));
        Check.True(GeminiQuotaParser.IsUnsupported(root), "지원 종료");
        Check.True(!GeminiQuotaParser.IsUnsupported(new JsonObject { ["currentTier"] = new JsonObject { ["id"] = "free-tier" } }), "등급 있음");
    }

    [Test]
    public static void CliQuotaUsesLowestBucketPerModel()
    {
        var snapshot = GeminiQuotaParser.FromQuota(Fixtures.Bytes("gemini_quota.json"), null, Fixtures.Now);
        Check.Sequence(["gemini-2.5-flash", "gemini-2.5-pro"], snapshot.Windows.Select(w => w.Title));
        Check.Near(40, snapshot.Windows[1].UsedPercent, 0.001);
    }

    [Test]
    public static void OAuthClientFromCliSource()
    {
        // 지어낸 값
        var client = Check.NotNull(GeminiCliQuota.ParseOAuthClient("""
            const OAUTH_CLIENT_ID = '123-abc.apps.googleusercontent.com';
            const OAUTH_CLIENT_SECRET = "test-secret";
            """));
        Check.Equal("123-abc.apps.googleusercontent.com", client.Id);
        Check.Equal("test-secret", client.Secret);
        Check.Null(GeminiCliQuota.ParseOAuthClient("const OAUTH_CLIENT_ID = 'x';"));
    }
}

internal static class FormatTests
{
    [Test]
    public static void WindowTitles()
    {
        Check.Equal("5시간", UsageFormat.WindowTitle(18000));
        Check.Equal("주간", UsageFormat.WindowTitle(604800));
        Check.Equal("30일", UsageFormat.WindowTitle(2592000));
        Check.Equal("하루", UsageFormat.WindowTitle(86400));
    }

    [Test]
    public static void ResetTexts()
    {
        var now = Fixtures.Now;
        Check.Equal("3시간 12분 후 리셋", UsageFormat.ResetText(now.AddSeconds(3 * 3600 + 12 * 60 + 30), now));
        Check.Equal("2일 4시간 후 리셋", UsageFormat.ResetText(now.AddSeconds(2 * 86400 + 4 * 3600), now));
        Check.Equal("곧 리셋", UsageFormat.ResetText(now.AddSeconds(30), now));
        Check.Null(UsageFormat.ResetText(null, now));
    }

    [Test]
    public static void Dates()
    {
        Check.True(UsageFormat.ParseDate("2026-10-15T04:59:59.805834+00:00") is not null, "소수점 6자리");
        Check.True(UsageFormat.ParseDate("2026-10-22T00:36:49Z") is not null, "Z");
        Check.True(UsageFormat.ParseDate("2026-10-22T00:36:49.123456789+0900") is not null, "소수점 9자리·콜론 없는 시간대");
        Check.Null(UsageFormat.ParseDate("2026-10-22T00:36:49"), "시간대 없음");
        Check.Equal(DateTimeOffset.FromUnixTimeSeconds(1_794_616_475), UsageFormat.EpochDate(1_794_616_475_000));
        Check.Equal(DateTimeOffset.FromUnixTimeSeconds(1_794_616_475), UsageFormat.EpochDate(1_794_616_475));
    }

    [Test]
    public static void WindowClampsPercent()
    {
        Check.Equal(100.0, new UsageWindow("a", "a", 130, null).UsedPercent);
        Check.Equal(0.0, new UsageWindow("a", "a", double.NaN, null).UsedPercent);
    }

    [Test]
    public static void CompactNumbers()
    {
        Check.Equal("1.2M", UsageFormat.CompactNumber(1_234_567));
        Check.Equal("12K", UsageFormat.CompactNumber(12_345));
        Check.Equal("1.2K", UsageFormat.CompactNumber(1_234));
        Check.Equal("999", UsageFormat.CompactNumber(999));
    }
}

internal static class NetworkErrorTests
{
    [Test]
    public static void FriendlyMessages()
    {
        Check.Equal("api.anthropic.com 응답이 늦어요(시간 초과).",
            Http.FriendlyMessage(new TaskCanceledException("t", new TimeoutException()), "api.anthropic.com", online: true));
        Check.Equal("인터넷에 연결돼 있지 않아요.",
            Http.FriendlyMessage(new HttpRequestException(HttpRequestError.NameResolutionError), "x", online: false));
        Check.Equal("x 주소를 찾지 못했어요.",
            Http.FriendlyMessage(new HttpRequestException(HttpRequestError.NameResolutionError), "x", online: true));
    }

    [Test]
    public static void TransientErrorsAreRetried()
    {
        Check.True(Http.IsTransient(new TaskCanceledException("t", new TimeoutException())), "시간 초과");
        Check.True(Http.IsTransient(new HttpRequestException(HttpRequestError.ResponseEnded)), "끊김");
        Check.True(!Http.IsTransient(new HttpRequestException(HttpRequestError.InvalidResponse)), "잘못된 응답");
    }

    [Test]
    public static async Task LocalRequestsStayOnLoopback()
    {
        try
        {
            await Http.SendLocalAsync(new Uri("https://example.com/x"));
            throw new CheckFailed("루프백이 아닌 주소로 보냈어요.");
        }
        catch (ArgumentException)
        {
        }
    }
}

internal static class CommandTests
{
    [Test]
    public static void CmdArgumentsAreQuotedStrictly()
    {
        Check.Equal("-p", CommandRunner.QuoteForCmd("-p"));
        Check.Equal("settings.json", CommandRunner.QuoteForCmd("settings.json"));
        Check.Equal("\"/usage list\"", CommandRunner.QuoteForCmd("/usage list"));
        Check.Equal("\"\"", CommandRunner.QuoteForCmd(""));
        Check.Throws<ArgumentException>(() => CommandRunner.QuoteForCmd("a\"b"));
        Check.Throws<ArgumentException>(() => CommandRunner.QuoteForCmd("%PATH%"));
        Check.Throws<ArgumentException>(() => CommandRunner.QuoteForCmd("a!b"));
        Check.True(CommandRunner.IsBatchFile(@"C:\Users\me\AppData\Roaming\npm\codex.CMD"), ".CMD");
        Check.True(!CommandRunner.IsBatchFile(@"C:\Users\me\.local\bin\claude.exe"), ".exe");
    }
}
