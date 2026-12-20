using System.Text.Json;

namespace Mactatus.Core.Island;

/// <summary>파일 트레이에 담긴 파일 하나.</summary>
/// <param name="Path">원본 또는 Mactatus가 보관한 복사본의 위치</param>
/// <param name="IsCopy">Mactatus가 복사해 보관하는 파일인지(트레이에서 빼거나 비우면 지운다)</param>
public sealed record TrayItem(Guid Id, string Path, bool IsCopy, DateTimeOffset AddedAt)
{
    public string Name => System.IO.Path.GetFileName(Path.TrimEnd('\\', '/')) is { Length: > 0 } name ? name : Path;
}

/// <summary>트레이 목록 규칙(디스크와 떨어진 부분이라 테스트한다). 맥 버전 TrayRules와 같다.</summary>
public static class TrayRules
{
    /// <summary>담기: 같은 파일은 다시 담지 않고 맨 앞으로 올린다.</summary>
    public static IReadOnlyList<TrayItem> Adding(IReadOnlyList<TrayItem> added, IReadOnlyList<TrayItem> items)
    {
        var result = items.ToList();
        foreach (var item in added.Reverse())
        {
            result.RemoveAll(existing => string.Equals(existing.Path, item.Path, StringComparison.OrdinalIgnoreCase));
            result.Insert(0, item);
        }
        return result;
    }

    /// <summary>자동 비우기: 담은 지 <paramref name="hours"/>시간이 지난 것(0이면 비우지 않음).</summary>
    public static IReadOnlyList<TrayItem> Expired(IReadOnlyList<TrayItem> items, int hours, DateTimeOffset now) =>
        hours <= 0 ? [] : items.Where(item => now - item.AddedAt > TimeSpan.FromHours(hours)).ToList();
}

/// <summary>트레이 목록을 이 PC(%LOCALAPPDATA%\Mactatus\Tray)에만 저장한다.</summary>
public sealed class TrayDisk(string folder)
{
    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true };

    public static TrayDisk Default => new(System.IO.Path.Combine(UserPaths.MactatusLocal, "Tray"));

    private string ListPath => System.IO.Path.Combine(folder, "tray.json");
    private string FilesFolder => System.IO.Path.Combine(folder, "Files");

    public IReadOnlyList<TrayItem> Load()
    {
        if (SharedFile.ReadAllBytes(ListPath) is not { } bytes) return [];
        try
        {
            return JsonSerializer.Deserialize<List<TrayItem>>(bytes, Options) ?? [];
        }
        catch (JsonException)
        {
            Log.Error("tray", "트레이 목록을 읽지 못했어요.");
            return [];
        }
    }

    public void Save(IReadOnlyList<TrayItem> items)
    {
        try
        {
            Directory.CreateDirectory(folder);
            var temporary = ListPath + ".tmp";
            File.WriteAllBytes(temporary, JsonSerializer.SerializeToUtf8Bytes(items, Options));
            File.Move(temporary, ListPath, overwrite: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Error("tray", $"트레이 목록을 저장하지 못했어요: {error.GetType().Name}");
        }
    }

    /// <summary>담을 항목을 만든다. 복사 모드면 보관 폴더로 복사한다(폴더는 복사하지 않고 원본을 가리킨다).</summary>
    public TrayItem? MakeItem(string path, bool copy, DateTimeOffset now)
    {
        var id = Guid.NewGuid();
        if (!copy || Directory.Exists(path)) return File.Exists(path) || Directory.Exists(path) ? new TrayItem(id, path, false, now) : null;
        try
        {
            var destination = System.IO.Path.Combine(FilesFolder, id.ToString("N"), System.IO.Path.GetFileName(path));
            Directory.CreateDirectory(System.IO.Path.GetDirectoryName(destination)!);
            File.Copy(path, destination);
            return new TrayItem(id, destination, true, now);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            Log.Error("tray", $"파일을 복사하지 못했어요: {error.GetType().Name}");
            return null;
        }
    }

    /// <summary>파일이 아직 있는지(옮겨지거나 지워졌으면 목록에서 뺀다).</summary>
    public static bool Exists(TrayItem item) => File.Exists(item.Path) || Directory.Exists(item.Path);

    /// <summary>복사본이면 보관 폴더에서 지운다(원본은 건드리지 않는다).</summary>
    public void Discard(TrayItem item)
    {
        if (!item.IsCopy) return;
        try
        {
            // 보관 폴더 안의 복사본만 지운다
            var parent = System.IO.Path.GetDirectoryName(item.Path);
            var root = System.IO.Path.GetFullPath(FilesFolder) + System.IO.Path.DirectorySeparatorChar;
            if (parent is not null && System.IO.Path.GetFullPath(parent).StartsWith(root, StringComparison.OrdinalIgnoreCase))
                Directory.Delete(parent, recursive: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Error("tray", $"복사본을 지우지 못했어요: {error.GetType().Name}");
        }
    }
}
