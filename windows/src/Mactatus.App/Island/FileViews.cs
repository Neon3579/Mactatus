using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using Mactatus.App.Interop;
using Mactatus.App.Services;
using Mactatus.App.UI;

namespace Mactatus.App.Island;

/// <summary>파일 목록 한 줄·한 칸(다운로드·파일 트레이·스크린샷이 같이 쓴다). 누르면 열고, 끌면 다른 곳에 놓을 수 있다.</summary>
internal static class FileViews
{
    private static readonly Dictionary<string, ImageSource?> Icons = [];

    /// <summary>한 줄: 아이콘 · 이름 · 보조 설명 · (오른쪽 버튼).</summary>
    public static Border Row(string path, string name, string? detail, Func<IIslandHost?> host, UIElement? trailing = null, params (string Header, Action Action)[] extra)
    {
        var icon = new Image { Width = 28, Height = 28, Margin = new Thickness(0, 0, 10, 0), VerticalAlignment = VerticalAlignment.Center };
        LoadIcon(icon, path, 64);
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        texts.Children.Add(IslandStyle.Line(name, Theme.Caption + 1));
        if (!string.IsNullOrEmpty(detail)) texts.Children.Add(IslandStyle.Line(detail, Theme.Caption - 1, Theme.TextSecondary));
        var row = new DockPanel { LastChildFill = true };
        DockPanel.SetDock(icon, Dock.Left);
        row.Children.Add(icon);
        if (trailing is not null)
        {
            DockPanel.SetDock(trailing, Dock.Right);
            row.Children.Add(trailing);
        }
        row.Children.Add(texts);
        var border = Interactive(row, path, host, extra);
        border.Padding = new Thickness(8, 4, 4, 4);
        AutomationProperties.SetName(border, detail is null ? name : $"{name}, {detail}");
        return border;
    }

    /// <summary>
    /// 누르면 열고(끌지 않았을 때), 끌면 파일을 내보내고, 오른쪽 클릭하면 메뉴(열기 · 폴더에서 보기 · 추가 항목)를 띄우는 판.
    /// 안에 있는 버튼을 누를 때는 열지 않는다.
    /// </summary>
    public static Border Interactive(UIElement content, string path, Func<IIslandHost?> host, params (string Header, Action Action)[] extra) =>
        Interactive(content, () => [path], () => FileActions.Open(path), host, Menu(path, extra));

    /// <summary>여러 파일을 한꺼번에 끌 수도 있는 판.</summary>
    public static Border Interactive(UIElement content, Func<IReadOnlyList<string>> paths, Action open, Func<IIslandHost?> host, ContextMenu? menu)
    {
        var border = new Border { Child = content, CornerRadius = new CornerRadius(6), Background = Brushes.Transparent, Cursor = Cursors.Hand, Focusable = true };
        border.MouseEnter += (_, _) => border.SetResourceReference(Border.BackgroundProperty, "SubtleFillColorSecondaryBrush");
        Point? start = null;
        void Drag()
        {
            start = null;
            FileActions.DragOut(border, paths(), host());
        }
        border.MouseLeave += (_, e) =>
        {
            border.Background = Brushes.Transparent;
            // 끌기 거리를 채우기 전에 판을 벗어나도 끌기로 본다
            if (start is not null && e.LeftButton == MouseButtonState.Pressed) Drag();
            start = null;
        };
        border.PreviewMouseLeftButtonDown += (_, e) => start = InsideButton(e.OriginalSource, border) ? null : e.GetPosition(border);
        border.MouseMove += (_, e) =>
        {
            if (start is not { } origin || e.LeftButton != MouseButtonState.Pressed) return;
            if (FileActions.IsDragGesture(origin, e.GetPosition(border))) Drag();
        };
        border.MouseLeftButtonUp += (_, e) =>
        {
            if (start is null) return;
            start = null;
            e.Handled = true;
            open();
        };
        border.KeyDown += (_, e) =>
        {
            if (e.Key is not (Key.Enter or Key.Space) || e.OriginalSource != border) return;
            e.Handled = true;
            open();
        };
        border.ContextMenu = menu;
        return border;
    }

    private static bool InsideButton(object source, DependencyObject stop)
    {
        for (var node = source as DependencyObject; node is not null && node != stop; node = Parent(node))
        {
            if (node is ButtonBase) return true;
        }
        return false;
    }

    private static DependencyObject? Parent(DependencyObject node) =>
        node is Visual or System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(node) : LogicalTreeHelper.GetParent(node);

    public static MenuItem MenuItem(string header, Action action)
    {
        var item = new MenuItem { Header = header };
        item.Click += (_, _) => action();
        return item;
    }

    private static ContextMenu Menu(string path, (string Header, Action Action)[] extra)
    {
        var menu = new ContextMenu();
        menu.Items.Add(MenuItem("열기", () => FileActions.Open(path)));
        menu.Items.Add(MenuItem("폴더에서 보기", () => FileActions.ShowInFolder(path)));
        if (extra.Length > 0) menu.Items.Add(new Separator());
        foreach (var (header, action) in extra) menu.Items.Add(MenuItem(header, action));
        return menu;
    }

    /// <summary>탐색기 아이콘(그림이면 미리보기)을 뒤에서 읽어 넣는다.</summary>
    public static void LoadIcon(Image image, string path, int pixels, int flags = ShellItems.ResizeToFit)
    {
        var key = $"{path}|{pixels}|{flags}|{LastWrite(path)}";
        if (Icons.TryGetValue(key, out var known))
        {
            image.Source = known;
            return;
        }
        _ = LoadAsync(image, path, key, pixels, flags);
    }

    private static async Task LoadAsync(Image image, string path, string key, int pixels, int flags)
    {
        var source = await ShellItems.ImageAsync(path, pixels, flags);
        if (Icons.Count > 300) Icons.Clear();
        Icons[key] = source;
        image.Source = source;
    }

    private static long LastWrite(string path)
    {
        try
        {
            return File.GetLastWriteTimeUtc(path).Ticks;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return 0;
        }
    }

    /// <summary>"1.2 MB" 같은 크기.</summary>
    public static string Size(long bytes) => Core.Metrics.MetricsFormat.Storage(bytes);
}
