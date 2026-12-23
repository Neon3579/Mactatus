//! 시각은 유닉스 밀리초(UTC, `i64`)로 다룬다. 지역 시간대는 앱이 [`Zone`]으로 알려 준다
//! (core는 Windows API를 쓰지 않는다). 날짜 계산은 그레고리력 기준.

use crate::t;

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

/// 시간대: 어느 UTC 시각에서의 오프셋(분, 지역 시각 = UTC + 오프셋).
pub trait Zone {
    fn offset_minutes(&self, utc_ms: i64) -> i32;
}

/// 고정 오프셋(테스트, UTC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedZone(pub i32);

impl Zone for FixedZone {
    fn offset_minutes(&self, _utc_ms: i64) -> i32 {
        self.0
    }
}

impl<F: Fn(i64) -> i32> Zone for F {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        self(utc_ms)
    }
}

/// UTC → 지역 벽시계 시각(오프셋을 더한 밀리초).
pub fn to_local(zone: &dyn Zone, utc_ms: i64) -> i64 {
    utc_ms + i64::from(zone.offset_minutes(utc_ms)) * MINUTE
}

/// 지역 벽시계 시각 → UTC. 서머타임이 바뀌는 때에는 두 번 맞춰 본다.
pub fn from_local(zone: &dyn Zone, wall_ms: i64) -> i64 {
    let first = wall_ms - i64::from(zone.offset_minutes(wall_ms)) * MINUTE;
    let second = wall_ms - i64::from(zone.offset_minutes(first)) * MINUTE;
    if second == first {
        return first;
    }
    let third = wall_ms - i64::from(zone.offset_minutes(second)) * MINUTE;
    if third == second { second } else { first.min(second) }
}

/// 그 시각이 속한 지역 날짜의 0시(UTC 밀리초).
pub fn local_day_start(zone: &dyn Zone, utc_ms: i64) -> i64 {
    let wall = to_local(zone, utc_ms);
    from_local(zone, wall - wall.rem_euclid(DAY))
}

/// 걸리는 시간(분): "2일 4시간", "3시간 12분", "45분". 하루가 넘으면 분은 뺀다.
pub fn duration_text(minutes: i64) -> String {
    let (days, hours, mins) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    match (days, hours, mins) {
        (0, 0, _) => t!("{mins}분", mins),
        (0, _, 0) => t!("{hours}시간", hours),
        (0, ..) => t!("{hours}시간 {mins}분", hours, mins),
        (_, 0, _) => t!("{days}일", days),
        _ => t!("{days}일 {hours}시간", days, hours),
    }
}

pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// 1970-01-01부터 센 날 수(Howard Hinnant의 days_from_civil).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// 날 수 → (년, 월, 일).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted + 2) / 5 + 1) as u32;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// 벽시계 시각을 나눈 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

impl Civil {
    pub fn from_ms(ms: i64) -> Civil {
        let (year, month, day) = civil_from_days(ms.div_euclid(DAY));
        let rest = ms.rem_euclid(DAY);
        Civil {
            year,
            month,
            day,
            hour: (rest / HOUR) as u32,
            minute: (rest % HOUR / MINUTE) as u32,
            second: (rest % MINUTE / SECOND) as u32,
            millisecond: (rest % SECOND) as u32,
        }
    }

    /// 범위를 벗어난 값(13월, 2월 30일, 24시 …)이면 `None`.
    pub fn to_ms(&self) -> Option<i64> {
        let valid = (1..=12).contains(&self.month)
            && (1..=days_in_month(self.year, self.month)).contains(&self.day)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
            && self.millisecond < 1000;
        valid.then(|| {
            days_from_civil(self.year, self.month, self.day) * DAY
                + i64::from(self.hour) * HOUR
                + i64::from(self.minute) * MINUTE
                + i64::from(self.second) * SECOND
                + i64::from(self.millisecond)
        })
    }
}

/// ISO-8601 UTC 표기("2026-10-15T01:00:00.000Z").
pub fn format_iso_utc(ms: i64) -> String {
    let civil = Civil::from_ms(ms);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        civil.year, civil.month, civil.day, civil.hour, civil.minute, civil.second, civil.millisecond
    )
}

/// 지금(UTC 밀리초).
pub fn now_ms() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}

/// 파일 시각 등 `SystemTime` → UTC 밀리초.
pub fn system_time_ms(time: std::time::SystemTime) -> i64 {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, with_lang};

    #[test]
    fn durations() {
        assert_eq!(duration_text(45), "45분");
        assert_eq!(duration_text(120), "2시간");
        assert_eq!(duration_text(174), "2시간 54분");
        assert_eq!(duration_text(1440), "1일");
        assert_eq!(duration_text(2 * 1440 + 4 * 60 + 5), "2일 4시간");
        let in_lang = |lang| with_lang(lang, || [duration_text(174), duration_text(1440), duration_text(2 * 1440 + 60)]);
        assert_eq!(in_lang(Lang::En), ["2 hr 54 min", "1 day", "2 days 1 hr"]);
        assert_eq!(in_lang(Lang::Ja), ["2時間54分", "1日", "2日1時間"]);
        assert_eq!(in_lang(Lang::Zh), ["2 小时 54 分钟", "1 天", "2 天 1 小时"]);
    }

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        for days in (-800_000..800_000).step_by(997) {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
        let ms = 1_794_616_475_123;
        assert_eq!(Civil::from_ms(ms).to_ms(), Some(ms));
        assert_eq!(format_iso_utc(1_794_616_475_123), "2026-11-14T00:34:35.123Z");
        let invalid = Civil { year: 2026, month: 2, day: 29, hour: 0, minute: 0, second: 0, millisecond: 0 };
        assert_eq!(invalid.to_ms(), None, "윤년이 아닌 해의 2월 29일");
    }

    #[test]
    fn local_days() {
        let seoul = FixedZone(9 * 60);
        // 2026-10-15T01:00Z = 서울 10시 → 그날 0시는 전날 15:00Z
        let now = Civil { year: 2026, month: 10, day: 15, hour: 1, minute: 0, second: 0, millisecond: 0 }.to_ms().unwrap();
        assert_eq!(format_iso_utc(local_day_start(&seoul, now)), "2026-10-14T15:00:00.000Z");
        assert_eq!(from_local(&seoul, to_local(&seoul, now)), now);
        // 서머타임: 3시(UTC) 전에는 +60분, 뒤에는 +120분인 가상의 시간대
        let boundary = 3 * HOUR;
        let summer = move |utc: i64| if utc < boundary { 60 } else { 120 };
        assert_eq!(from_local(&summer, 5 * HOUR + 30 * MINUTE), 3 * HOUR + 30 * MINUTE);
        assert_eq!(from_local(&summer, 2 * HOUR), HOUR);
    }
}
