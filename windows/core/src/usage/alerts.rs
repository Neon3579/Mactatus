//! 한도 알림: 주의·위험 기준을 넘으면(같은 리셋 주기에 한 번씩) 알리고, 리셋되면 알린다.

use std::collections::HashMap;

use super::format::reset_text;
use super::{ProviderId, UsageSnapshot};
use crate::fmt::round_away;
use crate::time::{HOUR, SECOND};

/// 알림 설정(설정 화면의 값).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlertSettings {
    pub enabled: bool,
    pub warn_percent: i32,
    pub critical_percent: i32,
    pub reset_alerts: bool,
}

/// 보낼 알림 하나. `id`가 같으면 같은 알림이다(같은 리셋 주기의 같은 한도).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageAlert {
    pub id: String,
    pub title: String,
    pub body: String,
}

/// 이전 값이 주의 기준 이상이었다가 10% 밑으로 떨어지면 리셋 알림을 만든다.
#[derive(Default)]
pub struct UsageAlertPlanner {
    /// 리셋 주기별로 이미 알린 가장 높은 기준
    notified_level: HashMap<String, i32>,
    last_percent: HashMap<String, f64>,
}

impl UsageAlertPlanner {
    pub fn handle(&mut self, snapshot: &UsageSnapshot, settings: AlertSettings, now: i64) -> Vec<UsageAlert> {
        if !settings.enabled {
            return Vec::new();
        }
        let mut alerts = Vec::new();
        let service = service_name(snapshot);
        for window in &snapshot.windows {
            let key = format!("{}.{}", snapshot.provider.key(), window.id);
            let previous = self.last_percent.insert(key.clone(), window.used_percent);

            // 리셋 시각(시간 단위)으로 주기를 구분한다
            let cycle = match window.resets_at {
                Some(reset) => format!("{key}@{}", reset.div_euclid(SECOND).div_euclid(HOUR / SECOND)),
                None => format!("{key}@-"),
            };
            let level = if window.used_percent >= f64::from(settings.critical_percent) {
                settings.critical_percent
            } else if window.used_percent >= f64::from(settings.warn_percent) {
                settings.warn_percent
            } else {
                0
            };
            if level > self.notified_level.get(&cycle).copied().unwrap_or(0) {
                self.notified_level.insert(cycle.clone(), level);
                let percent = round_away(window.used_percent);
                let body = match reset_text(window.resets_at, now) {
                    Some(reset) => format!("{reset}돼요."),
                    None => "남은 한도를 확인해 주세요.".to_owned(),
                };
                alerts.push(UsageAlert { id: cycle, title: format!("{service} {} 한도 {percent}%", window.title), body });
            }

            if settings.reset_alerts
                && previous.is_some_and(|previous| previous >= f64::from(settings.warn_percent))
                && window.used_percent < 10.0
            {
                alerts.push(UsageAlert {
                    id: format!("{key}.reset"),
                    title: format!("{service} {} 한도가 리셋됐어요", window.title),
                    body: "다시 쓸 수 있어요.".into(),
                });
            }
        }
        alerts
    }

    /// 보여주지 못한 한도 알림을 되돌린다: 다음 조회 때도 기준을 넘어 있으면 다시 알린다(리셋 알림은 되돌리지 않는다).
    pub fn forget(&mut self, alerts: &[UsageAlert]) {
        for alert in alerts {
            self.notified_level.remove(&alert.id);
        }
    }
}

/// 알림 제목 앞의 서비스 이름. Gemini 할당량은 실제로 읽은 곳("Antigravity" 또는 "Gemini CLI")을 붙인다
/// (Antigravity 창 이름에는 모델 이름이 이미 들어 있다: "Gemini · 주간", "Claude·GPT · 주간").
pub fn service_name(snapshot: &UsageSnapshot) -> &str {
    if snapshot.provider == ProviderId::Gemini && !snapshot.source.is_empty() { &snapshot.source } else { snapshot.provider.display_name() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::now;
    use crate::usage::UsageWindow;

    fn snapshot(provider: ProviderId, source: &str, windows: Vec<UsageWindow>) -> UsageSnapshot {
        UsageSnapshot { provider, source: source.into(), plan: None, windows, notes: vec![], fetched_at: now() }
    }

    fn titles(alerts: &[UsageAlert]) -> Vec<&str> {
        alerts.iter().map(|alert| alert.title.as_str()).collect()
    }

    #[test]
    fn alerts_once_per_level_and_cycle() {
        let mut planner = UsageAlertPlanner::default();
        let settings = AlertSettings { enabled: true, warn_percent: 80, critical_percent: 95, reset_alerts: true };
        let reset = now() + (3 * 3600 + 12 * 60 + 30) * 1000;
        let at = |percent: f64, resets_at: i64| {
            snapshot(ProviderId::Claude, "Claude", vec![UsageWindow::new("five_hour", "5시간", percent, Some(resets_at))])
        };

        assert!(planner.handle(&at(50.0, reset), settings, now()).is_empty(), "기준 아래");
        let warn = planner.handle(&at(81.5, reset), settings, now());
        assert_eq!(titles(&warn), ["Claude Code 5시간 한도 82%"]);
        assert_eq!(warn[0].body, "3시간 12분 후 리셋돼요.");
        assert!(planner.handle(&at(85.0, reset), settings, now()).is_empty(), "같은 기준은 한 번만");
        assert_eq!(titles(&planner.handle(&at(96.0, reset), settings, now())), ["Claude Code 5시간 한도 96%"]);
        assert!(planner.handle(&at(99.0, reset), settings, now()).is_empty(), "위험도 한 번만");

        // 리셋되면(값이 10% 밑으로) 리셋 알림, 새 주기에는 다시 알린다
        let next = reset + 5 * HOUR;
        assert_eq!(titles(&planner.handle(&at(2.0, next), settings, now())), ["Claude Code 5시간 한도가 리셋됐어요"]);
        assert_eq!(planner.handle(&at(90.0, next), settings, now()).len(), 1, "새 주기의 주의 알림");
    }

    #[test]
    fn undelivered_alerts_are_sent_again() {
        let mut planner = UsageAlertPlanner::default();
        let settings = AlertSettings { enabled: true, warn_percent: 80, critical_percent: 95, reset_alerts: false };
        let reset = now() + 2 * HOUR;
        let at = |percent: f64| snapshot(ProviderId::Claude, "Claude", vec![UsageWindow::new("five_hour", "5시간", percent, Some(reset))]);

        let warn = planner.handle(&at(85.0), settings, now());
        assert_eq!(warn.len(), 1);
        planner.forget(&warn);
        assert_eq!(planner.handle(&at(85.0), settings, now()), warn, "보여주지 못했으면 다음 조회 때 다시");
        assert!(planner.handle(&at(86.0), settings, now()).is_empty(), "보여준 뒤에는 한 번만");

        // 위험 알림을 못 보여줬어도 다음에는 위험으로 다시 알린다
        let critical = planner.handle(&at(96.0), settings, now());
        planner.forget(&critical);
        assert_eq!(planner.handle(&at(96.0), settings, now()), critical);
    }

    #[test]
    fn alerts_can_be_turned_off() {
        let mut planner = UsageAlertPlanner::default();
        let snapshot = snapshot(ProviderId::Codex, "Codex", vec![UsageWindow::new("w", "주간", 99.0, None)]);
        let off = AlertSettings { enabled: false, warn_percent: 80, critical_percent: 95, reset_alerts: true };
        assert!(planner.handle(&snapshot, off, now()).is_empty());
        let on = AlertSettings { enabled: true, reset_alerts: false, ..off };
        let alerts = planner.handle(&snapshot, on, now());
        assert_eq!(alerts.iter().map(|a| a.body.as_str()).collect::<Vec<_>>(), ["남은 한도를 확인해 주세요."]);
    }

    #[test]
    fn antigravity_alerts_name_the_source() {
        // Antigravity 창 이름에는 모델 이름이 이미 들어 있다("Gemini Gemini · 주간"처럼 겹치지 않게)
        let mut planner = UsageAlertPlanner::default();
        let snapshot = snapshot(
            ProviderId::Gemini,
            "Antigravity",
            vec![UsageWindow::new("g", "Gemini · 주간", 93.0, None), UsageWindow::new("c", "Claude·GPT · 주간", 96.0, None)],
        );
        let settings = AlertSettings { enabled: true, warn_percent: 80, critical_percent: 95, reset_alerts: false };
        let alerts = planner.handle(&snapshot, settings, now());
        assert_eq!(titles(&alerts), ["Antigravity Gemini · 주간 한도 93%", "Antigravity Claude·GPT · 주간 한도 96%"]);
        let cli = self::snapshot(ProviderId::Gemini, "Gemini CLI", vec![UsageWindow::new("p", "gemini-2.5-pro", 90.0, None)]);
        assert_eq!(service_name(&cli), "Gemini CLI", "Gemini CLI에서 읽었으면 그 이름");
    }
}
