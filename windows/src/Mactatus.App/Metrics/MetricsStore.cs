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
    private readonly Dispatcher dispatcher;
    private readonly MetricsSampler sampler = new();
    private readonly MetricsSchedule schedule = new();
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

    private static string Found(bool found) => found ? "읽음" : "없음";

    private async Task RunAsync()
    {
        var detailOpen = false;
        var reportNext = false;
        while (!disposed)
        {
            if (paused || (!detailed && !iconVisible))
            {
                if (detailOpen)
                {
                    sampler.CloseDetail();
                    detailOpen = false;
                    Log.Info("metrics", "측정을 멈춰 무거운 카운터를 닫음");
                }
                await WaitAsync(Timeout.InfiniteTimeSpan);
                continue;
            }

            var isDetailed = detailed;
            var limit = processLimit;
            SystemSnapshot snapshot;
            try
            {
                if (isDetailed && schedule.NeedsPrime(clock.Elapsed))
                {
                    sampler.Prime(limit);
                    detailOpen = true;
                    reportNext = true;
                    await WaitAsync(TimeSpan.FromMilliseconds(300));
                    if (disposed || paused || !detailed) continue;
                }
                else if (!isDetailed && detailOpen && schedule.ShouldCloseDetail(clock.Elapsed))
                {
                    // 창을 닫고 한동안 안 열면 무거운 카운터를 닫는다
                    sampler.CloseDetail();
                    detailOpen = false;
                    Log.Info("metrics", "창을 닫은 지 30초: 무거운 카운터를 닫음");
                }
                snapshot = sampler.Sample(isDetailed, limit);
                if (isDetailed) schedule.DetailedSampled(clock.Elapsed);
                if (isDetailed && reportNext)
                {
                    // 기준점을 잡은 뒤 첫 결과: 무엇을 읽었는지(값은 남기지 않는다)
                    reportNext = false;
                    Log.Info("metrics", $"자세히 재기 시작: GPU {Found(snapshot.Gpu is not null)}, 디스크 {Found(snapshot.Disk is not null)}, " +
                        $"네트워크 {Found(snapshot.Network is not null)}, 배터리 {Found(snapshot.Battery is not null)}, 프로그램 {snapshot.Processes.Count}개");
                }
            }
            catch (Exception error)
            {
                Log.Error("metrics", $"측정 실패: {error.GetType().Name}");
                await WaitAsync(MetricsSchedule.IdleInterval);
                continue;
            }

            _ = dispatcher.BeginInvoke(() => Publish(snapshot, isDetailed));
            var saver = snapshot.Battery?.BatterySaver ?? (!isDetailed && BatteryDetails.SaverOn());
            await WaitAsync(MetricsSchedule.Interval(isDetailed, saver));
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
