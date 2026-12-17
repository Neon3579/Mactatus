using System.Buffers.Binary;
using Mactatus.Core.Usage;
using Mactatus.Core.Usage.Gemini;

namespace Mactatus.Core.Tests;

/// <summary>Windows에서 Antigravity language_server 찾기. 토큰·포트는 모두 지어낸 값이다.</summary>
internal static class AntigravityTests
{
    private static AntigravityQuota.Address V4(int port) => new("127.0.0.1", port);

    private static AntigravityQuota.Address V6(int port) => new("[::1]", port);

    [Test]
    public static void CommandLineSplitsLikeWindows()
    {
        var line = """
            "C:\Users\me\AppData\Local\Programs\Antigravity\resources\bin\language_server_windows_x64.exe" --standalone --csrf_token arg-token --app_data_dir antigravity --path "C:\a b\" next
            """;
        Check.Sequence(
            [@"C:\Users\me\AppData\Local\Programs\Antigravity\resources\bin\language_server_windows_x64.exe",
             "--standalone", "--csrf_token", "arg-token", "--app_data_dir", "antigravity", "--path", "C:\\a b\" next"],
            CommandLineArguments.Split(line.Trim()));
        // 역슬래시는 따옴표 앞에서만 특별하다: a\\b → 그대로, c\"d → c"d, "e\\\"f" → e\"f
        Check.Sequence(["a.exe", @"a\\b", "c\"d", @"e\""f"], CommandLineArguments.Split(@"a.exe a\\b c\""d ""e\\\""f"""));
        Check.Sequence(["a.exe", "x y", "z"], CommandLineArguments.Split("a.exe   \"x y\"\tz  "));
        Check.Sequence(["prog"], CommandLineArguments.Split("prog"));
    }

    [Test]
    public static void TokenFromArguments()
    {
        string? Token(params string[] arguments) => AntigravityQuota.Option("--csrf_token", arguments);
        Check.Equal("arg-token", Token("ls", "--csrf_token", "arg-token", "--app_data_dir", "antigravity"));
        Check.Equal("eq-token", Token("ls", "--csrf_token=eq-token"));
        // 값 없는 옵션 뒤의 다른 옵션을 토큰으로 착각하지 않는다
        Check.Null(Token("ls", "--csrf_token", "--app_data_dir", "antigravity"));
        Check.Null(Token("ls", "--csrf_token", ""));
        Check.Null(Token("ls", "--csrf_token"));
    }

    [Test]
    public static void OnlyTheDesktopAppServer()
    {
        Check.True(AntigravityQuota.IsAppServer(["ls", "--app_data_dir", "antigravity"]), "이름");
        Check.True(AntigravityQuota.IsAppServer(["ls", "--app_data_dir=antigravity"]), "=");
        Check.True(AntigravityQuota.IsAppServer(["ls", "--app_data_dir", @"C:\Users\me\.gemini\antigravity\"]), "Windows 경로");
        Check.True(AntigravityQuota.IsAppServer(["ls", "--app_data_dir", "/Users/me/.gemini/antigravity"]), "macOS 경로");
        Check.True(!AntigravityQuota.IsAppServer(["ls", "--app_data_dir", "antigravity-ide"]), "IDE");
        Check.True(!AntigravityQuota.IsAppServer(["ls", "--app_data_dir", @"C:\x\antigravity-ide"]), "IDE 경로");
        Check.True(!AntigravityQuota.IsAppServer(["ls", "--csrf_token", "x"]), "폴더 없음");
    }

    [Test]
    public static void DaemonFile()
    {
        var entry = Check.NotNull(AntigravityQuota.ParseDaemon(
            """{"pid": 4242, "httpsPort": 58653, "httpPort": 58654, "lsVersion": "1.0", "csrfToken": "file-token"}"""u8));
        Check.Equal(4242, entry.Pid);
        Check.Equal("file-token", entry.Csrf);
        Check.Sequence([V4(58653), V4(58654)], entry.Addresses);
        Check.True(!entry.ToString().Contains("file-token"), "ToString에 토큰이 없음");
        Check.Null(AntigravityQuota.ParseDaemon("""{"pid": 4242}"""u8), "토큰 없음");
        Check.Null(AntigravityQuota.ParseDaemon("""{"pid": 0, "csrfToken": "t"}"""u8), "pid 0");
        Check.Null(AntigravityQuota.ParseDaemon("""{"pid": 1.5, "csrfToken": "t"}"""u8), "pid 소수");
        Check.Equal(4242, AntigravityQuota.ParseDaemon("""{"pid": "4242", "csrfToken": "t", "httpsPort": 70000}"""u8)?.Pid);
    }

    /// <summary>MIB_TCPTABLE_OWNER_PID: 개수 + 24바이트 행.</summary>
    private static byte[] IPv4Table(params (byte[] Address, int Port, int Pid)[] rows)
    {
        var table = new byte[4 + rows.Length * 24];
        BinaryPrimitives.WriteUInt32LittleEndian(table, (uint)rows.Length);
        for (var i = 0; i < rows.Length; i++)
        {
            var row = table.AsSpan(4 + i * 24, 24);
            BinaryPrimitives.WriteUInt32LittleEndian(row, 2); // LISTEN
            rows[i].Address.CopyTo(row[4..]);
            BinaryPrimitives.WriteUInt16BigEndian(row[8..], (ushort)rows[i].Port);
            BinaryPrimitives.WriteInt32LittleEndian(row[20..], rows[i].Pid);
        }
        return table;
    }

    /// <summary>MIB_TCP6TABLE_OWNER_PID: 개수 + 56바이트 행.</summary>
    private static byte[] IPv6Table(params (byte[] Address, int Port, int Pid)[] rows)
    {
        var table = new byte[4 + rows.Length * 56];
        BinaryPrimitives.WriteUInt32LittleEndian(table, (uint)rows.Length);
        for (var i = 0; i < rows.Length; i++)
        {
            var row = table.AsSpan(4 + i * 56, 56);
            rows[i].Address.CopyTo(row);
            BinaryPrimitives.WriteUInt16BigEndian(row[20..], (ushort)rows[i].Port);
            BinaryPrimitives.WriteUInt32LittleEndian(row[48..], 2); // LISTEN
            BinaryPrimitives.WriteInt32LittleEndian(row[52..], rows[i].Pid);
        }
        return table;
    }

    [Test]
    public static void ListeningPortsFromTcpTables()
    {
        var v4 = IPv4Table(
            ([127, 0, 0, 1], 58653, 4242),
            ([0, 0, 0, 0], 58600, 4242),
            ([192, 168, 0, 10], 58700, 4242), // 루프백이 아니면 뺀다
            ([127, 0, 0, 1], 9000, 77)); // 다른 프로세스
        Check.Sequence([V4(58653), V4(58600)], TcpListeners.ParseIPv4(v4, 4242));

        var loopback = new byte[16];
        loopback[15] = 1;
        var other = new byte[16];
        other[0] = 0xfe;
        other[1] = 0x80;
        var v6 = IPv6Table((loopback, 58654, 4242), (new byte[16], 58655, 4242), (other, 58656, 4242));
        Check.Sequence([V6(58654), V6(58655)], TcpListeners.ParseIPv6(v6, 4242));

        // 잘린 표는 온전한 행까지만 읽는다
        Check.Sequence([V4(58653)], TcpListeners.ParseIPv4(v4.AsSpan(0, 4 + 24 + 10), 4242));
        Check.Equal(0, TcpListeners.ParseIPv4([], 4242).Count);
    }

    [Test]
    public static void AddressesAreMergedAndSorted()
    {
        var merged = AntigravityQuota.MergeAddresses([V4(58653), V6(58654), V4(58600)], [V4(58653), V4(58654)]);
        Check.Sequence([V4(58600), V4(58653), V4(58654), V6(58654)], merged);
    }

    [Test]
    public static void Diagnosis()
    {
        Check.True(AntigravityQuota.Diagnose(false, false, []).Message.Contains("접속 정보를 찾지 못했어요"), "토큰 없음");
        Check.True(AntigravityQuota.Diagnose(true, false, []).Message.Contains("포트"), "포트 없음");
        Check.True(AntigravityQuota.Diagnose(true, true, [400, 401]).Message.Contains("거부"), "401");
        Check.True(AntigravityQuota.Diagnose(true, true, [400, 404]).Message.Contains("404"), "404");
        Check.Equal("Antigravity에서 한도 정보를 받지 못했어요(HTTP 500).", AntigravityQuota.Diagnose(true, true, [400, 500]).Message);
        Check.Equal("Antigravity 한도 서버에 연결하지 못했어요.", AntigravityQuota.Diagnose(true, true, [400]).Message);
    }

    [Test]
    public static async Task NotWindowsIsUnsupported()
    {
        if (OperatingSystem.IsWindows()) return;
        try
        {
            await AntigravityQuota.FetchAsync(CancellationToken.None);
            throw new CheckFailed("실패해야 해요.");
        }
        catch (UsageIssue issue)
        {
            Check.Equal(IssueKind.Unsupported, issue.Kind);
        }
    }

    [Test]
    public static void EmptyCommandLine() => Check.Sequence([""], CommandLineArguments.Split(""));
}
