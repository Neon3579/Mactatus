using System.Collections.Specialized;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;
using Mactatus.App.Services;
using Mactatus.App.UI;
using Mactatus.Core;
using Mactatus.Core.Island;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 파일 트레이(맥 버전 FileTrayModule). 아일랜드로 파일을 끌어다 놓으면 잠깐 담아 두고, 탭에서 끌어서 꺼내거나 연다.
/// 기본은 원본 위치만 기억하고, 설정에서 "복사본 보관"을 켜면 %LOCALAPPDATA%\Mactatus\Tray에 복사해 둔다.
/// </summary>
internal sealed class FileTrayModule : IslandModule
{
    private readonly TrayDisk disk = TrayDisk.Default;
    private readonly DispatcherTimer expiry = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMinutes(10) };
    private IReadOnlyList<TrayItem> items;
    private bool disposed;

    private readonly StackPanel expanded = new();
    private readonly WrapPanel tiles = new() { Margin = new Thickness(-4, 0, -4, 0) };
    private readonly TextBlock count = IslandStyle.Line("", Theme.Caption, Theme.TextSecondary);
    private readonly Button clearAll;
    private readonly FrameworkElement empty;

    public FileTrayModule(bool keepsCopies, int clearHours)
    {
        KeepsCopies = keepsCopies;
        ClearHours = clearHours;
        clearAll = IslandStyle.TextGlyphButton(IslandStyle.GlyphDelete, "모두 비우기", (_, _) => RemoveAll());
        expanded.Children.Add(IslandStyle.Header("파일 트레이", count, clearAll));
        expanded.Children.Add(tiles);
        empty = IslandStyle.EmptyState(IslandStyle.GlyphTray, "파일을 여기로 끌어 놓으세요", "잠깐 담아 두었다가 끌어서 다른 앱이나 폴더로 꺼낼 수 있어요.");
        expanded.Children.Add(empty);

        items = disk.Load().Where(TrayDisk.Exists).ToList();
        expiry.Tick += (_, _) => RemoveExpired();
        expiry.Start();
        RemoveExpired();
        Render();
    }

    public override string Title => "파일 트레이";
    public override string Glyph => IslandStyle.GlyphTray;
    public override bool AcceptsFileDrops => true;
    public override FrameworkElement Expanded => expanded;

    /// <summary>담을 때 복사본을 만들지(설정).</summary>
    public bool KeepsCopies { get; set; }

    /// <summary>담은 지 몇 시간 지나면 비울지(0이면 비우지 않음, 설정).</summary>
    public int ClearHours
    {
        get;
        set
        {
            field = value;
            RemoveExpired();
        }
    }

    public override void TabShown()
    {
        // 그사이 옮겨지거나 지워진 파일은 뺀다
        var missing = items.Where(item => !TrayDisk.Exists(item)).ToList();
        if (missing.Count > 0) Remove(missing);
    }

    public override async void DropFiles(IReadOnlyList<string> paths)
    {
        var copy = KeepsCopies;
        var now = DateTimeOffset.Now;
        IReadOnlyList<TrayItem> added;
        try
        {
            // 복사는 오래 걸릴 수 있어 뒤에서
            added = await Task.Run(() => paths.Select(path => disk.MakeItem(path, copy, now)).OfType<TrayItem>().ToList());
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Error("tray", $"파일을 담지 못했어요: {error.GetType().Name}");
            return;
        }
        if (disposed)
        {
            foreach (var item in added) disk.Discard(item);
            return;
        }
        if (added.Count == 0) return;
        // 같은 원본을 다시 담으면 예전 복사본은 지운다
        var replaced = items.Where(existing => added.Any(item => string.Equals(item.Path, existing.Path, StringComparison.OrdinalIgnoreCase))).ToList();
        items = TrayRules.Adding(added, items);
        disk.Save(items);
        foreach (var item in replaced.Where(item => !items.Contains(item))) disk.Discard(item);
        Render();
        var label = $"{added.Count}개 담음";
        Flash.Show(IslandStyle.FlashRow(IslandStyle.FlashGlyph(IslandStyle.GlyphTray), label, null, $"파일 트레이에 {label}"), TimeSpan.FromSeconds(2));
    }

    private void RemoveExpired()
    {
        if (items is null) return;
        var expired = TrayRules.Expired(items, ClearHours, DateTimeOffset.Now);
        if (expired.Count > 0) Remove(expired);
    }

    private void Remove(IReadOnlyCollection<TrayItem> removed)
    {
        items = items.Where(item => !removed.Contains(item)).ToList();
        disk.Save(items);
        foreach (var item in removed) disk.Discard(item);
        Render();
    }

    private void RemoveAll() => Remove(items.ToList());

    private static void CopyToClipboard(IEnumerable<string> paths)
    {
        var list = new StringCollection();
        list.AddRange(paths.ToArray());
        try
        {
            Clipboard.SetFileDropList(list);
        }
        catch (Exception error) when (error is COMException or ExternalException)
        {
            Log.Error("tray", $"클립보드에 넣지 못했어요: {error.GetType().Name}");
        }
    }

    // MARK: - 화면

    private void Render()
    {
        tiles.Children.Clear();
        foreach (var item in items) tiles.Children.Add(Tile(item));
        count.Text = items.Count > 0 ? $"{items.Count}개" : "";
        clearAll.Visibility = items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        empty.Visibility = items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        NotifyChanged();
    }

    /// <summary>칸 하나: 아이콘(그림이면 미리보기) · 이름. 누르면 열고, 끌면 꺼내고, 오른쪽 클릭하면 메뉴.</summary>
    private Border Tile(TrayItem item)
    {
        var icon = new Image { Width = 48, Height = 48, HorizontalAlignment = HorizontalAlignment.Center };
        FileViews.LoadIcon(icon, item.Path, 96);
        var name = Theme.Text(item.Name, Theme.Caption - 1);
        name.TextAlignment = TextAlignment.Center;
        name.TextTrimming = TextTrimming.CharacterEllipsis;
        name.MaxHeight = 32;
        name.Margin = new Thickness(0, 6, 0, 0);
        var content = new StackPanel { Width = 88 };
        content.Children.Add(icon);
        content.Children.Add(name);

        var menu = new ContextMenu();
        menu.Items.Add(FileViews.MenuItem("열기", () => FileActions.Open(item.Path)));
        menu.Items.Add(FileViews.MenuItem("폴더에서 보기", () => FileActions.ShowInFolder(item.Path)));
        menu.Items.Add(FileViews.MenuItem("복사", () => CopyToClipboard([item.Path])));
        menu.Items.Add(new Separator());
        menu.Items.Add(FileViews.MenuItem("트레이에서 빼기", () => Remove([item])));
        var tile = FileViews.Interactive(content, () => [item.Path], () => FileActions.Open(item.Path), () => Host, menu);
        tile.Padding = new Thickness(6, 8, 6, 6);
        tile.Margin = new Thickness(2);
        tile.ToolTip = item.Name;
        tile.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Delete) return;
            e.Handled = true;
            Remove([item]);
        };
        AutomationProperties.SetName(tile, item.Name);
        AutomationProperties.SetHelpText(tile, "Enter로 열기, Delete로 트레이에서 빼기");
        return tile;
    }

    public override void Dispose()
    {
        disposed = true;
        expiry.Stop();
        base.Dispose();
    }
}
