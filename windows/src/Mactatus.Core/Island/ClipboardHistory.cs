using System.Text.Json;
using System.Text.Json.Serialization;

namespace Mactatus.Core.Island;

public enum ClipboardKind
{
    Text,
    Image,
    Files,
}

/// <summary>클립보드 기록 하나.</summary>
/// <param name="ImageName">기록 폴더에 저장한 그림 파일 이름(그림일 때)</param>
/// <param name="ImageHash">같은 그림을 두 번 기록하지 않으려고 남기는 SHA-256(16진수)</param>
public sealed record ClipboardItem(
    Guid Id,
    ClipboardKind Kind,
    string? Text,
    string? ImageName,
    string? ImageHash,
    IReadOnlyList<string>? Paths,
    DateTimeOffset Date,
    bool IsPinned)
{
    public static ClipboardItem FromText(string text, DateTimeOffset now) => new(Guid.NewGuid(), ClipboardKind.Text, text, null, null, null, now, false);

    public static ClipboardItem FromImage(string name, string hash, DateTimeOffset now) => new(Guid.NewGuid(), ClipboardKind.Image, null, name, hash, null, now, false);

    public static ClipboardItem FromFiles(IReadOnlyList<string> paths, DateTimeOffset now) => new(Guid.NewGuid(), ClipboardKind.Files, null, null, null, paths, now, false);

    /// <summary>목록에 보일 한 줄.</summary>
    [JsonIgnore]
    public string Summary => Kind switch
    {
        ClipboardKind.Text => (Text ?? "").Split('\n').Select(line => line.Trim()).FirstOrDefault(line => line.Length > 0) ?? "",
        ClipboardKind.Image => "이미지",
        _ => Paths is { Count: > 0 } paths
            ? paths.Count == 1 ? FileName(paths[0]) : $"{FileName(paths[0])} 외 {paths.Count - 1}개"
            : "파일",
    };

    /// <summary>같은 내용인지(같은 글·같은 파일들·같은 그림).</summary>
    public bool SameContent(ClipboardItem other) => Kind == other.Kind && Kind switch
    {
        ClipboardKind.Text => Text == other.Text,
        ClipboardKind.Image => ImageHash is not null && ImageHash == other.ImageHash,
        _ => (Paths ?? []).SequenceEqual(other.Paths ?? [], StringComparer.OrdinalIgnoreCase),
    };

    private static string FileName(string path) => Path.GetFileName(path.TrimEnd('\\', '/')) is { Length: > 0 } name ? name : path;
}

/// <summary>기록 규칙(디스크와 떨어진 부분이라 테스트한다). 맥 버전 ClipboardRules와 같은 동작.</summary>
public static class ClipboardRules
{
    /// <summary>
    /// 비밀번호 관리자 등이 "기록하지 말라"고 표시하는 클립보드 형식(Windows 클립보드 기록·클라우드 동기화가 따르는 약속).
    /// <c>CanIncludeInClipboardHistory</c>는 값이 0일 때만 기록하지 않는다.
    /// </summary>
    public const string ExcludeFormat = "ExcludeClipboardContentFromMonitorProcessing";
    public const string ViewerIgnoreFormat = "Clipboard Viewer Ignore";
    public const string HistoryFormat = "CanIncludeInClipboardHistory";

    public static bool ShouldSkip(IReadOnlyCollection<string> formats, Func<string, int?> readNumber)
    {
        if (formats.Contains(ExcludeFormat) || formats.Contains(ViewerIgnoreFormat)) return true;
        return formats.Contains(HistoryFormat) && readNumber(HistoryFormat) == 0;
    }

    /// <summary>
    /// 새 항목을 맨 앞에 넣는다. 같은 내용은 하나만 남기고(고정 여부는 이어받음),
    /// 고정하지 않은 항목이 <paramref name="limit"/>개를 넘으면 오래된 것부터 뺀다. 빠진 항목도 돌려준다(그림 파일 정리용).
    /// </summary>
    public static (IReadOnlyList<ClipboardItem> Items, IReadOnlyList<ClipboardItem> Removed) Adding(ClipboardItem item, IReadOnlyList<ClipboardItem> items, int limit)
    {
        var added = item;
        var result = items.ToList();
        var removed = new List<ClipboardItem>();
        if (result.FirstOrDefault(existing => existing.SameContent(item)) is { } duplicate)
        {
            added = item with { IsPinned = duplicate.IsPinned };
            result.Remove(duplicate);
            // 같은 그림이면 새로 저장한 파일 대신 예전 파일을 지운다
            if (duplicate.ImageName is not null && duplicate.ImageName != item.ImageName) removed.Add(duplicate);
        }
        result.Insert(0, added);
        var trimmed = Trimmed(result, limit);
        removed.AddRange(trimmed.Removed);
        return (trimmed.Items, removed);
    }

    /// <summary>고정하지 않은 항목을 앞에서부터 <paramref name="limit"/>개만 남긴다(개수 설정을 줄였을 때).</summary>
    public static (IReadOnlyList<ClipboardItem> Items, IReadOnlyList<ClipboardItem> Removed) Trimmed(IReadOnlyList<ClipboardItem> items, int limit)
    {
        var unpinned = 0;
        var kept = new List<ClipboardItem>();
        var removed = new List<ClipboardItem>();
        foreach (var entry in items)
        {
            if (!entry.IsPinned && ++unpinned > limit) removed.Add(entry);
            else kept.Add(entry);
        }
        return (kept, removed);
    }

    /// <summary>고정한 것을 먼저, 그다음 최신 순. 검색어가 있으면 글·파일 이름에 들어 있는 것만.</summary>
    public static IReadOnlyList<ClipboardItem> Filtered(IReadOnlyList<ClipboardItem> items, string query)
    {
        var matched = string.IsNullOrWhiteSpace(query)
            ? items
            : items.Where(item => SearchText(item).Contains(query.Trim(), StringComparison.CurrentCultureIgnoreCase)).ToList();
        return [.. matched.Where(item => item.IsPinned), .. matched.Where(item => !item.IsPinned)];
    }

    private static string SearchText(ClipboardItem item) => item.Kind switch
    {
        ClipboardKind.Text => item.Text ?? "",
        ClipboardKind.Image => "이미지 그림",
        _ => string.Join(" ", item.Paths ?? []),
    };
}

/// <summary>
/// 기록을 이 PC(%LOCALAPPDATA%\Mactatus\Clipboard)에만 저장한다. 글·그림은 <paramref name="protect"/>로
/// 암호화해서 쓴다(앱은 Windows 데이터 보호 API로 이 사용자만 풀 수 있게 한다).
/// </summary>
public sealed class ClipboardDisk(string folder, Func<byte[], byte[]?> protect, Func<byte[], byte[]?> unprotect)
{
    private static readonly JsonSerializerOptions Options = new()
    {
        Converters = { new JsonStringEnumConverter() },
    };

    private string ListPath => Path.Combine(folder, "history.dat");
    private string ImagesFolder => Path.Combine(folder, "Images");

    public IReadOnlyList<ClipboardItem> Load()
    {
        if (SharedFile.ReadAllBytes(ListPath) is not { } stored || unprotect(stored) is not { } bytes) return [];
        try
        {
            return JsonSerializer.Deserialize<List<ClipboardItem>>(bytes, Options) ?? [];
        }
        catch (JsonException)
        {
            Log.Error("clipboard", "클립보드 기록을 읽지 못했어요.");
            return [];
        }
    }

    public void Save(IReadOnlyList<ClipboardItem> items) =>
        Write(ListPath, JsonSerializer.SerializeToUtf8Bytes(items, Options));

    /// <summary>그림(PNG)을 저장하고 이름을 돌려준다.</summary>
    public string? SaveImage(byte[] png)
    {
        var name = Guid.NewGuid().ToString("N") + ".dat";
        return Write(Path.Combine(ImagesFolder, name), png) ? name : null;
    }

    public byte[]? LoadImage(string name) =>
        IsPlainName(name) && SharedFile.ReadAllBytes(Path.Combine(ImagesFolder, name)) is { } stored ? unprotect(stored) : null;

    /// <summary>빠진 항목의 그림 파일을 지운다.</summary>
    public void Discard(IEnumerable<ClipboardItem> items)
    {
        foreach (var item in items)
        {
            if (item.ImageName is not { } name || !IsPlainName(name)) continue;
            try
            {
                File.Delete(Path.Combine(ImagesFolder, name));
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
                Log.Error("clipboard", $"그림 파일을 지우지 못했어요: {error.GetType().Name}");
            }
        }
    }

    private bool Write(string path, byte[] plain)
    {
        if (protect(plain) is not { } bytes) return false;
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            var temporary = path + ".tmp";
            File.WriteAllBytes(temporary, bytes);
            File.Move(temporary, path, overwrite: true);
            return true;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Error("clipboard", $"클립보드 기록을 저장하지 못했어요: {error.GetType().Name}");
            return false;
        }
    }

    /// <summary>기록 파일에 적힌 이름이 폴더 밖을 가리키지 않게 한다.</summary>
    private static bool IsPlainName(string name) => name.Length > 0 && name == Path.GetFileName(name) && !name.Contains("..", StringComparison.Ordinal);
}
