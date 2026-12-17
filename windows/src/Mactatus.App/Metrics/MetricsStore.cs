using System.Diagnostics;
using System.Windows.Threading;
using Mactatus.Core;
using Mactatus.Core.Metrics;

namespace Mactatus.App.Metrics;

/// <summary>
/// 시스템 리소스를 주기적으로 잰다. 측정은 백그라운드 스레드에서 하고, 결과는 UI 스레드로 보낸다.
/// 창이 열려 있으면 1초, 닫혀 있으면 5초(배터리 절약 모드 10초)마다 CPU·메모리만 잰다.
/// 화면이 잠기거나 꺼지면 멈추고, 아이콘도 창도 없으면 재지 않는다.
/// </summary>
internal sealed class MetricsStore : IDisposable
{
    private static readonly TimeSpan DetailInterval = TimeSpan.FromSeconds(1);
    private static readonly TimeSpan IdleInterval = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan SaverInterval = TimeSpan.FromSeconds(10);

    /// <summary>자세히 재다가 이만큼 쉬면 기준점을 다시 잡는다(그동안의 평균이 보이지 않게).</summary>
    private static readonly TimeSpan PrimeAfter = TimeSpan.FromSeconds(3);

    private readonly Dispatcher dispatcher;
    private readonly MetricsSampler sampler = new();
    private readonly SemaphoreSlim signal = new(0, 1);
    private readonly Stopwatch clock = Stopwatch.StartNew();
    private Task? loop;
    private volatile bool detailed;
    private volatile bool paused;
    private volatile bool iconVisible = true;
    private volatile bool disposed;
    private volatile int processLimit = 5;

    public MetricsStore(Dispatcher dispatcher) => this.dispatcher = dispatcher;

    /// <summary>가장 최근 측정값(UI 스레드).</summary>
    public SystemSnapshot? Latest { get; private set; }

    /// <summary>그래프용 최근 값(UI 스레드).</summary>
    public MetricsHistory History { get; } = new();

    /// <summary>새 측정값이 들어옴(UI 스레드).</summary>
    public event Action? Changed;

    /// <summary>시스템 창이 열려 있음: 1초마다 전부 잰다.</summary>
    public bool Detailed
    {
        get => detailed;
        set
        {
            if (detailed == value) return;
            detailed = value;
            Wake();
        }
    }

    /// <summary>화면 잠김·꺼짐·절전.</summary>
    public bool Paused
    {
        get => paused;
        set
        {
            if (paused == value) return;
            paused = value;
            Wake();
        }
    }

    /// <summary>알림 영역에 시스템 아이콘이 있음(없으면 창이 열려 있을 때만 잰다).</summary>
    public bool IconVisible
    {
        get => iconVisible;
        set
        {
            if (iconVisible == value) return;
            iconVisible = value;
            Wake();
        }
    }

    public int ProcessLimit
    {
        get => processLimit;
        set => processLimit = Math.Clamp(value, 0, 10);
    }

    public void Start() => loop ??= Task.Run(RunAsync);

    private void Wake()
    {
        // 신호가 이미 있으면 더 쌓지 않는다(최대 1)
        try
        {
            if (signal.CurrentCount == 0) signal.Release();
        }
        catch (SemaphoreFullException)
        {
        }
        catch (ObjectDisposedException)
        {
        }
    }

    private async Task RunAsync()
    {
        var lastDetailed = TimeSpan.MinValue;
        var detailOpen = false;
        while (!disposed)
        {
            if (paused || (!detailed && !iconVisible))
            {
                if (detailOpen)
                {
                    sampler.CloseDetail();
                    detailOpen = false;
                }
                await WaitAsync(Timeout.InfiniteTimeSpan);
                continue;
            }

            var isDetailed = detailed;
            var limit = processLimit;
            SystemSnapshot snapshot;
            try
            {
                if (isDetailed && clock.Elapsed - lastDetailed > PrimeAfter)
                {
                    sampler.Prime(limit);
                    detailOpen = true;
                    await WaitAsync(TimeSpan.FromMilliseconds(300));
                    if (disposed || paused || !detailed) continue;
                }
                else if (!isDetailed && detailOpen && clock.Elapsed - lastDetailed > TimeSpan.FromSeconds(30))
                {
                    // 창을 닫고 한동안 안 열면 무거운 카운터를 닫는다
                    sampler.CloseDetail();
                    detailOpen = false;
                }
                snapshot = sampler.Sample(isDetailed, limit);
                if (isDetailed) lastDetailed = clock.Elapsed;
            }
            catch (Exception error)
            {
                Log.Error("metrics", $"측정 실패: {error.GetType().Name}");
                await WaitAsync(IdleInterval);
                continue;
            }

            _ = dispatcher.BeginInvoke(() => Publish(snapshot, isDetailed));
            var saver = snapshot.Battery?.BatterySaver ?? (!isDetailed && BatteryDetails.SaverOn());
            await WaitAsync(isDetailed ? DetailInterval : saver ? SaverInterval : IdleInterval);
        }
    }

    /// <summary>시간이 지나거나 설정이 바뀔 때까지 기다린다.</summary>
    private async Task WaitAsync(TimeSpan timeout)
    {
        try
        {
            await signal.WaitAsync(timeout).ConfigureAwait(false);
        }
        catch (ObjectDisposedException)
        {
        }
    }

    private void Publish(SystemSnapshot snapshot, bool isDetailed)
    {
        if (disposed) return;
        History.Append(snapshot);
        // 창을 닫은 동안에는 CPU·메모리만 재므로, 다시 열었을 때 자리가 비지 않게 지난 자세한 값을 남겨 둔다
        // (열면 곧바로 새 값으로 바뀐다)
        Latest = isDetailed || Latest is not { } previous
            ? snapshot
            : snapshot with
            {
                Gpu = previous.Gpu,
                Disk = previous.Disk,
                Network = previous.Network,
                Battery = previous.Battery,
                Processes = previous.Processes,
            };
        Changed?.Invoke();
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed = true;
        Wake();
        try
        {
            loop?.Wait(TimeSpan.FromSeconds(2));
        }
        catch (AggregateException)
        {
        }
        sampler.Dispose();
        signal.Dispose();
    }
}
