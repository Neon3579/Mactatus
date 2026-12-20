using Mactatus.Core.Usage;

namespace Mactatus.Core.Tests;

internal static class StoreTests
{
    /// <summary>미리 정한 결과를 차례로 돌려주는 가짜 서비스.</summary>
    private sealed class FakeProvider(ProviderId id, params Func<UsageSnapshot>[] results) : IUsageProvider
    {
        private int index;
        public int Calls { get; private set; }
        public ProviderId Id => id;

        public Task<UsageSnapshot> FetchAsync(CancellationToken cancellation)
        {
            Calls++;
            var result = results[Math.Min(index++, results.Length - 1)];
            return Task.FromResult(result());
        }
    }

    private static UsageSnapshot Snapshot(ProviderId id, params double[] percents) =>
        new(id, id.DisplayName(), null, percents.Select((p, i) => new UsageWindow($"w{i}", $"창{i}", p, null)).ToList(), [], Fixtures.Now);

    [Test]
    public static async Task VisibleProvidersAndHeadline()
    {
        var claude = new FakeProvider(ProviderId.Claude, () => Snapshot(ProviderId.Claude, 20, 55));
        var codex = new FakeProvider(ProviderId.Codex, () => throw UsageIssue.NotConfigured("로그인 안 됨"));
        var gemini = new FakeProvider(ProviderId.Gemini, () => Snapshot(ProviderId.Gemini, 70));
        var store = new UsageStore([claude, codex, gemini], id => id != ProviderId.Gemini, () => TimeSpan.FromMinutes(3));

        // 조회 전에는 켜진 서비스를 모두 보여준다
        Check.Sequence([ProviderId.Claude, ProviderId.Codex], store.VisibleProviders);
        var changes = 0;
        store.Changed += () => changes++;
        await store.RefreshAsync();

        // 로그인이 안 된 Codex는 빠지고, 꺼 둔 Gemini는 조회하지 않는다
        Check.Sequence([ProviderId.Claude], store.VisibleProviders);
        Check.Equal(0, gemini.Calls, "꺼 둔 서비스 조회");
        var headline = Check.NotNull(store.Headline);
        Check.Equal(ProviderId.Claude, headline.Provider);
        Check.Equal(55.0, headline.Window.UsedPercent);
        Check.True(changes >= 3, "변경 알림");
        Check.True(store.LastRefresh is not null, "마지막 조회 시각");
        Check.True(!store.IsRefreshing, "조회 끝남");
    }

    [Test]
    public static async Task FailuresKeepLastSnapshotAndBackOff()
    {
        var calls = 0;
        var provider = new FakeProvider(ProviderId.Claude,
            () => Snapshot(ProviderId.Claude, 40),
            () => { calls++; throw UsageIssue.Failed("형식이 바뀜"); });
        var store = new UsageStore([provider], _ => true, () => TimeSpan.FromMinutes(3));
        await store.RefreshAsync();
        await store.RefreshAsync(); // 실패 1번
        var state = Check.NotNull(store.State(ProviderId.Claude));
        Check.Equal(40.0, state.Snapshot?.Windows[0].UsedPercent, "마지막 성공 값 유지");
        Check.Equal(IssueKind.Failed, state.Issue?.Kind);

        // 실패 뒤에는 간격이 늘어나 바로 다시 묻지 않는다
        await store.RefreshAsync();
        Check.Equal(1, calls, "기다리는 동안 조회 안 함");
        // 사용자가 새로고침을 누르면 바로 묻는다
        await store.RefreshAsync(force: true);
        Check.Equal(2, calls, "강제 새로고침");
    }

    [Test]
    public static async Task NetworkFailuresDoNotBackOff()
    {
        var provider = new FakeProvider(ProviderId.Codex, () => throw UsageIssue.Network("인터넷에 연결돼 있지 않아요."));
        var store = new UsageStore([provider], _ => true, () => TimeSpan.FromMinutes(3));
        await store.RefreshAsync();
        await store.RefreshAsync();
        Check.Equal(2, provider.Calls, "네트워크 오류는 다음 주기에 다시 묻는다");
    }

    [Test]
    public static async Task UnexpectedErrorsBecomeIssues()
    {
        var provider = new FakeProvider(ProviderId.Gemini, () => throw new InvalidOperationException(@"C:\Users\me\secret path"));
        var store = new UsageStore([provider], _ => true, () => TimeSpan.FromMinutes(3));
        UsageSnapshot? received = null;
        store.SnapshotReceived += snapshot => received = snapshot;
        await store.RefreshAsync();
        var issue = Check.NotNull(store.State(ProviderId.Gemini)?.Issue);
        Check.True(!issue.Message.Contains("secret"), "메시지에 경로를 넣지 않음");
        Check.Null(received);
    }

    [Test]
    public static void AlertsOncePerLevelAndCycle()
    {
        var planner = new UsageAlertPlanner();
        var settings = new AlertSettings(Enabled: true, WarnPercent: 80, CriticalPercent: 95, ResetAlerts: true);
        var reset = Fixtures.Now.AddHours(3).AddMinutes(12).AddSeconds(30);
        UsageSnapshot At(double percent, DateTimeOffset? resetsAt = null) =>
            new(ProviderId.Claude, "Claude", null, [new UsageWindow("five_hour", "5시간", percent, resetsAt ?? reset)], [], Fixtures.Now);

        Check.Equal(0, planner.Handle(At(50), settings, Fixtures.Now).Count, "기준 아래");
        var warn = planner.Handle(At(81.5), settings, Fixtures.Now);
        Check.Sequence(["Claude Code 5시간 한도 82%"], warn.Select(a => a.Title));
        Check.Sequence(["3시간 12분 후 리셋돼요."], warn.Select(a => a.Body));
        Check.Equal(0, planner.Handle(At(85), settings, Fixtures.Now).Count, "같은 기준은 한 번만");
        Check.Sequence(["Claude Code 5시간 한도 96%"], planner.Handle(At(96), settings, Fixtures.Now).Select(a => a.Title));
        Check.Equal(0, planner.Handle(At(99), settings, Fixtures.Now).Count, "위험도 한 번만");

        // 리셋되면(값이 10% 밑으로) 리셋 알림, 새 주기에는 다시 알린다
        var next = reset.AddHours(5);
        Check.Sequence(["Claude Code 5시간 한도가 리셋됐어요"], planner.Handle(At(2, next), settings, Fixtures.Now).Select(a => a.Title));
        Check.Equal(1, planner.Handle(At(90, next), settings, Fixtures.Now).Count, "새 주기의 주의 알림");
    }

    [Test]
    public static void AlertsCanBeTurnedOff()
    {
        var planner = new UsageAlertPlanner();
        var snapshot = new UsageSnapshot(ProviderId.Codex, "Codex", null, [new UsageWindow("w", "주간", 99, null)], [], Fixtures.Now);
        Check.Equal(0, planner.Handle(snapshot, new AlertSettings(false, 80, 95, true), Fixtures.Now).Count);
        var alerts = planner.Handle(snapshot, new AlertSettings(true, 80, 95, false), Fixtures.Now);
        Check.Sequence(["남은 한도를 확인해 주세요."], alerts.Select(a => a.Body));
    }

    [Test]
    public static void AntigravityAlertsNameTheSource()
    {
        // Antigravity 창 이름에는 모델 이름이 이미 들어 있다("Gemini Gemini · 주간"처럼 겹치지 않게)
        var planner = new UsageAlertPlanner();
        var snapshot = new UsageSnapshot(ProviderId.Gemini, "Antigravity", null,
            [new UsageWindow("g", "Gemini · 주간", 93, null), new UsageWindow("c", "Claude·GPT · 주간", 96, null)], [], Fixtures.Now);
        var alerts = planner.Handle(snapshot, new AlertSettings(true, 80, 95, false), Fixtures.Now);
        Check.Sequence(["Antigravity Gemini · 주간 한도 93%", "Antigravity Claude·GPT · 주간 한도 96%"], alerts.Select(a => a.Title));
        var cli = new UsageSnapshot(ProviderId.Gemini, "Gemini CLI", null, [new UsageWindow("p", "gemini-2.5-pro", 90, null)], [], Fixtures.Now);
        Check.Equal("Gemini", UsageAlertPlanner.ServiceName(cli), "Gemini CLI는 서비스 이름");
    }
}
