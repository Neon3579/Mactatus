namespace Mactatus.Core.Usage.Claude;

/// <summary>
/// Claude Code 로컬 로그(JSONL)에서 오늘 쓴 토큰을 센다. 대화 내용은 읽지 않고 <c>usage</c>만 본다.
/// 로그는 뒤에 붙기만 하므로 파일마다 어디까지 읽었는지 기억하고, 새로 붙은 부분만 읽는다
/// (긴 세션의 로그는 수십 MB라 통째로 다시 읽으면 메모리를 많이 쓴다).
/// </summary>
internal sealed class ClaudeLocalUsage(Func<IEnumerable<string>>? roots = null)
{
    /// <summary>파일 하나를 어디까지 읽었는지와 그때까지의 합계.</summary>
    private sealed class FileState(DateTime day)
    {
        public DateTime Day { get; } = day;
        /// <summary>다 읽은 줄의 끝(아직 다 쓰지 않은 마지막 줄은 다음에 다시 읽는다)</summary>
        public long Offset { get; set; }
        public long OutputTokens { get; set; }
        public long InputTokens { get; set; }
        public int Messages { get; set; }
        public HashSet<string> Seen { get; } = [];
    }

    /// <summary>큰 객체 영역(85,000바이트 이상)에 들어가지 않는 크기. 더 긴 줄을 만나면 그때만 키운다.</summary>
    private const int ChunkSize = 64 * 1024;

    private static readonly byte[] UsageMarker = "\"usage\""u8.ToArray();

    private readonly Dictionary<string, FileState> cache = new(StringComparer.OrdinalIgnoreCase);
    private readonly Lock gate = new();
    private readonly Func<IEnumerable<string>> roots = roots ?? DefaultRoots;

    public IReadOnlyList<string> TodayNotes(DateTimeOffset now)
    {
        var today = now.ToLocalTime().Date;
        long output = 0, input = 0;
        var messages = 0;
        lock (gate)
        {
            var live = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var file in RecentLogFiles(today))
            {
                live.Add(file.FullName);
                if (!cache.TryGetValue(file.FullName, out var state) || state.Day != today)
                {
                    state = new FileState(today);
                    cache[file.FullName] = state;
                }
                // 쓰는 중인 파일은 폴더 목록의 크기·시각이 늦게 바뀔 수 있어 매번 열어 본다(새로 붙은 게 없으면 바로 끝난다)
                Update(file.FullName, state);
                output += state.OutputTokens;
                input += state.InputTokens;
                messages += state.Messages;
            }
            foreach (var stale in cache.Keys.Where(key => !live.Contains(key)).ToList()) cache.Remove(stale);
        }
        if (messages == 0) return [];
        return [$"오늘: 응답 {messages}개 · 입력 {UsageFormat.CompactNumber(input)} · 출력 {UsageFormat.CompactNumber(output)} 토큰"];
    }

    internal static (long Output, long Input, int Messages) Count(ReadOnlySpan<byte> data, DateTime today) => Count(data, today, []);

    /// <summary>완성된 줄들에서 오늘의 응답을 센다. 같은 응답(메시지 ID·요청 ID)은 <paramref name="seen"/>으로 한 번만.</summary>
    private static (long Output, long Input, int Messages) Count(ReadOnlySpan<byte> data, DateTime today, HashSet<string> seen)
    {
        var start = new DateTimeOffset(today, TimeZoneInfo.Local.GetUtcOffset(today));
        long output = 0, input = 0;
        var messages = 0;
        while (!data.IsEmpty)
        {
            var end = data.IndexOf((byte)'\n');
            var line = end < 0 ? data : data[..end];
            data = end < 0 ? [] : data[(end + 1)..];
            // 빠른 걸러내기: usage가 없는 줄은 JSON을 풀지 않는다
            if (line.Length <= 20 || line.IndexOf(UsageMarker) < 0) continue;
            if (Json.Object(line) is not { } row
                || Json.String(row["type"]) != "assistant"
                || row["message"] is not System.Text.Json.Nodes.JsonObject message
                || message["usage"] is not System.Text.Json.Nodes.JsonObject usage
                || UsageFormat.ParseDate(Json.String(row["timestamp"])) is not { } stamp
                || stamp < start) continue;
            var key = $"{Json.String(message["id"])}|{Json.String(row["requestId"])}";
            if (!seen.Add(key)) continue;
            output += Json.Integer(usage["output_tokens"]) ?? 0;
            input += (Json.Integer(usage["input_tokens"]) ?? 0) + (Json.Integer(usage["cache_creation_input_tokens"]) ?? 0);
            messages += 1;
        }
        return (output, input, messages);
    }

    /// <summary>
    /// 지난번에 읽은 곳부터 끝까지 조각씩 읽어 센다. 파일이 줄었으면(새로 쓰임) 처음부터 다시 센다.
    /// 끝에 아직 줄바꿈이 없는 줄은 세지 않고 남겨 둔다.
    /// </summary>
    private static void Update(string path, FileState state)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, 1, FileOptions.SequentialScan);
            var length = stream.Length;
            if (length < state.Offset)
            {
                state.Offset = 0;
                state.OutputTokens = state.InputTokens = 0;
                state.Messages = 0;
                state.Seen.Clear();
            }
            stream.Position = state.Offset;
            var buffer = System.Buffers.ArrayPool<byte>.Shared.Rent(ChunkSize);
            try
            {
                var filled = 0;
                while (true)
                {
                    if (filled == buffer.Length)
                    {
                        // 한 줄이 조각보다 길다: 조각을 키운다
                        var bigger = System.Buffers.ArrayPool<byte>.Shared.Rent(buffer.Length * 2);
                        buffer.AsSpan(0, filled).CopyTo(bigger);
                        System.Buffers.ArrayPool<byte>.Shared.Return(buffer);
                        buffer = bigger;
                    }
                    var read = stream.Read(buffer, filled, buffer.Length - filled);
                    if (read == 0) break;
                    filled += read;
                    var complete = buffer.AsSpan(0, filled).LastIndexOf((byte)'\n') + 1;
                    if (complete == 0) continue;
                    var (output, input, messages) = Count(buffer.AsSpan(0, complete), state.Day, state.Seen);
                    state.OutputTokens += output;
                    state.InputTokens += input;
                    state.Messages += messages;
                    state.Offset += complete;
                    buffer.AsSpan(complete, filled - complete).CopyTo(buffer);
                    filled -= complete;
                }
            }
            finally
            {
                System.Buffers.ArrayPool<byte>.Shared.Return(buffer);
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            // 다음에 다시 읽는다
        }
    }

    /// <summary>CLI와 데스크톱 앱 세션 로그 중 오늘 수정된 파일.</summary>
    private IEnumerable<FileInfo> RecentLogFiles(DateTime today)
    {
        var options = new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint };
        foreach (var root in roots())
        {
            IEnumerable<FileInfo> files;
            try
            {
                var directory = new DirectoryInfo(root);
                if (!directory.Exists) continue;
                files = directory.EnumerateFiles("*.jsonl", options).Where(file => file.LastWriteTime >= today).ToList();
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Security.SecurityException)
            {
                continue;
            }
            foreach (var file in files) yield return file;
        }
    }

    private static IEnumerable<string> DefaultRoots()
    {
        yield return Path.Combine(ClaudeCredentials.ConfigDirectory, "projects");
        yield return Path.Combine(UserPaths.Home, ".config", "claude", "projects");
        // 데스크톱 앱(Cowork 등) 세션. Windows 위치는 macOS 구조를 보고 짐작한 것이라 아직 확인하지 못했다
        var appData = Path.Combine(UserPaths.RoamingAppData, "Claude");
        foreach (var sub in new[] { "local-agent-mode-sessions", "claude-code-sessions" })
        {
            foreach (var projects in FindProjectDirectories(Path.Combine(appData, sub), depth: 0)) yield return projects;
        }
    }

    /// <summary>데스크톱 앱 세션 폴더 안의 <c>.claude\projects</c>들.</summary>
    private static IEnumerable<string> FindProjectDirectories(string directory, int depth)
    {
        if (depth > 8) yield break;
        foreach (var child in Subdirectories(directory))
        {
            if (Path.GetFileName(child) == "projects" && Path.GetFileName(directory) == ".claude")
            {
                yield return child;
                continue;
            }
            foreach (var found in FindProjectDirectories(child, depth + 1)) yield return found;
        }
    }

    private static string[] Subdirectories(string directory)
    {
        try
        {
            return Directory.Exists(directory) ? Directory.GetDirectories(directory) : [];
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }
}
