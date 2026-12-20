namespace Mactatus.Core.Usage;

/// <summary>알림 설정(설정 화면의 값).</summary>
public readonly record struct AlertSettings(bool Enabled, int WarnPercent, int CriticalPercent, bool ResetAlerts);

/// <summary>보낼 알림 하나. Id가 같으면 같은 알림이다(같은 리셋 주기의 같은 한도).</summary>
public sealed record UsageAlert(string Id, string Title, string Body);

/// <summary>
/// 한도가 주의·위험 기준을 넘으면(같은 리셋 주기에 한 번씩) 알림을 만든다.
/// 이전 값이 주의 기준 이상이었다가 10% 밑으로 떨어지면 리셋 알림을 만든다.
/// UI 스레드에서만 부른다.
/// </summary>
public sealed class UsageAlertPlanner
{
    /// <summary>리셋 주기별로 이미 알린 가장 높은 기준.</summary>
    private readonly Dictionary<string, int> notifiedLevel = [];
    private readonly Dictionary<string, double> lastPercent = [];

    public IReadOnlyList<UsageAlert> Handle(UsageSnapshot snapshot, AlertSettings settings, DateTimeOffset now)
    {
        if (!settings.Enabled) return [];
        var alerts = new List<UsageAlert>();
        var service = ServiceName(snapshot);
        foreach (var window in snapshot.Windows)
        {
            var key = $"{snapshot.Provider.Key()}.{window.Id}";
            var hadPrevious = lastPercent.TryGetValue(key, out var previous);
            lastPercent[key] = window.UsedPercent;

            // 리셋 시각(시간 단위)으로 주기를 구분한다
            var cycle = key + "@" + (window.ResetsAt is { } reset ? (reset.ToUnixTimeSeconds() / 3600).ToString(System.Globalization.CultureInfo.InvariantCulture) : "-");
            var level = window.UsedPercent >= settings.CriticalPercent ? settings.CriticalPercent
                : window.UsedPercent >= settings.WarnPercent ? settings.WarnPercent
                : 0;
            if (level > notifiedLevel.GetValueOrDefault(cycle))
            {
                notifiedLevel[cycle] = level;
                var percent = (int)Math.Round(window.UsedPercent, MidpointRounding.AwayFromZero);
                var body = UsageFormat.ResetText(window.ResetsAt, now) is { } resetText ? $"{resetText}돼요." : "남은 한도를 확인해 주세요.";
                alerts.Add(new UsageAlert(cycle, $"{service} {window.Title} 한도 {percent}%", body));
            }

            if (settings.ResetAlerts && hadPrevious && previous >= settings.WarnPercent && window.UsedPercent < 10)
                alerts.Add(new UsageAlert(key + ".reset", $"{service} {window.Title} 한도가 리셋됐어요", "다시 쓸 수 있어요."));
        }
        return alerts;
    }

    /// <summary>
    /// 알림 제목 앞의 서비스 이름. Antigravity에서 읽은 Gemini 한도는 창 이름에 모델 이름이 이미 들어 있어서
    /// ("Gemini · 주간", "Claude·GPT · 주간") 서비스 이름을 Gemini로 붙이면 "Gemini Gemini · 주간"처럼 겹치거나
    /// Claude 한도가 Gemini 것처럼 읽힌다. 그래서 실제로 읽은 곳(Antigravity)을 붙인다.
    /// </summary>
    public static string ServiceName(UsageSnapshot snapshot) =>
        snapshot.Provider == ProviderId.Gemini && snapshot.Source == "Antigravity" ? snapshot.Source : snapshot.Provider.DisplayName();
}
