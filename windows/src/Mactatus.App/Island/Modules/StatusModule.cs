using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.Tray;
using Mactatus.App.UI;
using Mactatus.Core;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 상태 알림(맥 버전 StatusModule). 미니에 잠깐: Caps Lock 켬/끔, 충전 시작/배터리 사용, 에너지 절약 켬/끔,
/// (설정에서 켜면) 볼륨. 탭은 없다.
/// - Caps Lock: 키보드 원시 입력에서 Caps Lock 키만 보고(다른 키는 읽지 않고 버린다), 켜짐 상태는 GetKeyState로 읽는다
/// - 충전: 전원 상태가 바뀔 때 Windows가 알려 준다(배터리가 없는 PC에서는 보이지 않는다)
/// - 에너지 절약: 전원 설정 알림(GUID_POWER_SAVING_STATUS)
/// </summary>
internal sealed unsafe class StatusModule : IslandModule
{
    private static readonly TimeSpan ShortFlash = TimeSpan.FromSeconds(1.5);
    private static readonly TimeSpan LongFlash = TimeSpan.FromSeconds(3);

    private readonly MessageWindow window;
    private readonly HwndSourceHook hook;
    private readonly Dispatcher dispatcher = Dispatcher.CurrentDispatcher;
    private readonly bool rawInput;
    private readonly nint savingNotification;
    private bool savingFirst = true;
    private bool capsDown;
    private bool capsLock;
    private byte acLine;
    private AudioVolume? volume;
    private readonly Lock volumeLock = new();
    private (float Level, bool Muted)? pendingVolume;

    public StatusModule(MessageWindow window, bool showsVolume)
    {
        this.window = window;
        hook = WndProc;
        window.AddHook(hook);
        capsLock = (Native.GetKeyState(Native.VK_CAPITAL) & 1) != 0;
        acLine = Native.GetSystemPowerStatus(out var power) ? power.ACLineStatus : (byte)255;

        // 키보드(사용 페이지 1, 사용 6). 앱이 앞에 없어도 받게(INPUTSINK)
        var device = new Native.RAWINPUTDEVICE { UsagePage = 1, Usage = 6, Flags = Native.RIDEV_INPUTSINK, Target = window.Handle };
        rawInput = Native.RegisterRawInputDevices(&device, 1, (uint)sizeof(Native.RAWINPUTDEVICE));
        if (!rawInput) Log.Error("status", $"Caps Lock 알림을 받지 못해요: {Marshal.GetLastPInvokeError()}");

        var saving = Native.GUID_POWER_SAVING_STATUS;
        savingNotification = Native.RegisterPowerSettingNotification(window.Handle, ref saving, 0);
        ShowsVolume = showsVolume;
    }

    public override string Title => "상태";
    public override string Glyph => Theme.GlyphInfo;

    /// <summary>볼륨이 바뀔 때도 보여줄지(설정, 기본 끔: Windows도 볼륨 창을 띄운다).</summary>
    public bool ShowsVolume
    {
        get => volume is not null;
        set
        {
            if (value == (volume is not null)) return;
            if (value)
            {
                volume = new AudioVolume();
                volume.Changed += OnVolume;
                volume.Start();
            }
            else
            {
                volume?.Dispose();
                volume = null;
            }
        }
    }

    private nint WndProc(nint hwnd, int message, nint wParam, nint lParam, ref bool handled)
    {
        try
        {
            switch (message)
            {
                case Native.WM_INPUT:
                    ReadKey(lParam);
                    break;
                case Native.WM_POWERBROADCAST when (int)wParam == Native.PBT_APMPOWERSTATUSCHANGE:
                    PowerChanged();
                    break;
                case Native.WM_POWERBROADCAST when (int)wParam == Native.PBT_POWERSETTINGCHANGE && lParam != 0:
                    SettingChanged(lParam);
                    break;
            }
        }
        catch (Exception error)
        {
            Log.Error("status", $"알림 처리 실패: {error.GetType().Name}");
        }
        // 다른 곳(메시지 창·Windows 기본 처리)도 받아야 해서 handled는 켜지 않는다
        return 0;
    }

    // MARK: - Caps Lock

    /// <summary>원시 입력 한 건을 읽어 Caps Lock 키만 본다. 다른 키는 아무것도 하지 않는다.</summary>
    private void ReadKey(nint input)
    {
        const int capacity = 64;
        var buffer = stackalloc byte[capacity];
        var size = (uint)capacity;
        var read = Native.GetRawInputData(input, Native.RID_INPUT, buffer, ref size, (uint)sizeof(Native.RAWINPUTHEADER));
        if (read == uint.MaxValue || read < sizeof(Native.RAWINPUTHEADER) + sizeof(Native.RAWKEYBOARD)) return;
        var header = (Native.RAWINPUTHEADER*)buffer;
        if (header->Type != Native.RIM_TYPEKEYBOARD) return;
        var keyboard = (Native.RAWKEYBOARD*)(buffer + sizeof(Native.RAWINPUTHEADER));
        if (keyboard->VKey != Native.VK_CAPITAL) return;
        if ((keyboard->Flags & Native.RI_KEY_BREAK) != 0)
        {
            capsDown = false;
            return;
        }
        // 누르고 있으면 계속 오므로 처음 누를 때만
        if (capsDown) return;
        capsDown = true;
        // 켜짐 상태는 키 처리가 끝난 뒤에 바뀐다
        dispatcher.BeginInvoke(CheckCapsLock, DispatcherPriority.Background);
    }

    private void CheckCapsLock()
    {
        var on = (Native.GetKeyState(Native.VK_CAPITAL) & 1) != 0;
        if (on == capsLock) return;
        capsLock = on;
        var symbol = Theme.Text(IslandStyle.CapsLockSymbol, 15, on ? Theme.Success : Theme.TextSecondary, strong: true);
        symbol.VerticalAlignment = VerticalAlignment.Center;
        Flash.Show(IslandStyle.FlashRow(symbol, "Caps Lock", on ? "켬" : "끔", $"Caps Lock {(on ? "켬" : "끔")}"), ShortFlash);
    }

    // MARK: - 전원

    private void PowerChanged()
    {
        if (!Native.GetSystemPowerStatus(out var power)) return;
        // 배터리가 없는 PC(데스크톱)는 알리지 않는다
        if ((power.BatteryFlag & 128) != 0 || power.ACLineStatus == 255 || power.ACLineStatus == acLine) return;
        acLine = power.ACLineStatus;
        int? percent = power.BatteryLifePercent <= 100 ? power.BatteryLifePercent : null;
        var charging = power.ACLineStatus == 1;
        var icon = IslandStyle.FlashGlyph(charging ? IslandStyle.GlyphCharging : IslandStyle.GlyphBattery, charging ? Theme.Success : Theme.TextPrimary);
        var title = charging ? "충전 중" : "배터리 사용";
        var detail = percent is { } value ? $"{value}%" : null;
        Flash.Show(IslandStyle.FlashRow(icon, title, detail), LongFlash);
    }

    /// <summary>POWERBROADCAST_SETTING: GUID(16) · 길이(4) · 값.</summary>
    private void SettingChanged(nint data)
    {
        var setting = Marshal.PtrToStructure<Guid>(data);
        if (setting != Native.GUID_POWER_SAVING_STATUS || Marshal.ReadInt32(data, 16) < 4) return;
        var on = Marshal.ReadInt32(data, 20) != 0;
        // 등록하자마자 지금 값을 한 번 보내 준다(바뀐 것이 아니다)
        if (savingFirst)
        {
            savingFirst = false;
            return;
        }
        var icon = IslandStyle.FlashGlyph(IslandStyle.GlyphLeaf, on ? Theme.Caution : Theme.TextPrimary);
        Flash.Show(IslandStyle.FlashRow(icon, "에너지 절약", on ? "켬" : "끔", $"에너지 절약 {(on ? "켬" : "끔")}"), LongFlash);
    }

    // MARK: - 볼륨

    /// <summary>오디오 스레드에서 온다. 슬라이더를 끌면 아주 자주 오므로 마지막 값만 화면에 넘긴다.</summary>
    private void OnVolume(float level, bool muted)
    {
        lock (volumeLock)
        {
            var queued = pendingVolume is not null;
            pendingVolume = (level, muted);
            if (queued) return;
        }
        dispatcher.BeginInvoke(() =>
        {
            (float Level, bool Muted)? value;
            lock (volumeLock)
            {
                value = pendingVolume;
                pendingVolume = null;
            }
            if (value is { } current && volume is not null) ShowVolume(current.Level, current.Muted);
        }, DispatcherPriority.Background);
    }

    private void ShowVolume(float level, bool muted)
    {
        var silent = muted || level <= 0.001f;
        var glyph = silent ? IslandStyle.GlyphMute : level < 0.34f ? IslandStyle.GlyphVolume1 : level < 0.67f ? IslandStyle.GlyphVolume2 : IslandStyle.GlyphVolume3;
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var icon = IslandStyle.FlashGlyph(glyph);
        icon.Width = 18;
        icon.Margin = new Thickness(0, 0, 10, 0);
        row.Children.Add(icon);
        var bar = new FractionBar { Width = 72, Height = 4, Fraction = silent ? 0 : level, VerticalAlignment = VerticalAlignment.Center };
        bar.SetResourceReference(FractionBar.FillProperty, Theme.TextPrimary);
        row.Children.Add(bar);
        var percent = (int)Math.Round(level * 100);
        var number = Theme.Number(muted ? "음소거" : $"{percent}", Theme.Caption, Theme.TextSecondary);
        number.MinWidth = 24;
        number.TextAlignment = TextAlignment.Right;
        number.Margin = new Thickness(10, 0, 0, 0);
        number.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(number);
        System.Windows.Automation.AutomationProperties.SetName(row, muted ? "음소거" : $"볼륨 {percent}%");
        Flash.Show(row, ShortFlash);
    }

    public override void Dispose()
    {
        ShowsVolume = false;
        if (rawInput)
        {
            var device = new Native.RAWINPUTDEVICE { UsagePage = 1, Usage = 6, Flags = Native.RIDEV_REMOVE, Target = 0 };
            Native.RegisterRawInputDevices(&device, 1, (uint)sizeof(Native.RAWINPUTDEVICE));
        }
        if (savingNotification != 0) Native.UnregisterPowerSettingNotification(savingNotification);
        window.RemoveHook(hook);
        base.Dispose();
    }
}
