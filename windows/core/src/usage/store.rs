//! 서비스별 사용량 상태. 조회는 앱의 작업 스레드가 하고, 여기서는 언제 물을지와 결과 반영만 정한다.
//! UI 스레드에서만 쓴다.

use super::{IssueKind, ProviderId, ProviderState, UsageResult, UsageWindow};

#[derive(Default)]
pub struct UsageStore {
    states: [ProviderState; 3],
    consecutive_failures: [u32; 3],
    /// 이번 조회에서 아직 결과가 오지 않은 서비스
    pending: Vec<ProviderId>,
    last_refresh: Option<i64>,
}

impl UsageStore {
    pub fn state(&self, id: ProviderId) -> &ProviderState {
        &self.states[id.index()]
    }

    pub fn is_refreshing(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn last_refresh(&self) -> Option<i64> {
        self.last_refresh
    }

    /// 화면에 보여줄 서비스(켜져 있고, 설치·로그인이 안 된 것은 뺀다). 아직 조회 전이면 보여준다.
    pub fn visible_providers(&self, is_enabled: impl Fn(ProviderId) -> bool) -> Vec<ProviderId> {
        ProviderId::ALL
            .into_iter()
            .filter(|id| is_enabled(*id))
            .filter(|id| {
                let state = self.state(*id);
                state.snapshot.is_some() || state.issue.as_ref().is_none_or(|issue| issue.kind != IssueKind::NotConfigured)
            })
            .collect()
    }

    /// 알림 영역 아이콘·미니 표시에 쓸 가장 빠듯한 한도.
    pub fn headline(&self, is_enabled: impl Fn(ProviderId) -> bool) -> Option<(ProviderId, &UsageWindow)> {
        let mut best: Option<(ProviderId, &UsageWindow)> = None;
        for id in self.visible_providers(is_enabled) {
            let Some(window) = self.state(id).snapshot.as_ref().and_then(|snapshot| snapshot.most_constrained()) else { continue };
            if best.is_none_or(|(_, current)| window.used_percent > current.used_percent) {
                best = Some((id, window));
            }
        }
        best
    }

    /// 조회를 시작한다: 켜져 있고 물을 때가 된 서비스를 돌려준다(앱이 이것들을 조회한 뒤 [`finish`](Self::finish)를 부른다).
    /// 이미 조회 중이면 빈 목록. `force`면(사용자가 새로고침을 누름) 실패 뒤 늘려 둔 간격도 무시한다.
    pub fn begin_refresh(&mut self, now: i64, interval_ms: i64, force: bool, is_enabled: impl Fn(ProviderId) -> bool) -> Vec<ProviderId> {
        if self.is_refreshing() {
            return Vec::new();
        }
        let targets: Vec<ProviderId> =
            ProviderId::ALL.into_iter().filter(|id| is_enabled(*id) && (force || self.is_due(*id, now, interval_ms))).collect();
        for id in &targets {
            self.states[id.index()].is_loading = true;
        }
        if targets.is_empty() {
            self.last_refresh = Some(now);
        }
        self.pending = targets.clone();
        targets
    }

    /// 한 서비스의 결과. 성공하면 마지막 결과를 바꾸고, 실패하면 이유만 바꾼다(마지막 성공 값은 남긴다).
    pub fn finish(&mut self, id: ProviderId, result: UsageResult, now: i64) {
        let index = id.index();
        let state = &mut self.states[index];
        state.is_loading = false;
        state.last_attempt = Some(now);
        match result {
            Ok(snapshot) => {
                state.snapshot = Some(snapshot);
                state.issue = None;
                self.consecutive_failures[index] = 0;
            }
            Err(issue) => {
                if issue.kind != IssueKind::Network {
                    self.consecutive_failures[index] += 1;
                }
                crate::log::error("usage", &format!("{} 조회 실패: {}", id.key(), issue.message));
                state.issue = Some(issue);
            }
        }
        self.pending.retain(|pending| *pending != id);
        if self.pending.is_empty() {
            self.last_refresh = Some(now);
        }
    }

    /// 네트워크가 아닌 실패가 이어지면 조회 간격을 늘린다(2번째부터 최대 4배).
    fn is_due(&self, id: ProviderId, now: i64, interval_ms: i64) -> bool {
        let failures = self.consecutive_failures[id.index()];
        let Some(last) = self.state(id).last_attempt.filter(|_| failures > 0) else { return true };
        let multiplier = 1i64 << failures.min(2);
        (now - last) as f64 >= (interval_ms * multiplier) as f64 * 0.9
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::now;
    use crate::usage::{UsageIssue, UsageSnapshot};

    const INTERVAL: i64 = 3 * 60_000;

    fn snapshot(id: ProviderId, percents: &[f64]) -> UsageSnapshot {
        UsageSnapshot {
            provider: id,
            source: id.display_name().into(),
            plan: None,
            windows: percents.iter().enumerate().map(|(i, p)| UsageWindow::new(format!("w{i}"), format!("창{i}").as_str(), *p, None)).collect(),
            notes: vec![],
            fetched_at: now(),
        }
    }

    #[test]
    fn visible_providers_and_headline() {
        let mut store = UsageStore::default();
        let enabled = |id: ProviderId| id != ProviderId::Gemini;
        // 조회 전에는 켜진 서비스를 모두 보여준다
        assert_eq!(store.visible_providers(enabled), [ProviderId::Claude, ProviderId::Codex]);
        let targets = store.begin_refresh(now(), INTERVAL, false, enabled);
        assert_eq!(targets, [ProviderId::Claude, ProviderId::Codex], "꺼 둔 Gemini는 조회하지 않음");
        assert!(store.is_refreshing());
        assert!(store.state(ProviderId::Claude).is_loading);
        store.finish(ProviderId::Claude, Ok(snapshot(ProviderId::Claude, &[20.0, 55.0])), now());
        assert!(store.is_refreshing(), "Codex를 기다림");
        store.finish(ProviderId::Codex, Err(UsageIssue::not_configured("로그인 안 됨")), now());

        // 로그인이 안 된 Codex는 빠진다
        assert_eq!(store.visible_providers(enabled), [ProviderId::Claude]);
        let (provider, window) = store.headline(enabled).unwrap();
        assert_eq!(provider, ProviderId::Claude);
        assert_eq!(window.used_percent, 55.0);
        assert_eq!(store.last_refresh(), Some(now()));
        assert!(!store.is_refreshing(), "조회 끝남");
        assert!(!store.state(ProviderId::Claude).is_loading);
    }

    #[test]
    fn failures_keep_last_snapshot_and_back_off() {
        let mut store = UsageStore::default();
        let mut clock = now();
        let refresh = |store: &mut UsageStore, result: fn() -> UsageResult, force: bool, clock: i64| {
            let targets = store.begin_refresh(clock, INTERVAL, force, |id| id == ProviderId::Claude);
            for id in &targets {
                store.finish(*id, result(), clock);
            }
            targets.len()
        };
        assert_eq!(refresh(&mut store, || Ok(snapshot(ProviderId::Claude, &[40.0])), false, clock), 1);
        clock += INTERVAL;
        assert_eq!(refresh(&mut store, || Err(UsageIssue::failed("형식이 바뀜")), false, clock), 1, "실패 1번");
        let state = store.state(ProviderId::Claude);
        assert_eq!(state.snapshot.as_ref().unwrap().windows[0].used_percent, 40.0, "마지막 성공 값 유지");
        assert_eq!(state.issue.as_ref().map(|issue| issue.kind), Some(IssueKind::Failed));

        // 실패 뒤에는 간격이 늘어나 바로 다시 묻지 않는다(2배)
        clock += INTERVAL;
        assert_eq!(refresh(&mut store, || Err(UsageIssue::failed("형식이 바뀜")), false, clock), 0, "기다리는 동안 조회 안 함");
        // 사용자가 새로고침을 누르면 바로 묻는다
        assert_eq!(refresh(&mut store, || Err(UsageIssue::failed("형식이 바뀜")), true, clock), 1, "강제 새로고침");
        clock += 3 * INTERVAL;
        assert_eq!(refresh(&mut store, || Err(UsageIssue::failed("형식이 바뀜")), false, clock), 0, "두 번 넘게 실패하면 4배");
        clock += INTERVAL;
        assert_eq!(refresh(&mut store, || Ok(snapshot(ProviderId::Claude, &[10.0])), false, clock), 1);
        clock += INTERVAL;
        assert_eq!(refresh(&mut store, || Ok(snapshot(ProviderId::Claude, &[10.0])), false, clock), 1, "성공하면 원래 간격");
    }

    #[test]
    fn network_failures_do_not_back_off() {
        let mut store = UsageStore::default();
        let only_codex = |id| id == ProviderId::Codex;
        for _ in 0..2 {
            let targets = store.begin_refresh(now(), INTERVAL, false, only_codex);
            assert_eq!(targets, [ProviderId::Codex], "네트워크 오류는 다음 주기에 다시 묻는다");
            store.finish(ProviderId::Codex, Err(UsageIssue::network("인터넷에 연결돼 있지 않아요.")), now());
        }
    }

    #[test]
    fn nothing_to_refresh_finishes_at_once() {
        let mut store = UsageStore::default();
        assert!(store.begin_refresh(now(), INTERVAL, false, |_| false).is_empty());
        assert!(!store.is_refreshing());
        assert_eq!(store.last_refresh(), Some(now()));
    }
}
