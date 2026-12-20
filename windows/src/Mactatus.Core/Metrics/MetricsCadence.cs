namespace Mactatus.Core.Metrics;

/// <summary>
/// 시스템 리소스를 언제 어떻게 잴지 정한다. 시각은 앱이 켜진 뒤 흐른 시간(Stopwatch)이다.
/// - 창이 열려 있으면 1초마다 전부, 닫혀 있으면 5초(에너지 절약 중 10초)마다 CPU·메모리만
/// - 자세히 재다가 3초 넘게 쉬었으면 기준점을 다시 잡는다(그동안의 평균이 보이지 않게)
/// - 창을 닫고 30초가 지나면 무거운 카운터(GPU 엔진 등)를 닫는다
/// 측정 스레드 하나에서만 쓴다.
/// </summary>
public sealed class MetricsCadence
{
    public static readonly TimeSpan DetailInterval = TimeSpan.FromSeconds(1);
    public static readonly TimeSpan IdleInterval = TimeSpan.FromSeconds(5);
    public static readonly TimeSpan SaverInterval = TimeSpan.FromSeconds(10);
    public static readonly TimeSpan PrimeAfter = TimeSpan.FromSeconds(3);
    public static readonly TimeSpan CloseDetailAfter = TimeSpan.FromSeconds(30);

    /// <summary>마지막으로 자세히 잰 때. 아직 없으면 null(MinValue를 쓰면 빼기에서 넘친다).</summary>
    private TimeSpan? lastDetailed;

    /// <summary>자세히 재기 전에 기준점을 다시 잡아야 하는지(처음이거나 한동안 쉬었음).</summary>
    public bool NeedsPrime(TimeSpan now) => lastDetailed is not { } last || now - last > PrimeAfter;

    /// <summary>창을 닫은 지 오래되어 무거운 카운터를 닫아도 되는지.</summary>
    public bool ShouldCloseDetail(TimeSpan now) => lastDetailed is not { } last || now - last > CloseDetailAfter;

    /// <summary>한 번 잰 뒤에 부른다.</summary>
    public void Sampled(bool detailed, TimeSpan now)
    {
        if (detailed) lastDetailed = now;
    }

    /// <summary>다음 측정까지 기다릴 시간.</summary>
    public static TimeSpan Interval(bool detailed, bool saver) => detailed ? DetailInterval : saver ? SaverInterval : IdleInterval;
}

/// <summary>
/// 일정 간격으로만 다시 읽는 값(배터리 상세·볼륨 이름처럼 자주 바뀌지 않고 읽기가 비싼 것).
/// 처음에는 항상 읽는다.
/// </summary>
public sealed class Refresher(TimeSpan interval)
{
    private TimeSpan? last;

    /// <summary>다시 읽을 때가 됐으면 true를 돌려주고 시각을 기록한다.</summary>
    public bool IsDue(TimeSpan now)
    {
        if (last is { } previous && now - previous < interval) return false;
        last = now;
        return true;
    }
}
