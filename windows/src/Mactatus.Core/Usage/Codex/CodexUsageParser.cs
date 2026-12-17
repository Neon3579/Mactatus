using System.Text.Json.Nodes;

namespace Mactatus.Core.Usage.Codex;

public static class CodexUsageParser
{
    private static readonly string[] WhamKeys = ["primary_window", "secondary_window"];

    /// <summary><c>wham/usage</c> 응답.</summary>
    public static UsageSnapshot FromWham(ReadOnlySpan<byte> data, DateTimeOffset now)
    {
        if (Json.Object(data) is not { } root || root["rate_limit"] is not JsonObject limit)
            throw UsageIssue.Failed("Codex 응답을 읽지 못했어요.");
        var windows = new List<UsageWindow>();
        foreach (var key in WhamKeys)
        {
            if (limit[key] is JsonObject w && WhamWindow(w, key, prefix: null) is { } window) windows.Add(window);
        }
        foreach (var extra in Json.Objects(root["additional_rate_limits"]))
        {
            var name = Json.String(extra["limit_name"]) ?? Json.String(extra["limit_id"]);
            var inner = extra["rate_limit"] as JsonObject ?? extra;
            foreach (var key in WhamKeys)
            {
                if (inner[key] is JsonObject w && WhamWindow(w, $"{name ?? "extra"}.{key}", name) is { } window) windows.Add(window);
            }
        }
        if (windows.Count == 0) throw UsageIssue.Failed("Codex 응답에 한도 정보가 없어요.");

        var notes = new List<string>();
        if (Json.Integer(Json.Get(root, "rate_limit_reset_credits", "applicable_available_count")) is long count and > 0)
            notes.Add($"한도 즉시 리셋 쿠폰 {count}개 사용 가능");
        return new UsageSnapshot(ProviderId.Codex, "Codex", UsageFormat.PlanName(Json.String(root["plan_type"])), windows, notes, now);
    }

    private static UsageWindow? WhamWindow(JsonObject w, string id, string? prefix)
    {
        if (Json.Double(w["used_percent"]) is not { } used) return null;
        var title = Json.Double(w["limit_window_seconds"]) is { } seconds ? UsageFormat.WindowTitle(seconds) : "한도";
        return new UsageWindow(id, prefix is null ? title : $"{prefix} · {title}", used, UsageFormat.EpochDate(Json.Double(w["reset_at"])));
    }

    /// <summary><c>account/rateLimits/read</c> 결과.</summary>
    public static UsageSnapshot FromAppServer(JsonObject result, DateTimeOffset now)
    {
        if (result["rateLimits"] is not JsonObject limits) throw UsageIssue.Failed("Codex 응답을 읽지 못했어요.");
        var windows = new List<UsageWindow>();
        foreach (var key in new[] { "primary", "secondary" })
        {
            if (limits[key] is not JsonObject w || Json.Double(w["usedPercent"]) is not { } used) continue;
            var title = Json.Double(w["windowDurationMins"]) is { } minutes ? UsageFormat.WindowTitle(minutes * 60) : "한도";
            windows.Add(new UsageWindow(key, title, used, UsageFormat.EpochDate(Json.Double(w["resetsAt"]))));
        }
        if (windows.Count == 0) throw UsageIssue.Failed("Codex 응답에 한도 정보가 없어요.");
        var notes = new List<string> { "codex app-server 기준" };
        if (Json.Integer(Json.Get(result, "rateLimitResetCredits", "availableCount")) is long count and > 0)
            notes.Add($"무료 리셋 쿠폰 {count}개 보유");
        return new UsageSnapshot(ProviderId.Codex, "Codex", UsageFormat.PlanName(Json.String(limits["planType"])), windows, notes, now);
    }
}
