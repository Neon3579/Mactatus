//! 아일랜드가 앞으로 나왔다 돌아가는 규칙 가운데 시간과 장면 계산. 창을 옮기는 일은 앱의 island/front.rs가 한다.
//! 평소에는 바탕화면 바로 위, 다른 창 뒤에 있고 휠 호출·알림·바뀐 내용·펼치기 때만 잠깐 앞으로 나온다.
//! 까닭이 무엇이든 같은 모습으로 나오고 같은 모습으로 돌아간다.

use std::time::{Duration, Instant};

use super::layout::COMPACT_HEIGHT;

/// 내려오거나 올라가는 장면의 길이(초)
const SLIDE_SECONDS: f32 = 0.18;
/// 장면이 움직이는 거리(DIP). 키가 큰 알림 카드도 요약과 같은 빠르기로 움직인다
pub const SLIDE_DISTANCE: f32 = COMPACT_HEIGHT as f32;

/// 바뀐 내용을 보여주는 시간
const CHANGE_MS: u32 = 3_000;
/// 읽던 알림에서 마우스를 떼면 적어도 이만큼 더 보여준다
const LINGER_MS: u32 = 1_500;
/// 다른 알림에 밀렸던 알림은 적어도 이만큼 다시 보여준다
const RESUME_MS: u32 = 2_000;
/// Windows가 알림을 보여주는 기본 시간(초)
pub const WINDOWS_MESSAGE_SECONDS: u32 = 5;

/// 위에서 내려오며 나타나거나 올라가며 사라지는 장면.
#[derive(Clone, Copy, Debug)]
pub struct Slide {
    start: Instant,
    leaving: bool,
}

impl Slide {
    /// `start`에 나오기 시작한 장면.
    pub fn enter(start: Instant) -> Slide {
        Slide { start, leaving: false }
    }

    /// `start`에 들어가기 시작한 장면.
    pub fn leave(start: Instant) -> Slide {
        Slide { start, leaving: true }
    }

    pub fn is_leaving(self) -> bool {
        self.leaving
    }

    fn fraction(self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.start).as_secs_f32() / SLIDE_SECONDS).min(1.0)
    }

    /// 보이는 정도: 0이면 위로 올라가 투명하고 1이면 제자리에 또렷하다. 나올 때는 천천히 멈추고 들어갈 때는 점점 빨라진다.
    pub fn progress(self, now: Instant) -> f32 {
        let t = self.fraction(now);
        1.0 - if self.leaving { t } else { 1.0 - t }.powi(3)
    }

    pub fn is_over(self, now: Instant) -> bool {
        self.fraction(now) >= 1.0
    }

    /// 지금 보이는 자리에서 방향만 바꾼다(들어가다 새 알림이 오거나, 나오다 돌려보냄).
    pub fn reverse(self, now: Instant) -> Slide {
        let passed = Duration::from_secs_f32(SLIDE_SECONDS * (1.0 - self.fraction(now)));
        Slide { start: now.checked_sub(passed).unwrap_or(now), leaving: !self.leaving }
    }
}

/// 알림 카드를 보여주는 시간. Windows 접근성 설정에서 알림을 더 오래 보기로 했으면 그만큼 보여준다.
pub fn card_ms(planned: u32, windows_seconds: u32) -> u32 {
    if windows_seconds > WINDOWS_MESSAGE_SECONDS { planned.max(windows_seconds.saturating_mul(1_000)) } else { planned }
}

/// 바뀐 내용을 보여주는 시간. `raise_ms`는 휠로 부른 요약이 돌아가기까지의 시간(설정).
pub fn change_ms(raise_ms: u32) -> u32 {
    raise_ms.min(CHANGE_MS)
}

/// 알림에서 마우스를 뗀 뒤 보여줄 시간: 남은 시간보다 짧아지지 않는다.
pub fn after_hover_ms(left: Duration) -> u32 {
    millis(left).max(LINGER_MS)
}

/// 밀렸던 알림을 다시 보여줄 시간.
pub fn resume_ms(left: Duration) -> u32 {
    millis(left).max(RESUME_MS)
}

fn millis(time: Duration) -> u32 {
    u32::try_from(time.as_millis()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn enters_and_leaves_at_the_same_place() {
        let start = Instant::now();
        let (enter, leave) = (Slide::enter(start), Slide::leave(start));
        assert_eq!((enter.progress(start), leave.progress(start)), (0.0, 1.0));
        assert!(enter.progress(after(start, 90)) > 0.8, "빨리 나와서 천천히 멈춤");
        assert!(leave.progress(after(start, 90)) > 0.8, "천천히 움직이기 시작해서 빨리 사라짐");
        for slide in [enter, leave] {
            assert!(!slide.is_over(after(start, 170)));
            assert!(slide.is_over(after(start, 180)));
        }
        assert_eq!((enter.progress(after(start, 500)), leave.progress(after(start, 500))), (1.0, 0.0));
    }

    #[test]
    fn turning_back_never_jumps() {
        let start = Instant::now();
        for slide in [Slide::enter(start), Slide::leave(start)] {
            for ms in [0, 40, 90, 150, 180] {
                let now = after(start, ms);
                let back = slide.reverse(now);
                assert_eq!(back.is_leaving(), !slide.is_leaving());
                assert!((back.progress(now) - slide.progress(now)).abs() < 0.01, "{ms}ms에서 자리가 그대로");
                assert!(back.is_over(after(now, ms + 1)), "온 만큼만 되돌아감");
            }
        }
    }

    #[test]
    fn cards_stay_as_long_as_windows_was_told_to() {
        assert_eq!(card_ms(4_000, 5), 4_000, "Windows 기본값이면 정해 둔 시간");
        assert_eq!(card_ms(4_000, 0), 4_000, "못 읽음");
        assert_eq!(card_ms(4_000, 15), 15_000, "접근성에서 늘림");
        assert_eq!(card_ms(6_000, 300), 300_000);
    }

    #[test]
    fn reading_never_shortens_an_alert() {
        assert_eq!(after_hover_ms(Duration::from_millis(5_200)), 5_200, "마우스가 스쳐 지나가도 남은 시간은 그대로");
        assert_eq!(after_hover_ms(Duration::ZERO), 1_500, "읽고 있던 알림은 바로 사라지지 않음");
        assert_eq!(resume_ms(Duration::from_millis(300)), 2_000);
        assert_eq!(resume_ms(Duration::from_millis(4_300)), 4_300);
        assert_eq!((change_ms(5_000), change_ms(2_000)), (3_000, 2_000), "돌아가는 시간을 짧게 정했으면 그만큼만");
    }
}
