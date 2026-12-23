//! 비공식: Claude Code 사용량 API(`api.anthropic.com/api/oauth/usage`) 응답과 `claude -p /usage` 출력.
//! macOS 27.0.1 · Claude Code 2.1.294에서 확인한 형식을 그대로 쓴다.

use super::format::{parse_date, plan_name};
use super::{ProviderId, TitlePart, UsageIssue, UsageSnapshot, UsageWindow, WindowTitle};
use crate::json::Json;
use crate::msg;
use crate::time::{Civil, DAY, Zone, from_local, to_local};

/// 창 이름, 길이, 모델
const LEGACY_WINDOWS: [(&str, TitlePart, Option<&str>); 4] = [
    ("five_hour", TitlePart::Hours(5), None),
    ("seven_day", TitlePart::Weekly, None),
    ("seven_day_opus", TitlePart::Weekly, Some("Opus")),
    ("seven_day_sonnet", TitlePart::Weekly, Some("Sonnet")),
];

/// "주간" 또는 "주간 · Opus".
fn title(length: TitlePart, model: Option<&str>) -> WindowTitle {
    match model.filter(|model| !model.is_empty()) {
        Some(model) => [length, TitlePart::Name(model.to_owned())].into(),
        None => length.into(),
    }
}

/// 사용량 API 응답 → 스냅숏. `limits[]`가 있으면 그것을, 없으면 `five_hour`/`seven_day`를 쓴다.
pub fn snapshot(data: &[u8], plan: Option<&str>, now: i64) -> Result<UsageSnapshot, UsageIssue> {
    let root = Json::parse_object(data).ok_or_else(|| UsageIssue::failed(msg!("Claude 응답을 읽지 못했어요.")))?;
    let mut windows = Vec::new();

    match root["limits"].as_array() {
        Some(limits) if !limits.is_empty() => {
            for limit in root["limits"].objects() {
                let Some(percent) = limit["percent"].f64() else { continue };
                let kind = limit["kind"].str().unwrap_or("limit");
                let scope = limit["scope"].str();
                let length = match limit["group"].str() {
                    Some("session") => TitlePart::Hours(5),
                    Some("weekly") => TitlePart::Weekly,
                    _ => TitlePart::Name(kind.to_owned()),
                };
                let id = match scope {
                    Some(scope) => format!("{kind}.{scope}"),
                    None => kind.to_owned(),
                };
                windows.push(UsageWindow::new(id, title(length, scope), percent, limit["resets_at"].str().and_then(parse_date)));
            }
        }
        _ => {
            for (key, length, model) in LEGACY_WINDOWS {
                let window = &root[key];
                let Some(used) = window["utilization"].f64().filter(|_| window.is_object()) else { continue };
                windows.push(UsageWindow::new(key, title(length, model), used, window["resets_at"].str().and_then(parse_date)));
            }
        }
    }
    if windows.is_empty() {
        return Err(UsageIssue::failed(msg!("Claude 응답에 한도 정보가 없어요.")));
    }

    let mut notes = Vec::new();
    let parts: Vec<String> = root
        .path(&["seven_day_breakdown", "rows"])
        .objects()
        .filter_map(|row| {
            let name = row["display_name"].str()?;
            let percent = row["percent"].f64().filter(|percent| *percent > 0.0)?;
            Some(format!("{name} {}%", percent.trunc() as i64))
        })
        .collect();
    if !parts.is_empty() {
        notes.push(msg!("주간 사용 비중: {parts}", parts = parts.join(" · ")));
    }
    Ok(UsageSnapshot {
        provider: ProviderId::Claude,
        source: "Claude Code".into(),
        plan: plan.map(str::to_owned),
        windows,
        notes,
        fetched_at: now,
    })
}

/// 시간대 이름(IANA)을 찾는 곳. 앱은 Windows의 ICU로 찾는다.
pub trait ZoneLookup {
    /// 이 PC의 시간대.
    fn local(&self) -> &dyn Zone;
    /// "Asia/Seoul" 같은 이름. 모르면 `None`(그때는 이 PC의 시간대로 본다).
    fn find(&self, name: &str) -> Option<Box<dyn Zone + '_>>;
}

/// `claude -p /usage` 텍스트 → 스냅숏.
/// 예: "Current session: 46% used · resets Oct 15 at 2pm (Asia/Seoul)"
pub fn snapshot_from_cli_text(text: &str, plan: Option<&str>, now: i64, zones: &dyn ZoneLookup) -> Result<UsageSnapshot, UsageIssue> {
    let mut windows = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("Current ") {
        let start = from + found;
        let Some(limit) = match_cli_limit(&text[start..]) else {
            from = start + 1;
            continue;
        };
        from = start + limit.length;
        let Ok(percent) = limit.percent.parse::<f64>() else { continue };
        let scope = limit.scope.filter(|scope| *scope != "all models");
        let length = if limit.kind == "session" { TitlePart::Hours(5) } else { TitlePart::Weekly };
        let reset = limit.reset.and_then(|raw| parse_cli_reset(raw, now, zones));
        windows.push(UsageWindow::new(format!("cli.{}.{}", limit.kind, scope.unwrap_or("all")), title(length, scope), percent, reset));
    }
    if windows.is_empty() {
        return Err(UsageIssue::failed(msg!("claude /usage 출력에서 한도를 찾지 못했어요.")));
    }
    Ok(UsageSnapshot {
        provider: ProviderId::Claude,
        source: "Claude Code".into(),
        plan: plan.map(str::to_owned),
        windows,
        notes: vec![msg!("claude /usage 기준")],
        fetched_at: now,
    })
}

struct CliLimit<'a> {
    kind: &'a str,
    scope: Option<&'a str>,
    percent: &'a str,
    reset: Option<&'a str>,
    length: usize,
}

/// `Current (session|week)(?: \(([^)]*)\))?:\s*([\d.]+)% used(?:\s*·\s*resets ([^\r\n]+))?`
fn match_cli_limit(text: &str) -> Option<CliLimit<'_>> {
    let rest = text.strip_prefix("Current ")?;
    let kind = ["session", "week"].into_iter().find(|kind| rest.starts_with(kind))?;
    let mut rest = &rest[kind.len()..];
    let mut scope = None;
    if let Some(inner) = rest.strip_prefix(" (")
        && let Some(close) = inner.find(')')
    {
        scope = Some(&inner[..close]);
        rest = &inner[close + 1..];
    }
    let rest = rest.strip_prefix(':')?.trim_start();
    let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    if digits == 0 {
        return None;
    }
    let percent = &rest[..digits];
    let mut rest = rest[digits..].strip_prefix("% used")?;
    let mut reset = None;
    if let Some(after_dot) = rest.trim_start().strip_prefix('·')
        && let Some(value) = after_dot.trim_start().strip_prefix("resets ")
    {
        let end = value.find(['\r', '\n']).unwrap_or(value.len());
        if end > 0 {
            reset = Some(&value[..end]);
            rest = &value[end..];
        }
    }
    Some(CliLimit { kind, scope, percent, reset, length: text.len() - rest.len() })
}

/// "Oct 15 at 2pm (Asia/Seoul)", "Oct 20 at 3:30pm (Asia/Seoul)", "2pm (Asia/Seoul)" → UTC 밀리초.
pub fn parse_cli_reset(raw: &str, now: i64, zones: &dyn ZoneLookup) -> Option<i64> {
    let mut text = raw.trim();
    let mut found = None;
    if let (Some(open), Some(close)) = (text.rfind('('), text.rfind(')'))
        && close > open
    {
        found = zones.find(&text[open + 1..close]);
        text = text[..open].trim();
    }
    let zone: &dyn Zone = found.as_deref().unwrap_or(zones.local());
    let local_now = Civil::from_ms(to_local(zone, now));

    if let Some((month, day, clock)) = match_date_and_time(text) {
        let (hour, minute) = clock.unwrap_or((0, 0));
        let result = wall_time(local_now.year, month, day, hour, minute, zone)?;
        if result < now - DAY {
            return Some(wall_time(local_now.year + 1, month, day, hour, minute, zone).unwrap_or(result));
        }
        return Some(result);
    }
    if let Some((hour, minute)) = match_clock(text).filter(|(_, rest)| rest.is_empty()).map(|(clock, _)| clock) {
        let result = wall_time(local_now.year, local_now.month, local_now.day, hour, minute, zone)?;
        return Some(if result < now { result + DAY } else { result });
    }
    None
}

fn wall_time(year: i64, month: u32, day: u32, hour: u32, minute: u32, zone: &dyn Zone) -> Option<i64> {
    let civil = Civil { year, month, day, hour, minute, second: 0, millisecond: 0 };
    Some(from_local(zone, civil.to_ms()?))
}

type MonthDayTime = (u32, u32, Option<(u32, u32)>);

/// `^[A-Za-z]{3,}\.?\s+\d{1,2}(?:,?\s+(?:at\s+)?<clock>)?$` → (월, 일, 시각)
fn match_date_and_time(text: &str) -> Option<MonthDayTime> {
    let letters = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    if letters < 3 {
        return None;
    }
    let month = month_number(&text[..letters])?;
    let mut rest = &text[letters..];
    rest = rest.strip_prefix('.').unwrap_or(rest);
    let spaced = rest.trim_start();
    if spaced.len() == rest.len() {
        return None;
    }
    let (day, rest) = take_number(spaced, 2)?;
    if rest.is_empty() {
        return Some((month, day, None));
    }
    let after_comma = rest.strip_prefix(',').unwrap_or(rest);
    let spaced = after_comma.trim_start();
    if spaced.len() == after_comma.len() {
        return None;
    }
    let mut clock_text = spaced;
    if let Some(after_at) = strip_prefix_ignore_case(spaced, "at") {
        let trimmed = after_at.trim_start();
        if trimmed.len() < after_at.len() {
            clock_text = trimmed;
        }
    }
    let (clock, rest) = match_clock(clock_text)?;
    rest.is_empty().then_some((month, day, Some(clock)))
}

/// `\d{1,2}(?::\d{2})?\s*(am|pm)` → ((시, 분), 남은 글자)
fn match_clock(text: &str) -> Option<((u32, u32), &str)> {
    let (hour, mut rest) = take_number(text, 2)?;
    let mut minute = 0;
    if let Some(after_colon) = rest.strip_prefix(':') {
        let digits = after_colon.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 2 {
            minute = after_colon[..2].parse().ok()?;
            rest = &after_colon[2..];
        }
    }
    let rest = rest.trim_start();
    let (pm, rest) = if let Some(rest) = strip_prefix_ignore_case(rest, "pm") {
        (true, rest)
    } else {
        (false, strip_prefix_ignore_case(rest, "am")?)
    };
    let hour = hour % 12 + if pm { 12 } else { 0 };
    Some(((hour, minute), rest))
}

/// 앞의 숫자 1~`max`자리(그 뒤에 숫자가 더 이어지면 실패).
fn take_number(text: &str, max: usize) -> Option<(u32, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > max {
        return None;
    }
    Some((text[..digits].parse().ok()?, &text[digits..]))
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

fn month_number(name: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let prefix = name.get(..3)?.to_ascii_lowercase();
    MONTHS.iter().position(|month| *month == prefix).map(|index| index as u32 + 1)
}

/// Claude Code 로그인 정보. 토큰은 메모리에서만 쓰고 `Debug`에 넣지 않는다.
#[derive(Clone)]
pub struct ClaudeOAuth {
    pub access_token: String,
    /// 만료 시각(UTC 밀리초)
    pub expires_at: i64,
    pub plan: Option<String>,
}

impl ClaudeOAuth {
    /// 만료까지 1분이 안 남았으면 만료로 본다.
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at - now < 60_000
    }
}

impl std::fmt::Debug for ClaudeOAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClaudeOAuth(expires {})", crate::time::format_iso_utc(self.expires_at))
    }
}

/// `.credentials.json`의 `claudeAiOauth`(읽기만 한다).
pub fn parse_credentials(data: &[u8]) -> Option<ClaudeOAuth> {
    let root = Json::parse_object(data)?;
    let oauth = &root["claudeAiOauth"];
    let token = oauth["accessToken"].str().filter(|token| !token.is_empty())?;
    let expires = oauth["expiresAt"].f64().filter(|_| oauth.is_object())?;
    Some(ClaudeOAuth {
        access_token: token.to_owned(),
        expires_at: expires as i64,
        plan: plan_name(oauth["subscriptionType"].str()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{date, fixture, fixture_text, now};
    use crate::time::FixedZone;

    /// 테스트용 시간대: 이 PC는 UTC, "Asia/Seoul"만 안다.
    struct TestZones;

    impl ZoneLookup for TestZones {
        fn local(&self) -> &dyn Zone {
            &FixedZone(0)
        }

        fn find(&self, name: &str) -> Option<Box<dyn Zone + '_>> {
            (name == "Asia/Seoul").then(|| Box::new(FixedZone(9 * 60)) as Box<dyn Zone>)
        }
    }

    fn titles(snapshot: &UsageSnapshot) -> Vec<String> {
        snapshot.windows.iter().map(|w| w.title.to_string()).collect()
    }

    fn percents(snapshot: &UsageSnapshot) -> Vec<f64> {
        snapshot.windows.iter().map(|w| w.used_percent).collect()
    }

    #[test]
    fn limits_array() {
        let snapshot = super::snapshot(&fixture("claude_usage.json"), Some("Pro"), now()).unwrap();
        assert_eq!(titles(&snapshot), ["5시간", "주간"]);
        assert_eq!(percents(&snapshot), [21.0, 4.0]);
        let reset = snapshot.windows[0].resets_at.unwrap();
        assert!((reset - date("2026-10-15T05:00:00Z")).abs() < 1000, "리셋 시각");
        assert_eq!(snapshot.notes, [msg!("주간 사용 비중: {parts}", parts = "Claude Code 79% · Cowork 21%")]);
        assert_eq!(snapshot.most_constrained().map(|w| w.title.to_string()).as_deref(), Some("5시간"));
        assert_eq!(snapshot.plan.as_deref(), Some("Pro"));
    }

    #[test]
    fn legacy_fields_when_no_limits() {
        let snapshot = super::snapshot(&fixture("claude_usage_legacy.json"), None, now()).unwrap();
        assert_eq!(titles(&snapshot), ["5시간", "주간", "주간 · Opus"]);
        assert_eq!(percents(&snapshot), [63.5, 12.0, 30.0]);
        assert_eq!(snapshot.windows[2].resets_at, None);
    }

    #[test]
    fn cli_text() {
        let snapshot = snapshot_from_cli_text(&fixture_text("claude_cli_usage.txt"), Some("Pro"), now(), &TestZones).unwrap();
        assert_eq!(titles(&snapshot), ["5시간", "주간"]);
        assert_eq!(percents(&snapshot), [46.0, 8.0]);
        // Oct 15 2pm Asia/Seoul = 05:00 UTC
        assert_eq!(snapshot.windows[0].resets_at, Some(date("2026-10-15T05:00:00Z")));
        assert_eq!(snapshot.windows[1].resets_at, Some(date("2026-10-20T06:00:00Z")));
        assert_eq!(snapshot.windows[1].id, "cli.week.all");
    }

    #[test]
    fn cli_text_with_windows_line_endings() {
        let text = fixture_text("claude_cli_usage.txt").replace("\r\n", "\n").replace('\n', "\r\n");
        let snapshot = snapshot_from_cli_text(&text, None, now(), &TestZones).unwrap();
        assert_eq!(snapshot.windows[0].resets_at, Some(date("2026-10-15T05:00:00Z")));
    }

    #[test]
    fn cli_reset_forms() {
        let now = now(); // 서울 10시
        let reset = |text: &str| parse_cli_reset(text, now, &TestZones);
        assert_eq!(reset("Oct 20 at 3:30pm (Asia/Seoul)"), Some(date("2026-10-20T06:30:00Z")));
        assert_eq!(reset("2pm (Asia/Seoul)"), Some(date("2026-10-15T05:00:00Z")), "오늘 오후 2시");
        assert_eq!(reset("9am (Asia/Seoul)"), Some(date("2026-10-16T00:00:00Z")), "지났으면 내일");
        assert_eq!(reset("Jan 2, 9am (Asia/Seoul)"), Some(date("2027-01-02T00:00:00Z")), "지난 날짜면 내년");
        assert_eq!(reset("Oct 15 (Asia/Seoul)"), Some(date("2026-10-14T15:00:00Z")), "시각 없음");
        assert_eq!(reset("Oct 15 at 2pm (Mars/Base)"), Some(date("2026-10-15T14:00:00Z")), "모르는 시간대는 이 PC 기준");
        assert_eq!(reset("Feb 30 at 2pm"), None, "없는 날짜");
        assert_eq!(reset("soon"), None);
        assert_eq!(reset("Oct 155"), None);
    }

    #[test]
    fn empty_response_fails() {
        assert!(super::snapshot(b"{}", None, now()).is_err());
        assert!(super::snapshot(b"not json", None, now()).is_err());
        assert!(snapshot_from_cli_text("nothing", None, now(), &TestZones).is_err());
    }

    #[test]
    fn credentials_file() {
        // 지어낸 값
        let oauth = parse_credentials(
            br#"{"claudeAiOauth": {"accessToken": "sk-test", "refreshToken": "r", "expiresAt": 1794616475000, "subscriptionType": "max"}}"#,
        )
        .unwrap();
        assert_eq!(oauth.plan.as_deref(), Some("Max"));
        assert_eq!(oauth.expires_at, 1_794_616_475_000);
        assert!(!format!("{oauth:?}").contains("sk-test"), "Debug에 토큰이 없음");
        assert!(parse_credentials(br#"{"claudeAiOauth": {"expiresAt": 1}}"#).is_none());
        assert!(oauth.is_expired(1_794_616_475_000 - 30_000));
        assert!(!oauth.is_expired(1_794_616_475_000 - 120_000));
    }
}
