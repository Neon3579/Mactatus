using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.Island;
using Mactatus.App.Island.Modules;
using Mactatus.App.Metrics;
using Mactatus.App.Services;
using Mactatus.App.Tray;
using Mactatus.App.UI;
using Mactatus.Core;
using Mactatus.Core.Metrics;
using Mactatus.Core.Settings;
using Mactatus.Core.Usage;
using Mactatus.Core.Usage.Claude;
using Mactatus.Core.Usage.Codex;
using Mactatus.Core.Usage.Gemini;

namespace Mactatus.App;

/// <summary>
/// 알림 영역 앱. AI 사용량 아이콘(①)과 시스템 리소스 아이콘(②)을 알림 영역에 두고 누르면 작업 표시줄 위에 창을 띄운다.
/// 화면 위쪽 가운데의 다이나믹 아일랜드(④)에는 사용량·시스템 요약과 음악·다운로드·파일 트레이 등 맥 노치 허브 기능을 모은다.
/// </summary>
public partial class App : Application
{
    private const int UsageIconId = 1;
    private const int SystemIconId = 2;
    private const string InstanceName = @"Local\Mactatus.Windows.Instance";

    private readonly UsageAlertPlanner alertPlanner = new();
    private Mutex? instance;
    private AppSettings? settings;
    private MessageWindow? messages;
    private TrayIcon? usageIcon;
    private TrayIcon? systemIcon;
    private UsageStore? usage;
    private MetricsStore? metrics;
    private UsageFlyoutView? usageView;
    private SystemFlyoutView? systemView;
    private FlyoutWindow? usageFlyout;
    private FlyoutWindow? systemFlyout;
    private SettingsWindow? settingsWindow;
    private ContextMenu? menu;
    private IslandController? island;
    private OverviewModule? overviewModule;
    private UsageModule? usageModule;
    private SystemModule? systemModule;
    private MediaModule? mediaModule;
    private DownloadsModule? downloadsModule;
    private FileTrayModule? fileTrayModule;
    private ScreenshotsModule? screenshotsModule;
    private ClipboardModule? clipboardModule;
    private BluetoothModule? bluetoothModule;
    private StatusModule? statusModule;
    private bool islandSystemDetail;
    private DispatcherTimer? clock;
    private DispatcherTimer? appearanceTimer;
    private TrayIconRenderer.Look look;
    private int iconSize = 16;
    private bool forceDetail;
    private string usageIconKey = "";
    private string systemIconKey = "";

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        DispatcherUnhandledException += OnDispatcherUnhandledException;
        TaskScheduler.UnobservedTaskException += OnUnobservedTaskException;

        var args = e.Args;
        var snapshot = Array.IndexOf(args, "--snapshot");
        if (snapshot >= 0)
        {
            var folder = snapshot + 1 < args.Length ? args[snapshot + 1] : Path.Combine(Environment.CurrentDirectory, "snapshots");
            _ = RunSnapshotAsync(Path.GetFullPath(folder));
            return;
        }

        instance = new Mutex(initiallyOwned: false, InstanceName, out var created);
        if (!created)
        {
            // 이미 켜져 있으면 그쪽 사용량 창을 열고 끝낸다
            var existing = Native.FindWindow(null, MessageWindow.Title);
            if (existing != 0)
            {
                // 지금 앞에 있는 것은 이 프로세스이므로, 켜져 있는 쪽이 창을 앞으로 띄울 수 있게 허락한다
                Native.AllowSetForegroundWindow(-1);
                Native.PostMessage(existing, MessageWindow.ShowRequestMessage, 0, 0);
            }
            Shutdown();
            return;
        }

        ComponentDispatcher.ThreadFilterMessage += OnThreadMessage;
        StartTray(forceDetail: args.Contains("--metrics-detail"));
    }

    /// <summary>
    /// 밖에서 큐로 보낸(PostMessage) WM_CLOSE는 어느 창에 오든 앱을 끄라는 요청으로 받는다.
    /// Windows의 taskkill(/f 없이)은 숨은 메시지 창이 아니라 WPF 내부 창(MediaContextNotificationWindow)에 보내서,
    /// 그대로 두면 그 창만 없어지고 앱은 망가진 채 남는다(Windows 11 10.0.26300에서 확인).
    /// Alt+F4·Window.Close()의 WM_CLOSE는 SendMessage라 여기로 오지 않는다.
    /// </summary>
    private void OnThreadMessage(ref MSG message, ref bool handled)
    {
        if (handled || message.message != Native.WM_CLOSE) return;
        handled = true;
        Dispatcher.BeginInvoke(Shutdown);
    }

    private void StartTray(bool forceDetail)
    {
        this.forceDetail = forceDetail;
        var settings = this.settings = AppSettings.Load();
        var messages = this.messages = new MessageWindow();
        look = TrayIconRenderer.CurrentLook();
        iconSize = TrayIconRenderer.IconSize();

        var usage = this.usage = new UsageStore(
            [new ClaudeProvider(() => settings.ClaudeCliRefresh), new CodexProvider(), new GeminiProvider()],
            settings.IsEnabled,
            () => TimeSpan.FromMinutes(settings.RefreshMinutes));
        usage.Changed += OnUsageChanged;
        usage.SnapshotReceived += OnSnapshotReceived;

        var metrics = this.metrics = new MetricsStore(Dispatcher)
        {
            ProcessLimit = settings.ProcessCount,
            IconVisible = settings.SystemIconEnabled,
            Detailed = forceDetail,
        };
        metrics.Changed += OnMetricsChanged;

        // 사용량 창
        var usageView = this.usageView = new UsageFlyoutView(usage);
        usageView.RefreshRequested += () => _ = usage.RefreshAsync(force: true);
        usageView.SettingsRequested += () => OpenSettings(SettingsView.Page.Usage);
        usageView.QuitRequested += Shutdown;
        var usageFlyout = this.usageFlyout = new FlyoutWindow("AI 사용량", usageView);
        usageFlyout.IsVisibleChanged += (_, _) => OnUsageFlyoutVisibility();
        clock = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromSeconds(30) };
        clock.Tick += (_, _) => usageView.Update(DateTimeOffset.Now);

        // 시스템 창
        var systemView = this.systemView = new SystemFlyoutView();
        systemView.TaskManagerRequested += () =>
        {
            this.systemFlyout?.HideFlyout();
            Shell.Open("taskmgr.exe");
        };
        systemView.SettingsRequested += () => OpenSettings(SettingsView.Page.System);
        var systemFlyout = this.systemFlyout = new FlyoutWindow("시스템", systemView);
        systemFlyout.IsVisibleChanged += (_, _) => OnSystemFlyoutVisibility();

        // 알림 영역 아이콘
        var usageIcon = this.usageIcon = new TrayIcon(messages, UsageIconId);
        usageIcon.Activated += ToggleUsage;
        usageIcon.ContextMenuRequested += ShowMenu;
        usageIcon.BalloonClicked += ShowUsageWithoutClick;
        var systemIcon = this.systemIcon = new TrayIcon(messages, SystemIconId);
        systemIcon.Activated += ToggleSystem;
        systemIcon.ContextMenuRequested += ShowMenu;

        messages.ShowRequested += ShowUsageWithoutClick;
        messages.CloseRequested += Shutdown;
        messages.Idle += OnIdle;
        messages.Resumed += usage.Wake;
        messages.AppearanceChanged += ScheduleAppearanceUpdate;
        messages.TaskbarCreated += ScheduleAppearanceUpdate;
        settings.Changed += OnSettingChanged;

        UpdateUsageIcon(force: true);
        UpdateSystemIcon(force: true);
        if (settings.UsageIconEnabled) usageIcon.Show();
        if (settings.SystemIconEnabled) systemIcon.Show();
        if (settings.IslandEnabled) StartIsland();

        usage.Start();
        metrics.Start();
    }

    // 사용량

    private void OnUsageChanged()
    {
        UpdateUsageIcon();
        if (usageFlyout?.IsVisible == true) usageView?.Update(DateTimeOffset.Now);
        overviewModule?.Update(usage, metrics?.Latest);
        usageModule?.Refresh();
    }

    private void OnSnapshotReceived(UsageSnapshot snapshot)
    {
        if (settings is null || usageIcon is null) return;
        var alerts = alertPlanner.Handle(snapshot, settings.Alerts, DateTimeOffset.Now);
        if (alerts.Count == 0) return;
        // 리셋 알림만 있으면 정보, 한도 알림이 있으면 경고 아이콘
        var warning = alerts.Any(alert => !alert.Id.EndsWith(".reset", StringComparison.Ordinal));
        var title = alerts.Count == 1 ? alerts[0].Title : $"한도 알림 {alerts.Count}개";
        var body = alerts.Count == 1 ? alerts[0].Body : string.Join("\n", alerts.Select(alert => alert.Title));
        // 아일랜드에 잠깐 보여주고, 알림 영역 아이콘이 있으면 Windows 알림도 보낸다(방해 금지 중에는 Windows가 조용히 넘긴다)
        if (island is { IsHidden: false }) usageModule?.ShowAlert(title, body, warning);
        if (settings.UsageIconEnabled) usageIcon.ShowBalloon(title, body, warning);
    }

    private void ToggleUsage(Native.RECT icon)
    {
        if (usageFlyout is null) return;
        // 열기 전에 내용을 채워서 처음부터 맞는 크기로 뜨게 한다
        if (!usageFlyout.IsVisible && !usageFlyout.RecentlyHidden) usageView?.Update(DateTimeOffset.Now);
        systemFlyout?.HideFlyout();
        usageFlyout.Toggle(icon);
    }

    /// <summary>아이콘을 누르지 않고 연다(알림을 누름·Mactatus를 한 번 더 실행함).</summary>
    private void ShowUsageWithoutClick()
    {
        if (usageFlyout is null || usageIcon is null || usageFlyout.IsVisible) return;
        usageView?.Update(DateTimeOffset.Now);
        systemFlyout?.HideFlyout();
        usageFlyout.ShowAt(usageIcon.Bounds() ?? TaskbarCorner());
    }

    private void OnUsageFlyoutVisibility()
    {
        if (usageFlyout is null || usage is null || clock is null) return;
        if (!usageFlyout.IsVisible)
        {
            clock.Stop();
            return;
        }
        clock.Start();
        // 열 때 1분 넘게 지났으면 바로 새로 고친다
        if (usage.LastRefresh is not { } last || DateTimeOffset.Now - last > TimeSpan.FromMinutes(1)) _ = usage.RefreshAsync();
    }

    private void UpdateUsageIcon(bool force = false)
    {
        if (usage is null || usageIcon is null || settings is null) return;
        var percent = usage.Headline?.Window.UsedPercent;
        var tooltip = UsageTooltip();
        var rounded = percent is { } value ? (int)Math.Round(value, MidpointRounding.AwayFromZero) : -1;
        var key = $"{settings.UsageIconStyle}|{rounded}|{look}|{iconSize}|{tooltip}";
        if (!force && key == usageIconKey) return;
        usageIconKey = key;
        var handle = TrayIconRenderer.ToIcon(TrayIconRenderer.UsageIcon(settings.UsageIconStyle, percent, look, iconSize));
        if (handle != 0) usageIcon.SetIcon(handle, tooltip);
    }

    /// <summary>"AI 사용량" + 서비스마다 가장 많이 쓴 한도(알림 영역 도구 설명은 127자까지).</summary>
    private string UsageTooltip()
    {
        if (usage is null) return "AI 사용량";
        var lines = new List<string> { "AI 사용량" };
        foreach (var id in usage.VisibleProviders)
        {
            var state = usage.State(id);
            if (state?.Snapshot?.MostConstrained is { } window)
                lines.Add($"{id.DisplayName()} {window.Title} {(int)Math.Round(window.UsedPercent, MidpointRounding.AwayFromZero)}%");
            else if (state?.Issue is not null)
                lines.Add($"{id.DisplayName()} 확인 필요");
        }
        var text = string.Join("\n", lines);
        return text.Length > 127 ? text[..127] : text;
    }

    // 시스템 리소스

    private void OnMetricsChanged()
    {
        UpdateSystemIcon();
        if (systemFlyout?.IsVisible == true) UpdateSystemView();
        overviewModule?.Update(usage, metrics?.Latest);
        if (metrics is not null && settings is not null) systemModule?.Update(metrics.Latest, metrics.History, settings.ProcessCount);
    }

    private void ToggleSystem(Native.RECT icon)
    {
        if (systemFlyout is null) return;
        if (!systemFlyout.IsVisible && !systemFlyout.RecentlyHidden) UpdateSystemView();
        usageFlyout?.HideFlyout();
        systemFlyout.Toggle(icon);
    }

    private void OnSystemFlyoutVisibility()
    {
        if (systemFlyout is null || metrics is null) return;
        UpdateDetail();
        if (systemFlyout.IsVisible) UpdateSystemView();
    }

    /// <summary>시스템 창이나 아일랜드의 시스템 탭이 보이는 동안만 1초마다 자세히 잰다.</summary>
    private void UpdateDetail()
    {
        if (metrics is null) return;
        metrics.Detailed = forceDetail || systemFlyout?.IsVisible == true || islandSystemDetail;
    }

    private void UpdateSystemView()
    {
        if (metrics is null || settings is null) return;
        systemView?.Update(metrics.Latest, metrics.History, settings.ProcessCount);
    }

    private void UpdateSystemIcon(bool force = false)
    {
        if (metrics is null || systemIcon is null || settings is null) return;
        var cpu = metrics.Latest?.Cpu?.Total;
        var history = metrics.History.Cpu;
        var style = settings.SystemIconStyle;
        var tooltip = SystemTooltip(metrics.Latest);
        // 그림이 바뀔 때만 아이콘을 새로 만든다
        var shape = style switch
        {
            SystemIconStyle.Graph => $"{history.Count}:{(history.Count > 0 ? history[^1] : -1):F3}",
            SystemIconStyle.Number => cpu is { } value ? ((int)Math.Round(value * 100, MidpointRounding.AwayFromZero)).ToString() : "-",
            _ => "",
        };
        var key = $"{style}|{shape}|{look}|{iconSize}|{tooltip}";
        if (!force && key == systemIconKey) return;
        systemIconKey = key;
        var handle = TrayIconRenderer.ToIcon(TrayIconRenderer.SystemIcon(style, cpu, history, look, iconSize));
        if (handle != 0) systemIcon.SetIcon(handle, tooltip);
    }

    private static string SystemTooltip(SystemSnapshot? snapshot)
    {
        var parts = new List<string>();
        if (snapshot?.Cpu is { } cpu) parts.Add($"CPU {MetricsFormat.Percent(cpu.Total)}");
        if (snapshot?.Memory is { } memory) parts.Add($"메모리 {MetricsFormat.Percent(memory.UsedFraction)}");
        return parts.Count == 0 ? "시스템 리소스" : "시스템 리소스\n" + string.Join(" · ", parts);
    }

    // 다이나믹 아일랜드

    private void StartIsland()
    {
        if (island is not null || settings is null) return;
        island = new IslandController(BuildMenu)
        {
            HoverExpand = settings.IslandHoverExpand,
            HideInFullScreen = settings.IslandHideInFullScreen,
        };
        island.SettingsRequested += () => OpenSettings(SettingsView.Page.Island);
        island.SetModules(BuildModules());
        overviewModule?.Update(usage, metrics?.Latest);
        island.Show();
    }

    private void StopIsland()
    {
        if (island is null) return;
        island.Dispose();
        island = null;
        overviewModule = null;
        usageModule = null;
        systemModule = null;
        mediaModule = null;
        downloadsModule = null;
        fileTrayModule = null;
        screenshotsModule = null;
        clipboardModule = null;
        bluetoothModule = null;
        statusModule = null;
        islandSystemDetail = false;
        UpdateDetail();
    }

    /// <summary>설정에서 켠 모듈 목록(이미 있는 모듈은 그대로 쓴다). 꺼진 모듈은 아일랜드가 정리한다.</summary>
    private List<IslandModule> BuildModules()
    {
        var list = new List<IslandModule>();
        if (settings is null || usage is null || metrics is null) return list;

        usageModule ??= new UsageModule(usage);
        if (systemModule is null)
        {
            systemModule = new SystemModule();
            systemModule.DetailChanged += visible =>
            {
                islandSystemDetail = visible;
                if (visible && this.metrics is { } store && this.settings is { } current) systemModule?.Prepare(store.Latest, store.History, current.ProcessCount);
                UpdateDetail();
            };
            systemModule.TaskManagerRequested += () =>
            {
                island?.Collapse();
                Shell.Open("taskmgr.exe");
            };
        }
        overviewModule ??= new OverviewModule(usageModule, systemModule);

        list.Add(overviewModule);
        list.Add(usageModule);
        list.Add(systemModule);

        // 맥 버전 노치 기능. 꺼진 모듈은 아일랜드가 정리하므로 여기서는 잊기만 한다.
        // 하나가 시작하지 못해도 나머지는 뜨게 한다(그 기능만 빠진다).
        var window = messages;
        mediaModule = Keep(settings.MediaEnabled, mediaModule, () => new MediaModule());
        downloadsModule = Keep(settings.DownloadsEnabled, downloadsModule, () => new DownloadsModule());
        fileTrayModule = Keep(settings.FileTrayEnabled, fileTrayModule, () => new FileTrayModule(settings.FileTrayKeepsCopies, settings.FileTrayClearHours));
        screenshotsModule = Keep(settings.ScreenshotsEnabled, screenshotsModule, () => new ScreenshotsModule());
        clipboardModule = Keep(settings.ClipboardEnabled && window is not null, clipboardModule, () => new ClipboardModule(window!, settings.ClipboardLimit));
        bluetoothModule = Keep(settings.BluetoothEnabled && window is not null, bluetoothModule, () => new BluetoothModule(window!));
        statusModule = Keep(settings.StatusEnabled && window is not null, statusModule, () => new StatusModule(window!, settings.StatusVolume));
        IslandModule?[] features = [mediaModule, downloadsModule, fileTrayModule, screenshotsModule, clipboardModule, bluetoothModule, statusModule];
        list.AddRange(features.OfType<IslandModule>());
        return list;
    }

    /// <summary>켜져 있으면 있던 모듈을 그대로 쓰거나 새로 만들고, 꺼져 있으면 null.</summary>
    private static T? Keep<T>(bool enabled, T? existing, Func<T> make) where T : IslandModule
    {
        if (!enabled) return null;
        if (existing is not null) return existing;
        try
        {
            return make();
        }
        catch (Exception error) when (error is not OutOfMemoryException)
        {
            Log.Error("island", $"{typeof(T).Name}을 시작하지 못했어요: {error.GetType().Name}");
            return null;
        }
    }

    /// <summary>설정의 "기록 모두 지우기". 클립보드 기능이 꺼져 있어도 저장된 기록을 지운다.</summary>
    private void ClearClipboardHistory()
    {
        if (clipboardModule is not null) clipboardModule.ClearAll();
        else _ = Task.Run(ClipboardModule.DeleteStored);
    }

    // 공통

    /// <summary>오른쪽 클릭 메뉴(두 아이콘과 아일랜드가 같이 쓴다).</summary>
    private void ShowMenu()
    {
        if (messages is null) return;
        usageFlyout?.HideFlyout();
        systemFlyout?.HideFlyout();
        menu ??= BuildMenu();
        // 메뉴 밖을 누르면 닫히도록 먼저 앞으로 가져온다(알림 영역 메뉴의 정해진 방식)
        Native.SetForegroundWindow(messages.Handle);
        menu.Placement = PlacementMode.MousePoint;
        menu.IsOpen = true;
    }

    private ContextMenu BuildMenu()
    {
        static MenuItem Item(string header, Action action)
        {
            var item = new MenuItem { Header = header };
            item.Click += (_, _) => action();
            return item;
        }

        var result = new ContextMenu();
        if (settings?.IslandEnabled == true) result.Items.Add(Item("다이나믹 아일랜드 펼치기", () => island?.OpenWithKeyboard()));
        result.Items.Add(Item("지금 새로 고침", () => _ = usage?.RefreshAsync(force: true)));
        result.Items.Add(Item("설정…", () => OpenSettings(SettingsView.Page.General)));
        result.Items.Add(new Separator());
        result.Items.Add(Item("Mactatus 종료", Shutdown));
        return result;
    }

    private void OpenSettings(SettingsView.Page page)
    {
        if (settings is null) return;
        usageFlyout?.HideFlyout();
        systemFlyout?.HideFlyout();
        if (settingsWindow is null)
        {
            settingsWindow = new SettingsWindow(settings, page);
            settingsWindow.Closed += (_, _) => settingsWindow = null;
            settingsWindow.View.ClearClipboardRequested += ClearClipboardHistory;
            settingsWindow.Show();
        }
        else
        {
            settingsWindow.View.Select(page);
            if (settingsWindow.WindowState == WindowState.Minimized) settingsWindow.WindowState = WindowState.Normal;
        }
        settingsWindow.Activate();
    }

    private void OnSettingChanged(string name)
    {
        if (settings is null || usage is null || metrics is null) return;
        switch (name)
        {
            case nameof(AppSettings.ClaudeEnabled):
            case nameof(AppSettings.CodexEnabled):
            case nameof(AppSettings.GeminiEnabled):
                OnUsageChanged();
                _ = usage.RefreshAsync();
                break;
            case nameof(AppSettings.RefreshMinutes):
                usage.Wake();
                break;
            case nameof(AppSettings.UsageIconStyle):
                UpdateUsageIcon(force: true);
                break;
            case nameof(AppSettings.UsageIconEnabled):
                if (settings.UsageIconEnabled)
                {
                    UpdateUsageIcon(force: true);
                    usageIcon?.Show();
                }
                else
                {
                    usageFlyout?.HideFlyout();
                    usageIcon?.Hide();
                }
                break;
            case nameof(AppSettings.IslandEnabled):
                menu = null;
                if (settings.IslandEnabled) StartIsland();
                else StopIsland();
                break;
            case nameof(AppSettings.IslandHoverExpand):
                if (island is not null) island.HoverExpand = settings.IslandHoverExpand;
                break;
            case nameof(AppSettings.IslandHideInFullScreen):
                if (island is not null) island.HideInFullScreen = settings.IslandHideInFullScreen;
                break;
            case nameof(AppSettings.MediaEnabled):
            case nameof(AppSettings.DownloadsEnabled):
            case nameof(AppSettings.FileTrayEnabled):
            case nameof(AppSettings.ScreenshotsEnabled):
            case nameof(AppSettings.ClipboardEnabled):
            case nameof(AppSettings.BluetoothEnabled):
            case nameof(AppSettings.StatusEnabled):
                if (island is not null) island.SetModules(BuildModules());
                break;
            case nameof(AppSettings.FileTrayKeepsCopies):
                if (fileTrayModule is not null) fileTrayModule.KeepsCopies = settings.FileTrayKeepsCopies;
                break;
            case nameof(AppSettings.FileTrayClearHours):
                if (fileTrayModule is not null) fileTrayModule.ClearHours = settings.FileTrayClearHours;
                break;
            case nameof(AppSettings.ClipboardLimit):
                if (clipboardModule is not null) clipboardModule.Limit = settings.ClipboardLimit;
                break;
            case nameof(AppSettings.StatusVolume):
                if (statusModule is not null) statusModule.ShowsVolume = settings.StatusVolume;
                break;
            case nameof(AppSettings.SystemIconEnabled):
                metrics.IconVisible = settings.SystemIconEnabled;
                if (settings.SystemIconEnabled)
                {
                    UpdateSystemIcon(force: true);
                    systemIcon?.Show();
                }
                else
                {
                    systemFlyout?.HideFlyout();
                    systemIcon?.Hide();
                }
                break;
            case nameof(AppSettings.SystemIconStyle):
                UpdateSystemIcon(force: true);
                break;
            case nameof(AppSettings.ProcessCount):
                metrics.ProcessLimit = settings.ProcessCount;
                if (systemFlyout?.IsVisible == true) UpdateSystemView();
                systemModule?.Update(metrics.Latest, metrics.History, settings.ProcessCount);
                break;
        }
    }

    /// <summary>화면이 잠기거나 꺼지거나 절전이면 재지도 조회하지도 않는다.</summary>
    private void OnIdle(bool idle)
    {
        if (usage is null || metrics is null) return;
        metrics.Paused = idle;
        if (idle)
        {
            usage.Stop();
            usageFlyout?.HideFlyout();
            systemFlyout?.HideFlyout();
            island?.Collapse();
        }
        else
        {
            usage.Start();
        }
    }

    /// <summary>테마·배율이 바뀌면 메시지가 여러 번 오므로 잠깐 모았다가 아이콘을 다시 그린다.</summary>
    private void ScheduleAppearanceUpdate()
    {
        if (appearanceTimer is null)
        {
            appearanceTimer = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(500) };
            appearanceTimer.Tick += (_, _) =>
            {
                appearanceTimer.Stop();
                look = TrayIconRenderer.CurrentLook();
                iconSize = TrayIconRenderer.IconSize();
                UpdateUsageIcon(force: true);
                UpdateSystemIcon(force: true);
                // 해상도·배율·작업 표시줄 위치가 바뀌었을 수 있다
                island?.Reposition();
            };
        }
        appearanceTimer.Stop();
        appearanceTimer.Start();
    }

    /// <summary>아이콘 위치를 모를 때(숨은 아이콘 목록 안): 마우스가 있는 화면의 작업 표시줄 오른쪽 끝.</summary>
    private static Native.RECT TaskbarCorner()
    {
        Native.GetCursorPos(out var cursor);
        var monitor = Native.MonitorFromPoint(cursor, Native.MONITOR_DEFAULTTONEAREST);
        var info = new Native.MONITORINFO { cbSize = System.Runtime.InteropServices.Marshal.SizeOf<Native.MONITORINFO>() };
        if (monitor == 0 || !Native.GetMonitorInfo(monitor, ref info))
            return new Native.RECT { Left = cursor.X, Top = cursor.Y, Right = cursor.X + 1, Bottom = cursor.Y + 1 };
        var work = info.rcWork;
        return new Native.RECT { Left = work.Right - 1, Top = work.Bottom - 1, Right = work.Right, Bottom = work.Bottom };
    }

    private async Task RunSnapshotAsync(string folder)
    {
        var code = 0;
        try
        {
            await SnapshotMode.RunAsync(folder);
        }
        catch (Exception error)
        {
            Log.Error("snapshot", $"스냅숏 실패: {error.GetType().Name}");
            code = 1;
            // 화면을 그리다 실패한 경우라 토큰은 들어 있지 않다. 원인을 찾을 수 있게 스택까지 남긴다
            try
            {
                await File.WriteAllTextAsync(Path.Combine(folder, "error.txt"), error.ToString(), new System.Text.UTF8Encoding(true));
            }
            catch (Exception writeError) when (writeError is IOException or UnauthorizedAccessException)
            {
                Log.Error("snapshot", $"error.txt를 쓰지 못함: {writeError.GetType().Name}");
            }
        }
        Shutdown(code);
    }

    private void OnDispatcherUnhandledException(object sender, DispatcherUnhandledExceptionEventArgs e)
    {
        // 화면 하나가 실패해도 앱 전체가 꺼지지 않게 한다
        Log.Error("app", $"처리되지 않은 오류: {e.Exception.GetType().Name}");
        e.Handled = true;
    }

    private static void OnUnobservedTaskException(object? sender, UnobservedTaskExceptionEventArgs e)
    {
        Log.Error("app", $"처리되지 않은 작업 오류: {e.Exception.InnerException?.GetType().Name ?? e.Exception.GetType().Name}");
        e.SetObserved();
    }

    protected override void OnExit(ExitEventArgs e)
    {
        ComponentDispatcher.ThreadFilterMessage -= OnThreadMessage;
        clock?.Stop();
        appearanceTimer?.Stop();
        StopIsland();
        usage?.Stop();
        metrics?.Dispose();
        usageIcon?.Dispose();
        systemIcon?.Dispose();
        messages?.Dispose();
        instance?.Dispose();
        base.OnExit(e);
    }
}
