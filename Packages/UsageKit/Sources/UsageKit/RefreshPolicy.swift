import Foundation

/// 새로 고침 때 서비스를 다시 조회할지 정한다(`UsageStore.refresh`가 쓰는 순수 함수).
enum RefreshPolicy {
    /// - Parameters:
    ///   - failures: 네트워크가 아닌 실패가 이어진 횟수
    ///   - lastAttempt: 마지막 조회가 끝난 시각
    ///   - interval: 기본 조회 간격(설정의 새로 고침 주기)
    ///   - force: 사용자가 새로 고침 버튼을 눌렀는지. 그러면 실패 대기 간격을 무시한다
    static func isDue(failures: Int, lastAttempt: Date?, interval: TimeInterval, now: Date, force: Bool) -> Bool {
        guard !force, failures > 0, let lastAttempt else { return true }
        return now.timeIntervalSince(lastAttempt) >= retryDelay(failures: failures, interval: interval)
    }

    /// 네트워크가 아닌 실패가 이어졌을 때 다시 묻기까지 기다리는 시간(비공식 API를 너무 자주 부르지 않게).
    /// 1번이면 간격의 2배, 2번 이상이면 4배. × 0.9는 시각 오차로 한 바퀴를 통째로 건너뛰지 않게 두는 여유.
    static func retryDelay(failures: Int, interval: TimeInterval) -> TimeInterval {
        // 1 << failures는 실패가 63번 이상이면 음수나 0이 되므로 지수를 먼저 2로 묶는다
        interval * Double(1 << min(failures, 2)) * 0.9
    }
}
