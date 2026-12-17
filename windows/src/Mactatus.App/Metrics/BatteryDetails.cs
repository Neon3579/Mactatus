using Mactatus.App.Interop;

namespace Mactatus.App.Metrics;

/// <summary>
/// 배터리 장치에 직접 묻는 자세한 정보(설계 용량·완충 용량·충전 횟수·전력).
/// 문서화된 배터리 IOCTL(IOCTL_BATTERY_QUERY_TAG·QUERY_INFORMATION·QUERY_STATUS)을 쓴다.
/// 못 읽으면 null(기본 정보는 GetSystemPowerStatus로 따로 읽는다).
/// </summary>
internal static unsafe class BatteryDetails
{
    public readonly record struct Reading(int? CycleCount, double? Health, double? Watts);

    private static readonly Guid BatteryClass = new("72631E54-78A4-11D0-BCF7-00AA00B7B32A");

    private const uint IOCTL_BATTERY_QUERY_TAG = 0x294040;
    private const uint IOCTL_BATTERY_QUERY_INFORMATION = 0x294044;
    private const uint IOCTL_BATTERY_QUERY_STATUS = 0x29404C;
    private const int BatteryInformationLevel = 0;
    private const uint BATTERY_CAPACITY_RELATIVE = 0x40000000;
    private const uint BATTERY_UNKNOWN_RATE = 0x80000000;

    // BATTERY_INFORMATION: Capabilities(0) · Technology(4) · Reserved(5) · Chemistry(8) · DesignedCapacity(12)
    //   · FullChargedCapacity(16) · DefaultAlert1(20) · DefaultAlert2(24) · CriticalBias(28) · CycleCount(32)
    private const int InformationSize = 36;

    // BATTERY_STATUS: PowerState(0) · Capacity(4) · Voltage(8) · Rate(12, mW, 방전이면 음수)
    private const int StatusSize = 16;

    /// <summary>첫 번째 배터리의 정보. 노트북이 아니거나 못 읽으면 null.</summary>
    public static Reading? Read()
    {
        var classGuid = BatteryClass;
        var set = Native.SetupDiGetClassDevs(ref classGuid, 0, 0, Native.DIGCF_PRESENT | Native.DIGCF_DEVICEINTERFACE);
        if (set == 0 || set == -1) return null;
        try
        {
            var data = new Native.SP_DEVICE_INTERFACE_DATA { cbSize = sizeof(Native.SP_DEVICE_INTERFACE_DATA) };
            if (!Native.SetupDiEnumDeviceInterfaces(set, 0, ref classGuid, 0, ref data)) return null;
            Native.SetupDiGetDeviceInterfaceDetail(set, ref data, null, 0, out var required, 0);
            if (required <= 4 || required > 4096) return null;
            var detail = stackalloc byte[required];
            // SP_DEVICE_INTERFACE_DETAIL_DATA_W.cbSize: 64비트 8, 32비트 6(DWORD + WCHAR[1]의 정렬 크기)
            *(int*)detail = IntPtr.Size == 8 ? 8 : 6;
            if (!Native.SetupDiGetDeviceInterfaceDetail(set, ref data, detail, required, out _, 0)) return null;
            var path = new string((char*)(detail + 4));
            return Query(path);
        }
        finally
        {
            Native.SetupDiDestroyDeviceInfoList(set);
        }
    }

    private static Reading? Query(string devicePath)
    {
        using var device = Native.CreateFile(devicePath, Native.GENERIC_READ | Native.GENERIC_WRITE,
            Native.FILE_SHARE_READ | Native.FILE_SHARE_WRITE, 0, Native.OPEN_EXISTING, Native.FILE_ATTRIBUTE_NORMAL, 0);
        if (device.IsInvalid) return null;

        uint wait = 0;
        uint tag = 0;
        if (!Native.DeviceIoControl(device, IOCTL_BATTERY_QUERY_TAG, &wait, sizeof(uint), &tag, sizeof(uint), out _, 0) || tag == 0)
            return null;

        // BATTERY_QUERY_INFORMATION: BatteryTag(4) · InformationLevel(4) · AtRate(4)
        var query = stackalloc uint[3];
        query[0] = tag;
        query[1] = BatteryInformationLevel;
        query[2] = 0;
        var information = stackalloc byte[InformationSize];
        if (!Native.DeviceIoControl(device, IOCTL_BATTERY_QUERY_INFORMATION, query, 12, information, InformationSize, out _, 0))
            return null;
        var capabilities = *(uint*)information;
        var designed = *(uint*)(information + 12);
        var full = *(uint*)(information + 16);
        var cycles = *(uint*)(information + 32);
        // 용량을 mWh가 아닌 비율로만 알려주는 배터리는 상태·전력을 계산하지 않는다
        var relative = (capabilities & BATTERY_CAPACITY_RELATIVE) != 0;

        double? health = !relative && designed > 0 && full > 0 ? Math.Min(1.0, (double)full / designed) : null;
        int? cycleCount = cycles > 0 ? (int)cycles : null;

        double? watts = null;
        if (!relative)
        {
            // BATTERY_WAIT_STATUS: BatteryTag · Timeout · PowerState · LowCapacity · HighCapacity(모두 4바이트)
            var waitStatus = stackalloc uint[5];
            waitStatus[0] = tag;
            var status = stackalloc byte[StatusSize];
            if (Native.DeviceIoControl(device, IOCTL_BATTERY_QUERY_STATUS, waitStatus, 20, status, StatusSize, out _, 0))
            {
                var rate = *(uint*)(status + 12);
                if (rate != BATTERY_UNKNOWN_RATE) watts = unchecked((int)rate) / 1000.0;
            }
        }
        return new Reading(cycleCount, health, watts);
    }

    /// <summary>GetSystemPowerStatus로 읽는 기본 정보. 배터리가 없으면 null.</summary>
    public static (int Percent, bool Charging, bool OnAC, int? Minutes, bool Saver)? Basic()
    {
        if (!Native.GetSystemPowerStatus(out var status)) return null;
        // BatteryFlag 128 = 배터리 없음, 255 = 알 수 없음
        if (status.BatteryFlag == 128 || status.BatteryLifePercent > 100) return null;
        var onAC = status.ACLineStatus == 1;
        var charging = (status.BatteryFlag & 8) != 0;
        int? minutes = !onAC && status.BatteryLifeTime > 0 ? status.BatteryLifeTime / 60 : null;
        return (status.BatteryLifePercent, charging, onAC, minutes, status.SystemStatusFlag == 1);
    }

    /// <summary>배터리 절약 모드(에너지 절약)가 켜져 있는지.</summary>
    public static bool SaverOn() => Native.GetSystemPowerStatus(out var status) && status.SystemStatusFlag == 1;
}
