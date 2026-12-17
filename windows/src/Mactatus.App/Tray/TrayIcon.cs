using Mactatus.App.Interop;

namespace Mactatus.App.Tray;

/// <summary>
/// 알림 영역 아이콘 하나(Shell_NotifyIcon, NOTIFYICON_VERSION_4).
/// GUID 대신 창 + ID로 구분한다(GUID는 실행 파일 경로에 묶여서 빌드 폴더를 옮기면 등록이 실패한다).
/// </summary>
internal sealed unsafe class TrayIcon : IDisposable
{
    private readonly MessageWindow window;
    private readonly int id;
    private nint icon;
    private string tooltip = "Mactatus";
    private bool added;
    private DateTime lastActivation = DateTime.MinValue;

    public TrayIcon(MessageWindow window, int id)
    {
        this.window = window;
        this.id = id;
        window.TrayEvent += OnTrayEvent;
        window.TaskbarCreated += OnTaskbarCreated;
    }

    /// <summary>왼쪽 클릭·Enter(아이콘의 화면 영역).</summary>
    public event Action<Native.RECT>? Activated;

    /// <summary>오른쪽 클릭·Shift+F10.</summary>
    public event Action? ContextMenuRequested;

    public event Action? BalloonClicked;

    public bool IsVisible => added;

    /// <summary>아이콘을 바꾼다(이전 아이콘은 셸이 복사해 간 뒤에 지운다).</summary>
    public void SetIcon(nint newIcon, string newTooltip)
    {
        var old = icon;
        icon = newIcon;
        tooltip = newTooltip;
        if (added) Send(Native.NIM_MODIFY, Native.NIF_ICON | Native.NIF_TIP | Native.NIF_SHOWTIP);
        if (old != 0) Native.DestroyIcon(old);
    }

    public void Show()
    {
        if (added || icon == 0) return;
        added = Send(Native.NIM_ADD, Native.NIF_MESSAGE | Native.NIF_ICON | Native.NIF_TIP | Native.NIF_SHOWTIP);
        if (added) Send(Native.NIM_SETVERSION, 0);
    }

    public void Hide()
    {
        if (!added) return;
        Send(Native.NIM_DELETE, 0);
        added = false;
    }

    /// <summary>알림(Windows 10·11에서는 알림 센터 알림으로 뜬다). 방해 금지 시간에는 조용히 넘어간다.</summary>
    public void ShowBalloon(string title, string text, bool warning)
    {
        if (!added) return;
        var data = NewData(Native.NIF_INFO);
        Native.CopyTo(title, data.szInfoTitle, 64);
        Native.CopyTo(text, data.szInfo, 256);
        data.dwInfoFlags = (warning ? Native.NIIF_WARNING : Native.NIIF_INFO) | Native.NIIF_RESPECT_QUIET_TIME;
        Native.Shell_NotifyIcon(Native.NIM_MODIFY, &data);
    }

    /// <summary>아이콘의 화면 영역(물리 픽셀). 숨은 아이콘 목록에 있어서 못 구하면 null.</summary>
    public Native.RECT? Bounds()
    {
        var identifier = new Native.NotifyIconIdentifier
        {
            cbSize = sizeof(Native.NotifyIconIdentifier),
            hWnd = window.Handle,
            uID = id,
        };
        return Native.Shell_NotifyIconGetRect(ref identifier, out var rect) == 0 && !rect.IsEmpty ? rect : null;
    }

    private void OnTrayEvent(int iconId, int message, int x, int y)
    {
        if (iconId != id) return;
        switch (message)
        {
            case Native.NIN_SELECT:
            case Native.NIN_KEYSELECT:
                // Enter는 NIN_KEYSELECT가 두 번 올 수 있어 짧은 간격의 반복은 무시한다
                if ((DateTime.UtcNow - lastActivation).TotalMilliseconds < 200) return;
                lastActivation = DateTime.UtcNow;
                Activated?.Invoke(Bounds() ?? new Native.RECT { Left = x, Top = y, Right = x + 1, Bottom = y + 1 });
                break;
            case Native.WM_CONTEXTMENU:
                ContextMenuRequested?.Invoke();
                break;
            case Native.NIN_BALLOONUSERCLICK:
                BalloonClicked?.Invoke();
                break;
        }
    }

    /// <summary>탐색기가 다시 시작되면 아이콘을 다시 등록한다.</summary>
    private void OnTaskbarCreated()
    {
        if (!added) return;
        added = false;
        Show();
    }

    private Native.NotifyIconData NewData(int flags)
    {
        var data = new Native.NotifyIconData
        {
            cbSize = sizeof(Native.NotifyIconData),
            hWnd = window.Handle,
            uID = id,
            uFlags = flags,
            uCallbackMessage = MessageWindow.TrayCallbackMessage,
            hIcon = icon,
            uVersion = Native.NOTIFYICON_VERSION_4,
        };
        Native.CopyTo(tooltip, data.szTip, 128);
        return data;
    }

    private bool Send(int message, int flags)
    {
        var data = NewData(flags);
        return Native.Shell_NotifyIcon(message, &data);
    }

    public void Dispose()
    {
        window.TrayEvent -= OnTrayEvent;
        window.TaskbarCreated -= OnTaskbarCreated;
        Hide();
        if (icon != 0)
        {
            Native.DestroyIcon(icon);
            icon = 0;
        }
    }
}
