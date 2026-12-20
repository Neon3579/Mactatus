using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.Services;
using Mactatus.App.UI;
using Mactatus.Core;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 스크린샷(맥 버전 ScreenshotModule). 스크린샷 폴더(캡처 도구·Win+PrtScn이 저장하는 곳)에 새 그림이 생기면
/// 미리보기를 잠깐 띄우고, 탭에는 최근 8장. 누르면 열고, 끌어서 다른 앱에 놓고, 오른쪽 클릭으로 복사·편집·휴지통.
/// 미리보기는 탐색기 축소판을 쓴다(OneDrive에만 있는 파일도 받지 않고 보인다).
/// </summary>
internal sealed class ScreenshotsModule : IslandModule
{
    private static readonly HashSet<string> Extensions = new(StringComparer.OrdinalIgnoreCase) { ".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp" };
    private const int RecentCount = 8;

    private readonly Dispatcher dispatcher = Dispatcher.CurrentDispatcher;
    private readonly DispatcherTimer settle = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(400) };
    private readonly DispatcherTimer folderCheck = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMinutes(5) };
    private string? folder;
    private FileSystemWatcher? watcher;
    private string? pending;
    private IReadOnlyList<FileInfo> recent = [];
    private bool tabVisible;
    private bool disposed;
    private int scanVersion;

    private readonly StackPanel expanded = new();
    private readonly UniformGrid grid = new() { Columns = 4, Margin = new Thickness(-3, 0, -3, 0) };
    private readonly FrameworkElement empty;

    public ScreenshotsModule()
    {
        var openFolder = IslandStyle.TextGlyphButton(IslandStyle.GlyphFolder, "폴더 열기", (_, _) => OpenFolder());
        expanded.Children.Add(IslandStyle.Header("스크린샷", null, openFolder));
        expanded.Children.Add(grid);
        empty = IslandStyle.EmptyState(IslandStyle.GlyphScreenshot, "최근 스크린샷이 없어요", "Win+Shift+S(캡처 도구)나 Win+PrtScn으로 찍으면 여기에 보여요.");
        expanded.Children.Add(empty);

        settle.Tick += (_, _) => Settled();
        folderCheck.Tick += (_, _) => Watch();
        Watch();
    }

    public override string Title => "스크린샷";
    public override string Glyph => IslandStyle.GlyphScreenshot;
    public override FrameworkElement Expanded => expanded;

    public override void TabShown()
    {
        tabVisible = true;
        if (watcher is null) Watch();
        ScanRecent();
    }

    public override void TabHidden() => tabVisible = false;

    /// <summary>스크린샷 폴더를 지켜본다. 아직 한 번도 찍지 않아 폴더가 없으면 가끔 다시 본다(폴더를 만들지는 않는다).</summary>
    private void Watch()
    {
        if (disposed || watcher is not null) return;
        folder = FileActions.KnownFolder(Native.FOLDERID_Screenshots);
        if (folder is null || !Directory.Exists(folder))
        {
            folderCheck.Start();
            return;
        }
        folderCheck.Stop();
        try
        {
            watcher = new FileSystemWatcher(folder)
            {
                NotifyFilter = NotifyFilters.FileName,
                IncludeSubdirectories = false,
            };
            watcher.Created += (_, e) => dispatcher.BeginInvoke(() => Arrived(e.FullPath));
            watcher.Renamed += (_, e) => dispatcher.BeginInvoke(() => Arrived(e.FullPath));
            watcher.Deleted += (_, _) => dispatcher.BeginInvoke(() =>
            {
                if (tabVisible) ScanRecent();
            });
            watcher.Error += (_, e) => Log.Error("screenshots", $"폴더 지켜보기 오류: {e.GetException().GetType().Name}");
            watcher.EnableRaisingEvents = true;
        }
        catch (Exception error) when (error is IOException or ArgumentException or UnauthorizedAccessException or PlatformNotSupportedException)
        {
            Log.Error("screenshots", $"스크린샷 폴더를 지켜보지 못했어요: {error.GetType().Name}");
            watcher?.Dispose();
            watcher = null;
        }
    }

    /// <summary>새 그림 파일. 다 써질 때까지 잠깐 기다린 뒤 알린다(여러 장이 한꺼번에 오면 마지막 것만).</summary>
    private void Arrived(string path)
    {
        if (disposed || !Extensions.Contains(Path.GetExtension(path))) return;
        pending = path;
        settle.Stop();
        settle.Start();
    }

    private void Settled()
    {
        settle.Stop();
        if (pending is not { } path || !File.Exists(path)) return;
        pending = null;
        var thumbnail = new Image { Width = 36, Height = 22, Stretch = System.Windows.Media.Stretch.UniformToFill };
        FileViews.LoadIcon(thumbnail, path, 96, ShellItems.ThumbnailOnly | ShellItems.BiggerSizeOk);
        var frame = new Border { Width = 36, Height = 22, CornerRadius = new CornerRadius(3), ClipToBounds = true, Child = thumbnail };
        frame.SetResourceReference(Border.BackgroundProperty, Theme.Track);
        Flash.Show(IslandStyle.FlashRow(frame, "스크린샷 저장됨", null), TimeSpan.FromSeconds(4));
        ScanRecent();
    }

    private void ScanRecent()
    {
        if (folder is not { } root || !Directory.Exists(root))
        {
            recent = [];
            Render();
            return;
        }
        var version = ++scanVersion;
        _ = Task.Run(() =>
        {
            var files = new List<FileInfo>();
            try
            {
                foreach (var info in new DirectoryInfo(root).EnumerateFiles())
                {
                    if ((info.Attributes & (FileAttributes.Hidden | FileAttributes.System)) != 0) continue;
                    if (Extensions.Contains(info.Extension)) files.Add(info);
                }
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Security.SecurityException)
            {
                Log.Error("screenshots", $"스크린샷 폴더를 읽지 못했어요: {error.GetType().Name}");
            }
            return files.OrderByDescending(info => info.CreationTimeUtc).Take(RecentCount).ToList();
        }).ContinueWith(task =>
        {
            if (disposed || version != scanVersion || !task.IsCompletedSuccessfully) return;
            recent = task.Result;
            Render();
        }, TaskScheduler.FromCurrentSynchronizationContext());
    }

    // MARK: - 화면

    private void Render()
    {
        grid.Children.Clear();
        var now = DateTimeOffset.Now;
        foreach (var file in recent) grid.Children.Add(Tile(file, now));
        empty.Visibility = recent.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        grid.Visibility = recent.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        NotifyChanged();
    }

    private Border Tile(FileInfo file, DateTimeOffset now)
    {
        var path = file.FullName;
        var image = new Image { Stretch = System.Windows.Media.Stretch.UniformToFill };
        System.Windows.Media.RenderOptions.SetBitmapScalingMode(image, System.Windows.Media.BitmapScalingMode.HighQuality);
        FileViews.LoadIcon(image, path, 256, ShellItems.ThumbnailOnly | ShellItems.BiggerSizeOk);
        var frame = new Border { Height = 78, CornerRadius = new CornerRadius(6), Child = image, ClipToBounds = true };
        frame.SetResourceReference(Border.BackgroundProperty, Theme.Track);
        frame.SizeChanged += (_, _) => frame.Clip = new System.Windows.Media.RectangleGeometry(new Rect(0, 0, frame.ActualWidth, frame.ActualHeight), 6, 6);
        var when = IslandStyle.Line(IslandStyle.Ago(new DateTimeOffset(file.CreationTimeUtc), now), Theme.Caption - 1, Theme.TextSecondary);
        when.HorizontalAlignment = HorizontalAlignment.Center;
        when.Margin = new Thickness(0, 4, 0, 0);
        var content = new StackPanel();
        content.Children.Add(frame);
        content.Children.Add(when);

        var menu = new ContextMenu();
        menu.Items.Add(FileViews.MenuItem("열기", () => FileActions.Open(path)));
        menu.Items.Add(FileViews.MenuItem("복사", () => CopyImage(path)));
        menu.Items.Add(FileViews.MenuItem("편집", () => FileActions.Edit(path)));
        menu.Items.Add(FileViews.MenuItem("폴더에서 보기", () => FileActions.ShowInFolder(path)));
        menu.Items.Add(new Separator());
        menu.Items.Add(FileViews.MenuItem("휴지통으로 보내기", () =>
        {
            if (FileActions.Recycle(path)) ScanRecent();
        }));
        var tile = FileViews.Interactive(content, () => [path], () => FileActions.Open(path), () => Host, menu);
        tile.Padding = new Thickness(3);
        tile.Margin = new Thickness(0, 0, 0, 2);
        tile.ToolTip = file.Name;
        AutomationProperties.SetName(tile, $"스크린샷, {when.Text}");
        return tile;
    }

    /// <summary>그림 자체를 클립보드에 넣는다(다른 앱에 바로 붙여넣기).</summary>
    private static void CopyImage(string path)
    {
        if (IslandStyle.DecodeFile(path, 0) is not { } image) return;
        try
        {
            Clipboard.SetImage(image);
        }
        catch (ExternalException error)
        {
            Log.Error("screenshots", $"클립보드에 넣지 못했어요: {error.GetType().Name}");
        }
    }

    private void OpenFolder()
    {
        if (folder is not null && Directory.Exists(folder)) FileActions.Open(folder);
    }

    public override void Dispose()
    {
        disposed = true;
        settle.Stop();
        folderCheck.Stop();
        watcher?.Dispose();
        watcher = null;
        base.Dispose();
    }
}
