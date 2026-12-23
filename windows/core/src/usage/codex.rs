//! 비공식: ChatGPT 백엔드 사용량 API(`chatgpt.com/backend-api/wham/usage`)와 `codex app-server` JSON-RPC 응답.
//! macOS 27.0.1 · codex 0.159에서 확인한 형식을 그대로 쓴다.

use super::format::{epoch_date, plan_name, window_length};
use super::{ProviderId, TitlePart, UsageIssue, UsageSnapshot, UsageWindow, WindowTitle};
use crate::json::Json;
use crate::msg;

const WHAM_KEYS: [&str; 2] = ["primary_window", "secondary_window"];

/// `wham/usage` 응답.
pub fn from_wham(data: &[u8], now: i64) -> Result<UsageSnapshot, UsageIssue> {
    let unreadable = || UsageIssue::failed(msg!("Codex 응답을 읽지 못했어요."));
    let root = Json::parse_object(data).ok_or_else(unreadable)?;
    let limit = &root["rate_limit"];
    if !limit.is_object() {
        return Err(unreadable());
    }
    let mut windows: Vec<UsageWindow> = WHAM_KEYS.iter().filter_map(|key| wham_window(&limit[key], key, None)).collect();
    for extra in root["additional_rate_limits"].objects() {
        let name = extra["limit_name"].str().or_else(|| extra["limit_id"].str());
        let inner = if extra["rate_limit"].is_object() { &extra["rate_limit"] } else { extra };
        for key in WHAM_KEYS {
            let id = format!("{}.{key}", name.unwrap_or("extra"));
            windows.extend(wham_window(&inner[key], &id, name));
        }
    }
    if windows.is_empty() {
        return Err(UsageIssue::failed(msg!("Codex 응답에 한도 정보가 없어요.")));
    }
    let mut notes = Vec::new();
    if let Some(count) = root.path(&["rate_limit_reset_credits", "applicable_available_count"]).i64().filter(|count| *count > 0) {
        notes.push(msg!("한도 즉시 리셋 쿠폰 {count}개 사용 가능", count));
    }
    Ok(UsageSnapshot {
        provider: ProviderId::Codex,
        source: "Codex".into(),
        plan: plan_name(root["plan_type"].str()),
        windows,
        notes,
        fetched_at: now,
    })
}

fn wham_window(window: &Json, id: &str, prefix: Option<&str>) -> Option<UsageWindow> {
    if !window.is_object() {
        return None;
    }
    let used = window["used_percent"].f64()?;
    let length = window["limit_window_seconds"].f64().map_or(TitlePart::Limit, window_length);
    let title: WindowTitle = match prefix {
        Some(prefix) => [TitlePart::Name(prefix.to_owned()), length].into(),
        None => length.into(),
    };
    Some(UsageWindow::new(id, title, used, epoch_date(window["reset_at"].f64())))
}

/// `account/rateLimits/read`의 `result`.
pub fn from_app_server(result: &Json, now: i64) -> Result<UsageSnapshot, UsageIssue> {
    let limits = &result["rateLimits"];
    if !limits.is_object() {
        return Err(UsageIssue::failed(msg!("Codex 응답을 읽지 못했어요.")));
    }
    let windows: Vec<UsageWindow> = ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let window = &limits[key];
            let used = window["usedPercent"].f64().filter(|_| window.is_object())?;
            let length = window["windowDurationMins"].f64().map_or(TitlePart::Limit, |minutes| window_length(minutes * 60.0));
            Some(UsageWindow::new(key, length, used, epoch_date(window["resetsAt"].f64())))
        })
        .collect();
    if windows.is_empty() {
        return Err(UsageIssue::failed(msg!("Codex 응답에 한도 정보가 없어요.")));
    }
    let mut notes = vec![msg!("codex app-server 기준")];
    if let Some(count) = result.path(&["rateLimitResetCredits", "availableCount"]).i64().filter(|count| *count > 0) {
        notes.push(msg!("무료 리셋 쿠폰 {count}개 보유", count));
    }
    Ok(UsageSnapshot {
        provider: ProviderId::Codex,
        source: "Codex".into(),
        plan: plan_name(limits["planType"].str()),
        windows,
        notes,
        fetched_at: now,
    })
}

/// Codex 로그인 정보. 토큰은 메모리에서만 쓰고 `Debug`에 넣지 않는다.
#[derive(Clone)]
pub struct CodexAuth {
    pub access_token: String,
    pub account_id: Option<String>,
    /// 토큰 만료 시각(JWT의 `exp`, UTC 밀리초)
    pub expires_at: Option<i64>,
}

impl CodexAuth {
    /// 만료까지 5분이 안 남았으면 만료로 본다.
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|expires| expires - now < 5 * 60_000)
    }
}

impl std::fmt::Debug for CodexAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CodexAuth")
    }
}

/// `auth.json`. 파일이 없거나 API 키 로그인이면 `None`(읽기만 한다).
pub fn parse_auth(data: &[u8]) -> Option<CodexAuth> {
    let root = Json::parse_object(data)?;
    let tokens = &root["tokens"];
    let access = tokens["access_token"].str().filter(|token| !token.is_empty() && tokens.is_object())?;
    Some(CodexAuth {
        access_token: access.to_owned(),
        account_id: tokens["account_id"].str().map(str::to_owned),
        expires_at: jwt_expiry(access),
    })
}

/// JWT 가운데 조각의 `exp`(서명은 확인하지 않는다: 만료 시각을 미리 아는 데만 쓴다).
pub fn jwt_expiry(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64_url_decode(payload)?;
    epoch_date(Json::parse_object(&bytes)?["exp"].f64())
}

/// base64url(패딩 없어도 됨). 표준 알파벳(`+`, `/`)도 받는다.
pub fn base64_url_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    // 남은 6비트 한 조각은 올바른 base64가 아니다
    (bits < 6).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{fixture, now};

    fn titles(snapshot: &UsageSnapshot) -> Vec<String> {
        snapshot.windows.iter().map(|w| w.title.to_string()).collect()
    }

    #[test]
    fn free_plan_has_single_monthly_window() {
        let snapshot = from_wham(&fixture("codex_wham_free.json"), now()).unwrap();
        assert_eq!(snapshot.plan.as_deref(), Some("Free"));
        assert_eq!(titles(&snapshot), ["30일"]);
        assert_eq!(snapshot.windows[0].resets_at, Some(1_794_616_475_000));
        assert!(snapshot.notes.is_empty(), "쿠폰 안내 없음");
    }

    #[test]
    fn plus_plan_has_session_and_weekly() {
        let snapshot = from_wham(&fixture("codex_wham_plus.json"), now()).unwrap();
        assert_eq!(titles(&snapshot), ["5시간", "주간"]);
        assert_eq!(snapshot.windows.iter().map(|w| w.used_percent).collect::<Vec<_>>(), [3.0, 44.0]);
        assert_eq!(snapshot.notes, [msg!("한도 즉시 리셋 쿠폰 {count}개 사용 가능", count = 1)]);
    }

    #[test]
    fn additional_limits_are_prefixed() {
        let data = br#"{"rate_limit": {}, "additional_rate_limits": [
            {"limit_name": "GPT-5 Codex", "rate_limit": {"primary_window": {"used_percent": 12, "limit_window_seconds": 18000}}},
            {"primary_window": {"used_percent": 7}}]}"#;
        let snapshot = from_wham(data, now()).unwrap();
        assert_eq!(titles(&snapshot), ["GPT-5 Codex · 5시간", "한도"]);
        assert_eq!(snapshot.windows[0].id, "GPT-5 Codex.primary_window");
        assert_eq!(snapshot.windows[1].id, "extra.primary_window");
        assert!(from_wham(br#"{"rate_limit": {}}"#, now()).is_err());
        assert!(from_wham(br#"{"plan_type": "free"}"#, now()).is_err());
    }

    #[test]
    fn app_server_result() {
        let result = Json::parse_object(&fixture("codex_appserver_free.json")).unwrap();
        let snapshot = from_app_server(&result, now()).unwrap();
        assert_eq!(titles(&snapshot), ["30일"]);
        assert_eq!(snapshot.plan.as_deref(), Some("Free"));
        assert!(snapshot.notes.contains(&msg!("무료 리셋 쿠폰 {count}개 보유", count = 2)), "쿠폰 안내");
    }

    #[test]
    fn auth_file_and_token_expiry() {
        // 지어낸 JWT(서명 없음): {"exp":1794616475}
        let token = "e30.eyJleHAiOjE3OTQ2MTY0NzV9.sig";
        let file = Json::object([("tokens", Json::object([("access_token", Json::from(token)), ("account_id", Json::from("acct"))]))]);
        let auth = parse_auth(file.to_compact().as_bytes()).unwrap();
        assert_eq!(auth.expires_at, Some(1_794_616_475_000));
        assert_eq!(auth.account_id.as_deref(), Some("acct"));
        assert_eq!(format!("{auth:?}"), "CodexAuth");
        assert!(parse_auth(br#"{"OPENAI_API_KEY": "sk-x"}"#).is_none());
        assert!(auth.is_expired(1_794_616_475_000 - 60_000));
        assert!(!auth.is_expired(1_794_616_475_000 - 600_000));
    }

    #[test]
    fn base64_url() {
        assert_eq!(base64_url_decode("eyJleHAiOjE3OTQ2MTY0NzV9").unwrap(), br#"{"exp":1794616475}"#);
        assert_eq!(base64_url_decode("-_8").unwrap(), [0xfb, 0xff]);
        assert_eq!(base64_url_decode("YQ==").unwrap(), b"a");
        assert_eq!(base64_url_decode("Y"), None);
        assert_eq!(base64_url_decode("a$b"), None);
    }
}
