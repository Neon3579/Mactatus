using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Threading;
using Mactatus.App.Interop;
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
/// 알림 영역 앱. AI 사용량 아이콘(①)과 시스템 리소스 아이콘(②)을 알림 영역에 두고,
/// 누르면 작업 표시줄 위에 창을 띄운다.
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
    private DispatcherTimer? clock;
    private DispatcherTimer? appearanceTimer;
    private TrayIconRenderer.Look look;
    private int iconSize = 16;
    private bool forceDetail;
    private string usageIconKey = "";
    private string systemIconKey = "";
    private IDisposable? logFile;
    private bool quitting;

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        DispatcherUnhandledException += OnDispatcherUnhandledException;
        TaskScheduler.UnobservedTaskException += OnUnobservedTaskException;

        var args = e.Args;
        var logAt = Array.IndexOf(args, "--log");
        if (logAt >= 0 && logAt + 1 < args.Length) OpenLogFile(args[logAt + 1]);

        if (args.Contains("--quit"))
        {
            Shutdown(QuitRunningCopy() ? 0 : 1);
            return;
        }

        var snapshot = Array.IndexOf(args, "--snapshot");
        if (snapshot >= 0)
        {
            var folder = snapshot + 1 < args.Length ? args[snapshot + 1] : Path.Combine(Environment.CurrentDirectory, "snapshots");
            Log.Info("app", "스냅숏 모드");
            _ = RunSnapshotAsync(Path.GetFullPath(folder));
            return;
        }

        instance = new Mutex(initiallyOwned: false, InstanceName, out var created);
        if (!created)
        {
            // 이미 켜져 있으면 그쪽 사용량 창을 열고 끝낸다
            var existing = Native.FindWindow(null, MessageWindow.Title);
            Log.Info("app", existing != 0 ? "이미 켜져 있음: 그쪽에 사용량 창을 열어 달라고 보냄" : "이미 켜져 있지만 메시지 창을 찾지 못함");
            if (existing != 0)
            {
                // 지금 앞에 있는 것은 이 프로세스이므로, 켜져 있는 쪽이 창을 앞으로 띄울 수 있게 허락한다
                Native.AllowSetForegroundWindow(-1);
                Native.PostMessage(existing, MessageWindow.ShowRequestMessage, 0, 0);
            }
            Shutdown();
            return;
        }

        StartTray(forceDetail: args.Contains("--metrics-detail"));
    }

    /// <summary>
    /// --quit: 켜져 있는 Mactatus의 숨은 메시지 창에 WM_CLOSE를 보내고 끝날 때까지 10초 기다린다.
    /// 실제 Windows(Server 2025, 2026-12-17)에서 /f 없는 taskkill로는 이 앱이 꺼지지 않을 때가 있어서 run.cmd가 이것을 쓴다.
    /// 켜져 있지 않았거나 꺼졌으면 true.
    /// </summary>
    private static bool QuitRunningCopy()
    {
        var existing = Native.FindWindow(null, MessageWindow.Title);
        if (existing == 0)
        {
            Log.Info("app", "--quit: 켜져 있는 Mactatus가 없음");
            return true;
        }
        Native.GetWindowThreadProcessId(existing, out var processId);
        Native.PostMessage(existing, Native.WM_CLOSE, 0, 0);
        try
        {
            using var running = System.Diagnostics.Process.GetProcessById((int)processId);
            var exited = running.WaitForExit(TimeSpan.FromSeconds(10));
            Log.Info("app", exited ? "--quit: 꺼짐" : "--quit: 10초 안에 꺼지지 않음");
            return exited;
        }
        catch (ArgumentException)
        {
            // 벌써 끝났다
            Log.Info("app", "--quit: 꺼짐");
            return true;
        }
    }

    /// <summary>--log &lt;파일&gt;: 기록을 이 파일에도 남긴다(CI 확인, 문제를 찾을 때). 못 열면 파일 없이 계속한다.</summary>
    private void OpenLogFile(string path)
    {
        try
        {
            logFile = Log.ToFile(Path.GetFullPath(path));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            Log.Error("app", $"기록 파일을 열지 못함: {error.GetType().Name}");
        }
    }

    /// <summary>앱을 끈다. 끄는 동안 창이 닫히며 다시 불려도 한 번만 기록한다.</summary>
    private void Quit(string reason)
    {
        if (quitting) return;
        quitting = true;
        Log.Info("app", $"끄기: {reason}");
        Shutdown();
    }

    private void StartTray(bool forceDetail)
    {
        Log.Info("app", forceDetail ? "알림 영역 모드(--metrics-detail)" : "알림 영역 모드");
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
        usageView.QuitRequested += () => Quit("사용량 창의 종료 단추");
        var usageFlyout = this.usageFlyout = new FlyoutWindow("AI 사용량", usageView);
        usageFlyout.IsVisibleChanged += (_, _) => OnUsageFlyoutVisibility();
        usageFlyout.CloseRequestedWhileHidden += () => Quit("숨은 사용량 창에 WM_CLOSE");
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
        systemFlyout.CloseRequestedWhileHidden += () => Quit("숨은 시스템 창에 WM_CLOSE");

        // 알림 영역 아이콘
        var usageIcon = this.usageIcon = new TrayIcon(messages, UsageIconId);
        usageIcon.Activated += ToggleUsage;
        usageIcon.ContextMenuRequested += ShowMenu;
        usageIcon.BalloonClicked += ShowUsageWithoutClick;
        var systemIcon = this.systemIcon = new TrayIcon(messages, SystemIconId);
        systemIcon.Activated += ToggleSystem;
        systemIcon.ContextMenuRequested += ShowMenu;

        messages.ShowRequested += ShowUsageWithoutClick;
        messages.CloseRequested += () => Quit("메시지 창에 WM_CLOSE");
        messages.Idle += OnIdle;
        messages.Resumed += usage.Wake;
        messages.AppearanceChanged += ScheduleAppearanceUpdate;
        messages.TaskbarCreated += ScheduleAppearanceUpdate;
        settings.Changed += OnSettingChanged;

        UpdateUsageIcon(force: true);
        UpdateSystemIcon(force: true);
        usageIcon.Show();
        if (settings.SystemIconEnabled) systemIcon.Show();

        usage.Start();
        metrics.Start();
    }

    // 사용량

    private void OnUsageChanged()
    {
        UpdateUsageIcon();
        if (usageFlyout?.IsVisible == true) usageView?.Update(DateTimeOffset.Now);
    }

    private void OnSnapshotReceived(UsageSnapshot snapshot)
    {
        if (settings is null || usageIcon is null) return;
        var alerts = alertPlanner.Handle(snapshot, settings.Alerts, DateTimeOffset.Now);
        if (alerts.Count == 0) return;
        // 리셋 알림만 있으면 정보, 한도 알림이 있으면 경고 아이콘
        var warning = alerts.Any(alert => !alert.Id.EndsWith(".reset", StringComparison.Ordinal));
        if (alerts.Count == 1) usageIcon.ShowBalloon(alerts[0].Title, alerts[0].Body, warning);
        else usageIcon.ShowBalloon($"한도 알림 {alerts.Count}개", string.Join("\n", alerts.Select(alert => alert.Title)), warning);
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
        metrics.Detailed = systemFlyout.IsVisible || forceDetail;
        if (systemFlyout.IsVisible) UpdateSystemView();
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

    // 공통

    /// <summary>오른쪽 클릭 메뉴(두 아이콘이 같이 쓴다).</summary>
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
        result.Items.Add(Item("지금 새로 고침", () => _ = usage?.RefreshAsync(force: true)));
        result.Items.Add(Item("설정…", () => OpenSettings(SettingsView.Page.General)));
        result.Items.Add(new Separator());
        result.Items.Add(Item("Mactatus 종료", () => Quit("메뉴의 종료")));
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
        clock?.Stop();
        appearanceTimer?.Stop();
        usage?.Stop();
        metrics?.Dispose();
        usageIcon?.Dispose();
        systemIcon?.Dispose();
        messages?.Dispose();
        instance?.Dispose();
        base.OnExit(e);
        Log.Info("app", $"끝남(종료 코드 {e.ApplicationExitCode})");
        logFile?.Dispose();
    }
}
