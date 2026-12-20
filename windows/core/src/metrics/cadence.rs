//! 시스템 리소스를 언제 어떻게 잴지 정한다. 시각은 앱이 켜진 뒤 흐른 시간이다.
//! - 펼쳐 보고 있으면 1초마다 전부, 아니면 5초(에너지 절약 중 10초)마다 CPU·메모리만
//! - 자세히 재다가 3초 넘게 쉬었으면 기준점을 다시 잡는다(그동안의 평균이 보이지 않게)
//! - 펼침을 닫고 30초가 지나면 무거운 카운터(GPU 엔진 등)를 닫는다
//!
//! 측정 스레드 하나에서만 쓴다.

use std::time::Duration;

pub const DETAIL_INTERVAL: Duration = Duration::from_secs(1);
pub const IDLE_INTERVAL: Duration = Duration::from_secs(5);
pub const SAVER_INTERVAL: Duration = Duration::from_secs(10);
pub const PRIME_AFTER: Duration = Duration::from_secs(3);
pub const CLOSE_DETAIL_AFTER: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct MetricsCadence {
    /// 마지막으로 자세히 잰 때(아직 없으면 `None`)
    last_detailed: Option<Duration>,
}

impl MetricsCadence {
    /// 자세히 재기 전에 기준점을 다시 잡아야 하는지(처음이거나 한동안 쉬었음).
    pub fn needs_prime(&self, now: Duration) -> bool {
        self.last_detailed.is_none_or(|last| now.saturating_sub(last) > PRIME_AFTER)
    }

    /// 펼침을 닫은 지 오래되어 무거운 카운터를 닫아도 되는지.
    pub fn should_close_detail(&self, now: Duration) -> bool {
        self.last_detailed.is_none_or(|last| now.saturating_sub(last) > CLOSE_DETAIL_AFTER)
    }

    /// 한 번 잰 뒤에 부른다.
    pub fn sampled(&mut self, detailed: bool, now: Duration) {
        if detailed {
            self.last_detailed = Some(now);
        }
    }

    /// 다음 측정까지 기다릴 시간.
    pub fn interval(detailed: bool, saver: bool) -> Duration {
        if detailed {
            DETAIL_INTERVAL
        } else if saver {
            SAVER_INTERVAL
        } else {
            IDLE_INTERVAL
        }
    }
}

/// 일정 간격으로만 다시 읽는 값(배터리 상세·볼륨 이름처럼 자주 바뀌지 않고 읽기가 비싼 것). 처음에는 항상 읽는다.
pub struct Refresher {
    interval: Duration,
    last: Option<Duration>,
}

impl Refresher {
    pub fn new(interval: Duration) -> Refresher {
        Refresher { interval, last: None }
    }

    /// 다시 읽을 때가 됐으면 `true`를 돌려주고 시각을 기록한다.
    pub fn is_due(&mut self, now: Duration) -> bool {
        if self.last.is_some_and(|previous| now.saturating_sub(previous) < self.interval) {
            return false;
        }
        self.last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAYS_400: Duration = Duration::from_secs(400 * 86400);

    #[test]
    fn cadence_starts_safely_and_backs_off() {
        let mut cadence = MetricsCadence::default();
        // 처음에는 언제든(켜진 직후 0초, 오래 켜져 있던 뒤) 기준점부터 잡는다
        assert!(cadence.needs_prime(Duration::ZERO), "켜진 직후");
        assert!(cadence.needs_prime(DAYS_400), "오래 켜져 있던 뒤");
        assert!(cadence.should_close_detail(DAYS_400), "자세히 잰 적이 없으면 닫아도 됨");

        cadence.sampled(false, Duration::from_secs(10));
        assert!(cadence.needs_prime(Duration::from_secs(10)), "간단히 잰 것은 기준점이 아님");

        cadence.sampled(true, Duration::from_secs(20));
        assert!(!cadence.needs_prime(Duration::from_secs(21)), "1초 간격이면 이어서 잰다");
        assert!(cadence.needs_prime(Duration::from_millis(23_500)), "3초 넘게 쉬면 다시 기준점");
        assert!(!cadence.should_close_detail(Duration::from_secs(45)), "닫고 30초 전에는 카운터를 둔다");
        assert!(cadence.should_close_detail(Duration::from_secs(51)), "30초가 지나면 닫는다");

        assert_eq!(MetricsCadence::interval(true, true), Duration::from_secs(1), "펼쳐 보면 절약 중에도 1초");
        assert_eq!(MetricsCadence::interval(false, false), Duration::from_secs(5));
        assert_eq!(MetricsCadence::interval(false, true), Duration::from_secs(10));

        let mut refresher = Refresher::new(Duration::from_secs(10));
        assert!(refresher.is_due(DAYS_400), "처음에는 바로 읽는다");
        assert!(!refresher.is_due(DAYS_400 + Duration::from_secs(5)));
        assert!(refresher.is_due(DAYS_400 + Duration::from_secs(10)));
    }
}
