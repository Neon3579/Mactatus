//! 아일랜드의 크기와 자리. 크기는 DIP(배율 100% 기준), 화면 좌표는 물리 픽셀이다.

/// 미니 상태 높이.
pub const COMPACT_HEIGHT: f64 = 36.0;
/// 화면(작업 영역) 위쪽과 아일랜드 사이 간격.
pub const TOP_GAP: f64 = 8.0;
pub const COMPACT_MIN_WIDTH: f64 = 140.0;
pub const COMPACT_MAX_WIDTH: f64 = 420.0;
pub const EXPANDED_WIDTH: f64 = 600.0;
pub const EXPANDED_MIN_HEIGHT: f64 = 200.0;
pub const EXPANDED_MAX_HEIGHT: f64 = 480.0;
/// 펼친 모양의 모서리 반지름(미니는 높이의 절반 = 알약 모양).
pub const EXPANDED_RADIUS: f64 = 28.0;
/// 모양 둘레의 그림자 여유(왼쪽·오른쪽·아래).
pub const SHADOW_MARGIN: f64 = 32.0;

/// 화면 좌표의 사각형(물리 픽셀, 오른쪽·아래는 포함하지 않음).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> PixelRect {
        PixelRect { left, top, right, bottom }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn center_x(&self) -> i32 {
        (self.left + self.right) / 2
    }

    pub fn center_y(&self) -> i32 {
        (self.top + self.bottom) / 2
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

fn valid_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

/// 가장 크게 펼쳤을 때 창 크기(DIP): 모양 + 양옆·아래 그림자 + 위 간격.
pub fn window_size() -> (f64, f64) {
    (EXPANDED_WIDTH + SHADOW_MARGIN * 2.0, TOP_GAP + EXPANDED_MAX_HEIGHT + SHADOW_MARGIN)
}

/// 창 영역(픽셀): 모니터 가운데, 작업 영역 맨 위(작업 표시줄이 위에 있으면 그 아래).
pub fn window_bounds(monitor: PixelRect, work: PixelRect, scale: f64) -> PixelRect {
    let scale = valid_scale(scale);
    let (width, height) = window_size();
    let width = (width * scale).ceil() as i32;
    let height = (height * scale).ceil() as i32;
    let left = monitor.center_x() - width / 2;
    PixelRect::new(left, work.top, left + width, work.top + height)
}

/// 모양 높이에 맞는 모서리 반지름: 낮으면 알약, 높으면 둥근 사각형.
pub fn radius(height: f64) -> f64 {
    if height.is_nan() { return EXPANDED_RADIUS; }
    (height / 2.0).clamp(0.0, EXPANDED_RADIUS)
}

pub fn compact_width(requested: f64) -> f64 {
    if requested.is_nan() { COMPACT_MIN_WIDTH } else { requested.clamp(COMPACT_MIN_WIDTH, COMPACT_MAX_WIDTH) }
}

pub fn expanded_height(content: f64) -> f64 {
    if content.is_nan() { EXPANDED_MIN_HEIGHT } else { content.clamp(EXPANDED_MIN_HEIGHT, EXPANDED_MAX_HEIGHT) }
}

/// 여러 모듈이 동시에 미니로 보여줄 것이 있을 때의 우선순위(맥 계획서 4.4와 같음):
/// 일시 알림 > 다운로드 진행 > 음악 재생 > 기본 상태(AI 사용량 · CPU).
pub mod priority {
    pub const ALERT: i32 = 300;
    pub const DOWNLOAD: i32 = 200;
    pub const MEDIA: i32 = 100;
    pub const OVERVIEW: i32 = 0;

    /// 우선순위가 가장 높은 것(같으면 앞의 것). 보여줄 것이 없으면(`None`) 건너뛴다.
    pub fn pick<T>(items: impl IntoIterator<Item = T>, priority: impl Fn(&T) -> Option<i32>) -> Option<T> {
        let mut best: Option<(T, i32)> = None;
        for item in items {
            let Some(value) = priority(&item) else { continue };
            if best.as_ref().is_none_or(|(_, current)| value > *current) {
                best = Some((item, value));
            }
        }
        best.map(|(item, _)| item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_sits_at_top_center_of_monitor() {
        // 4K 200%, 작업 표시줄 아래
        let bounds = window_bounds(PixelRect::new(0, 0, 3840, 2160), PixelRect::new(0, 0, 3840, 2064), 2.0);
        assert_eq!(bounds.center_x(), 1920, "가운데");
        assert_eq!(bounds.top, 0, "위");
        assert_eq!(bounds.width(), (window_size().0 * 2.0).ceil() as i32, "폭");

        // 작업 표시줄이 위에 있으면 그 아래부터
        let top_bar = window_bounds(PixelRect::new(3840, 0, 6400, 1440), PixelRect::new(3840, 48, 6400, 1440), 1.0);
        assert_eq!(top_bar.top, 48, "위쪽 작업 표시줄 아래");
        assert_eq!(top_bar.center_x(), 5120, "보조 모니터 가운데");

        // 왼쪽 작업 표시줄이 있어도 모니터 가운데
        let left = window_bounds(PixelRect::new(0, 0, 1920, 1080), PixelRect::new(48, 0, 1920, 1080), 1.0);
        assert_eq!(left.center_x(), 960, "모니터 가운데");
        assert_eq!(window_bounds(PixelRect::new(0, 0, 100, 100), PixelRect::new(0, 0, 100, 100), f64::NAN).width(), 664, "이상한 배율은 1");
    }

    #[test]
    fn shape_sizes_stay_in_range() {
        assert_eq!(radius(COMPACT_HEIGHT), COMPACT_HEIGHT / 2.0, "미니는 알약");
        assert_eq!(radius(300.0), EXPANDED_RADIUS, "펼침은 둥근 사각형");
        assert_eq!(compact_width(10.0), COMPACT_MIN_WIDTH, "최소 폭");
        assert_eq!(compact_width(5000.0), COMPACT_MAX_WIDTH, "최대 폭");
        assert_eq!(expanded_height(f64::NAN), EXPANDED_MIN_HEIGHT, "모르면 최소 높이");
        assert_eq!(expanded_height(9000.0), EXPANDED_MAX_HEIGHT, "최대 높이");
    }

    #[test]
    fn priority_picks_highest_then_first() {
        let items = [("overview", Some(0)), ("media", Some(100)), ("none", None), ("download", Some(200)), ("alert-a", Some(300)), ("alert-b", Some(300))];
        assert_eq!(priority::pick(items, |item| item.1).map(|item| item.0), Some("alert-a"), "알림 먼저, 같으면 앞의 것");
        let below = items.into_iter().filter(|item| item.1.is_some_and(|value| value < 300));
        assert_eq!(priority::pick(below, |item| item.1).map(|item| item.0), Some("download"), "다운로드");
        assert_eq!(priority::pick(items.into_iter().filter(|item| item.1.is_none()), |item| item.1), None, "보여줄 것 없음");
    }
}

/// 주 모니터 상단 가운데. 클릭이나 이동은 처리하지 않는다.
pub fn wheel_zone(center: i32, top: i32, scale: f32) -> PixelRect {
    let half = (100.0 * scale).round() as i32;
    PixelRect::new(center - half, top, center + half, top + (4.0 * scale).round() as i32)
}

#[test]
fn wheel_zone_scales_without_covering_the_tab_strip() {
    let zone = wheel_zone(960, 0, 1.5);
    assert!(zone.contains(810, 0));
    assert!(zone.contains(1109, 5));
    assert!(!zone.contains(1110, 0));
    assert!(!zone.contains(960, 6));
    assert!(!zone.contains(960, -1));
}
