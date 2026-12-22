import Foundation
import Testing
@testable import UsageKit

/// 실패가 이어진 서비스를 언제 다시 묻는지(기본 주기 3분 기준).
@Suite("새로 고침 대상")
struct RefreshPolicyTests {
    let interval: TimeInterval = 180
    let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func isDue(failures: Int, secondsAgo: TimeInterval?, force: Bool = false) -> Bool {
        RefreshPolicy.isDue(failures: failures, lastAttempt: secondsAgo.map { now.addingTimeInterval(-$0) },
                            interval: interval, now: now, force: force)
    }

    @Test func withoutFailuresAlwaysDue() {
        #expect(isDue(failures: 0, secondsAgo: 0))
        #expect(isDue(failures: 0, secondsAgo: nil))
    }

    @Test func neverAttemptedIsDue() {
        #expect(isDue(failures: 2, secondsAgo: nil))
    }

    /// 1번 실패면 2배 × 0.9 = 324초(약 5분), 2번 이상이면 4배 × 0.9 = 648초(약 11분)에서 멈춘다.
    /// 63번 이상에서도 대기 간격이 사라지지 않아야 한다(1 << 63은 음수, 1 << 64는 0).
    @Test(arguments: [(1, 324.0), (2, 648), (3, 648), (62, 648), (63, 648), (64, 648), (1_000, 648)])
    func waitGrowsThenStops(failures: Int, delay: TimeInterval) {
        #expect(abs(RefreshPolicy.retryDelay(failures: failures, interval: interval) - delay) < 0.001)
        #expect(!isDue(failures: failures, secondsAgo: 0))
        #expect(!isDue(failures: failures, secondsAgo: delay - 1))
        #expect(isDue(failures: failures, secondsAgo: delay + 1))
    }

    @Test func waitFollowsInterval() {
        #expect(abs(RefreshPolicy.retryDelay(failures: 1, interval: 60) - 108) < 0.001)
        #expect(abs(RefreshPolicy.retryDelay(failures: 2, interval: 900) - 3_240) < 0.001)
    }

    /// 새로 고침 버튼: 실패 횟수·마지막 시도 시각과 상관없이 바로 묻는다.
    @Test(arguments: [0, 1, 2, 64])
    func forceIgnoresWait(failures: Int) {
        #expect(isDue(failures: failures, secondsAgo: 0, force: true))
        #expect(isDue(failures: failures, secondsAgo: 1, force: true))
        #expect(isDue(failures: failures, secondsAgo: nil, force: true))
    }
}

/// 정해진 순서대로 결과를 돌려주는 가짜 서비스(마지막 결과를 계속 반복).
private actor ScriptedProvider: UsageProvider {
    nonisolated let id: ProviderID
    private var results: [Result<UsageSnapshot, UsageIssue>]
    private(set) var calls = 0

    init(_ id: ProviderID, _ results: [Result<UsageSnapshot, UsageIssue>]) {
        self.id = id
        self.results = results
    }

    func fetch() async throws -> UsageSnapshot {
        calls += 1
        let result = results.count > 1 ? results.removeFirst() : results[0]
        return try result.get()
    }
}

/// UsageStore가 실패 대기 간격과 새로 고침 버튼(force)을 함께 다루는지.
@MainActor
@Suite("새로 고침 버튼")
struct UsageStoreRefreshTests {
    let antigravityOff = UsageIssue.needsAction("Antigravity 앱을 켜면 Gemini 한도를 볼 수 있어요.")
    let antigravityOn = UsageSnapshot(provider: .gemini, source: "Antigravity", plan: nil,
                                      windows: [UsageWindow(id: "gemini-5h", title: "Gemini · 5시간", usedPercent: 25, resetsAt: nil)])

    /// Mactatus를 켠 뒤에 Antigravity를 켠 경우: 자동 조회는 기다리고, 버튼은 바로 한도를 가져온다.
    @Test func buttonRetriesWaitingService() async {
        let gemini = ScriptedProvider(.gemini, [.failure(antigravityOff), .success(antigravityOn)])
        let store = UsageStore(providers: [gemini], isEnabled: { _ in true }, interval: { 180 })

        await store.refresh()
        #expect(store.states[.gemini]?.issue == antigravityOff)

        // 주기 조회·팝오버를 열 때의 자동 새로 고침: 대기 간격 안이라 건너뛴다
        await store.refresh()
        let callsBeforeButton = await gemini.calls
        #expect(callsBeforeButton == 1)
        #expect(store.states[.gemini]?.issue == antigravityOff)

        await store.refresh(force: true)
        let callsAfterButton = await gemini.calls
        #expect(callsAfterButton == 2)
        #expect(store.states[.gemini]?.issue == nil)
        #expect(store.states[.gemini]?.snapshot == antigravityOn)
    }

    @Test func buttonSkipsDisabledService() async {
        let gemini = ScriptedProvider(.gemini, [.success(antigravityOn)])
        let store = UsageStore(providers: [gemini], isEnabled: { $0 != .gemini }, interval: { 180 })

        await store.refresh(force: true)
        let calls = await gemini.calls
        #expect(calls == 0)
        #expect(store.states[.gemini] == nil)
    }

    /// 네트워크 실패는 대기 간격을 늘리지 않아 다음 자동 조회에서 바로 다시 묻는다.
    @Test func networkFailureRetriesNextTime() async {
        let gemini = ScriptedProvider(.gemini, [.failure(.network("인터넷에 연결돼 있지 않아요.")), .success(antigravityOn)])
        let store = UsageStore(providers: [gemini], isEnabled: { _ in true }, interval: { 180 })

        await store.refresh()
        await store.refresh()
        let calls = await gemini.calls
        #expect(calls == 2)
        #expect(store.states[.gemini]?.snapshot == antigravityOn)
    }
}
