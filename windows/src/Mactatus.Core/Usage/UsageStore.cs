namespace Mactatus.Core.Usage;

/// <summary>
/// 서비스별 사용량을 주기적으로 모아 화면에 내보낸다.
/// UI 스레드에서 만들고 부른다(조회는 스레드 풀에서 하고, 결과 반영은 부른 스레드로 돌아와서 한다).
/// </summary>
public sealed class UsageStore(IEnumerable<IUsageProvider> providers, Func<ProviderId, bool> isEnabled, Func<TimeSpan> interval)
{
    private readonly Dictionary<ProviderId, IUsageProvider> providers = providers.ToDictionary(provider => provider.Id);
    private readonly Dictionary<ProviderId, ProviderState> states = [];
    private readonly Dictionary<ProviderId, int> consecutiveFailures = [];
    private CancellationTokenSource? loop;
    private CancellationTokenSource? sleeper;

    /// <summary>상태가 바뀔 때마다(조회 시작·결과 도착).</summary>
    public event Action? Changed;

    /// <summary>새 결과가 들어올 때마다(알림 등).</summary>
    public event Action<UsageSnapshot>? SnapshotReceived;

    public bool IsRefreshing { get; private set; }
    public DateTimeOffset? LastRefresh { get; private set; }

    public ProviderState? State(ProviderId id) => states.GetValueOrDefault(id);

    /// <summary>화면에 보여줄 서비스(켜져 있고, 설치·로그인이 안 된 것은 뺀다). 아직 조회 전이면 보여준다.</summary>
    public IReadOnlyList<ProviderId> VisibleProviders =>
        ProviderIds.All.Where(id =>
        {
            if (!isEnabled(id)) return false;
            if (!states.TryGetValue(id, out var state)) return true;
            return state.Snapshot is not null || state.Issue?.Kind != IssueKind.NotConfigured;
        }).ToList();

    /// <summary>트레이 아이콘에 쓸 가장 빠듯한 한도.</summary>
    public (ProviderId Provider, UsageWindow Window)? Headline
    {
        get
        {
            (ProviderId, UsageWindow)? best = null;
            foreach (var id in VisibleProviders)
            {
                if (State(id)?.Snapshot?.MostConstrained is not { } window) continue;
                if (best is null || window.UsedPercent > best.Value.Item2.UsedPercent) best = (id, window);
            }
            return best;
        }
    }

    public void Start()
    {
        if (loop is not null) return;
        loop = new CancellationTokenSource();
        _ = RunLoopAsync(loop.Token);
    }

    public void Stop()
    {
        loop?.Cancel();
        loop = null;
        sleeper?.Cancel();
    }

    /// <summary>다음 주기를 기다리지 않고 바로 한 번 더 돈다(조회 간격을 바꿨을 때 등).</summary>
    public void Wake() => sleeper?.Cancel();

    private async Task RunLoopAsync(CancellationToken cancellation)
    {
        while (!cancellation.IsCancellationRequested)
        {
            await RefreshAsync();
            using var wait = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
            sleeper = wait;
            try
            {
                await Task.Delay(interval(), wait.Token);
            }
            catch (OperationCanceledException)
            {
                // 깨우기 또는 멈춤
            }
            finally
            {
                sleeper = null;
            }
        }
    }

    /// <summary>
    /// 켜진 서비스를 모두 조회한다. <paramref name="force"/>면(사용자가 새로고침을 누름) 실패 뒤 늘려 둔 간격도 무시한다.
    /// </summary>
    public async Task RefreshAsync(bool force = false)
    {
        if (IsRefreshing) return;
        IsRefreshing = true;
        try
        {
            var now = DateTimeOffset.Now;
            var targets = providers.Values.Where(provider => isEnabled(provider.Id) && (force || IsDue(provider.Id, now))).ToList();
            foreach (var provider in targets) StateFor(provider.Id).IsLoading = true;
            Changed?.Invoke();

            await foreach (var finished in Task.WhenEach(targets.Select(FetchAsync)))
            {
                var (id, snapshot, issue) = await finished;
                var state = StateFor(id);
                state.IsLoading = false;
                state.LastAttempt = DateTimeOffset.Now;
                if (snapshot is not null)
                {
                    state.Snapshot = snapshot;
                    state.Issue = null;
                    consecutiveFailures[id] = 0;
                }
                else if (issue is not null)
                {
                    state.Issue = issue;
                    if (issue.Kind != IssueKind.Network) consecutiveFailures[id] = consecutiveFailures.GetValueOrDefault(id) + 1;
                    Log.Error("usage", $"{id.Key()} 조회 실패: {issue.Message}");
                }
                Changed?.Invoke();
                if (snapshot is not null) SnapshotReceived?.Invoke(snapshot);
            }
        }
        finally
        {
            IsRefreshing = false;
            LastRefresh = DateTimeOffset.Now;
            Changed?.Invoke();
        }
    }

    /// <summary>네트워크가 아닌 실패가 이어지면 조회 간격을 늘린다(2번째부터 최대 4배).</summary>
    private bool IsDue(ProviderId id, DateTimeOffset now)
    {
        var failures = consecutiveFailures.GetValueOrDefault(id);
        if (failures == 0 || State(id)?.LastAttempt is not { } last) return true;
        var multiplier = 1 << Math.Min(failures, 2);
        return now - last >= interval() * multiplier * 0.9;
    }

    private ProviderState StateFor(ProviderId id)
    {
        if (!states.TryGetValue(id, out var state)) states[id] = state = new ProviderState();
        return state;
    }

    private static async Task<(ProviderId Id, UsageSnapshot? Snapshot, UsageIssue? Issue)> FetchAsync(IUsageProvider provider)
    {
        try
        {
            var snapshot = await Task.Run(() => provider.FetchAsync(CancellationToken.None)).ConfigureAwait(false);
            return (provider.Id, snapshot, null);
        }
        catch (UsageIssue issue)
        {
            return (provider.Id, null, issue);
        }
        catch (Exception error)
        {
            // 예상하지 못한 오류: 화면에는 종류만 보여준다(메시지에 경로 등이 들어 있을 수 있어서)
            Log.Error("usage", $"{provider.Id.Key()}: {error.GetType().Name}");
            return (provider.Id, null, UsageIssue.Failed($"조회 중 오류가 났어요({error.GetType().Name})."));
        }
    }
}
