using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Interop;
using System.Windows.Media;
using Mactatus.App.Interop;
using Mactatus.Core.Island;
using Mactatus.Core.Layout;

namespace Mactatus.App.Island;

/// <summary>
/// 다이나믹 아일랜드 창: 주 모니터 위쪽 가운데의 투명한 고정 크기 창(맥 노치 패널과 같은 방식).
/// 모양 밖은 완전히 투명해서 클릭이 아래 창으로 간다. 눌러도 다른 창의 포커스를 빼앗지 않고(WS_EX_NOACTIVATE),
/// 작업 표시줄·Alt+Tab에 나오지 않는다. 전체 화면 앱이 앞에 있으면 숨는다.
/// </summary>
internal sealed unsafe class IslandWindow : Window
{
    private const int AppBarMessage = Native.WM_APP + 20;

    private static IslandWindow? current;
    private nint hwnd;
    private nint monitor;
    private nint foregroundHook;
    private bool appBar;
    private bool hiddenForFullScreen;
    private bool wanted;

    public IslandWindow(IslandSurface surface)
    {
        Title = "Mactatus 다이나믹 아일랜드";
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        Topmost = true;
        ShowActivated = false;
        SizeToContent = SizeToContent.Manual;
        Width = IslandLayout.WindowWidth;
        Height = IslandLayout.WindowHeight;
        Left = -10000;
        Top = -10000;
        // 맥 노치처럼 항상 어두운 모양(고대비에서는 시스템 색을 따른다)
        ThemeMode = SystemParameters.HighContrast ? ThemeMode.System : ThemeMode.Dark;
        Content = surface;
        Surface = surface;
        AutomationProperties.SetName(this, "다이나믹 아일랜드");
    }

    public IslandSurface Surface { get; }

    /// <summary>전체 화면 앱 때문에 숨겼다가 다시 보임 등, 보이는 상태가 바뀜.</summary>
    public event Action<bool>? FullScreenChanged;

    /// <summary>전체 화면 앱이 있으면 숨길지.</summary>
    public bool HideInFullScreen { get; set; } = true;

    public bool IsHiddenForFullScreen => hiddenForFullScreen;

    public nint Handle => hwnd;

    /// <summary>보이기(전체 화면 앱이 앞에 있으면 그게 끝날 때까지 기다린다).</summary>
    public void ShowIsland()
    {
        wanted = true;
        if (hwnd == 0)
        {
            hwnd = new WindowInteropHelper(this).EnsureHandle();
        }
        Reposition();
        EvaluateFullScreen();
        if (!hiddenForFullScreen) Show();
    }

    public void HideIsland()
    {
        wanted = false;
        Hide();
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        hwnd = new WindowInteropHelper(this).Handle;
        var style = (long)Native.GetWindowLongPtr(hwnd, Native.GWL_EXSTYLE);
        style = (style | Native.WS_EX_TOOLWINDOW | Native.WS_EX_NOACTIVATE) & ~Native.WS_EX_APPWINDOW;
        Native.SetWindowLongPtr(hwnd, Native.GWL_EXSTYLE, (nint)style);
        if (HwndSource.FromHwnd(hwnd) is { } source)
        {
            source.AddHook(WndProc);
            // 반투명 창은 GPU로 그려도 화면에 올리려면 다시 CPU 메모리로 읽어 와야 한다.
            // 작은 창이라 처음부터 CPU로 그리는 편이 Direct3D 장치·버퍼(수십 MB)를 만들지 않아 가볍다
            if (Environment.GetEnvironmentVariable("MACTATUS_ISLAND_GPU") != "1") source.CompositionTarget.RenderMode = RenderMode.SoftwareOnly;
        }

        // 전체 화면 앱 알림을 받는 앱바(자리를 차지하지 않는다: ABM_SETPOS를 부르지 않음)
        var data = new Native.APPBARDATA { cbSize = Marshal.SizeOf<Native.APPBARDATA>(), hWnd = hwnd, uCallbackMessage = AppBarMessage };
        appBar = Native.SHAppBarMessage(Native.ABM_NEW, ref data) != 0;

        current = this;
        foregroundHook = Native.SetWinEventHook(Native.EVENT_SYSTEM_FOREGROUND, Native.EVENT_SYSTEM_FOREGROUND, 0,
            &OnForegroundChanged, 0, 0, Native.WINEVENT_OUTOFCONTEXT | Native.WINEVENT_SKIPOWNPROCESS);
    }

    /// <summary>주 모니터 위쪽 가운데로 옮긴다(해상도·배율·작업 표시줄 위치가 바뀌면 다시 부른다).</summary>
    public void Reposition()
    {
        if (hwnd == 0) return;
        monitor = Native.MonitorFromPoint(default, Native.MONITOR_DEFAULTTOPRIMARY);
        var info = new Native.MONITORINFO { cbSize = Marshal.SizeOf<Native.MONITORINFO>() };
        if (monitor == 0 || !Native.GetMonitorInfo(monitor, ref info)) return;
        var area = Pixels(info.rcMonitor);
        var work = Pixels(info.rcWork);
        // 먼저 그 모니터로 옮겨서 WPF가 그 배율로 크기를 맞추게 한 뒤, 실제 창 크기로 가운데를 맞춘다
        Native.SetWindowPos(hwnd, 0, work.Left, work.Top, 0, 0, Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
        var scale = Native.GetDpiForWindow(hwnd) is var dpi and > 0 ? dpi / 96.0 : 1;
        var bounds = IslandLayout.WindowBounds(area, work, scale);
        var width = Native.GetWindowRect(hwnd, out var rect) ? rect.Width : bounds.Width;
        var left = area.CenterX - width / 2;
        Native.SetWindowPos(hwnd, Native.HWND_TOPMOST, left, bounds.Top, 0, 0, Native.SWP_NOSIZE | Native.SWP_NOACTIVATE);
    }

    private static PixelRect Pixels(Native.RECT rect) => new(rect.Left, rect.Top, rect.Right, rect.Bottom);

    private nint WndProc(nint window, int message, nint wParam, nint lParam, ref bool handled)
    {
        if (message == AppBarMessage && (int)wParam == Native.ABN_FULLSCREENAPP)
        {
            // 셸이 알려 주는 "전체 화면 앱 열림·닫힘". 어느 모니터인지는 직접 확인한다
            Dispatcher.BeginInvoke(EvaluateFullScreen);
            handled = true;
        }
        else if (message == Native.WM_DPICHANGED)
        {
            Dispatcher.BeginInvoke(Reposition);
        }
        return 0;
    }

    [UnmanagedCallersOnly]
    private static void OnForegroundChanged(nint hook, uint eventType, nint window, int objectId, int childId, uint thread, uint time)
    {
        try
        {
            current?.EvaluateFullScreen();
        }
        catch (Exception error)
        {
            Core.Log.Error("island", $"앞 창 확인 실패: {error.GetType().Name}");
        }
    }

    /// <summary>
    /// 앞에 있는 창이 아일랜드가 있는 모니터 전체를 덮고(최대화가 아님) 바탕 화면·작업 표시줄이 아니면 전체 화면으로 본다.
    /// (자동 숨김 작업 표시줄에서 최대화한 창도 화면을 다 덮으므로 최대화는 뺀다.)
    /// </summary>
    public void EvaluateFullScreen()
    {
        var full = HideInFullScreen && IsFullScreenForeground();
        if (full == hiddenForFullScreen) return;
        hiddenForFullScreen = full;
        if (full) Hide();
        else if (wanted) Show();
        FullScreenChanged?.Invoke(full);
    }

    private bool IsFullScreenForeground()
    {
        var foreground = Native.GetForegroundWindow();
        if (foreground == 0 || foreground == hwnd || monitor == 0) return false;
        if (Native.MonitorFromWindow(foreground, Native.MONITOR_DEFAULTTONEAREST) != monitor) return false;
        if (Native.IsZoomed(foreground) || !Native.IsWindowVisible(foreground)) return false;
        var name = ClassName(foreground);
        if (name is "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd" or "Windows.UI.Core.CoreWindow" or "XamlExplorerHostIslandWindow") return false;
        Native.RECT rect;
        if (Native.DwmGetWindowAttribute(foreground, Native.DWMWA_EXTENDED_FRAME_BOUNDS, &rect, sizeof(Native.RECT)) != 0 && !Native.GetWindowRect(foreground, out rect)) return false;
        var info = new Native.MONITORINFO { cbSize = Marshal.SizeOf<Native.MONITORINFO>() };
        if (!Native.GetMonitorInfo(monitor, ref info)) return false;
        var area = info.rcMonitor;
        return rect.Left <= area.Left && rect.Top <= area.Top && rect.Right >= area.Right && rect.Bottom >= area.Bottom;
    }

    private static string ClassName(nint window)
    {
        var buffer = stackalloc char[256];
        var length = Native.GetClassName(window, buffer, 256);
        return length > 0 ? new string(buffer, 0, length) : "";
    }

    /// <summary>앱이 끝날 때만 닫는다(Alt+F4로는 닫히지 않게).</summary>
    public bool AllowClose { get; set; }

    protected override void OnClosing(CancelEventArgs e)
    {
        if (!AllowClose) e.Cancel = true;
        base.OnClosing(e);
    }

    protected override void OnClosed(EventArgs e)
    {
        if (foregroundHook != 0) Native.UnhookWinEvent(foregroundHook);
        foregroundHook = 0;
        if (appBar)
        {
            var data = new Native.APPBARDATA { cbSize = Marshal.SizeOf<Native.APPBARDATA>(), hWnd = hwnd };
            Native.SHAppBarMessage(Native.ABM_REMOVE, ref data);
            appBar = false;
        }
        if (current == this) current = null;
        base.OnClosed(e);
    }
}
