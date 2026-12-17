// 비공식: Gemini Code Assist(cloudcode-pa) 할당량 응답과 Antigravity 응답 형식.
// macOS 27.0.1에서 확인한 형식을 그대로 쓴다. Windows에서는 아직 확인하지 못했다.
using System.Text.Json.Nodes;

namespace Mactatus.Core.Usage.Gemini;

public static class GeminiQuotaParser
{
    /// <summary>loadCodeAssist에서 개인 무료 등급 지원 종료 여부.</summary>
    public static bool IsUnsupported(JsonObject loadCodeAssist)
    {
        // 값이 null이어도 키가 있으면 등급 정보가 있는 것으로 본다(macOS 버전과 같게)
        if (loadCodeAssist.ContainsKey("currentTier") || loadCodeAssist.ContainsKey("paidTier")) return false;
        return Json.Objects(loadCodeAssist["ineligibleTiers"])
            .Any(tier => Json.String(tier["reasonCode"]) == "UNSUPPORTED_CLIENT");
    }

    /// <summary>Gemini CLI <c>retrieveUserQuota</c>: 모델마다 가장 적게 남은 버킷을 쓴다.</summary>
    public static UsageSnapshot FromQuota(ReadOnlySpan<byte> data, string? plan, DateTimeOffset now)
    {
        if (Json.Object(data)?["buckets"] is not JsonArray buckets) throw UsageIssue.Failed("Gemini 응답을 읽지 못했어요.");
        var lowest = new Dictionary<string, (double Fraction, DateTimeOffset? Reset)>(StringComparer.Ordinal);
        foreach (var bucket in Json.Objects(buckets))
        {
            if (Json.String(bucket["modelId"]) is not { } model || Json.Double(bucket["remainingFraction"]) is not { } fraction) continue;
            if (!lowest.TryGetValue(model, out var current) || fraction < current.Fraction)
                lowest[model] = (fraction, UsageFormat.ParseDate(Json.String(bucket["resetTime"])));
        }
        var windows = lowest
            .OrderBy(pair => pair.Key, StringComparer.Ordinal)
            .Select(pair => new UsageWindow(pair.Key, pair.Key, (1 - pair.Value.Fraction) * 100, pair.Value.Reset))
            .ToList();
        if (windows.Count == 0) throw UsageIssue.Failed("Gemini 응답에 한도 정보가 없어요.");
        return new UsageSnapshot(ProviderId.Gemini, "Gemini CLI", plan, windows, [], now);
    }

    /// <summary>Antigravity <c>RetrieveUserQuotaSummary</c>: 모델 그룹 × (5시간, 주간).</summary>
    public static UsageSnapshot FromAntigravitySummary(ReadOnlySpan<byte> data, string? plan, DateTimeOffset now)
    {
        var root = Json.Object(data);
        var body = root?["response"] as JsonObject ?? root;
        if (body?["groups"] is not JsonArray groups) throw UsageIssue.Failed("Antigravity 응답을 읽지 못했어요.");

        var windows = new List<UsageWindow>();
        foreach (var group in Json.Objects(groups))
        {
            var name = Json.String(group["displayName"]) ?? "모델";
            // "Gemini 4 Argon"은 이름에 Gemini가 들어 있지만 따로 세는 한도라 먼저 가른다
            var shortName = name.Contains("argon", StringComparison.OrdinalIgnoreCase) ? "Argon"
                : name.Contains("gemini", StringComparison.OrdinalIgnoreCase) ? "Gemini"
                : name.Contains("claude", StringComparison.OrdinalIgnoreCase) ? "Claude·GPT"
                : name;
            foreach (var bucket in Json.Objects(group["buckets"]))
            {
                if (Json.Bool(bucket["disabled"]) == true) continue;
                var reset = UsageFormat.ParseDate(Json.String(bucket["resetTime"]));
                var remaining = Json.Double(bucket["remainingFraction"]) ?? Json.Double(Json.Get(bucket, "remaining", "remainingFraction"));
                // proto3 JSON은 0인 값을 빼고 보낸다: 리셋 시각은 있는데 남은 비율이 없으면 다 쓴 것(0)
                if (remaining is null && reset is not null) remaining = 0;
                if (remaining is not { } fraction) continue;
                var window = Json.String(bucket["window"]) switch
                {
                    "5h" => "5시간",
                    "weekly" => "주간",
                    { } other => other,
                    null => Json.String(bucket["displayName"]) ?? "한도",
                };
                var id = Json.String(bucket["bucketId"]) ?? $"{shortName}.{window}";
                windows.Add(new UsageWindow(id, $"{shortName} · {window}", (1 - fraction) * 100, reset));
            }
        }
        if (windows.Count == 0) throw UsageIssue.Failed("Antigravity 응답에 한도 정보가 없어요.");
        return new UsageSnapshot(ProviderId.Gemini, "Antigravity", plan, windows, [], now);
    }
}
