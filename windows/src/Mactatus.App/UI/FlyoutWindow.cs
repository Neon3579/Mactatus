using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Mactatus.App.Interop;
using Mactatus.Core.Layout;

namespace Mactatus.App.UI;

/// <summary>
/// 알림 영역 아이콘을 누르면 작업 표시줄 위에 뜨는 창(Windows 11의 빠른 설정·달력 창과 같은 모양).
/// 둥근 모서리 + 아크릴 배경(고대비에서는 단색), 다른 곳을 누르거나 Esc를 누르면 닫힌다.
/// </summary>
internal sealed class FlyoutWindow : Window
{
    public const double ContentWidth = 360;

    private readonly Border frame;
    private readonly ScrollViewer scroller;
    private PixelRect anchor;
    private PixelRect monitor;
    private PixelRect work;
    private double scale = 1;
    private bool anchored;
    private DateTime hiddenAt = DateTime.MinValue;

    /// <summary>
    /// 숨어 있는 동안 닫으라는 요청(WM_CLOSE)을 받음. 숨은 창은 사람이 닫을 수 없으니 다른 프로그램이
    /// 앱을 끄라고 보낸 것이다(/f 없는 taskkill은 앱의 창에 WM_CLOSE를 보낸다).
    /// </summary>
    public event Action? CloseRequestedWhileHidden;

    public FlyoutWindow(string title, FrameworkElement content)
    {
        Title = title;
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        Topmost = true;
        SizeToContent = SizeToContent.WidthAndHeight;
        ShowActivated = true;
        AutomationProperties.SetName(this, title);

        scroller = new ScrollViewer
        {
            Content = content,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Focusable = false,
        };
        frame = new Border
        {
            Child = scroller,
            Width = ContentWidth,
            CornerRadius = new CornerRadius(8),
            BorderThickness = new Thickness(1),
            RenderTransform = new TranslateTransform(),
        };
        frame.SetResourceReference(Border.BorderBrushProperty, Theme.FlyoutStroke);
        Content = frame;

        Deactivated += (_, _) => HideFlyout();
        Activated += (_, _) => ApplyBackdrop();
        SizeChanged += (_, _) => Reposition();
        PreviewKeyDown += (_, args) =>
        {
            if (args.Key != Key.Escape) return;
            HideFlyout();
            args.Handled = true;
        };
    }

    /// <summary>닫힌 직후의 아이콘 클릭(창 밖을 눌러 닫힌 그 클릭)은 다시 열지 않는다.</summary>
    public bool RecentlyHidden => (DateTime.UtcNow - hiddenAt).TotalMilliseconds < 300;

    /// <summary>열려 있으면 닫고, 닫혀 있으면 아이콘 옆에 연다.</summary>
    public void Toggle(Native.RECT icon)
    {
        if (IsVisible) HideFlyout();
        else if (!RecentlyHidden) ShowAt(icon);
    }

    public void ShowAt(Native.RECT icon)
    {
        var hwnd = new WindowInteropHelper(this).EnsureHandle();
        anchor = Pixels(icon);
        var center = new Native.POINT { X = anchor.CenterX, Y = anchor.CenterY };
        var handle = Native.MonitorFromPoint(center, Native.MONITOR_DEFAULTTONEAREST);
        var info = new Native.MONITORINFO { cbSize = Marshal.SizeOf<Native.MONITORINFO>() };
        anchored = handle != 0 && Native.GetMonitorInfo(handle, ref info);
        if (anchored)
        {
            monitor = Pixels(info.rcMonitor);
            work = Pixels(info.rcWork);
            scale = Native.GetDpiForMonitor(handle, Native.MDT_EFFECTIVE_DPI, out var dpi, out _) == 0 && dpi > 0 ? dpi / 96.0 : 1;
            // 숨은 창을 먼저 그 모니터로 옮겨서 WPF가 그 모니터 배율로 그리게 한다
            Native.SetWindowPos(hwnd, 0, work.Left, work.Top, 0, 0, Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
            // 화면보다 길면 안에서 스크롤한다
            MaxHeight = FlyoutPlacement.MaxHeight(anchor, monitor, work, scale);
            frame.Measure(new Size(double.PositiveInfinity, MaxHeight));
            var width = (int)Math.Ceiling(frame.DesiredSize.Width * scale);
            var height = (int)Math.Ceiling(Math.Min(frame.DesiredSize.Height, MaxHeight) * scale);
            var (x, y) = FlyoutPlacement.Place(anchor, monitor, work, width, height, scale);
            Native.SetWindowPos(hwnd, 0, x, y, 0, 0, Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
        }

        Show();
        Activate();
        Native.SetForegroundWindow(hwnd);
        Reposition();
        Animate();
    }

    public void HideFlyout()
    {
        if (!IsVisible) return;
        hiddenAt = DateTime.UtcNow;
        Hide();
    }

    /// <summary>
    /// Alt+F4 등으로 닫아도 없애지 않고 숨긴다(닫힌 창은 다시 열 수 없다). 숨어 있을 때 받은 요청은
    /// 앱을 끄라는 뜻으로 알린다. 앱이 끝날 때는 WPF가 이 취소를 무시하고 닫는다.
    /// </summary>
    protected override void OnClosing(CancelEventArgs e)
    {
        e.Cancel = true;
        if (IsVisible) HideFlyout();
        else CloseRequestedWhileHidden?.Invoke();
        base.OnClosing(e);
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        var hwnd = new WindowInteropHelper(this).Handle;
        // 작업 표시줄·Alt+Tab에 나오지 않는 도구 창
        var style = (long)Native.GetWindowLongPtr(hwnd, Native.GWL_EXSTYLE);
        Native.SetWindowLongPtr(hwnd, Native.GWL_EXSTYLE, (nint)((style | Native.WS_EX_TOOLWINDOW) & ~Native.WS_EX_APPWINDOW));
        ApplyBackdrop();
    }

    /// <summary>
    /// 둥근 모서리와 아크릴 배경. WPF는 창을 만들 때와 테마가 바뀔 때 Mica를 넣으므로(Window.OnSourceInitialized,
    /// ThemeManager.ApplyStyleOnWindow) 그 뒤와 열릴 때마다 아크릴로 되돌린다.
    /// 고대비에서는 배경을 비치게 하지 않는다(테마가 단색 바탕을 쓴다).
    /// </summary>
    private void ApplyBackdrop()
    {
        var hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == 0) return;
        var corner = Native.DWMWCP_ROUND;
        Native.DwmSetWindowAttribute(hwnd, Native.DWMWA_WINDOW_CORNER_PREFERENCE, ref corner, sizeof(int));
        if (SystemParameters.HighContrast) return;

        var policy = Native.DWMNCRP_ENABLED;
        Native.DwmSetWindowAttribute(hwnd, Native.DWMWA_NCRENDERING_POLICY, ref policy, sizeof(int));
        var dark = Theme.IsDark() ? 1 : 0;
        Native.DwmSetWindowAttribute(hwnd, Native.DWMWA_USE_IMMERSIVE_DARK_MODE, ref dark, sizeof(int));
        var margins = new Native.MARGINS { Left = -1, Right = -1, Top = -1, Bottom = -1 };
        Native.DwmExtendFrameIntoClientArea(hwnd, ref margins);
        // 창 바탕은 Fluent 창 스타일이 Windows 11에서 투명(#00FFFFFF), 고대비·Windows 10에서 단색으로 정한다
        if (HwndSource.FromHwnd(hwnd)?.CompositionTarget is { } target) target.BackgroundColor = Colors.Transparent;
        var backdrop = Native.DWMSBT_TRANSIENTWINDOW;
        Native.DwmSetWindowAttribute(hwnd, Native.DWMWA_SYSTEMBACKDROP_TYPE, ref backdrop, sizeof(int));
    }

    /// <summary>내용이 바뀌어 크기가 달라지면 작업 표시줄 쪽 끝을 기준으로 다시 맞춘다.</summary>
    private void Reposition()
    {
        if (!IsVisible || !anchored) return;
        var hwnd = new WindowInteropHelper(this).Handle;
        if (!Native.GetWindowRect(hwnd, out var rect)) return;
        var (x, y) = FlyoutPlacement.Place(anchor, monitor, work, rect.Width, rect.Height, scale);
        if (x != rect.Left || y != rect.Top)
            Native.SetWindowPos(hwnd, 0, x, y, 0, 0, Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
    }

    private static PixelRect Pixels(Native.RECT rect) => new(rect.Left, rect.Top, rect.Right, rect.Bottom);

    /// <summary>작업 표시줄 쪽에서 살짝 올라오는 움직임. "애니메이션 효과"를 끄면 움직이지 않는다.</summary>
    private void Animate()
    {
        if (frame.RenderTransform is not TranslateTransform transform) return;
        if (!SystemParameters.ClientAreaAnimation)
        {
            transform.BeginAnimation(TranslateTransform.YProperty, null);
            transform.Y = 0;
            return;
        }
        var distance = !anchored ? 0.0 : FlyoutPlacement.Edge(anchor, monitor, work) switch
        {
            TaskbarEdge.Top => -12.0,
            TaskbarEdge.Bottom => 12.0,
            _ => 0.0,
        };
        if (distance == 0) return;
        var animation = new DoubleAnimation(distance, 0, TimeSpan.FromMilliseconds(167))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
        };
        transform.BeginAnimation(TranslateTransform.YProperty, animation);
    }
}
