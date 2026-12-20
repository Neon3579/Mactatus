//! 사용량 표기(macOS 버전 UsageFormat과 같은 문구).

use crate::fmt::{fixed, round_away};
use crate::time::{Civil, MINUTE, SECOND};

/// 한도 창 길이(초) → "5시간", "주간", "30일".
pub fn window_title(seconds: f64) -> String {
    let hours = seconds / 3600.0;
    if (167.0..=169.0).contains(&hours) {
        return "주간".into();
    }
    if hours < 24.0 {
        return format!("{}시간", round_away(hours));
    }
    match round_away(hours / 24.0) {
        1 => "하루".into(),
        days => format!("{days}일"),
    }
}

/// "3시간 12분 후 리셋", "2일 4시간 후 리셋", "곧 리셋".
pub fn reset_text(date: Option<i64>, now: i64) -> Option<String> {
    let seconds = (date? - now) / SECOND;
    if seconds <= 60 {
        return Some("곧 리셋".into());
    }
    let minutes = seconds / 60;
    let days = minutes / 1440;
    let hours = minutes % 1440 / 60;
    let mins = minutes % 60;
    let text = if days > 0 {
        if hours > 0 { format!("{days}일 {hours}시간") } else { format!("{days}일") }
    } else if hours > 0 {
        if mins > 0 { format!("{hours}시간 {mins}분") } else { format!("{hours}시간") }
    } else {
        format!("{mins}분")
    };
    Some(format!("{text} 후 리셋"))
}

/// 1234567 → "1.2M", 12345 → "12K", 1234 → "1.2K".
pub fn compact_number(value: i64) -> String {
    match value {
        1_000_000.. => format!("{}M", fixed(value as f64 / 1_000_000.0, 1)),
        10_000.. => format!("{}K", value / 1000),
        1000.. => format!("{}K", fixed(value as f64 / 1000.0, 1)),
        _ => value.to_string(),
    }
}

/// "pro" → "Pro", "free" → "Free".
pub fn plan_name(raw: Option<&str>) -> Option<String> {
    let raw = raw.filter(|text| !text.is_empty())?;
    let mut characters = raw.chars();
    let first = characters.next()?;
    Some(first.to_uppercase().chain(characters).collect())
}

/// ISO-8601 날짜(소수점 초 자릿수·시간대 표기가 제각각인 것까지). 시간대가 없으면 `None`.
/// `^\d{4}-\d{2}-\d{2}[Tt ]\d{2}:\d{2}:\d{2}(\.\d+)?([Zz]|[+-]\d{2}:?\d{2})$`
pub fn parse_date(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = bytes.get(range)?;
        part.iter().all(u8::is_ascii_digit).then(|| part.iter().fold(0, |value, digit| value * 10 + u32::from(digit - b'0')))
    };
    let separators = [(4, b'-'), (7, b'-'), (13, b':'), (16, b':')];
    if bytes.len() < 20 || separators.iter().any(|&(index, byte)| bytes[index] != byte) || !matches!(bytes[10], b'T' | b't' | b' ') {
        return None;
    }
    let mut civil = Civil {
        year: i64::from(number(0..4)?),
        month: number(5..7)?,
        day: number(8..10)?,
        hour: number(11..13)?,
        minute: number(14..16)?,
        second: number(17..19)?,
        millisecond: 0,
    };
    let mut index = 19;
    if bytes[index] == b'.' {
        let digits = bytes[index + 1..].iter().take_while(|byte| byte.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        // 밀리초까지만 쓴다(그 아래는 버림)
        let mut millis = 0;
        for position in 0..3 {
            millis = millis * 10 + bytes.get(index + 1 + position).filter(|_| position < digits).map_or(0, |digit| u32::from(digit - b'0'));
        }
        civil.millisecond = millis;
        index += 1 + digits;
    }
    let zone = &bytes[index..];
    let offset_minutes = match zone {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), ..] => {
            let (hours, minutes) = match zone.len() {
                6 if zone[3] == b':' => (number(index + 1..index + 3)?, number(index + 4..index + 6)?),
                5 => (number(index + 1..index + 3)?, number(index + 3..index + 5)?),
                _ => return None,
            };
            if hours > 14 || minutes > 59 || hours * 60 + minutes > 14 * 60 {
                return None;
            }
            let total = i64::from(hours * 60 + minutes);
            if *sign == b'-' { -total } else { total }
        }
        _ => return None,
    };
    Some(civil.to_ms()? - offset_minutes * MINUTE)
}

/// 초 단위 또는 밀리초 단위 epoch(1e10보다 크면 밀리초) → UTC 밀리초. 0 이하·9999년 넘음은 `None`.
pub fn epoch_date(value: Option<f64>) -> Option<i64> {
    let number = value.filter(|number| number.is_finite() && *number > 0.0)?;
    let (seconds, millis) = if number > 10_000_000_000.0 { (number / 1000.0, number) } else { (number, number * 1000.0) };
    (seconds <= 253_402_300_799.0).then_some(millis as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::now;

    #[test]
    fn window_titles() {
        assert_eq!(window_title(18000.0), "5시간");
        assert_eq!(window_title(604_800.0), "주간");
        assert_eq!(window_title(2_592_000.0), "30일");
        assert_eq!(window_title(86400.0), "하루");
    }

    #[test]
    fn reset_texts() {
        let now = now();
        assert_eq!(reset_text(Some(now + (3 * 3600 + 12 * 60 + 30) * 1000), now).as_deref(), Some("3시간 12분 후 리셋"));
        assert_eq!(reset_text(Some(now + (2 * 86400 + 4 * 3600) * 1000), now).as_deref(), Some("2일 4시간 후 리셋"));
        assert_eq!(reset_text(Some(now + 30_000), now).as_deref(), Some("곧 리셋"));
        assert_eq!(reset_text(None, now), None);
    }

    #[test]
    fn dates() {
        assert!(parse_date("2026-10-15T04:59:59.805834+00:00").is_some(), "소수점 6자리");
        assert!(parse_date("2026-10-22T00:36:49Z").is_some(), "Z");
        assert!(parse_date("2026-10-22T00:36:49.123456789+0900").is_some(), "소수점 9자리·콜론 없는 시간대");
        assert_eq!(parse_date("2026-10-22T00:36:49"), None, "시간대 없음");
        assert_eq!(parse_date("2026-13-22T00:36:49Z"), None, "13월");
        assert_eq!(parse_date("2026-10-22T00:36:49.Z"), None, "빈 소수");
        assert_eq!(parse_date("2026-10-22T09:36:49+09:00"), parse_date("2026-10-22T00:36:49Z"));
        assert_eq!(parse_date("2026-10-22 00:36:49.5z").map(|ms| ms % 1000), Some(500));
        assert_eq!(epoch_date(Some(1_794_616_475_000.0)), Some(1_794_616_475_000));
        assert_eq!(epoch_date(Some(1_794_616_475.0)), Some(1_794_616_475_000));
        assert_eq!(epoch_date(Some(0.0)), None);
        assert_eq!(epoch_date(Some(f64::NAN)), None);
        assert_eq!(epoch_date(Some(1e300)), None);
    }

    #[test]
    fn compact_numbers() {
        assert_eq!(compact_number(1_234_567), "1.2M");
        assert_eq!(compact_number(12_345), "12K");
        assert_eq!(compact_number(1_234), "1.2K");
        assert_eq!(compact_number(999), "999");
        assert_eq!(plan_name(Some("pro")).as_deref(), Some("Pro"));
        assert_eq!(plan_name(Some("")), None);
    }
}
