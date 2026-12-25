//! 브라우저가 받는 중인 파일. Chrome·Edge는 ".crdownload", Firefox는 ".part"로 받다가
//! 다 받으면 원래 이름으로 바꾼다. 받기 시작할 때 이름을 아직 모르면 Chrome은 "Unconfirmed 123.crdownload"
//! (Chrome의 언어에 따라 "확인되지 않음 123.crdownload" 등)로 만든다.

use std::collections::VecDeque;
use std::time::Duration;

use crate::fmt;

const PARTIAL_EXTENSIONS: [&str; 5] = [".crdownload", ".part", ".partial", ".download", ".opdownload"];
const UNCONFIRMED_PREFIXES: [&str; 4] = ["Unconfirmed ", "확인되지 않음 ", "未確認 ", "未确认 "];
/// 이만큼 받고 있으면 받기 시작한 것을 보여준다. 이름을 아직 모르면 정해질 때까지 조금 더 기다린다
const SHOW_AFTER: Duration = Duration::from_secs(2);
const SHOW_UNNAMED_AFTER: Duration = Duration::from_secs(5);

/// 아직 받는 중인 파일 이름인지.
pub fn is_partial(path: &str) -> bool {
    let extension = fmt::extension(path);
    PARTIAL_EXTENSIONS.iter().any(|candidate| candidate.eq_ignore_ascii_case(extension))
}

/// 다 받은 뒤의 이름. 아직 이름을 모르면 `None`.
pub fn final_name(path: &str) -> Option<String> {
    let name = fmt::file_name(path);
    if !is_partial(name) {
        return Some(name.to_owned());
    }
    let name = fmt::stem(name);
    if name.is_empty() || UNCONFIRMED_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) {
        return None;
    }
    Some(name.to_owned())
}

/// 받기 시작한 파일을 잠깐 보여줄 때가 됐는지(금방 끝나는 파일은 다 받은 뒤에만 알린다).
pub fn is_worth_showing(path: &str, elapsed: Duration) -> bool {
    elapsed >= if final_name(path).is_some() { SHOW_AFTER } else { SHOW_UNNAMED_AFTER }
}

/// 받는 중인 파일 하나(크기와 속도만 안다. 전체 크기는 브라우저만 알아서 진행률은 없다).
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadItem {
    pub path: String,
    /// 다 받은 뒤의 이름(모르면 `None`)
    pub name: Option<String>,
    pub bytes: u64,
    pub bytes_per_second: Option<f64>,
}

/// 최근 몇 초 동안 늘어난 크기로 속도를 잰다. 시각은 아무 기준에서 잰 경과 시간이면 된다.
#[derive(Clone, Debug)]
pub struct RateMeter {
    window: Duration,
    samples: VecDeque<(Duration, u64)>,
}

impl RateMeter {
    pub fn new(window: Duration) -> RateMeter {
        RateMeter { window, samples: VecDeque::new() }
    }

    pub fn add(&mut self, time: Duration, bytes: u64) {
        self.samples.push_back((time, bytes));
        while self.samples.len() > 2 && self.samples.front().is_some_and(|(first, _)| time.saturating_sub(*first) > self.window) {
            self.samples.pop_front();
        }
    }

    /// 초당 바이트. 두 번 넘게 재지 않았으면 `None`.
    pub fn bytes_per_second(&self) -> Option<f64> {
        let (&(first_time, first_bytes), &(last_time, last_bytes)) = (self.samples.front()?, self.samples.back()?);
        let seconds = last_time.saturating_sub(first_time).as_secs_f64();
        if self.samples.len() < 2 || seconds <= 0.0 {
            return None;
        }
        Some(((last_bytes as f64 - first_bytes as f64) / seconds).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_browsers() {
        assert!(is_partial(r"C:\Users\a\Downloads\setup.exe.crdownload"), "Chrome·Edge");
        assert!(is_partial("movie.mp4.PART"), "Firefox(대소문자 무시)");
        assert!(!is_partial("report.pdf"), "다 받은 파일");
        assert_eq!(final_name(r"C:\Users\a\Downloads\setup.exe.crdownload").as_deref(), Some("setup.exe"), "원래 이름");
        assert_eq!(final_name("report.pdf").as_deref(), Some("report.pdf"), "그대로");
        assert_eq!(final_name("Unconfirmed 958315.crdownload"), None, "아직 이름 모름");
        assert_eq!(final_name("확인되지 않음 958315.crdownload"), None, "한국어 Chrome");
        assert_eq!(final_name("未確認 958315.crdownload"), None, "일본어 Chrome");
        assert_eq!(final_name("未确认 958315.crdownload"), None, "중국어 Chrome");
        assert_eq!(final_name(".crdownload"), None, "이름 없음");
    }

    #[test]
    fn shows_only_downloads_that_take_a_while() {
        let shown = |path, seconds| is_worth_showing(path, Duration::from_secs(seconds));
        assert!(!shown("setup.exe.crdownload", 1), "금방 끝날 수도 있음");
        assert!(shown("setup.exe.crdownload", 2));
        assert!(!shown("Unconfirmed 958315.crdownload", 2), "이름이 정해지기를 기다림");
        assert!(shown("Unconfirmed 958315.crdownload", 5), "끝내 안 정해져도 받는 중인 것은 알림");
    }

    #[test]
    fn rate_meter_uses_recent_window() {
        let mut meter = RateMeter::new(Duration::from_secs(3));
        meter.add(Duration::ZERO, 0);
        assert_eq!(meter.bytes_per_second(), None, "한 번만 재면 모름");
        meter.add(Duration::from_secs(1), 1000);
        assert_eq!(meter.bytes_per_second(), Some(1000.0), "초당 1000");
        meter.add(Duration::from_secs(2), 2000);
        meter.add(Duration::from_secs(10), 2000);
        assert_eq!(meter.bytes_per_second(), Some(0.0), "멈추면 0");
        meter.add(Duration::from_secs(11), 1000);
        assert_eq!(meter.bytes_per_second(), Some(0.0), "줄어도 0 아래로 가지 않음");

        let mut same_time = RateMeter::new(Duration::from_secs(3));
        same_time.add(Duration::from_secs(5), 0);
        same_time.add(Duration::from_secs(5), 5000);
        assert_eq!(same_time.bytes_per_second(), None, "같은 시각뿐이면 모름");
    }
}
