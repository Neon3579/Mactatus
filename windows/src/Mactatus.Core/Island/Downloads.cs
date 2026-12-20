namespace Mactatus.Core.Island;

/// <summary>
/// 브라우저가 받는 중인 파일의 이름 규칙. Chrome·Edge는 ".crdownload", Firefox는 ".part"로 받다가
/// 다 받으면 원래 이름으로 바꾼다. 받기 시작할 때 이름을 아직 모르면 Chrome은 "Unconfirmed 123.crdownload"
/// (한국어 Chrome은 "확인되지 않음 123.crdownload")로 만든다.
/// </summary>
public static class DownloadNames
{
    private static readonly HashSet<string> PartialExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".crdownload", ".part", ".partial", ".download", ".opdownload",
    };

    private static readonly string[] UnconfirmedPrefixes = ["Unconfirmed ", "확인되지 않음 "];

    public static bool IsPartial(string path) => PartialExtensions.Contains(Path.GetExtension(path));

    /// <summary>다 받은 뒤의 이름. 아직 이름을 모르면 null.</summary>
    public static string? FinalName(string path)
    {
        var name = Path.GetFileName(path);
        if (!IsPartial(name)) return name;
        var final = Path.GetFileNameWithoutExtension(name);
        if (final.Length == 0 || UnconfirmedPrefixes.Any(prefix => final.StartsWith(prefix, StringComparison.Ordinal))) return null;
        return final;
    }
}

/// <summary>받는 중인 파일 하나(크기와 속도만 안다. 전체 크기는 브라우저만 알아서 진행률은 없다).</summary>
public sealed record DownloadItem(string Path, string? Name, long Bytes, double? BytesPerSecond);

/// <summary>최근 몇 초 동안 늘어난 크기로 속도를 잰다.</summary>
public sealed class RateMeter(TimeSpan window)
{
    private readonly Queue<(TimeSpan Time, long Bytes)> samples = new();

    public void Add(TimeSpan time, long bytes)
    {
        samples.Enqueue((time, bytes));
        while (samples.Count > 2 && time - samples.Peek().Time > window) samples.Dequeue();
    }

    /// <summary>초당 바이트. 두 번 넘게 재지 않았으면 null.</summary>
    public double? BytesPerSecond
    {
        get
        {
            if (samples.Count < 2) return null;
            var first = samples.Peek();
            var last = samples.Last();
            var seconds = (last.Time - first.Time).TotalSeconds;
            return seconds <= 0 ? null : Math.Max(0, (last.Bytes - first.Bytes) / seconds);
        }
    }
}
