using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Mactatus.Core.Usage.Claude;

public static partial class ClaudeUsageParser
{
    private static readonly (string Key, string Title)[] LegacyWindows =
    [
        ("five_hour", "5시간"),
        ("seven_day", "주간"),
        ("seven_day_opus", "주간 · Opus"),
        ("seven_day_sonnet", "주간 · Sonnet"),
    ];

    /// <summary>사용량 API 응답 → 스냅샷. <c>limits[]</c>가 있으면 그것을, 없으면 <c>five_hour</c>/<c>seven_day</c>를 쓴다.</summary>
    public static UsageSnapshot Snapshot(ReadOnlySpan<byte> data, string? plan, DateTimeOffset now)
    {
        var root = Json.Object(data) ?? throw UsageIssue.Failed("Claude 응답을 읽지 못했어요.");
        var windows = new List<UsageWindow>();

        if (root["limits"] is JsonArray { Count: > 0 } limits)
        {
            foreach (var limit in Json.Objects(limits))
            {
                if (Json.Double(limit["percent"]) is not { } percent) continue;
                var kind = Json.String(limit["kind"]) ?? "limit";
                var scope = Json.String(limit["scope"]);
                var title = Json.String(limit["group"]) switch
                {
                    "session" => "5시간",
                    "weekly" => "주간",
                    _ => kind,
                };
                if (!string.IsNullOrEmpty(scope)) title += $" · {scope}";
                var id = scope is null ? kind : $"{kind}.{scope}";
                windows.Add(new UsageWindow(id, title, percent, UsageFormat.ParseDate(Json.String(limit["resets_at"]))));
            }
        }
        else
        {
            foreach (var (key, title) in LegacyWindows)
            {
                if (root[key] is not JsonObject window || Json.Double(window["utilization"]) is not { } used) continue;
                windows.Add(new UsageWindow(key, title, used, UsageFormat.ParseDate(Json.String(window["resets_at"]))));
            }
        }
        if (windows.Count == 0) throw UsageIssue.Failed("Claude 응답에 한도 정보가 없어요.");

        var notes = new List<string>();
        if (root["seven_day_breakdown"] is JsonObject breakdown && breakdown["rows"] is JsonArray rows)
        {
            var parts = Json.Objects(rows)
                .Select(row => (Name: Json.String(row["display_name"]), Percent: Json.Double(row["percent"])))
                .Where(row => row.Name is not null && row.Percent > 0)
                .Select(row => $"{row.Name} {(long)row.Percent!.Value}%")
                .ToList();
            if (parts.Count > 0) notes.Add("주간 사용 비중: " + string.Join(" · ", parts));
        }
        return new UsageSnapshot(ProviderId.Claude, "Claude Code", plan, windows, notes, now);
    }

    /// <summary>
    /// <c>claude -p /usage</c> 텍스트 → 스냅샷.
    /// 예: "Current session: 46% used · resets Oct 15 at 2pm (Asia/Seoul)"
    /// </summary>
    public static UsageSnapshot SnapshotFromCliText(string text, string? plan, DateTimeOffset now)
    {
        var windows = new List<UsageWindow>();
        foreach (Match match in CliLimit().Matches(text))
        {
            if (!double.TryParse(match.Groups[3].Value, System.Globalization.NumberStyles.Float,
                    System.Globalization.CultureInfo.InvariantCulture, out var percent)) continue;
            var kind = match.Groups[1].Value;
            var scope = match.Groups[2].Success && match.Groups[2].Value != "all models" ? match.Groups[2].Value : null;
            var title = kind == "session" ? "5시간" : "주간";
            if (scope is not null) title += $" · {scope}";
            var reset = match.Groups[4].Success ? ParseCliReset(match.Groups[4].Value, now) : null;
            windows.Add(new UsageWindow($"cli.{kind}.{scope ?? "all"}", title, percent, reset));
        }
        if (windows.Count == 0) throw UsageIssue.Failed("claude /usage 출력에서 한도를 찾지 못했어요.");
        return new UsageSnapshot(ProviderId.Claude, "Claude Code", plan, windows, ["claude /usage 기준"], now);
    }

    /// <summary>"Oct 15 at 2pm (Asia/Seoul)", "Oct 20 at 3:30pm (Asia/Seoul)", "2pm (Asia/Seoul)" → 날짜.</summary>
    internal static DateTimeOffset? ParseCliReset(string? raw, DateTimeOffset now)
    {
        if (raw is null) return null;
        var text = raw.Trim();
        var zone = TimeZoneInfo.Local;
        var open = text.LastIndexOf('(');
        var close = text.LastIndexOf(')');
        if (open >= 0 && close > open)
        {
            var name = text[(open + 1)..close];
            try
            {
                zone = TimeZoneInfo.FindSystemTimeZoneById(name);
            }
            catch (Exception error) when (error is TimeZoneNotFoundException or InvalidTimeZoneException)
            {
                // 모르는 시간대면 이 PC의 시간대로 본다
            }
            text = text[..open].Trim();
        }
        var localNow = TimeZoneInfo.ConvertTime(now, zone);

        if (DateAndTime().Match(text) is { Success: true } date)
        {
            if (Month(date.Groups["month"].Value) is not { } month) return null;
            var day = int.Parse(date.Groups["day"].Value, System.Globalization.CultureInfo.InvariantCulture);
            var (hour, minute) = date.Groups["hour"].Success ? Clock(date) : (0, 0);
            if (At(localNow.Year, month, day, hour, minute, zone) is not { } result) return null;
            if (result < now.AddDays(-1)) result = At(localNow.Year + 1, month, day, hour, minute, zone) ?? result;
            return result;
        }
        if (TimeOfDay().Match(text) is { Success: true } time)
        {
            var (hour, minute) = Clock(time);
            if (At(localNow.Year, localNow.Month, localNow.Day, hour, minute, zone) is not { } result) return null;
            if (result < now) result = result.AddDays(1);
            return result;
        }
        return null;
    }

    private static (int Hour, int Minute) Clock(Match match)
    {
        var hour = int.Parse(match.Groups["hour"].Value, System.Globalization.CultureInfo.InvariantCulture) % 12;
        if (match.Groups["ampm"].Value.Equals("pm", StringComparison.OrdinalIgnoreCase)) hour += 12;
        var minute = match.Groups["minute"].Success
            ? int.Parse(match.Groups["minute"].Value, System.Globalization.CultureInfo.InvariantCulture)
            : 0;
        return (hour, minute);
    }

    private static DateTimeOffset? At(int year, int month, int day, int hour, int minute, TimeZoneInfo zone)
    {
        if (month is < 1 or > 12 || day < 1 || day > DateTime.DaysInMonth(year, month) || hour > 23 || minute > 59) return null;
        var wall = new DateTime(year, month, day, hour, minute, 0, DateTimeKind.Unspecified);
        return new DateTimeOffset(wall, zone.GetUtcOffset(wall));
    }

    private static int? Month(string name)
    {
        if (name.Length < 3) return null;
        var index = Array.IndexOf(
            ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"],
            name[..3].ToLowerInvariant());
        return index < 0 ? null : index + 1;
    }

    [GeneratedRegex(@"Current (session|week)(?: \(([^)]*)\))?:\s*([\d.]+)% used(?:\s*·\s*resets ([^\r\n]+))?")]
    private static partial Regex CliLimit();

    [GeneratedRegex(@"^(?<month>[A-Za-z]{3,})\.?\s+(?<day>\d{1,2})(?:,?\s+(?:at\s+)?(?<hour>\d{1,2})(?::(?<minute>\d{2}))?\s*(?<ampm>am|pm))?$", RegexOptions.IgnoreCase)]
    private static partial Regex DateAndTime();

    [GeneratedRegex(@"^(?<hour>\d{1,2})(?::(?<minute>\d{2}))?\s*(?<ampm>am|pm)$", RegexOptions.IgnoreCase)]
    private static partial Regex TimeOfDay();
}
