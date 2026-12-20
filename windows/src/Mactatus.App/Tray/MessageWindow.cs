using System.Runtime.InteropServices;
using System.Windows.Interop;
using Mactatus.App.Interop;

namespace Mactatus.App.Tray;

/// <summary>
/// 보이지 않는 창. 알림 영역 아이콘의 클릭, 작업 표시줄 재시작, 화면 잠금·꺼짐, 절전·깨어남, 테마 변경을 받는다.
/// 최상위 창이어야 브로드캐스트(TaskbarCreated, WM_SETTINGCHANGE)를 받는다.
/// </summary>
internal sealed class MessageWindow : IDisposable
{
    public const string Title = "Mactatus.MessageWindow";

    /// <summary>두 번째로 실행된 Mactatus가 보내는 "사용량 창 열기".</summary>
    public const int ShowRequestMessage = Native.WM_APP + 1;

    /// <summary>알림 영역 아이콘 콜백 메시지.</summary>
    public const int TrayCallbackMessage = Native.WM_APP + 2;

    private readonly HwndSource source;
    private readonly uint taskbarCreated;
    private readonly nint displayNotification;
    private bool sessionRegistered;

    // 잠김·화면 꺼짐·절전을 따로 기억한다(잠긴 채 화면만 켜질 때 다시 재지 않게)
    private bool locked;
    private bool displayOff;
    private bool suspended;

    public MessageWindow()
    {
        source = new HwndSource(new HwndSourceParameters(Title)
        {
            WindowStyle = 0,
            ExtendedWindowStyle = (int)Native.WS_EX_TOOLWINDOW,
            Width = 0,
            Height = 0,
            PositionX = -32000,
            PositionY = -32000,
        });
        source.AddHook(WndProc);
        taskbarCreated = Native.RegisterWindowMessage("TaskbarCreated");
        sessionRegistered = Native.WTSRegisterSessionNotification(Handle, 0);
        var display = Native.GUID_CONSOLE_DISPLAY_STATE;
        displayNotification = Native.RegisterPowerSettingNotification(Handle, ref display, 0);
    }

    public nint Handle => source.Handle;

    /// <summary>
    /// 이 창으로 오는 메시지를 아일랜드 모듈(클립보드·키보드·전원·블루투스)도 받게 한다.
    /// 나중에 붙인 것이 먼저 받으므로, 다른 곳에서도 쓰는 메시지에는 handled를 켜지 않는다.
    /// </summary>
    public void AddHook(HwndSourceHook hook) => source.AddHook(hook);

    public void RemoveHook(HwndSourceHook hook) => source.RemoveHook(hook);

    /// <summary>아이콘 콜백(아이콘 ID, 이벤트, 화면 좌표).</summary>
    public event Action<int, int, int, int>? TrayEvent;

    public event Action? TaskbarCreated;
    public event Action? ShowRequested;

    /// <summary>다른 프로그램이 정중하게 끄라고 함(taskkill 등이 보내는 WM_CLOSE).</summary>
    public event Action? CloseRequested;

    /// <summary>화면이 잠기거나 꺼지거나 절전에 들어감(true) / 셋 다 풀림(false).</summary>
    public event Action<bool>? Idle;

    public bool IsIdle => locked || displayOff || suspended;

    /// <summary>절전에서 깨어남.</summary>
    public event Action? Resumed;

    /// <summary>테마·배율·해상도가 바뀜(아이콘을 다시 그린다).</summary>
    public event Action? AppearanceChanged;

    private nint WndProc(nint hwnd, int message, nint wParam, nint lParam, ref bool handled)
    {
        try
        {
            switch (message)
            {
                case TrayCallbackMessage:
                    // NOTIFYICON_VERSION_4: lParam 아래 16비트 = 이벤트, 위 16비트 = 아이콘 ID, wParam = 화면 좌표
                    TrayEvent?.Invoke(Native.HighWord(lParam), Native.LowWord(lParam), Native.SignedLowWord(wParam), Native.SignedHighWord(wParam));
                    handled = true;
                    break;
                case ShowRequestMessage:
                    ShowRequested?.Invoke();
                    handled = true;
                    break;
                case Native.WM_CLOSE:
                    // 창만 닫히지 않게 직접 처리하고 앱을 끈다
                    CloseRequested?.Invoke();
                    handled = true;
                    break;
                case Native.WM_WTSSESSION_CHANGE:
                    if ((int)wParam == Native.WTS_SESSION_LOCK) SetIdle(ref locked, true);
                    else if ((int)wParam == Native.WTS_SESSION_UNLOCK) SetIdle(ref locked, false);
                    break;
                case Native.WM_POWERBROADCAST:
                    HandlePower((int)wParam, lParam);
                    break;
                case Native.WM_SETTINGCHANGE:
                case Native.WM_DISPLAYCHANGE:
                case Native.WM_DPICHANGED:
                    AppearanceChanged?.Invoke();
                    break;
                default:
                    if (message == (int)taskbarCreated && taskbarCreated != 0) TaskbarCreated?.Invoke();
                    break;
            }
        }
        catch (Exception error)
        {
            Core.Log.Error("tray", $"메시지 처리 실패: {error.GetType().Name}");
        }
        return 0;
    }

    private void HandlePower(int kind, nint data)
    {
        switch (kind)
        {
            case Native.PBT_APMSUSPEND:
                SetIdle(ref suspended, true);
                break;
            case Native.PBT_APMRESUMEAUTOMATIC:
                SetIdle(ref suspended, false);
                Resumed?.Invoke();
                break;
            case Native.PBT_POWERSETTINGCHANGE when data != 0:
                // POWERBROADCAST_SETTING: GUID(16) · DataLength(4) · Data
                var setting = Marshal.PtrToStructure<Guid>(data);
                var length = Marshal.ReadInt32(data, 16);
                if (setting == Native.GUID_CONSOLE_DISPLAY_STATE && length >= 4)
                {
                    // 0 꺼짐 · 1 켜짐 · 2 어두워짐
                    var state = Marshal.ReadInt32(data, 20);
                    SetIdle(ref displayOff, state == 0);
                }
                break;
        }
    }

    private void SetIdle(ref bool flag, bool value)
    {
        var before = IsIdle;
        flag = value;
        if (IsIdle != before) Idle?.Invoke(IsIdle);
    }

    public void Dispose()
    {
        if (sessionRegistered)
        {
            Native.WTSUnRegisterSessionNotification(Handle);
            sessionRegistered = false;
        }
        if (displayNotification != 0) Native.UnregisterPowerSettingNotification(displayNotification);
        source.RemoveHook(WndProc);
        source.Dispose();
    }
}
