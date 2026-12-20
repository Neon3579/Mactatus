using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.Services;
using Mactatus.App.Tray;
using Mactatus.App.UI;
using Mactatus.Core;
using Mactatus.Core.Island;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 블루투스(맥 버전 BluetoothModule). 기기가 연결되거나 끊기면 미니에 이름·배터리를 잠깐 보여주고,
/// 탭에는 지금 연결된 기기와 배터리. 블루투스 어댑터가 없으면 탭도 없다.
/// </summary>
internal sealed class BluetoothModule : IslandModule
{
    /// <summary>켠 직후에 오는 연결 알림은 이미 연결돼 있던 것이라 보여주지 않는다.</summary>
    private static readonly TimeSpan QuietStart = TimeSpan.FromSeconds(2);
    private const int DBT_DEVNODES_CHANGED = 0x0007;

    private readonly MessageWindow window;
    private readonly HwndSourceHook hook;
    private readonly Stopwatch age = Stopwatch.StartNew();
    private readonly DispatcherTimer radioCheck = new(DispatcherPriority.Background) { Interval = TimeSpan.FromSeconds(1) };
    private nint radio;
    private nint notification;
    private IReadOnlyList<BluetoothDeviceInfo> devices = [];
    private readonly HashSet<ulong> connected = [];
    private bool tabVisible;
    private bool disposed;
    private int readVersion;

    private readonly StackPanel expanded = new();
    private readonly StackPanel list = new();
    private readonly FrameworkElement empty;

    public BluetoothModule(MessageWindow window)
    {
        this.window = window;
        var settings = IslandStyle.TextGlyphButton(Theme.GlyphSettings, "블루투스 설정", (_, _) =>
        {
            Host?.Collapse();
            Shell.Open("ms-settings:bluetooth");
        });
        expanded.Children.Add(IslandStyle.Header("블루투스", null, settings));
        expanded.Children.Add(list);
        empty = IslandStyle.EmptyState(IslandStyle.GlyphBluetooth, "연결된 블루투스 기기가 없어요", "이어폰·스피커·키보드 같은 기기를 연결하면 여기에 보여요.");
        expanded.Children.Add(empty);

        hook = WndProc;
        window.AddHook(hook);
        radioCheck.Tick += (_, _) =>
        {
            radioCheck.Stop();
            OpenRadio();
        };
        OpenRadio();
        Render();
    }

    public override string Title => "블루투스";
    public override string Glyph => IslandStyle.GlyphBluetooth;
    public override bool HasTab => radio != 0;
    public override FrameworkElement Expanded => expanded;

    public override void TabShown()
    {
        tabVisible = true;
        Refresh();
    }

    public override void TabHidden() => tabVisible = false;

    /// <summary>어댑터를 찾아 알림을 건다. 어댑터가 꺼져 있거나 없으면 장치가 바뀔 때 다시 본다.</summary>
    private void OpenRadio()
    {
        if (disposed || radio != 0) return;
        radio = BluetoothDevices.OpenRadio();
        if (radio == 0) return;
        notification = BluetoothDevices.Register(window.Handle, radio);
        if (notification == 0) Log.Error("bluetooth", "블루투스 연결 알림을 받지 못해요.");
        Refresh();
        NotifyChanged();
    }

    private void CloseRadio()
    {
        if (notification != 0) Native.UnregisterDeviceNotification(notification);
        if (radio != 0) Native.CloseHandle(radio);
        notification = 0;
        radio = 0;
        connected.Clear();
        devices = [];
    }

    private nint WndProc(nint hwnd, int message, nint wParam, nint lParam, ref bool handled)
    {
        if (message != Native.WM_DEVICECHANGE || disposed) return 0;
        try
        {
            switch ((int)wParam)
            {
                case Native.DBT_CUSTOMEVENT when BluetoothDevices.ReadEvent(lParam) is { } change:
                    if (change.Type is BluetoothDevices.ConnectionAcl or BluetoothDevices.ConnectionLe) DeviceChanged(change.Address, change.Connected);
                    break;
                case DBT_DEVNODES_CHANGED:
                    // 어댑터를 켜거나 꽂았을 수 있다(잠깐 모아서 한 번 본다)
                    if (radio == 0)
                    {
                        radioCheck.Stop();
                        radioCheck.Start();
                    }
                    else if (BluetoothDevices.OpenRadio() is var probe && probe == 0)
                    {
                        CloseRadio();
                        Render();
                        NotifyChanged();
                    }
                    else
                    {
                        Native.CloseHandle(probe);
                    }
                    break;
            }
        }
        catch (Exception error)
        {
            Log.Error("bluetooth", $"알림 처리 실패: {error.GetType().Name}");
        }
        return 0;
    }

    private void DeviceChanged(ulong address, bool isConnected)
    {
        if (isConnected ? !connected.Add(address) : !connected.Remove(address)) return;
        var quiet = age.Elapsed < QuietStart;
        var radioHandle = radio;
        _ = Describe(radioHandle, address).ContinueWith(task =>
        {
            if (disposed || !task.IsCompletedSuccessfully) return;
            var info = task.Result ?? new BluetoothDeviceInfo(address, "블루투스 기기", BluetoothKind.Other, null);
            if (!quiet) ShowFlash(info, isConnected);
            Refresh();
            if (isConnected && !quiet)
            {
                // 배터리는 연결되고 조금 뒤에 알려 주는 기기가 많다
                _ = Task.Delay(TimeSpan.FromSeconds(2)).ContinueWith(_ => Describe(radioHandle, address)).Unwrap().ContinueWith(later =>
                {
                    if (disposed || !later.IsCompletedSuccessfully || later.Result is not { Battery: not null } updated) return;
                    if (connected.Contains(address) && Flash.View?.Tag is ulong shown && shown == address) ShowFlash(updated, true);
                    Refresh();
                }, TaskScheduler.FromCurrentSynchronizationContext());
            }
        }, TaskScheduler.FromCurrentSynchronizationContext());
    }

    private static Task<BluetoothDeviceInfo?> Describe(nint radio, ulong address) => Task.Run(() => BluetoothDevices.Describe(radio, address));

    private void ShowFlash(BluetoothDeviceInfo device, bool isConnected)
    {
        var icon = IslandStyle.FlashGlyph(KindGlyph(device.Kind), isConnected ? Theme.TextPrimary : Theme.TextSecondary);
        var detail = isConnected ? device.Battery is { } battery ? $"{battery}%" : "연결됨" : "연결 끊김";
        var row = IslandStyle.FlashRow(icon, device.ShortName, detail, $"{device.Name} {(isConnected ? "연결됨" : "연결 끊김")}");
        row.Tag = device.Address;
        Flash.Show(row, TimeSpan.FromSeconds(isConnected ? 4 : 3));
    }

    /// <summary>연결된 기기 목록을 뒤에서 다시 읽는다(배터리 읽기가 조금 걸린다).</summary>
    private void Refresh()
    {
        if (radio == 0)
        {
            devices = [];
            Render();
            return;
        }
        var version = ++readVersion;
        var radioHandle = radio;
        _ = Task.Run(() => BluetoothDevices.Connected(radioHandle)).ContinueWith(task =>
        {
            if (disposed || version != readVersion || !task.IsCompletedSuccessfully) return;
            devices = task.Result;
            foreach (var device in devices) connected.Add(device.Address);
            Render();
        }, TaskScheduler.FromCurrentSynchronizationContext());
    }

    // MARK: - 화면

    private void Render()
    {
        list.Children.Clear();
        foreach (var device in devices) list.Children.Add(Row(device));
        empty.Visibility = devices.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (tabVisible) NotifyChanged();
    }

    private static FrameworkElement Row(BluetoothDeviceInfo device)
    {
        var icon = Theme.Glyph(KindGlyph(device.Kind), 18, Theme.TextPrimary);
        icon.Width = 28;
        icon.TextAlignment = TextAlignment.Center;
        icon.Margin = new Thickness(0, 0, 10, 0);
        var row = new DockPanel { Margin = new Thickness(8, 6, 8, 6) };
        DockPanel.SetDock(icon, Dock.Left);
        row.Children.Add(icon);

        var status = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        if (device.Battery is { } battery)
        {
            var batteryIcon = Theme.Glyph(battery <= 20 ? IslandStyle.GlyphBatteryLow : IslandStyle.GlyphBattery, 14, battery <= 20 ? Theme.Critical : Theme.TextSecondary);
            batteryIcon.Margin = new Thickness(0, 0, 6, 0);
            status.Children.Add(batteryIcon);
            status.Children.Add(Theme.Number($"{battery}%", Theme.Caption, Theme.TextSecondary));
        }
        else
        {
            status.Children.Add(IslandStyle.Line("연결됨", Theme.Caption, Theme.Success));
        }
        DockPanel.SetDock(status, Dock.Right);
        row.Children.Add(status);
        row.Children.Add(IslandStyle.Line(device.Name, Theme.Caption + 1));
        AutomationProperties.SetName(row, device.Battery is { } level ? $"{device.Name}, 배터리 {level}%" : $"{device.Name}, 연결됨");
        return row;
    }

    private static string KindGlyph(BluetoothKind kind) => kind switch
    {
        BluetoothKind.Headphones => IslandStyle.GlyphHeadphones,
        BluetoothKind.Speaker => IslandStyle.GlyphSpeaker,
        BluetoothKind.Keyboard => IslandStyle.GlyphKeyboard,
        BluetoothKind.Mouse => IslandStyle.GlyphMouse,
        BluetoothKind.Gamepad => IslandStyle.GlyphGamepad,
        BluetoothKind.Phone => IslandStyle.GlyphPhone,
        BluetoothKind.Computer => IslandStyle.GlyphComputer,
        _ => IslandStyle.GlyphBluetooth,
    };

    public override void Dispose()
    {
        disposed = true;
        radioCheck.Stop();
        window.RemoveHook(hook);
        CloseRadio();
        base.Dispose();
    }
}
