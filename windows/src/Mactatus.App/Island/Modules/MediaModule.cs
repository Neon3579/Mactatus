using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.UI;
using Mactatus.Core.Island;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 지금 재생 중인 음악(맥 버전 MediaModule). 재생 중이면 미니에 앨범아트·제목, 탭에서 진행 막대와 이전·재생·다음.
/// Windows 볼륨 창에 미디어 컨트롤이 나오는 앱(Spotify·브라우저·미디어 플레이어 등)이면 다 된다.
/// </summary>
internal sealed class MediaModule : IslandModule
{
    private static readonly Dictionary<string, (string Name, ImageSource? Icon)> Apps = [];

    private readonly MediaSessions sessions = new();
    private readonly DispatcherTimer clock = new(DispatcherPriority.Background) { Interval = TimeSpan.FromSeconds(1) };
    private NowPlaying? playing;
    private byte[]? artBytes;
    private ImageSource? art;
    private bool available = true;

    // 미니
    private readonly StackPanel compact = new() { Orientation = Orientation.Horizontal };
    private readonly Border compactArt;
    private readonly TextBlock compactTitle;

    // 탭
    private readonly Grid expanded = new();
    private readonly StackPanel details = new() { VerticalAlignment = VerticalAlignment.Center };
    private readonly Border bigArt;
    private readonly TextBlock title;
    private readonly TextBlock subtitle;
    private readonly Image appIcon = new() { Width = 14, Height = 14, Margin = new Thickness(0, 0, 6, 0) };
    private readonly TextBlock appName;
    private readonly FractionBar progress = new() { Height = 4, Margin = new Thickness(8, 0, 8, 0) };
    private readonly TextBlock elapsed;
    private readonly TextBlock remaining;
    private readonly DockPanel timeline = new() { Margin = new Thickness(0, 10, 0, 4) };
    private readonly Button previous;
    private readonly Button playPause;
    private readonly Button next;
    private readonly StackPanel empty = new();

    public MediaModule()
    {
        // 미니: 앨범아트 · 제목 · 재생 표시
        compactArt = IslandStyle.RoundedImage(null, 22, 22, 5);
        compactArt.Margin = new Thickness(0, 0, 8, 0);
        compactTitle = IslandStyle.Line("", Theme.Caption + 1, strong: true);
        compactTitle.MaxWidth = 200;
        compact.Children.Add(compactArt);
        compact.Children.Add(compactTitle);
        compact.Children.Add(new EqualizerBars { Margin = new Thickness(10, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center });
        compact.VerticalAlignment = VerticalAlignment.Center;

        // 탭: 큰 앨범아트 | 제목 · 가수 · 앱 · 진행 막대 · 버튼
        expanded.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        expanded.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bigArt = IslandStyle.RoundedImage(null, 104, 104, 10);
        bigArt.Margin = new Thickness(0, 4, 18, 4);
        bigArt.VerticalAlignment = VerticalAlignment.Top;
        expanded.Children.Add(bigArt);

        title = IslandStyle.Line("", Theme.Subtitle - 4, strong: true);
        subtitle = IslandStyle.Line("", Theme.Caption + 1, Theme.TextSecondary);
        subtitle.Margin = new Thickness(0, 2, 0, 0);
        appName = IslandStyle.Line("", Theme.Caption, Theme.TextTertiary);
        var appRow = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 6, 0, 0) };
        appRow.Children.Add(appIcon);
        appRow.Children.Add(appName);

        elapsed = Theme.Number("0:00", Theme.Caption - 1, Theme.TextSecondary);
        remaining = Theme.Number("0:00", Theme.Caption - 1, Theme.TextSecondary);
        elapsed.MinWidth = 34;
        remaining.MinWidth = 34;
        remaining.TextAlignment = TextAlignment.Right;
        elapsed.VerticalAlignment = VerticalAlignment.Center;
        remaining.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(elapsed, Dock.Left);
        DockPanel.SetDock(remaining, Dock.Right);
        timeline.Children.Add(elapsed);
        timeline.Children.Add(remaining);
        progress.VerticalAlignment = VerticalAlignment.Center;
        progress.MouseLeftButtonUp += OnSeek;
        timeline.Children.Add(progress);

        previous = IslandStyle.GlyphButton(IslandStyle.GlyphPrevious, "이전 곡", (_, _) => sessions.Previous(), size: 16, width: 44, height: 36);
        playPause = IslandStyle.GlyphButton(IslandStyle.GlyphPlay, "재생", (_, _) => sessions.TogglePlayPause(), size: 22, width: 52, height: 40);
        next = IslandStyle.GlyphButton(IslandStyle.GlyphNext, "다음 곡", (_, _) => sessions.Next(), size: 16, width: 44, height: 36);
        var controls = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center };
        controls.Children.Add(previous);
        controls.Children.Add(playPause);
        controls.Children.Add(next);

        details.Children.Add(title);
        details.Children.Add(subtitle);
        details.Children.Add(appRow);
        details.Children.Add(timeline);
        details.Children.Add(controls);
        Grid.SetColumn(details, 1);
        expanded.Children.Add(details);

        empty.Children.Add(Theme.Text("재생 중인 음악이 없어요", Theme.Body, strong: true));
        var hint = Theme.Text("Spotify·브라우저·미디어 플레이어 등에서 재생하면 여기에 나와요.", Theme.Caption, Theme.TextSecondary);
        hint.Margin = new Thickness(0, 4, 0, 0);
        empty.Children.Add(hint);
        empty.Margin = new Thickness(0, 12, 0, 12);
        Grid.SetColumnSpan(empty, 2);
        expanded.Children.Add(empty);
        expanded.MinHeight = 112;

        clock.Tick += (_, _) => UpdateTimeline();
        var dispatcher = Dispatcher.CurrentDispatcher;
        sessions.Changed += value => dispatcher.BeginInvoke(() => Apply(value));
        sessions.Unavailable += () => dispatcher.BeginInvoke(() =>
        {
            available = false;
            NotifyChanged();
        });
        Apply(null);
        sessions.Start();
    }

    public override string Title => "음악";
    public override string Glyph => IslandStyle.GlyphMusic;
    public override bool HasTab => available;
    public override FrameworkElement Expanded => expanded;

    protected override (FrameworkElement View, int Priority)? CompactContent =>
        playing is { IsPlaying: true } ? (compact, IslandPriority.Media) : null;

    public override void TabShown()
    {
        UpdateTimeline();
        if (playing?.IsPlaying == true) clock.Start();
    }

    public override void TabHidden() => clock.Stop();

    private void Apply(NowPlaying? value)
    {
        playing = value;
        var has = value is not null;
        empty.Visibility = has ? Visibility.Collapsed : Visibility.Visible;
        bigArt.Visibility = has ? Visibility.Visible : Visibility.Collapsed;
        details.Visibility = has ? Visibility.Visible : Visibility.Collapsed;
        if (value is not null)
        {
            if (!ReferenceEquals(value.Thumbnail, artBytes))
            {
                artBytes = value.Thumbnail;
                art = IslandStyle.Decode(artBytes, 208);
            }
            SetArt(compactArt, art);
            SetArt(bigArt, art);
            compactTitle.Text = value.Title;
            title.Text = value.Title.Length > 0 ? value.Title : "제목 없음";
            subtitle.Text = value.Subtitle;
            subtitle.Visibility = value.Subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            ShowApp(value.AppId);
            playPause.Content = Theme.Glyph(value.IsPlaying ? IslandStyle.GlyphPause : IslandStyle.GlyphPlay, 22, Theme.TextPrimary);
            AutomationProperties.SetName(playPause, value.IsPlaying ? "일시 정지" : "재생");
            playPause.ToolTip = value.IsPlaying ? "일시 정지" : "재생";
            playPause.IsEnabled = value.CanPlayPause;
            previous.IsEnabled = value.CanPrevious;
            next.IsEnabled = value.CanNext;
            progress.Cursor = value.CanSeek ? Cursors.Hand : null;
            AutomationProperties.SetName(compact, $"재생 중: {value.Title}{(value.Artist is { Length: > 0 } artist ? $", {artist}" : "")}");
        }
        UpdateTimeline();
        if (Host?.SelectedTab == this && value?.IsPlaying == true) clock.Start();
        else clock.Stop();
        NotifyChanged();
    }

    private static void SetArt(Border border, ImageSource? source)
    {
        if (border.Child is Image image) image.Source = source;
    }

    private void ShowApp(string appId)
    {
        if (Apps.TryGetValue(appId, out var known))
        {
            appName.Text = known.Name;
            appIcon.Source = known.Icon;
            appIcon.Visibility = known.Icon is null ? Visibility.Collapsed : Visibility.Visible;
            return;
        }
        appName.Text = MediaFormat.AppName(appId);
        appIcon.Visibility = Visibility.Collapsed;
        _ = LookUpAppAsync(appId);
    }

    /// <summary>시작 메뉴의 앱 이름·아이콘을 찾는다(못 찾으면 앱 ID에서 짐작한 이름).</summary>
    private async Task LookUpAppAsync(string appId)
    {
        var path = ShellItems.AppPath(appId);
        var name = await ShellItems.DisplayNameAsync(path);
        var icon = name is null ? null : await ShellItems.ImageAsync(path, 32, ShellItems.IconOnly);
        Apps[appId] = (string.IsNullOrWhiteSpace(name) ? MediaFormat.AppName(appId) : name, icon);
        if (playing?.AppId == appId) ShowApp(appId);
    }

    private void UpdateTimeline()
    {
        var value = playing;
        if (value?.Duration is not { } duration || duration <= TimeSpan.Zero)
        {
            timeline.Visibility = Visibility.Collapsed;
            return;
        }
        timeline.Visibility = Visibility.Visible;
        var position = value.Elapsed(DateTimeOffset.Now) ?? TimeSpan.Zero;
        elapsed.Text = MediaFormat.Time(position);
        remaining.Text = "-" + MediaFormat.Time(duration - position);
        progress.Show(position.TotalSeconds / duration.TotalSeconds, Theme.TextPrimary);
        AutomationProperties.SetName(progress, $"{MediaFormat.Time(position)} / {MediaFormat.Time(duration)}");
    }

    /// <summary>진행 막대를 누른 자리로 옮긴다(앱이 허락할 때만).</summary>
    private void OnSeek(object sender, MouseButtonEventArgs e)
    {
        if (playing is not { CanSeek: true, Duration: { } duration } || progress.ActualWidth <= 0) return;
        var fraction = Math.Clamp(e.GetPosition(progress).X / progress.ActualWidth, 0, 1);
        sessions.Seek(TimeSpan.FromTicks((long)(duration.Ticks * fraction)));
        e.Handled = true;
    }

    public override void Dispose()
    {
        clock.Stop();
        sessions.Dispose();
        base.Dispose();
    }
}
