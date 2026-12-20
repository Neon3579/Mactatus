using System.Runtime.CompilerServices;
using Mactatus.Core.Island;

namespace Mactatus.App.Interop;

/// <summary>
/// 블루투스 기기 목록·연결 알림·배터리(Windows 블루투스 API와 장치 속성, 공식 API).
/// 연결 목록(BluetoothFindFirstDevice)은 기본 블루투스(이어폰·스피커 등)만 보인다.
/// 연결·끊김 알림(GUID_BLUETOOTH_HCI_EVENT)은 저전력(LE) 기기도 오므로, 이름은 장치 관리자 정보에서 찾는다.
/// 배터리는 Windows 설정의 블루투스 화면이 쓰는 장치 속성({104EA319-…} 2)을 읽는다.
/// 이 PC(Windows 11 10.0.26300)에는 연결된 기기가 없어 연결 알림·배터리는 실제 기기로 확인하지 못했다.
/// </summary>
internal static unsafe class BluetoothDevices
{
    /// <summary>블루투스 기기 배터리(%, BYTE).</summary>
    private static readonly Native.DEVPROPKEY BatteryKey = new() { fmtid = new Guid("104EA319-6EE2-4701-BD47-8DDBF425BBE5"), pid = 2 };

    /// <summary>DEVPKEY_Device_FriendlyName · DEVPKEY_NAME.</summary>
    private static readonly Native.DEVPROPKEY FriendlyNameKey = new() { fmtid = new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"), pid = 14 };
    private static readonly Native.DEVPROPKEY NameKey = new() { fmtid = new Guid("B725F130-47EF-101A-A5F1-02608C9EBAC0"), pid = 10 };

    private const uint DEVPROP_TYPE_BYTE = 0x3;
    private const uint DEVPROP_TYPE_STRING = 0x12;

    // BTH_HCI_EVENT_INFO.connectionType
    public const int ConnectionAcl = 1;
    public const int ConnectionLe = 3;

    private static readonly string[] Enumerators = ["BTHENUM", "BTHLE", "BTHLEDEVICE"];

    /// <summary>첫 번째 블루투스 어댑터(라디오) 핸들. 없으면 0. 다 쓰면 <see cref="Native.CloseHandle"/>.</summary>
    public static nint OpenRadio()
    {
        var parameters = new Native.BLUETOOTH_FIND_RADIO_PARAMS { dwSize = sizeof(Native.BLUETOOTH_FIND_RADIO_PARAMS) };
        var find = Native.BluetoothFindFirstRadio(ref parameters, out var radio);
        if (find == 0) return 0;
        Native.BluetoothFindRadioClose(find);
        return radio;
    }

    /// <summary>지금 연결된 기본 블루투스 기기.</summary>
    public static IReadOnlyList<BluetoothDeviceInfo> Connected(nint radio)
    {
        var result = new List<BluetoothDeviceInfo>();
        var search = new Native.BLUETOOTH_DEVICE_SEARCH_PARAMS
        {
            dwSize = sizeof(Native.BLUETOOTH_DEVICE_SEARCH_PARAMS),
            fReturnAuthenticated = 1,
            fReturnRemembered = 1,
            fReturnConnected = 1,
            hRadio = radio,
        };
        var info = new Native.BLUETOOTH_DEVICE_INFO { dwSize = sizeof(Native.BLUETOOTH_DEVICE_INFO) };
        var find = Native.BluetoothFindFirstDevice(ref search, ref info);
        if (find == 0) return result;
        try
        {
            do
            {
                if (info.fConnected != 0) result.Add(Make(info));
                info = new Native.BLUETOOTH_DEVICE_INFO { dwSize = sizeof(Native.BLUETOOTH_DEVICE_INFO) };
            }
            while (Native.BluetoothFindNextDevice(find, ref info));
        }
        finally
        {
            Native.BluetoothFindDeviceClose(find);
        }
        return result;
    }

    /// <summary>주소로 기기 정보(이름·종류·배터리)를 찾는다. 기본 블루투스 정보가 없으면 장치 관리자 이름으로.</summary>
    public static BluetoothDeviceInfo? Describe(nint radio, ulong address)
    {
        var info = new Native.BLUETOOTH_DEVICE_INFO { dwSize = sizeof(Native.BLUETOOTH_DEVICE_INFO), Address = address };
        if (radio != 0 && Native.BluetoothGetDeviceInfo(radio, ref info) == 0) return Make(info);
        var name = DeviceName(address);
        return name is null ? null : new BluetoothDeviceInfo(address, name, BluetoothDeviceInfo.KindFrom(0, name), Battery(address));
    }

    private static BluetoothDeviceInfo Make(Native.BLUETOOTH_DEVICE_INFO info)
    {
        // 이름 칸(248자)은 NUL로 끝나지 않을 수도 있다
        var chars = new ReadOnlySpan<char>(info.szName, 248);
        var end = chars.IndexOf('\0');
        var name = new string(end < 0 ? chars : chars[..end]).Trim();
        if (name.Length == 0) name = BluetoothDeviceInfo.FormatAddress(info.Address);
        return new BluetoothDeviceInfo(info.Address, name, BluetoothDeviceInfo.KindFrom(info.ulClassofDevice, name), Battery(info.Address));
    }

    /// <summary>
    /// 알림 받기: 어댑터 핸들에 장치 알림을 건다. WM_DEVICECHANGE(DBT_CUSTOMEVENT)로 연결·끊김이 온다.
    /// 실패하면 0.
    /// </summary>
    public static nint Register(nint window, nint radio)
    {
        var filter = new Native.DEV_BROADCAST_HANDLE
        {
            Size = sizeof(Native.DEV_BROADCAST_HANDLE),
            DeviceType = Native.DBT_DEVTYP_HANDLE,
            Handle = radio,
        };
        return Native.RegisterDeviceNotification(window, &filter, 0);
    }

    /// <summary>
    /// WM_DEVICECHANGE(DBT_CUSTOMEVENT)의 lParam이 블루투스 연결·끊김이면 그 내용.
    /// BTH_HCI_EVENT_INFO: 주소(8) · 연결 종류(1) · 연결됨(1), DEV_BROADCAST_HANDLE의 52바이트 위치부터.
    /// </summary>
    public static (ulong Address, int Type, bool Connected)? ReadEvent(nint data)
    {
        if (data == 0) return null;
        var header = (Native.DEV_BROADCAST_HANDLE*)data;
        if (header->DeviceType != Native.DBT_DEVTYP_HANDLE || header->EventGuid != Native.GUID_BLUETOOTH_HCI_EVENT) return null;
        if (header->Size < 52 + 10) return null;
        var payload = (byte*)data + 52;
        var address = Unsafe.ReadUnaligned<ulong>(payload);
        return (address, payload[8], payload[9] != 0);
    }

    // MARK: - 장치 속성(배터리·이름)

    /// <summary>기기 배터리(1~100). 기기가 알려 주지 않으면 null.</summary>
    public static int? Battery(ulong address)
    {
        int? found = null;
        Visit(address, (set, data) =>
        {
            byte value = 0;
            if (Native.SetupDiGetDeviceProperty(set, ref data, BatteryKey, out var type, &value, 1, out _, 0) && type == DEVPROP_TYPE_BYTE)
                found = BluetoothDeviceInfo.ValidBattery(value);
            return found is not null;
        });
        return found;
    }

    /// <summary>장치 관리자에 보이는 이름(저전력 기기용).</summary>
    private static string? DeviceName(ulong address)
    {
        string? found = null;
        Visit(address, (set, data) =>
        {
            found = ReadString(set, ref data, FriendlyNameKey) ?? ReadString(set, ref data, NameKey);
            return found is { Length: > 0 };
        });
        return found;
    }

    private static string? ReadString(nint set, ref Native.SP_DEVINFO_DATA data, in Native.DEVPROPKEY key)
    {
        const int capacity = 512;
        var buffer = stackalloc char[capacity];
        if (!Native.SetupDiGetDeviceProperty(set, ref data, key, out var type, buffer, capacity * sizeof(char), out _, 0) || type != DEVPROP_TYPE_STRING)
            return null;
        var text = new string(buffer);
        return text.Length > 0 ? text : null;
    }

    /// <summary>주소(16진수 12자리)가 장치 인스턴스 ID에 들어 있는 블루투스 장치마다 <paramref name="visit"/>(true를 돌려주면 그만).</summary>
    private static void Visit(ulong address, Func<nint, Native.SP_DEVINFO_DATA, bool> visit)
    {
        var needle = address.ToString("X12", System.Globalization.CultureInfo.InvariantCulture);
        foreach (var enumerator in Enumerators)
        {
            var set = Native.SetupDiGetClassDevsByEnumerator(0, enumerator, 0, Native.DIGCF_PRESENT | Native.DIGCF_ALLCLASSES);
            if (set == 0 || set == -1) continue;
            try
            {
                var data = new Native.SP_DEVINFO_DATA { cbSize = sizeof(Native.SP_DEVINFO_DATA) };
                for (var index = 0; Native.SetupDiEnumDeviceInfo(set, index, ref data); index++)
                {
                    if (InstanceId(set, ref data) is { } id && id.Contains(needle, StringComparison.OrdinalIgnoreCase) && visit(set, data)) return;
                    data = new Native.SP_DEVINFO_DATA { cbSize = sizeof(Native.SP_DEVINFO_DATA) };
                }
            }
            finally
            {
                Native.SetupDiDestroyDeviceInfoList(set);
            }
        }
    }

    private static string? InstanceId(nint set, ref Native.SP_DEVINFO_DATA data)
    {
        const int capacity = 400;
        var buffer = stackalloc char[capacity];
        return Native.SetupDiGetDeviceInstanceId(set, ref data, buffer, capacity, out _) ? new string(buffer) : null;
    }
}
