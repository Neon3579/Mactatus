using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.Services;
using Mactatus.App.UI;
using Mactatus.Core;
using Mactatus.Core.Island;
using Mactatus.Core.Metrics;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 다운로드(맥 버전 DownloadsModule). 브라우저가 받는 중인 파일(.crdownload · .part 등)이 다운로드 폴더에 생기면
/// 미니에 이름과 속도를, 다 받아 원래 이름으로 바뀌면 잠깐 알린다. 탭에는 받는 중 목록과 최근 파일.
/// 전체 크기는 브라우저만 알아서 진행률(%)은 보여주지 못한다.
/// </summary>
internal sealed class DownloadsModule : IslandModule
{
    /// <summary>이만큼 커지지 않으면 받기가 멈춘 것으로 보고 미니에서 뺀다.</summary>
    private static readonly TimeSpan StaleAfter = TimeSpan.FromSeconds(30);

    /// <summary>이만큼 멈춰 있으면 지켜보기도 그만둔다(폴더에 남은 받다 만 파일).</summary>
    private static readonly TimeSpan ForgetAfter = TimeSpan.FromMinutes(2);

    private const int RecentCount = 5;

    private sealed class Tracker(TimeSpan now, long bytes)
    {
        public RateMeter Meter { get; } = new(TimeSpan.FromSeconds(5));
        public long Bytes { get; set; } = bytes;
        public TimeSpan LastGrowth { get; set; } = now;
        public TimeSpan Started { get; } = now;
    }

    private readonly Dispatcher dispatcher = Dispatcher.CurrentDispatcher;
    private readonly string? folder = FileActions.KnownFolder(Native.FOLDERID_Downloads);
    private readonly Dictionary<string, Tracker> partials = new(StringComparer.OrdinalIgnoreCase);
    private readonly Stopwatch clock = Stopwatch.StartNew();
    private readonly DispatcherTimer poll = new(DispatcherPriority.Background) { Interval = TimeSpan.FromSeconds(1) };
    private FileSystemWatcher? watcher;
    private IReadOnlyList<DownloadItem> active = [];
    private IReadOnlyList<FileInfo> recent = [];
    private bool tabVisible;
    private bool disposed;
    private int scanVersion;

    // 미니
    private readonly StackPanel compact = new() { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock compactName = IslandStyle.Line("", Theme.Caption + 1, strong: true);
    private readonly TextBlock compactRate = Theme.Number("", Theme.Caption, Theme.TextSecondary);

    // 탭
    private readonly StackPanel expanded = new();
    private readonly StackPanel activeList = new();
    private readonly StackPanel recentList = new();
    private readonly FrameworkElement empty;

    public DownloadsModule()
    {
        var glyph = Theme.Glyph(IslandStyle.GlyphDownload, 14, Theme.TextPrimary);
        glyph.Margin = new Thickness(0, 0, 8, 0);
        compact.Children.Add(glyph);
        compactName.MaxWidth = 200;
        compact.Children.Add(compactName);
        compactRate.Margin = new Thickness(10, 0, 0, 0);
        compactRate.VerticalAlignment = VerticalAlignment.Center;
        compact.Children.Add(compactRate);

        var openFolder = IslandStyle.TextGlyphButton(IslandStyle.GlyphFolder, "폴더 열기", (_, _) => OpenFolder());
        expanded.Children.Add(IslandStyle.Header("다운로드", null, openFolder));
        expanded.Children.Add(activeList);
        expanded.Children.Add(recentList);
        empty = IslandStyle.EmptyState(IslandStyle.GlyphDownload, "받는 중인 파일이 없어요", "브라우저에서 파일을 받으면 여기에 보여요.");
        expanded.Children.Add(empty);

        poll.Tick += (_, _) => Poll();
        Start();
    }

    public override string Title => "다운로드";
    public override string Glyph => IslandStyle.GlyphDownload;
    public override FrameworkElement Expanded => expanded;

    protected override (FrameworkElement View, int Priority)? CompactContent =>
        active.Count > 0 ? (compact, IslandPriority.Download) : null;

    public override void TabShown()
    {
        tabVisible = true;
        ScanRecent();
        Render();
    }

    public override void TabHidden() => tabVisible = false;

    private void Start()
    {
        if (folder is null || !Directory.Exists(folder))
        {
            Log.Error("downloads", "다운로드 폴더를 찾지 못했어요.");
            return;
        }
        try
        {
            watcher = new FileSystemWatcher(folder)
            {
                NotifyFilter = NotifyFilters.FileName | NotifyFilters.Size | NotifyFilters.LastWrite,
                IncludeSubdirectories = false,
                InternalBufferSize = 16 * 1024,
            };
            watcher.Created += (_, e) => dispatcher.BeginInvoke(() => Seen(e.FullPath));
            watcher.Changed += (_, e) => dispatcher.BeginInvoke(() => Seen(e.FullPath));
            watcher.Renamed += (_, e) => dispatcher.BeginInvoke(() => Renamed(e.OldFullPath, e.FullPath));
            watcher.Deleted += (_, e) => dispatcher.BeginInvoke(() => Forget(e.FullPath));
            watcher.Error += (_, e) => Log.Error("downloads", $"폴더 지켜보기 오류: {e.GetException().GetType().Name}");
            watcher.EnableRaisingEvents = true;
        }
        catch (Exception error) when (error is IOException or ArgumentException or UnauthorizedAccessException or PlatformNotSupportedException)
        {
            Log.Error("downloads", $"다운로드 폴더를 지켜보지 못했어요: {error.GetType().Name}");
            watcher?.Dispose();
            watcher = null;
            return;
        }
        // 켜기 전부터 받던 파일
        foreach (var path in SafeFiles(folder))
        {
            if (DownloadNames.IsPartial(path) && DateTime.UtcNow - LastWrite(path) < StaleAfter) Seen(path);
        }
    }

    // MARK: - 받는 중 파일 지켜보기

    private void Seen(string path)
    {
        if (disposed || !DownloadNames.IsPartial(path) || partials.ContainsKey(path)) return;
        var bytes = Length(path);
        if (bytes is null) return;
        var now = clock.Elapsed;
        var tracker = new Tracker(now, bytes.Value);
        tracker.Meter.Add(now, bytes.Value);
        partials[path] = tracker;
        if (!poll.IsEnabled) poll.Start();
        Update();
    }

    private void Renamed(string oldPath, string newPath)
    {
        if (disposed) return;
        partials.Remove(oldPath, out var tracker);
        if (DownloadNames.IsPartial(newPath))
        {
            // "Unconfirmed 123.crdownload" → "이름.crdownload"처럼 받는 중에 이름만 정해짐
            if (tracker is not null) partials[newPath] = tracker;
            else Seen(newPath);
            Update();
            return;
        }
        Update();
        // 받는 중 이름에서 원래 이름으로 바뀜 = 다 받음
        if (DownloadNames.IsPartial(oldPath) && File.Exists(newPath)) Finished(newPath);
    }

    private void Forget(string path)
    {
        // 지움 = 취소(다 받으면 지우지 않고 이름을 바꾼다)
        if (partials.Remove(path)) Update();
    }

    private void Poll()
    {
        var now = clock.Elapsed;
        foreach (var (path, tracker) in partials.ToArray())
        {
            if (Length(path) is not { } bytes)
            {
                partials.Remove(path);
                continue;
            }
            if (bytes != tracker.Bytes)
            {
                tracker.Bytes = bytes;
                tracker.LastGrowth = now;
            }
            tracker.Meter.Add(now, bytes);
            if (now - tracker.LastGrowth > ForgetAfter) partials.Remove(path);
        }
        if (partials.Count == 0) poll.Stop();
        Update();
    }

    private void Update()
    {
        var now = clock.Elapsed;
        active = partials
            .Where(pair => now - pair.Value.LastGrowth <= StaleAfter)
            .OrderBy(pair => pair.Value.Started)
            .Select(pair => new DownloadItem(pair.Key, DownloadNames.FinalName(pair.Key), pair.Value.Bytes, pair.Value.Meter.BytesPerSecond))
            .ToList();
        UpdateCompact();
        if (tabVisible) RenderActive();
        NotifyChanged();
    }

    private void UpdateCompact()
    {
        if (active.Count == 0) return;
        var rate = active.Sum(item => item.BytesPerSecond ?? 0);
        compactName.Text = active.Count == 1 ? active[0].Name ?? "파일 받는 중" : $"파일 {active.Count}개 받는 중";
        compactRate.Text = rate > 0 ? MetricsFormat.Rate(rate) : "받는 중";
        AutomationProperties.SetName(compact, $"다운로드 중: {compactName.Text}, {compactRate.Text}");
    }

    private void Finished(string path)
    {
        var name = Path.GetFileName(path);
        Log.Info("downloads", "다운로드 완료 알림");
        var icon = new Image { Width = 18, Height = 18 };
        FileViews.LoadIcon(icon, path, 36);
        var check = Theme.Glyph(IslandStyle.GlyphCheck, 12, Theme.Success);
        check.Margin = new Thickness(8, 0, 0, 0);
        var row = IslandStyle.FlashRow(icon, name, "다 받음", $"다 받음: {name}");
        if (row is StackPanel panel) panel.Children.Add(check);
        Flash.Show(row, TimeSpan.FromSeconds(4));
        if (tabVisible) ScanRecent();
    }

    // MARK: - 최근 파일

    /// <summary>다운로드 폴더에서 가장 최근 파일 몇 개(뒤에서 읽는다. 파일이 많아도 화면이 멈추지 않게).</summary>
    private void ScanRecent()
    {
        if (folder is null) return;
        var version = ++scanVersion;
        var root = folder;
        _ = Task.Run(() =>
        {
            var files = new List<FileInfo>();
            try
            {
                foreach (var info in new DirectoryInfo(root).EnumerateFiles())
                {
                    if ((info.Attributes & (FileAttributes.Hidden | FileAttributes.System | FileAttributes.Temporary)) != 0) continue;
                    if (DownloadNames.IsPartial(info.Name) || info.Extension.Equals(".tmp", StringComparison.OrdinalIgnoreCase)) continue;
                    files.Add(info);
                }
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Security.SecurityException)
            {
                Log.Error("downloads", $"다운로드 폴더를 읽지 못했어요: {error.GetType().Name}");
            }
            return files.OrderByDescending(Newest).Take(RecentCount).ToList();
        }).ContinueWith(task =>
        {
            if (disposed || version != scanVersion || !task.IsCompletedSuccessfully) return;
            recent = task.Result;
            Render();
        }, TaskScheduler.FromCurrentSynchronizationContext());
    }

    private static DateTime Newest(FileInfo info) => info.CreationTimeUtc > info.LastWriteTimeUtc ? info.CreationTimeUtc : info.LastWriteTimeUtc;

    // MARK: - 탭 화면

    private void Render()
    {
        RenderActive();
        recentList.Children.Clear();
        var now = DateTimeOffset.Now;
        if (recent.Count > 0)
        {
            var heading = IslandStyle.Line("최근 파일", Theme.Caption, Theme.TextSecondary);
            heading.Margin = new Thickness(8, active.Count > 0 ? 10 : 0, 0, 4);
            recentList.Children.Add(heading);
        }
        foreach (var file in recent)
        {
            var path = file.FullName;
            var detail = $"{IslandStyle.Ago(new DateTimeOffset(Newest(file)), now)} · {FileViews.Size(file.Length)}";
            var reveal = IslandStyle.GlyphButton(IslandStyle.GlyphFolder, "폴더에서 보기", (_, _) => FileActions.ShowInFolder(path), size: 14, width: 32, height: 28);
            recentList.Children.Add(FileViews.Row(path, file.Name, detail, () => Host, reveal, ("휴지통으로 보내기", () => Recycle(path))));
        }
        UpdateEmpty();
        NotifyChanged();
    }

    private void RenderActive()
    {
        activeList.Children.Clear();
        foreach (var item in active)
        {
            var icon = Theme.Glyph(IslandStyle.GlyphDownload, 18, Theme.TextPrimary);
            icon.Width = 28;
            icon.TextAlignment = TextAlignment.Center;
            icon.Margin = new Thickness(0, 0, 10, 0);
            var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            texts.Children.Add(IslandStyle.Line(item.Name ?? "이름을 정하는 중", Theme.Caption + 1));
            var status = item.BytesPerSecond is { } rate && rate > 0
                ? $"받는 중 · {FileViews.Size(item.Bytes)} · {MetricsFormat.Rate(rate)}"
                : $"받는 중 · {FileViews.Size(item.Bytes)}";
            texts.Children.Add(IslandStyle.Line(status, Theme.Caption - 1, Theme.TextSecondary));
            var row = new DockPanel { Margin = new Thickness(8, 4, 8, 4) };
            DockPanel.SetDock(icon, Dock.Left);
            row.Children.Add(icon);
            row.Children.Add(texts);
            AutomationProperties.SetName(row, $"{item.Name ?? "파일"}, {status}");
            activeList.Children.Add(row);
        }
        UpdateEmpty();
    }

    private void UpdateEmpty() =>
        empty.Visibility = active.Count == 0 && recent.Count == 0 ? Visibility.Visible : Visibility.Collapsed;

    private void Recycle(string path)
    {
        if (FileActions.Recycle(path)) ScanRecent();
    }

    private void OpenFolder()
    {
        if (folder is not null) FileActions.Open(folder);
    }

    // MARK: - 파일 읽기

    private static long? Length(string path)
    {
        try
        {
            var info = new FileInfo(path);
            return info.Exists ? info.Length : null;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return null;
        }
    }

    private static DateTime LastWrite(string path)
    {
        try
        {
            return File.GetLastWriteTimeUtc(path);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return DateTime.MinValue;
        }
    }

    private static IEnumerable<string> SafeFiles(string root)
    {
        try
        {
            return Directory.EnumerateFiles(root).ToList();
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }

    public override void Dispose()
    {
        disposed = true;
        poll.Stop();
        watcher?.Dispose();
        watcher = null;
        partials.Clear();
        base.Dispose();
    }
}
