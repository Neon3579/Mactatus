// 비공식: Antigravity 앱의 로컬 language_server(RetrieveUserQuotaSummary·GetUserStatus).
// 요청 형식은 macOS 27.0.1에서 확인했고, Windows 11(10.0.26300)에서도 같은 요청으로 한도를 읽었다(2026-12-18).
// - 접속 정보 파일 %USERPROFILE%\.gemini\antigravity\daemon\hub_<포트>.json(pid·httpsPort·httpPort·lsVersion·csrfToken)은
//   Windows 11에서 확인했다(2026-12-18). 명령줄에는 --csrf_token이 없어 이 파일로 접속한다.
// - 다른 프로세스의 명령줄은 문서에 없는 NtQueryInformationProcess(ProcessCommandLineInformation = 60)로 읽는다
//   (Windows 8.1부터 있는 값. 같은 사용자의 프로세스만 읽힌다).
using System.Buffers.Binary;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text;
using System.Text.Json.Nodes;
using Microsoft.Win32.SafeHandles;

namespace Mactatus.Core.Usage.Gemini;

/// <summary>
/// Antigravity 앱(IDE·CLI 아님)이 띄운 language_server에 한도를 묻는다.
/// - 접속 토큰(CSRF): 명령줄 <c>--csrf_token</c>(예전 버전) → daemon 파일의 <c>csrfToken</c>
/// - 포트: 실행 때 정해지므로 그 프로세스가 열어 둔 TCP 대기 포트와 daemon 파일에 적힌 포트를 쓴다
/// 토큰은 메모리에서만 쓰고, 토큰을 가진 그 프로세스의 루프백 포트로만 보낸다.
/// </summary>
public static class AntigravityQuota
{
    /// <summary>접속할 루프백 주소. Host는 URL에 그대로 넣는 형태("127.0.0.1", "[::1]").</summary>
    public readonly record struct Address(string Host, int Port);

    /// <summary>실행 중인 Antigravity 앱 language_server(토큰을 못 찾았으면 Csrf가 null).</summary>
    internal sealed class Candidate(int pid, string? csrf, IReadOnlyList<Address> knownAddresses)
    {
        public int Pid { get; } = pid;
        public string? Csrf { get; } = csrf;
        public IReadOnlyList<Address> KnownAddresses { get; } = knownAddresses;
        public override string ToString() => $"Candidate({Pid})";
    }

    /// <summary>daemon 파일 한 개(토큰은 ToString에 넣지 않는다).</summary>
    internal sealed class DaemonEntry(int pid, string csrf, IReadOnlyList<Address> addresses)
    {
        public int Pid { get; } = pid;
        public string Csrf { get; } = csrf;
        public IReadOnlyList<Address> Addresses { get; } = addresses;
        public override string ToString() => $"DaemonEntry({Pid})";
    }

    public static async Task<UsageSnapshot> FetchAsync(CancellationToken cancellation)
    {
        if (!OperatingSystem.IsWindows()) throw UsageIssue.Unsupported("이 운영체제에서는 Antigravity 한도를 읽지 못해요.");
        var candidates = FindCandidates();
        if (candidates.Count == 0) throw UsageIssue.NeedsAction("Antigravity 앱을 켜면 Gemini 한도를 볼 수 있어요.");

        bool tokenFound = false, portFound = false;
        var statuses = new List<int>();
        UsageIssue? unreadable = null;
        foreach (var candidate in candidates)
        {
            if (candidate.Csrf is not { } csrf) continue;
            tokenFound = true;
            var addresses = MergeAddresses(TcpListeners.ForProcess(candidate.Pid), candidate.KnownAddresses);
            portFound |= addresses.Count > 0;
            // 2.34 이후는 실행 때 정한 HTTPS 포트에서 답한다는 보고가 있다. 예전 버전을 위해 HTTP도 묻는다
            foreach (var scheme in (string[])["https", "http"])
            {
                foreach (var address in addresses)
                {
                    HttpResult response;
                    try
                    {
                        response = await Http.SendLocalAsync(RpcUrl(scheme, address, "RetrieveUserQuotaSummary"), Headers(csrf),
                            RequestBody(), cancellation).ConfigureAwait(false);
                    }
                    catch (UsageIssue)
                    {
                        continue;
                    }
                    if (response.Status != 200)
                    {
                        statuses.Add(response.Status);
                        continue;
                    }
                    try
                    {
                        var snapshot = GeminiQuotaParser.FromAntigravitySummary(response.Body, null, DateTimeOffset.Now);
                        return snapshot with { Plan = await PlanNameAsync(scheme, address, csrf, cancellation).ConfigureAwait(false) };
                    }
                    catch (UsageIssue problem)
                    {
                        // 다른 서버가 200으로 답했을 수도 있으니 나머지 포트도 묻는다
                        unreadable ??= problem;
                    }
                }
            }
        }
        throw unreadable ?? Diagnose(tokenFound, portFound, statuses);
    }

    /// <summary>어디서 막혔는지 화면에 알린다(토큰 값은 넣지 않는다).</summary>
    public static UsageIssue Diagnose(bool tokenFound, bool portFound, IReadOnlyList<int> statuses)
    {
        if (!tokenFound)
            return UsageIssue.Failed("Antigravity는 켜져 있지만 접속 정보를 찾지 못했어요. Antigravity 업데이트로 방식이 바뀐 것 같아요.");
        if (!portFound) return UsageIssue.Failed("Antigravity 한도 서버의 포트를 찾지 못했어요.");
        if (statuses.Contains(401) || statuses.Contains(403))
            return UsageIssue.Failed("Antigravity가 한도 요청을 거부했어요(접속 정보가 맞지 않아요).");
        if (statuses.Contains(404))
            return UsageIssue.Failed("Antigravity가 한도 요청을 알아듣지 못했어요(HTTP 404). 업데이트로 요청 방식이 바뀐 것 같아요.");
        // 400은 HTTPS 포트에 HTTP로 물었을 때 나오는 답이라 원인으로 보지 않는다
        foreach (var status in statuses)
        {
            if (status != 400) return UsageIssue.Failed($"Antigravity에서 한도 정보를 받지 못했어요(HTTP {status}).");
        }
        return UsageIssue.Failed("Antigravity 한도 서버에 연결하지 못했어요.");
    }

    // 요청

    private static JsonObject RequestBody() => new()
    {
        ["metadata"] = new JsonObject
        {
            ["ideName"] = "antigravity",
            ["extensionName"] = "antigravity",
            ["locale"] = "en",
            ["ideVersion"] = "unknown",
        },
    };

    private static Dictionary<string, string> Headers(string csrf) => new()
    {
        ["X-Codeium-Csrf-Token"] = csrf,
        ["Connect-Protocol-Version"] = "1",
    };

    private static Uri RpcUrl(string scheme, Address address, string method) =>
        new($"{scheme}://{address.Host}:{address.Port}/exa.language_server_pb.LanguageServerService/{method}");

    private static async Task<string?> PlanNameAsync(string scheme, Address address, string csrf, CancellationToken cancellation)
    {
        try
        {
            var response = await Http.SendLocalAsync(RpcUrl(scheme, address, "GetUserStatus"), Headers(csrf), RequestBody(), cancellation)
                .ConfigureAwait(false);
            if (response.Status != 200) return null;
            return Json.String(Json.Get(Json.Object(response.Body), "userStatus", "planStatus", "planInfo", "planName"));
        }
        catch (UsageIssue)
        {
            return null;
        }
    }

    // 서버 찾기

    /// <summary>
    /// 이름이 language_server로 시작하는 프로세스 가운데 앱이 띄운 것.
    /// daemon 파일에 적힌 pid이거나, 명령줄의 <c>--app_data_dir</c>가 앱 폴더인 것만 쓴다.
    /// </summary>
    [SupportedOSPlatform("windows")]
    private static List<Candidate> FindCandidates()
    {
        var daemon = DaemonEntries();
        var candidates = new List<Candidate>();
        foreach (var pid in LanguageServerPids())
        {
            var arguments = ProcessCommandLine.Read(pid) is { } line ? CommandLineArguments.Split(line) : null;
            daemon.TryGetValue(pid, out var entry);
            if (entry is null && (arguments is null || !IsAppServer(arguments))) continue;
            var csrf = (arguments is null ? null : NonEmpty(Option("--csrf_token", arguments))) ?? entry?.Csrf;
            candidates.Add(new Candidate(pid, csrf, entry?.Addresses ?? []));
        }
        return candidates;
    }

    private static List<int> LanguageServerPids()
    {
        var pids = new List<int>();
        foreach (var process in Process.GetProcesses())
        {
            using (process)
            {
                try
                {
                    if (process.ProcessName.StartsWith("language_server", StringComparison.OrdinalIgnoreCase)) pids.Add(process.Id);
                }
                catch (InvalidOperationException)
                {
                    // 그사이 끝난 프로세스
                }
            }
        }
        return pids;
    }

    /// <summary>앱이 띄운 서버만(IDE는 <c>--app_data_dir antigravity-ide</c>, CLI는 별도 폴더라 빠진다).</summary>
    public static bool IsAppServer(IReadOnlyList<string> arguments)
    {
        if (Option("--app_data_dir", arguments) is not { } folder) return false;
        folder = folder.TrimEnd('/', '\\');
        return folder.Equals("antigravity", StringComparison.OrdinalIgnoreCase)
            || folder.EndsWith("/antigravity", StringComparison.OrdinalIgnoreCase)
            || folder.EndsWith("\\antigravity", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary><c>--name value</c> 또는 <c>--name=value</c>의 값. 값이 비었거나 다음 옵션이 오면 null.</summary>
    public static string? Option(string name, IReadOnlyList<string> arguments)
    {
        for (var index = 0; index < arguments.Count; index++)
        {
            var argument = arguments[index];
            string? value;
            if (argument == name) value = index + 1 < arguments.Count ? arguments[index + 1] : null;
            else if (argument.StartsWith(name + "=", StringComparison.Ordinal)) value = argument[(name.Length + 1)..];
            else continue;
            return string.IsNullOrEmpty(value) || value.StartsWith("--", StringComparison.Ordinal) ? null : value;
        }
        return null;
    }

    /// <summary>TCP 표의 주소 다음에 daemon 파일의 포트를 붙이고(중복 제외), 포트 순으로 정렬한다.</summary>
    internal static List<Address> MergeAddresses(IEnumerable<Address> listening, IEnumerable<Address> known) =>
        listening.Concat(known)
            .Where(address => address.Port is >= 1 and <= 65535)
            .Distinct()
            .OrderBy(address => address.Port)
            .ThenBy(address => address.Host, StringComparer.Ordinal)
            .ToList();

    /// <summary>
    /// <c>%USERPROFILE%\.gemini\antigravity\daemon\*.json</c>. 읽기만 한다.
    /// Antigravity는 끝날 때 이 파일을 지우지 않아 몇 주 치(Windows 2.38에서 140개 넘게)가 쌓이고,
    /// 프로세스 번호가 다시 쓰이면 같은 번호의 파일이 여럿일 수 있다. 그때는 가장 최근에 쓴 파일을 쓴다.
    /// </summary>
    private static Dictionary<int, DaemonEntry> DaemonEntries()
    {
        var entries = new Dictionary<int, DaemonEntry>();
        List<FileInfo> files;
        try
        {
            files = new DirectoryInfo(Path.Combine(UserPaths.Home, ".gemini", "antigravity", "daemon"))
                .EnumerateFiles("*.json")
                .OrderBy(file => file.LastWriteTimeUtc)
                .ToList();
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return entries;
        }
        foreach (var file in files)
        {
            if (SharedFile.ReadAllBytes(file.FullName) is { } data && ParseDaemon(data) is { } entry) entries[entry.Pid] = entry;
        }
        return entries;
    }

    /// <summary>daemon 파일(pid·httpsPort·httpPort·lsVersion·csrfToken). 토큰이 없으면 null.</summary>
    internal static DaemonEntry? ParseDaemon(ReadOnlySpan<byte> data)
    {
        if (Json.Object(data) is not { } root || WholeNumber(root["pid"]) is not { } pid || pid <= 0) return null;
        if (NonEmpty(Json.String(root["csrfToken"])) is not { } csrf) return null;
        var addresses = new List<Address>();
        foreach (var key in (string[])["httpsPort", "httpPort"])
        {
            if (WholeNumber(root[key]) is { } port and >= 1 and <= 65535) addresses.Add(new Address("127.0.0.1", port));
        }
        return new DaemonEntry(pid, csrf, addresses);
    }

    private static int? WholeNumber(JsonNode? node) =>
        Json.Double(node) is { } number && number == Math.Floor(number) && number is >= int.MinValue and <= int.MaxValue ? (int)number : null;

    private static string? NonEmpty(string? text) => string.IsNullOrWhiteSpace(text) ? null : text.Trim();
}

/// <summary>Windows 명령줄을 인자로 나눈다(Microsoft C 런타임 규칙: 따옴표, 따옴표 앞 역슬래시).</summary>
internal static class CommandLineArguments
{
    public static List<string> Split(string commandLine)
    {
        var arguments = new List<string>();
        var current = new StringBuilder();
        var index = 0;
        var length = commandLine.Length;

        // 실행 파일 이름: 따옴표만 벗기고 역슬래시는 그대로 둔다
        var quoted = false;
        while (index < length && (quoted || !IsSpace(commandLine[index])))
        {
            if (commandLine[index] == '"') quoted = !quoted;
            else current.Append(commandLine[index]);
            index++;
        }
        arguments.Add(current.ToString());

        while (true)
        {
            while (index < length && IsSpace(commandLine[index])) index++;
            if (index >= length) break;
            current.Clear();
            quoted = false;
            while (index < length)
            {
                var character = commandLine[index];
                if (!quoted && IsSpace(character)) break;
                if (character == '\\')
                {
                    var start = index;
                    while (index < length && commandLine[index] == '\\') index++;
                    var slashes = index - start;
                    if (index < length && commandLine[index] == '"')
                    {
                        // 역슬래시 2n개 + " → 역슬래시 n개(따옴표는 구분자), 2n+1개 + " → 역슬래시 n개 + 따옴표 글자
                        current.Append('\\', slashes / 2);
                        if (slashes % 2 == 1)
                        {
                            current.Append('"');
                            index++;
                        }
                    }
                    else
                    {
                        current.Append('\\', slashes);
                    }
                    continue;
                }
                if (character == '"')
                {
                    // 따옴표 안의 "" → 따옴표 글자 하나
                    if (quoted && index + 1 < length && commandLine[index + 1] == '"')
                    {
                        current.Append('"');
                        index += 2;
                        continue;
                    }
                    quoted = !quoted;
                    index++;
                    continue;
                }
                current.Append(character);
                index++;
            }
            arguments.Add(current.ToString());
        }
        return arguments;
    }

    private static bool IsSpace(char character) => character is ' ' or '\t';
}

/// <summary>다른 프로세스의 명령줄(문서에 없는 NtQueryInformationProcess 정보 클래스 60).</summary>
[SupportedOSPlatform("windows")]
internal static unsafe partial class ProcessCommandLine
{
    private const int ProcessCommandLineInformation = 60;
    private const uint ProcessQueryLimitedInformation = 0x1000;
    private const int MaxLength = 1 << 20;

    public static string? Read(int pid)
    {
        using var handle = OpenProcess(ProcessQueryLimitedInformation, 0, (uint)pid);
        if (handle.IsInvalid) return null;
        // 처음에는 크기만 묻는다(STATUS_INFO_LENGTH_MISMATCH와 함께 필요한 크기가 돌아온다)
        _ = NtQueryInformationProcess(handle, ProcessCommandLineInformation, null, 0, out var needed);
        if (needed < sizeof(UnicodeString) || needed > MaxLength) return null;
        var buffer = (byte*)NativeMemory.Alloc((nuint)needed);
        try
        {
            if (NtQueryInformationProcess(handle, ProcessCommandLineInformation, buffer, needed, out _) < 0) return null;
            var text = (UnicodeString*)buffer;
            var start = (byte*)text->Buffer;
            // 문자열은 같은 버퍼 안(구조체 바로 뒤)에 있어야 한다
            if (start < buffer + sizeof(UnicodeString) || start + text->Length > buffer + needed) return null;
            return text->Length == 0 ? null : new string(text->Buffer, 0, text->Length / 2);
        }
        finally
        {
            NativeMemory.Free(buffer);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct UnicodeString
    {
        public ushort Length;
        public ushort MaximumLength;
        public char* Buffer;
    }

    [LibraryImport("kernel32.dll", SetLastError = true)]
    private static partial SafeProcessHandle OpenProcess(uint access, int inheritHandle, uint processId);

    [LibraryImport("ntdll.dll")]
    private static partial int NtQueryInformationProcess(SafeProcessHandle process, int informationClass, void* information, int length, out int returnLength);
}

/// <summary>TCP 대기 소켓 표(GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER).</summary>
internal static unsafe partial class TcpListeners
{
    private const int AddressFamilyIPv4 = 2;
    private const int AddressFamilyIPv6 = 23;
    private const int TableOwnerPidListener = 3;
    private const uint ErrorInsufficientBuffer = 122;
    private const int IPv4RowSize = 24;
    private const int IPv6RowSize = 56;

    /// <summary>그 프로세스가 루프백(또는 모든 주소)에서 기다리는 포트.</summary>
    [SupportedOSPlatform("windows")]
    public static List<AntigravityQuota.Address> ForProcess(int pid)
    {
        var addresses = ParseIPv4(Table(AddressFamilyIPv4), pid);
        addresses.AddRange(ParseIPv6(Table(AddressFamilyIPv6), pid));
        return addresses;
    }

    /// <summary>MIB_TCPTABLE_OWNER_PID: 개수(4바이트) 뒤에 24바이트 행(state·localAddr·localPort·remoteAddr·remotePort·pid).</summary>
    internal static List<AntigravityQuota.Address> ParseIPv4(ReadOnlySpan<byte> table, int pid)
    {
        var addresses = new List<AntigravityQuota.Address>();
        foreach (var row in Rows(table, IPv4RowSize))
        {
            var span = table.Slice(row, IPv4RowSize);
            if (BinaryPrimitives.ReadInt32LittleEndian(span[20..]) != pid) continue;
            string? host = span.Slice(4, 4) switch
            {
                [127, 0, 0, 1] or [0, 0, 0, 0] => "127.0.0.1",
                _ => null,
            };
            if (host is not null && NetworkPort(span[8..]) is { } port) addresses.Add(new(host, port));
        }
        return addresses;
    }

    /// <summary>MIB_TCP6TABLE_OWNER_PID: 개수(4바이트) 뒤에 56바이트 행(localAddr 16·scope·localPort·remoteAddr 16·scope·remotePort·state·pid).</summary>
    internal static List<AntigravityQuota.Address> ParseIPv6(ReadOnlySpan<byte> table, int pid)
    {
        var addresses = new List<AntigravityQuota.Address>();
        foreach (var row in Rows(table, IPv6RowSize))
        {
            var span = table.Slice(row, IPv6RowSize);
            if (BinaryPrimitives.ReadInt32LittleEndian(span[52..]) != pid) continue;
            var local = span[..16];
            // ::1(루프백) 또는 ::(모든 주소)
            if (local[..15].IndexOfAnyExcept((byte)0) >= 0 || local[15] > 1) continue;
            if (NetworkPort(span[20..]) is { } port) addresses.Add(new("[::1]", port));
        }
        return addresses;
    }

    /// <summary>행 시작 위치들(표가 잘려 있으면 온전한 행까지만).</summary>
    private static List<int> Rows(ReadOnlySpan<byte> table, int rowSize)
    {
        var rows = new List<int>();
        if (table.Length < 4) return rows;
        var count = BinaryPrimitives.ReadUInt32LittleEndian(table);
        for (long index = 0; index < count; index++)
        {
            var offset = 4 + index * rowSize;
            if (offset + rowSize > table.Length) break;
            rows.Add((int)offset);
        }
        return rows;
    }

    /// <summary>DWORD에 네트워크 바이트 순서(빅 엔디언)로 든 포트.</summary>
    private static int? NetworkPort(ReadOnlySpan<byte> value)
    {
        var port = (value[0] << 8) | value[1];
        return port is >= 1 and <= 65535 ? port : null;
    }

    [SupportedOSPlatform("windows")]
    private static byte[] Table(int family)
    {
        for (var attempt = 0; attempt < 4; attempt++)
        {
            var size = 0;
            var result = GetExtendedTcpTable(null, ref size, 0, family, TableOwnerPidListener, 0);
            if (result != ErrorInsufficientBuffer || size <= 0) return [];
            // 그사이 소켓이 늘어날 수 있어 조금 넉넉하게 잡는다
            var buffer = new byte[size + 1024];
            size = buffer.Length;
            fixed (byte* pointer = buffer)
            {
                result = GetExtendedTcpTable(pointer, ref size, 0, family, TableOwnerPidListener, 0);
            }
            if (result == 0) return buffer;
            if (result != ErrorInsufficientBuffer) return [];
        }
        return [];
    }

    [LibraryImport("iphlpapi.dll")]
    private static partial uint GetExtendedTcpTable(byte* table, ref int size, int order, int family, int tableClass, uint reserved);
}
