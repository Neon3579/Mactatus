//! AI 사용량: 서비스별 한도 모델과 응답 파서. 요청(WinHTTP·명령 실행)은 앱이 하고, 여기서는 읽기만 한다.

pub mod alerts;
pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod format;
pub mod gemini;
pub mod local_usage;
pub mod net;
pub mod store;

use crate::i18n::Message;
use crate::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderId {
    Claude,
    Codex,
    Gemini,
}

impl ProviderId {
    pub const ALL: [ProviderId; 3] = [ProviderId::Claude, ProviderId::Codex, ProviderId::Gemini];

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderId::Claude => "Claude Code",
            ProviderId::Codex => "Codex",
            // Gemini CLI·Antigravity 할당량(Antigravity에서 읽는 일이 대부분이라 그 이름으로 보여준다)
            ProviderId::Gemini => "Antigravity",
        }
    }

    /// 설정·알림 키에 쓰는 이름.
    pub fn key(self) -> &'static str {
        match self {
            ProviderId::Claude => "claude",
            ProviderId::Codex => "codex",
            ProviderId::Gemini => "gemini",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// 한도 창 이름의 한 조각. 글자는 보여줄 때 만들어서 언어를 바꾸면 함께 바뀐다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitlePart {
    /// 번역하지 않는 이름(모델 이름 등)
    Name(String),
    Hours(i64),
    Days(i64),
    Weekly,
    /// 길이를 모르는 한도
    Limit,
    /// 이름을 모르는 모델
    Model,
}

impl std::fmt::Display for TitlePart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TitlePart::Name(name) => f.write_str(name),
            TitlePart::Hours(hours) => f.write_str(&t!("{hours}시간" @ "한도 길이", hours)),
            TitlePart::Days(1) => f.write_str(t!("하루")),
            TitlePart::Days(days) => f.write_str(&t!("{days}일" @ "한도 길이", days)),
            TitlePart::Weekly => f.write_str(t!("주간")),
            TitlePart::Limit => f.write_str(t!("한도")),
            TitlePart::Model => f.write_str(t!("모델")),
        }
    }
}

/// 한도 창의 이름: 길이와 모델 이름("주간 · Opus", "Gemini · 5시간").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowTitle(Vec<TitlePart>);

impl WindowTitle {
    pub fn parts(&self) -> &[TitlePart] {
        &self.0
    }
}

impl std::fmt::Display for WindowTitle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, part) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(" · ")?;
            }
            std::fmt::Display::fmt(part, f)?;
        }
        Ok(())
    }
}

impl From<TitlePart> for WindowTitle {
    fn from(part: TitlePart) -> WindowTitle {
        WindowTitle(vec![part])
    }
}

impl From<[TitlePart; 2]> for WindowTitle {
    fn from(parts: [TitlePart; 2]) -> WindowTitle {
        WindowTitle(parts.into())
    }
}

impl From<&str> for WindowTitle {
    fn from(name: &str) -> WindowTitle {
        TitlePart::Name(name.to_owned()).into()
    }
}

/// 한도 창 하나(예: 5시간 세션, 주간). 사용한 비율은 0~100으로 자른다.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageWindow {
    pub id: String,
    pub title: WindowTitle,
    pub used_percent: f64,
    /// 리셋 시각(UTC 밀리초)
    pub resets_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitPeriod {
    FiveHours,
    Weekly,
}

impl UsageWindow {
    // 공급자마다 ID가 다르고 Codex의 primary도 기간이 바뀔 수 있다.
    // 파서가 표준화한 기간만 사용한다(모델 이름은 앞이나 뒤에 붙는다).
    pub fn period(&self) -> Option<LimitPeriod> {
        self.title.parts().iter().find_map(|part| match part {
            TitlePart::Hours(5) => Some(LimitPeriod::FiveHours),
            TitlePart::Weekly => Some(LimitPeriod::Weekly),
            _ => None,
        })
    }

    pub fn new(id: impl Into<String>, title: impl Into<WindowTitle>, used_percent: f64, resets_at: Option<i64>) -> UsageWindow {
        let used_percent = if used_percent.is_nan() { 0.0 } else { used_percent.clamp(0.0, 100.0) };
        UsageWindow { id: id.into(), title: title.into(), used_percent, resets_at }
    }
}

/// 한 서비스의 사용량 조회 결과. `source`는 실제로 읽은 곳(예: "Antigravity").
#[derive(Clone, Debug, PartialEq)]
pub struct UsageSnapshot {
    pub provider: ProviderId,
    pub source: String,
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub notes: Vec<Message>,
    pub fetched_at: i64,
}

impl UsageSnapshot {
    /// 가장 많이 쓴 한도 창(같으면 앞의 것).
    pub fn most_constrained(&self) -> Option<&UsageWindow> {
        self.most_constrained_in(None)
    }

    pub fn most_constrained_in(&self, period: Option<LimitPeriod>) -> Option<&UsageWindow> {
        self.windows.iter().filter(|w| period.is_none_or(|p| w.period() == Some(p)))
            .fold(None, |best: Option<&UsageWindow>, window| match best {
                Some(current) if window.used_percent <= current.used_percent => Some(current),
                _ => Some(window),
            })
    }

    pub fn adding_notes(mut self, notes: impl IntoIterator<Item = Message>) -> UsageSnapshot {
        self.notes.extend(notes);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueKind {
    /// 설치·로그인이 안 됨: 사용자가 이 서비스를 안 쓸 가능성이 큼
    NotConfigured,
    /// 사용자가 무언가 하면 풀림(예: 앱 켜기)
    NeedsAction,
    /// 지원이 끝난 경로
    Unsupported,
    /// 네트워크 연결·시간 초과(다음 조회 때 저절로 풀릴 가능성이 큼)
    Network,
    /// 그 밖의 실패(응답 형식이 바뀜 등)
    Failed,
}

/// 조회가 안 될 때 화면에 보여줄 이유. 메시지에 토큰 같은 비밀 값을 넣지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageIssue {
    pub kind: IssueKind,
    pub message: Message,
}

impl UsageIssue {
    pub fn new(kind: IssueKind, message: impl Into<Message>) -> UsageIssue {
        UsageIssue { kind, message: message.into() }
    }

    pub fn failed(message: impl Into<Message>) -> UsageIssue {
        UsageIssue::new(IssueKind::Failed, message)
    }

    pub fn network(message: impl Into<Message>) -> UsageIssue {
        UsageIssue::new(IssueKind::Network, message)
    }

    pub fn needs_action(message: impl Into<Message>) -> UsageIssue {
        UsageIssue::new(IssueKind::NeedsAction, message)
    }

    pub fn not_configured(message: impl Into<Message>) -> UsageIssue {
        UsageIssue::new(IssueKind::NotConfigured, message)
    }

    pub fn unsupported(message: impl Into<Message>) -> UsageIssue {
        UsageIssue::new(IssueKind::Unsupported, message)
    }
}

impl std::fmt::Display for UsageIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.message, f)
    }
}

impl std::error::Error for UsageIssue {}

pub type UsageResult = Result<UsageSnapshot, UsageIssue>;

/// 화면이 쓰는 서비스별 상태.
#[derive(Clone, Debug, Default)]
pub struct ProviderState {
    /// 마지막으로 성공한 결과(실패해도 남겨 둔다)
    pub snapshot: Option<UsageSnapshot>,
    pub issue: Option<UsageIssue>,
    pub is_loading: bool,
    pub last_attempt: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, with_lang};

    #[test]
    fn window_clamps_percent() {
        assert_eq!(UsageWindow::new("a", "a", 130.0, None).used_percent, 100.0);
        assert_eq!(UsageWindow::new("a", "a", f64::NAN, None).used_percent, 0.0);
        assert_eq!(UsageWindow::new("a", "a", -3.0, None).used_percent, 0.0);
    }

    #[test]
    fn titles_follow_the_language() {
        let weekly = UsageWindow::new("w", [TitlePart::Weekly, TitlePart::Name("Opus".into())], 0.0, None);
        let session = UsageWindow::new("s", [TitlePart::Name("Gemini".into()), TitlePart::Hours(5)], 0.0, None);
        let month = UsageWindow::new("m", TitlePart::Days(30), 0.0, None);
        let titles = |lang| with_lang(lang, || [&weekly, &session, &month].map(|window| window.title.to_string()));
        assert_eq!(titles(Lang::Ko), ["주간 · Opus", "Gemini · 5시간", "30일"]);
        assert_eq!(titles(Lang::En), ["Weekly · Opus", "Gemini · 5-hour", "30-day"]);
        // 언어가 달라도 같은 기간으로 센다
        with_lang(Lang::En, || {
            assert_eq!(weekly.period(), Some(LimitPeriod::Weekly));
            assert_eq!(session.period(), Some(LimitPeriod::FiveHours));
            assert_eq!(month.period(), None);
        });
    }

    #[test]
    fn most_constrained_prefers_first_on_ties() {
        let snapshot = UsageSnapshot {
            provider: ProviderId::Codex,
            source: "Codex".into(),
            plan: None,
            windows: vec![UsageWindow::new("a", "a", 40.0, None), UsageWindow::new("b", "b", 70.0, None), UsageWindow::new("c", "c", 70.0, None)],
            notes: vec![],
            fetched_at: 0,
        };
        assert_eq!(snapshot.most_constrained().map(|w| w.id.as_str()), Some("b"));
    }
}
