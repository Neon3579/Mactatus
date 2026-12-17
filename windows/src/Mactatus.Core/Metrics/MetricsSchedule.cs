namespace Mactatus.Core.Metrics;

/// <summary>
/// 마지막으로 한 때를 기억해 "다시 할 때가 됐나"를 정한다. 한 번도 안 했으면 늘 할 때다.
/// (기준을 TimeSpan.MinValue로 두고 빼면 OverflowException이 난다. 실제 Windows에서 자세한 측정이
/// 한 번도 돌지 않았던 원인이라, 시간 비교는 이 타입으로만 한다.)
/// </summary>
public sealed class LastRun
{
    private TimeSpan? at;

    public bool IsDue(TimeSpan now, TimeSpan interval) => at is not { } last || now - last >= interval;

    public void Mark(TimeSpan now) => at = now;
}

/// <summary>
/// 측정 반복(앱의 MetricsStore)의 시간 판단. 창이 열려 있으면 1초, 닫혀 있으면 5초(배터리 절약 모드 10초)마다 잰다.
/// 자세히 재기 시작할 때(처음이거나 3초 넘게 쉼)는 기준점을 먼저 잡고, 창을 닫고 30초가 지나면 무거운 카운터를 닫는다.
/// 시간은 앱이 켜진 뒤 흐른 시간(Stopwatch)이다.
/// </summary>
public sealed class MetricsSchedule
{
    public static readonly TimeSpan DetailInterval = TimeSpan.FromSeconds(1);
    public static readonly TimeSpan IdleInterval = TimeSpan.FromSeconds(5);
    public static readonly TimeSpan SaverInterval = TimeSpan.FromSeconds(10);

    /// <summary>자세히 재다가 이만큼 쉬면 기준점을 다시 잡는다(그동안의 평균이 보이지 않게).</summary>
    public static readonly TimeSpan PrimeAfter = TimeSpan.FromSeconds(3);

    /// <summary>창을 닫고 이만큼 다시 안 열면 무거운 카운터(GPU·디스크·네트워크)를 닫는다.</summary>
    public static readonly TimeSpan CloseDetailAfter = TimeSpan.FromSeconds(30);

    private readonly LastRun detailed = new();

    /// <summary>자세히 재기 전에 기준점부터 잡아야 하나.</summary>
    public bool NeedsPrime(TimeSpan now) => detailed.IsDue(now, PrimeAfter);

    /// <summary>열어 둔 무거운 카운터를 닫을 때가 됐나.</summary>
    public bool ShouldCloseDetail(TimeSpan now) => detailed.IsDue(now, CloseDetailAfter);

    public void DetailedSampled(TimeSpan now) => detailed.Mark(now);

    /// <summary>다음 측정까지 기다릴 시간.</summary>
    public static TimeSpan Interval(bool detailed, bool batterySaver) =>
        detailed ? DetailInterval : batterySaver ? SaverInterval : IdleInterval;
}
