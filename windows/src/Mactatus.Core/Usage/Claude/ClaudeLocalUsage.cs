namespace Mactatus.Core.Usage.Claude;

/// <summary>
/// Claude Code 로컬 로그(JSONL)에서 오늘 쓴 토큰을 센다. 대화 내용은 읽지 않고 <c>usage</c>만 본다.
/// 바뀐 파일만 다시 읽도록 파일별 결과를 캐시한다.
/// </summary>
internal sealed class ClaudeLocalUsage(Func<IEnumerable<string>>? roots = null)
{
    private sealed record FileTotals(DateTime Modified, DateTime Day, long OutputTokens, long InputTokens, int Messages);

    private static readonly byte[] UsageMarker = "\"usage\""u8.ToArray();

    private readonly Dictionary<string, FileTotals> cache = new(StringComparer.OrdinalIgnoreCase);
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
                if (!cache.TryGetValue(file.FullName, out var totals) || totals.Modified != file.LastWriteTimeUtc || totals.Day != today)
                {
                    totals = Read(file.FullName, file.LastWriteTimeUtc, today);
                    cache[file.FullName] = totals;
                }
                output += totals.OutputTokens;
                input += totals.InputTokens;
                messages += totals.Messages;
            }
            foreach (var stale in cache.Keys.Where(key => !live.Contains(key)).ToList()) cache.Remove(stale);
        }
        if (messages == 0) return [];
        return [$"오늘: 응답 {messages}개 · 입력 {UsageFormat.CompactNumber(input)} · 출력 {UsageFormat.CompactNumber(output)} 토큰"];
    }

    internal static (long Output, long Input, int Messages) Count(ReadOnlySpan<byte> data, DateTime today)
    {
        var start = new DateTimeOffset(today, TimeZoneInfo.Local.GetUtcOffset(today));
        var seen = new HashSet<string>();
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

    private static FileTotals Read(string path, DateTime modified, DateTime today)
    {
        var data = SharedFile.ReadAllBytes(path);
        if (data is null) return new FileTotals(modified, today, 0, 0, 0);
        var (output, input, messages) = Count(data, today);
        return new FileTotals(modified, today, output, input, messages);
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
