using System.Globalization;

namespace Mactatus.Core.Metrics;

/// <summary>Windows 표기(탐색기·작업 관리자처럼 바이트는 1024 기준, 네트워크는 비트 단위).</summary>
public static class MetricsFormat
{
    private const double Kibi = 1024;
    private const double Mebi = Kibi * 1024;
    private const double Gibi = Mebi * 1024;
    private const double Tebi = Gibi * 1024;

    /// <summary>메모리: "8.0 GB", "16 GB", "512 MB".</summary>
    public static string Memory(ulong bytes)
    {
        var gb = bytes / Gibi;
        if (gb >= 1) return Number(gb, gb >= 10 ? "0" : "0.0") + " GB";
        return Number(bytes / Mebi, "0") + " MB";
    }

    /// <summary>저장 공간: 탐색기처럼 1024 기준, 유효 숫자 3자리에서 버림("476 GB", "1.81 TB", "15.9 GB").</summary>
    public static string Storage(long bytes)
    {
        double value = Math.Max(bytes, 0);
        string unit;
        if (value >= 1000 * Gibi) (value, unit) = (value / Tebi, "TB");
        else if (value >= 1000 * Mebi) (value, unit) = (value / Gibi, "GB");
        else if (value >= 1000 * Kibi) (value, unit) = (value / Mebi, "MB");
        else (value, unit) = (value / Kibi, "KB");
        var digits = value >= 100 ? 0 : value >= 10 ? 1 : 2;
        var scale = Math.Pow(10, digits);
        var truncated = Math.Floor(value * scale + 1e-9) / scale;
        return Number(truncated, digits switch { 0 => "0", 1 => "0.0", _ => "0.00" }) + " " + unit;
    }

    /// <summary>디스크 속도: "1.2 MB/s", "340 KB/s", "0 KB/s".</summary>
    public static string Rate(double bytesPerSecond)
    {
        var value = Math.Max(bytesPerSecond, 0);
        if (value >= Gibi) return Number(value / Gibi, "0.0") + " GB/s";
        if (value >= Mebi) return Number(value / Mebi, value >= 100 * Mebi ? "0" : "0.0") + " MB/s";
        return Number(value / Kibi, "0") + " KB/s";
    }

    /// <summary>네트워크 속도(초당 바이트를 받아 비트로): "8.4 Mbps", "120 Kbps", "0 Kbps".</summary>
    public static string BitRate(double bytesPerSecond)
    {
        var bits = Math.Max(bytesPerSecond, 0) * 8;
        if (bits >= 1e9) return Number(bits / 1e9, "0.0") + " Gbps";
        if (bits >= 1e6) return Number(bits / 1e6, bits >= 1e8 ? "0" : "0.0") + " Mbps";
        return Number(bits / 1e3, "0") + " Kbps";
    }

    /// <summary>0~1 → "37%".</summary>
    public static string Percent(double fraction) =>
        Math.Round(fraction * 100, MidpointRounding.AwayFromZero).ToString("0", CultureInfo.InvariantCulture) + "%";

    /// <summary>분 → "2시간 54분", "45분".</summary>
    public static string Duration(int minutes)
    {
        var hours = minutes / 60;
        var rest = minutes % 60;
        if (hours == 0) return $"{rest}분";
        return rest == 0 ? $"{hours}시간" : $"{hours}시간 {rest}분";
    }

    private static string Number(double value, string format) => value.ToString(format, CultureInfo.InvariantCulture);
}
