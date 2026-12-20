using System.Reflection;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Markup;
using Mactatus.App.Services;
using Mactatus.Core.Settings;

namespace Mactatus.App.UI;

/// <summary>설정 창(Windows 설정 앱처럼 왼쪽 목록 + 오른쪽 카드). 바꾸면 바로 저장·적용된다.</summary>
internal sealed class SettingsWindow : Window
{
    public SettingsWindow(AppSettings settings, SettingsView.Page page = SettingsView.Page.General)
    {
        Title = "Mactatus 설정";
        Width = 760;
        Height = 580;
        MinWidth = 560;
        MinHeight = 400;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        View = new SettingsView(settings, page);
        Content = View;
    }

    public SettingsView View { get; }
}

internal sealed class SettingsView : Grid
{
    public enum Page
    {
        General,
        Usage,
        System,
        Island,
    }

    private static readonly (Page Page, string Title, string Glyph)[] Pages =
    [
        (Page.General, "일반", Theme.GlyphSettings),
        (Page.Usage, "AI 사용량", Theme.GlyphDiagnostic),
        (Page.System, "시스템 리소스", Theme.GlyphDevice),
        (Page.Island, "다이나믹 아일랜드", "\uE7F4"),
    ];

    private readonly AppSettings settings;
    private readonly ListBox navigation;
    private readonly ScrollViewer host;

    public SettingsView(AppSettings settings, Page page)
    {
        this.settings = settings;
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(220) });
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        navigation = new ListBox
        {
            Margin = new Thickness(8, 12, 4, 12),
            BorderThickness = new Thickness(0),
            Background = System.Windows.Media.Brushes.Transparent,
        };
        AutomationProperties.SetName(navigation, "설정 항목");
        foreach (var (_, title, glyph) in Pages)
        {
            var label = new StackPanel { Orientation = Orientation.Horizontal };
            var icon = Theme.Glyph(glyph, 16, Theme.TextPrimary);
            icon.Margin = new Thickness(0, 0, 12, 0);
            var text = Theme.Text(title);
            // 글자색은 항목을 따른다(고대비에서 선택하면 강조 표시 글자색으로 바뀐다)
            icon.ClearValue(TextBlock.ForegroundProperty);
            text.ClearValue(TextBlock.ForegroundProperty);
            label.Children.Add(icon);
            label.Children.Add(text);
            var item = new ListBoxItem { Content = label, Padding = new Thickness(12, 8, 12, 8) };
            AutomationProperties.SetName(item, title);
            navigation.Items.Add(item);
        }
        navigation.SelectionChanged += (_, _) => ShowPage(Current);
        navigation.Loaded += (_, _) => WatchContrast(true);
        navigation.Unloaded += (_, _) => WatchContrast(false);
        ApplyNavigationStyle();
        Children.Add(navigation);

        host = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Padding = new Thickness(24, 16, 24, 24),
        };
        SetColumn(host, 1);
        Children.Add(host);

        Select(page);
    }

    // Windows 11 설정 앱의 왼쪽 메뉴: 옅은 바탕 + 왼쪽 강조색 막대(선택), 옅은 바탕(가리킴)
    private static readonly Lazy<ControlTemplate> NavigationItemTemplate = new(() => (ControlTemplate)XamlReader.Parse("""
        <ControlTemplate TargetType="ListBoxItem"
            xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
            xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
          <Border x:Name="Chrome" Background="Transparent" CornerRadius="4" SnapsToDevicePixels="True">
            <Grid>
              <Rectangle x:Name="Pill" Width="3" Height="16" RadiusX="1.5" RadiusY="1.5"
                  HorizontalAlignment="Left" VerticalAlignment="Center" Visibility="Collapsed"
                  Fill="{DynamicResource AccentFillColorDefaultBrush}" />
              <ContentPresenter Margin="{TemplateBinding Padding}" VerticalAlignment="Center" />
            </Grid>
          </Border>
          <ControlTemplate.Triggers>
            <Trigger Property="IsMouseOver" Value="True">
              <Setter TargetName="Chrome" Property="Background" Value="{DynamicResource SubtleFillColorSecondaryBrush}" />
            </Trigger>
            <Trigger Property="IsSelected" Value="True">
              <Setter TargetName="Chrome" Property="Background" Value="{DynamicResource SubtleFillColorSecondaryBrush}" />
              <Setter TargetName="Pill" Property="Visibility" Value="Visible" />
            </Trigger>
            <MultiTrigger>
              <MultiTrigger.Conditions>
                <Condition Property="IsSelected" Value="True" />
                <Condition Property="IsMouseOver" Value="True" />
              </MultiTrigger.Conditions>
              <Setter TargetName="Chrome" Property="Background" Value="{DynamicResource SubtleFillColorTertiaryBrush}" />
            </MultiTrigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
        """));

    private bool watchingContrast;

    public Page Current => navigation.SelectedIndex is >= 0 and var index && index < Pages.Length ? Pages[index].Page : Page.General;

    /// <summary>고대비에서는 Fluent 기본 모양(강조 표시 색으로 칠함)을 그대로 쓴다.</summary>
    private void ApplyNavigationStyle()
    {
        if (SystemParameters.HighContrast)
        {
            navigation.ItemContainerStyle = null;
            return;
        }
        var style = new Style(typeof(ListBoxItem), Application.Current?.TryFindResource(typeof(ListBoxItem)) as Style);
        style.Setters.Add(new Setter(MarginProperty, new Thickness(0, 1, 0, 1)));
        style.Setters.Add(new Setter(MinHeightProperty, 36.0));
        style.Setters.Add(new Setter(Control.TemplateProperty, NavigationItemTemplate.Value));
        navigation.ItemContainerStyle = style;
    }

    private void WatchContrast(bool watch)
    {
        if (watch == watchingContrast) return;
        watchingContrast = watch;
        if (watch)
        {
            SystemParameters.StaticPropertyChanged += OnSystemParameterChanged;
            ApplyNavigationStyle();
        }
        else
        {
            SystemParameters.StaticPropertyChanged -= OnSystemParameterChanged;
        }
    }

    private void OnSystemParameterChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(SystemParameters.HighContrast)) ApplyNavigationStyle();
    }

    public void Select(Page page)
    {
        var index = Array.FindIndex(Pages, entry => entry.Page == page);
        if (navigation.SelectedIndex == index) ShowPage(page);
        else navigation.SelectedIndex = index;
    }

    private void ShowPage(Page page)
    {
        var content = new StackPanel { MaxWidth = 720, HorizontalAlignment = HorizontalAlignment.Stretch };
        content.Children.Add(Theme.Text(Pages.First(entry => entry.Page == page).Title, Theme.Subtitle, strong: true));
        switch (page)
        {
            case Page.Usage:
                BuildUsage(content);
                break;
            case Page.System:
                BuildSystem(content);
                break;
            case Page.Island:
                BuildIsland(content);
                break;
            default:
                BuildGeneral(content);
                break;
        }
        host.Content = content;
        host.ScrollToTop();
    }

    // 일반

    private void BuildGeneral(StackPanel page)
    {
        Section(page, "시작");
        var notice = Theme.Text("", Theme.Caption, Theme.Caution);
        var openStartup = Theme.TextButton("시작 프로그램 설정 열기", (_, _) => Autostart.OpenStartupSettings());
        openStartup.HorizontalAlignment = HorizontalAlignment.Left;
        openStartup.Margin = new Thickness(0, 8, 0, 0);
        var noticePanel = new StackPanel { Margin = new Thickness(2, 4, 2, 4) };
        noticePanel.Children.Add(notice);
        noticePanel.Children.Add(openStartup);

        void UpdateNotice(bool enabled, bool failed)
        {
            var blocked = enabled && Autostart.IsBlockedByUser;
            notice.Text = failed
                ? "시작 프로그램에 등록하지 못했어요."
                : blocked ? "작업 관리자나 설정 → 앱 → 시작 프로그램에서 꺼져 있어서 시작할 때 실행되지 않아요." : "";
            noticePanel.Visibility = notice.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            openStartup.Visibility = blocked ? Visibility.Visible : Visibility.Collapsed;
        }

        CheckRow(page, "Windows를 시작할 때 실행", "로그인하면 알림 영역에 바로 나타나요.", Autostart.IsEnabled, value =>
        {
            var ok = Autostart.Set(value);
            UpdateNotice(Autostart.IsEnabled, !ok);
        });
        page.Children.Add(noticePanel);
        UpdateNotice(Autostart.IsEnabled, failed: false);

        Section(page, "개인정보");
        Row(page, "이 PC에서만 동작해요",
            "설정은 %APPDATA%\\Mactatus에만 저장해요. 사용량 조회 토큰은 메모리에서만 쓰고, 각 서비스의 공식 주소로만 보내요. 사용 기록을 밖으로 보내지 않아요.",
            null);

        Section(page, "정보");
        var version = Assembly.GetExecutingAssembly().GetName().Version?.ToString(3) ?? "개발 빌드";
        Row(page, "버전", null, Theme.Text(version, Theme.Body, Theme.TextSecondary));
    }

    // AI 사용량

    private void BuildUsage(StackPanel page)
    {
        Section(page, "서비스");
        CheckRow(page, "Claude Code", null, settings.ClaudeEnabled, value => settings.ClaudeEnabled = value);
        CheckRow(page, "Codex", null, settings.CodexEnabled, value => settings.CodexEnabled = value);
        CheckRow(page, "Gemini", "Gemini CLI 한도를 못 읽으면 Antigravity 한도를 보여줘요.", settings.GeminiEnabled, value => settings.GeminiEnabled = value);

        Section(page, "조회");
        CheckRow(page, "알림 영역에 AI 사용량 아이콘 보이기", "끄면 한도 알림은 다이나믹 아일랜드에만 나와요.", settings.UsageIconEnabled, value => settings.UsageIconEnabled = value);
        Row(page, "새로 고침 주기", null, Choice(
            [1, 3, 5, 10, 15], minutes => $"{minutes}분", settings.RefreshMinutes, value => settings.RefreshMinutes = value));
        Row(page, "알림 영역 아이콘", "가장 많이 쓴 한도를 보여줘요.", Choice(
            [UsageIconStyle.Gauge, UsageIconStyle.Number],
            style => style == UsageIconStyle.Gauge ? "원형 게이지" : "퍼센트 숫자",
            settings.UsageIconStyle, value => settings.UsageIconStyle = value));

        Section(page, "알림");
        var dependents = new List<UIElement>();
        CheckRow(page, "한도 알림", "정한 비율을 넘으면 Windows 알림으로 알려줘요. 방해 금지 중에는 조용히 넘어가요.", settings.AlertsEnabled, value =>
        {
            settings.AlertsEnabled = value;
            foreach (var element in dependents) element.IsEnabled = value;
        });
        dependents.Add(Row(page, "주의", null, Choice(
            Enumerable.Range(10, 10).Select(step => step * 5).ToArray(), percent => $"{percent}%",
            settings.WarnPercent, value => settings.WarnPercent = value)));
        dependents.Add(Row(page, "위험", null, Choice(
            Enumerable.Range(12, 9).Select(step => step * 5).ToArray(), percent => $"{percent}%",
            settings.CriticalPercent, value => settings.CriticalPercent = value)));
        dependents.Add(CheckRow(page, "한도가 리셋되면 알림", null, settings.ResetAlertsEnabled, value => settings.ResetAlertsEnabled = value));
        foreach (var element in dependents) element.IsEnabled = settings.AlertsEnabled;

        Section(page, "Claude Code");
        CheckRow(page, "토큰이 만료되면 claude로 다시 읽기",
            "모델 요청 없이 claude -p /usage를 실행해요. 사용량을 쓰지 않고, 30분에 한 번까지만 실행해요.",
            settings.ClaudeCliRefresh, value => settings.ClaudeCliRefresh = value);
    }

    // 시스템 리소스

    private void BuildSystem(StackPanel page)
    {
        Section(page, "알림 영역");
        var style = Row(page, "표시 방식", null, Choice(
            [SystemIconStyle.Graph, SystemIconStyle.Number, SystemIconStyle.Icon],
            value => value switch
            {
                SystemIconStyle.Graph => "CPU 그래프",
                SystemIconStyle.Number => "CPU 퍼센트 숫자",
                _ => "아이콘만",
            },
            settings.SystemIconStyle, value => settings.SystemIconStyle = value));
        style.IsEnabled = settings.SystemIconEnabled;
        var visible = CheckRow(page, "알림 영역에 시스템 리소스 아이콘 보이기", "끄면 시스템 리소스 창도 열 수 없어요.", settings.SystemIconEnabled, value =>
        {
            settings.SystemIconEnabled = value;
            style.IsEnabled = value;
        });
        // 보이기를 표시 방식 위에 둔다
        page.Children.Remove(visible);
        page.Children.Insert(page.Children.IndexOf(style), visible);

        Section(page, "창");
        Row(page, "CPU 사용이 많은 프로그램", null, Choice(
            Enumerable.Range(0, 11).ToArray(), count => count == 0 ? "숨기기" : $"{count}개",
            settings.ProcessCount, value => settings.ProcessCount = value));
        var note = Theme.Text(
            "창이 열려 있을 때만 1초마다 모두 측정하고, 닫혀 있으면 5초(에너지 절약 중에는 10초)마다 CPU·메모리만 측정해요. 화면이 잠기거나 꺼지면 멈춰요.",
            Theme.Caption, Theme.TextSecondary);
        note.Margin = new Thickness(2, 8, 2, 0);
        page.Children.Add(note);
    }

    // 다이나믹 아일랜드

    /// <summary>클립보드 기록 모두 지우기를 누름.</summary>
    public event Action? ClearClipboardRequested;

    private void BuildIsland(StackPanel page)
    {
        // 켜고 끌 수 있는지는 위쪽 설정을 따른다(아일랜드 → 기능 → 세부 설정)
        var rules = new List<(UIElement Element, Func<bool> Enabled)>();
        void Refresh()
        {
            foreach (var (element, enabled) in rules) element.IsEnabled = enabled();
        }
        void Add(UIElement element, Func<bool> enabled) => rules.Add((element, enabled));
        bool Island() => settings.IslandEnabled;

        Section(page, "아일랜드");
        CheckRow(page, "다이나믹 아일랜드 보이기", "주 모니터 위쪽 가운데에 AI 사용량·CPU와 음악·다운로드 등을 모아 보여줘요.", settings.IslandEnabled, value =>
        {
            settings.IslandEnabled = value;
            Refresh();
        });
        Add(CheckRow(page, "마우스를 올리면 펼치기", "끄면 눌러야 펼쳐져요.", settings.IslandHoverExpand, value => settings.IslandHoverExpand = value), Island);
        Add(CheckRow(page, "전체 화면 앱에서는 숨기기", "게임·동영상·발표 화면을 가리지 않아요.", settings.IslandHideInFullScreen, value => settings.IslandHideInFullScreen = value), Island);

        Section(page, "기능");
        Add(CheckRow(page, "음악", "재생 중인 곡과 재생 버튼(Windows 볼륨 창에 미디어 컨트롤이 나오는 앱).", settings.MediaEnabled, value => settings.MediaEnabled = value), Island);
        Add(CheckRow(page, "다운로드", "다운로드 폴더에서 받는 중인 파일과 완료 알림, 최근 받은 파일.", settings.DownloadsEnabled, value => settings.DownloadsEnabled = value), Island);

        Add(CheckRow(page, "파일 트레이", "아일랜드로 파일을 끌어다 잠시 담아 두고, 필요할 때 다른 곳으로 끌어 놓아요.", settings.FileTrayEnabled, value =>
        {
            settings.FileTrayEnabled = value;
            Refresh();
        }), Island);
        bool Tray() => settings.IslandEnabled && settings.FileTrayEnabled;
        Add(CheckRow(page, "원본 대신 복사본 담기", "원본을 옮기거나 지워도 트레이의 파일은 남아요.", settings.FileTrayKeepsCopies, value => settings.FileTrayKeepsCopies = value), Tray);
        Add(Row(page, "자동으로 비우기", "담은 지 이 시간이 지나면 트레이에서 빼요(원본은 그대로).", Choice(
            [0, 1, 6, 24, 72, 168], hours => hours switch { 0 => "비우지 않음", < 24 => $"{hours}시간", _ => $"{hours / 24}일" },
            settings.FileTrayClearHours, value => settings.FileTrayClearHours = value)), Tray);

        Add(CheckRow(page, "스크린샷", "스크린샷을 찍으면 미리보기를 잠깐 보여주고 최근 스크린샷을 모아 둬요.", settings.ScreenshotsEnabled, value => settings.ScreenshotsEnabled = value), Island);

        Add(CheckRow(page, "클립보드 기록",
            "복사한 글·그림·파일을 이 PC에만 암호화해서 저장해요. 비밀번호 관리자 등이 기록하지 말라고 표시한 항목은 저장하지 않아요.",
            settings.ClipboardEnabled, value =>
            {
                settings.ClipboardEnabled = value;
                Refresh();
            }), Island);
        Add(Row(page, "기록 개수", "고정한 항목은 세지 않아요.", Choice(
            [20, 50, 100, 200], count => $"{count}개", settings.ClipboardLimit, value => settings.ClipboardLimit = value)),
            () => settings.IslandEnabled && settings.ClipboardEnabled);
        // 지우기는 기능을 꺼도 할 수 있어야 한다
        Row(page, "클립보드 기록 지우기", "고정한 항목까지 이 PC에서 지워요.", Theme.TextButton("기록 모두 지우기", (_, _) =>
        {
            var owner = Window.GetWindow(this);
            const string question = "클립보드 기록을 모두 지울까요? 고정한 항목도 지워지고 되돌릴 수 없어요.";
            var answer = owner is null
                ? MessageBox.Show(question, "Mactatus", MessageBoxButton.OKCancel, MessageBoxImage.Warning, MessageBoxResult.Cancel)
                : MessageBox.Show(owner, question, "Mactatus", MessageBoxButton.OKCancel, MessageBoxImage.Warning, MessageBoxResult.Cancel);
            if (answer == MessageBoxResult.OK) ClearClipboardRequested?.Invoke();
        }));

        Add(CheckRow(page, "블루투스", "기기가 연결되거나 끊기면 알려주고, 연결된 기기와 배터리를 보여줘요(목록에는 이어폰 같은 기본 블루투스 기기만 나와요).", settings.BluetoothEnabled, value => settings.BluetoothEnabled = value), Island);
        Add(CheckRow(page, "상태 알림", "충전 연결·해제(노트북), 에너지 절약, Caps Lock을 잠깐 보여줘요.", settings.StatusEnabled, value =>
        {
            settings.StatusEnabled = value;
            Refresh();
        }), Island);
        Add(CheckRow(page, "볼륨이 바뀔 때도 보여주기", "Windows도 볼륨 창을 띄워서 기본은 꺼져 있어요.", settings.StatusVolume, value => settings.StatusVolume = value),
            () => settings.IslandEnabled && settings.StatusEnabled);
        Refresh();
    }

    // 공통 모양

    private static void Section(StackPanel page, string title)
    {
        var header = Theme.Text(title, Theme.Body, strong: true);
        header.Margin = new Thickness(2, 24, 0, 8);
        page.Children.Add(header);
    }

    /// <summary>제목 · 설명 · 오른쪽 컨트롤이 있는 카드.</summary>
    private static Border Row(StackPanel page, string title, string? description, FrameworkElement? control)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(Labels(title, description));
        if (control is not null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            control.Margin = new Thickness(16, 0, 0, 0);
            AutomationProperties.SetName(control, title);
            Grid.SetColumn(control, 1);
            grid.Children.Add(control);
        }
        var card = Theme.Card(grid, 0);
        card.Padding = new Thickness(16, 12, 16, 12);
        card.Margin = new Thickness(0, 0, 0, 4);
        page.Children.Add(card);
        return card;
    }

    /// <summary>카드 전체가 눌리는 체크 상자.</summary>
    private static Border CheckRow(StackPanel page, string title, string? description, bool value, Action<bool> changed)
    {
        var box = new CheckBox
        {
            Content = Labels(title, description),
            IsChecked = value,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(box, title);
        if (description is not null) AutomationProperties.SetHelpText(box, description);
        box.Checked += (_, _) => changed(true);
        box.Unchecked += (_, _) => changed(false);
        var card = Theme.Card(box, 0);
        card.Padding = new Thickness(16, 10, 16, 10);
        card.Margin = new Thickness(0, 0, 0, 4);
        page.Children.Add(card);
        return card;
    }

    private static StackPanel Labels(string title, string? description)
    {
        var labels = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        labels.Children.Add(Theme.Text(title));
        if (description is not null) labels.Children.Add(Theme.Text(description, Theme.Caption, Theme.TextSecondary));
        return labels;
    }

    private static ComboBox Choice<T>(T[] values, Func<T, string> label, T current, Action<T> changed)
    {
        var box = new ComboBox { MinWidth = 160 };
        foreach (var value in values) box.Items.Add(new ComboBoxItem { Content = label(value), Tag = value });
        var index = Array.FindIndex(values, value => EqualityComparer<T>.Default.Equals(value, current));
        box.SelectedIndex = index >= 0 ? index : 0;
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedItem is ComboBoxItem { Tag: T value }) changed(value);
        };
        return box;
    }
}
