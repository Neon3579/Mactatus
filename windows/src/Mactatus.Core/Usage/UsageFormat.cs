using System.Globalization;
using System.Text.RegularExpressions;

namespace Mactatus.Core.Usage;

public static partial class UsageFormat
{
    /// <summary>한도 창 길이(초) → "5시간", "주간", "30일".</summary>
    public static string WindowTitle(double seconds)
    {
        var hours = seconds / 3600;
        if (hours is >= 167 and <= 169) return "주간";
        if (hours < 24) return $"{Round(hours)}시간";
        var days = Round(hours / 24);
        return days == 1 ? "하루" : $"{days}일";
    }

    /// <summary>"3시간 12분 후 리셋", "2일 4시간 후 리셋", "곧 리셋".</summary>
    public static string? ResetText(DateTimeOffset? date, DateTimeOffset now)
    {
        if (date is not { } reset) return null;
        var seconds = (long)(reset - now).TotalSeconds;
        if (seconds <= 60) return "곧 리셋";
        var minutes = seconds / 60;
        var days = minutes / 1440;
        var hours = minutes % 1440 / 60;
        var mins = minutes % 60;
        string text;
        if (days > 0) text = hours > 0 ? $"{days}일 {hours}시간" : $"{days}일";
        else if (hours > 0) text = mins > 0 ? $"{hours}시간 {mins}분" : $"{hours}시간";
        else text = $"{mins}분";
        return $"{text} 후 리셋";
    }

    public static string? ResetText(DateTimeOffset? date) => ResetText(date, DateTimeOffset.Now);

    /// <summary>1234567 → "1.2M", 12345 → "12K".</summary>
    public static string CompactNumber(long value) => value switch
    {
        >= 1_000_000 => (value / 1_000_000.0).ToString("0.0", CultureInfo.InvariantCulture) + "M",
        >= 10_000 => $"{value / 1000}K",
        >= 1000 => (value / 1000.0).ToString("0.0", CultureInfo.InvariantCulture) + "K",
        _ => value.ToString(CultureInfo.InvariantCulture),
    };

    /// <summary>"pro" → "Pro", "free" → "Free".</summary>
    public static string? PlanName(string? raw) =>
        string.IsNullOrEmpty(raw) ? null : char.ToUpperInvariant(raw[0]) + raw[1..];

    /// <summary>ISO-8601 날짜(소수점 초 자릿수·시간대 표기가 제각각인 것까지). 시간대가 없으면 null.</summary>
    public static DateTimeOffset? ParseDate(string? text)
    {
        if (string.IsNullOrEmpty(text)) return null;
        var match = IsoDate().Match(text);
        if (!match.Success) return null;
        // .NET은 소수점 이하 7자리까지만 읽으므로 그 뒤는 버린다
        var fraction = match.Groups["fraction"].Value;
        if (fraction.Length > 8) fraction = fraction[..8];
        var zone = match.Groups["zone"].Value;
        if (zone is "Z" or "z") zone = "+00:00";
        else if (zone.Length == 5) zone = zone[..3] + ":" + zone[3..];
        var normalized = match.Groups["main"].Value + fraction + zone;
        return DateTimeOffset.TryParse(normalized, CultureInfo.InvariantCulture, DateTimeStyles.None, out var date) ? date : null;
    }

    /// <summary>초 단위 또는 밀리초 단위 epoch → 날짜.</summary>
    public static DateTimeOffset? EpochDate(double? value)
    {
        if (value is not { } number || number <= 0 || double.IsNaN(number) || double.IsInfinity(number)) return null;
        var seconds = number > 10_000_000_000 ? number / 1000 : number;
        if (seconds > 253_402_300_799) return null; // 9999-12-31 이후
        return DateTimeOffset.UnixEpoch.AddTicks((long)(seconds * TimeSpan.TicksPerSecond));
    }

    private static long Round(double value) => (long)Math.Round(value, MidpointRounding.AwayFromZero);

    [GeneratedRegex(@"^(?<main>\d{4}-\d{2}-\d{2}[Tt ]\d{2}:\d{2}:\d{2})(?<fraction>\.\d+)?(?<zone>[Zz]|[+-]\d{2}:?\d{2})$")]
    private static partial Regex IsoDate();
}
