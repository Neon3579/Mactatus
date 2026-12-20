using System.Globalization;

namespace Mactatus.Core.Island;

public enum BluetoothKind
{
    Headphones,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
    Computer,
    Other,
}

/// <summary>연결된 블루투스 기기 한 대.</summary>
/// <param name="Battery">배터리(1~100). 모르면 null</param>
public sealed record BluetoothDeviceInfo(ulong Address, string Name, BluetoothKind Kind, int? Battery)
{
    /// <summary>미니 알림용 짧은 이름: "홍길동의 Galaxy Buds3 Pro" · "Kim's AirPods" → "Galaxy Buds3 Pro" · "AirPods".</summary>
    public string ShortName
    {
        get
        {
            foreach (var marker in new[] { "의 ", "’s ", "'s " })
            {
                var index = Name.LastIndexOf(marker, StringComparison.Ordinal);
                if (index < 0) continue;
                var rest = Name[(index + marker.Length)..].Trim();
                if (rest.Length > 0) return rest;
            }
            return Name;
        }
    }

    /// <summary>주소 문자열(AA:BB:CC:DD:EE:FF).</summary>
    public string AddressText => FormatAddress(Address);

    public static string FormatAddress(ulong address) =>
        string.Join(":", Enumerable.Range(0, 6).Select(index => ((address >> (8 * (5 - index))) & 0xFF).ToString("X2", CultureInfo.InvariantCulture)));

    /// <summary>
    /// 블루투스 기기 분류 번호(Class of Device)와 이름으로 종류를 정한다.
    /// 분류 번호: 2~7비트 세부 분류, 8~12비트 큰 분류(0x04 오디오, 0x05 주변기기, 0x02 전화, 0x01 컴퓨터).
    /// </summary>
    public static BluetoothKind KindFrom(uint classOfDevice, string name)
    {
        var lower = name.ToLowerInvariant();
        if (lower.Contains("buds") || lower.Contains("airpods") || lower.Contains("headphone") || lower.Contains("headset")) return BluetoothKind.Headphones;
        if (lower.Contains("keyboard") || lower.Contains("키보드")) return BluetoothKind.Keyboard;
        if (lower.Contains("mouse") || lower.Contains("마우스") || lower.Contains("trackpad")) return BluetoothKind.Mouse;
        if (lower.Contains("controller") || lower.Contains("gamepad")) return BluetoothKind.Gamepad;
        var major = (classOfDevice >> 8) & 0x1F;
        var minor = (classOfDevice >> 2) & 0x3F;
        return major switch
        {
            0x04 => minor is 0x05 or 0x07 ? BluetoothKind.Speaker : BluetoothKind.Headphones,
            0x05 when (minor & 0x10) != 0 => BluetoothKind.Keyboard,
            0x05 when (minor & 0x20) != 0 => BluetoothKind.Mouse,
            0x05 => BluetoothKind.Gamepad,
            0x02 => BluetoothKind.Phone,
            0x01 => BluetoothKind.Computer,
            _ => BluetoothKind.Other,
        };
    }

    /// <summary>배터리 값으로 쓸 수 있는지(0은 "모름"으로 본다).</summary>
    public static int? ValidBattery(int? value) => value is >= 1 and <= 100 ? value : null;
}
