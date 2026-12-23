//! 비공식: Gemini Code Assist(cloudcode-pa) 할당량 응답과 Antigravity 응답 형식.
//! macOS 27.0.1에서 확인한 형식을 그대로 쓴다. Windows의 Gemini CLI는 아직 확인하지 못했다.

use std::collections::BTreeMap;

use super::format::parse_date;
use super::{ProviderId, TitlePart, UsageIssue, UsageSnapshot, UsageWindow};
use crate::json::Json;
use crate::msg;

/// `loadCodeAssist` 응답에서 개인 무료 등급 지원 종료 여부.
pub fn is_unsupported(load_code_assist: &Json) -> bool {
    // 값이 null이어도 키가 있으면 등급 정보가 있는 것으로 본다(macOS 버전과 같게)
    if load_code_assist.has("currentTier") || load_code_assist.has("paidTier") {
        return false;
    }
    load_code_assist["ineligibleTiers"].objects().any(|tier| tier["reasonCode"].str() == Some("UNSUPPORTED_CLIENT"))
}

/// Gemini CLI `retrieveUserQuota`: 모델마다 가장 적게 남은 버킷을 쓴다.
pub fn from_quota(data: &[u8], plan: Option<&str>, now: i64) -> Result<UsageSnapshot, UsageIssue> {
    let root = Json::parse_object(data).ok_or_else(|| UsageIssue::failed(msg!("Gemini 응답을 읽지 못했어요.")))?;
    if root["buckets"].as_array().is_none() {
        return Err(UsageIssue::failed(msg!("Gemini 응답을 읽지 못했어요.")));
    }
    let mut lowest: BTreeMap<&str, (f64, Option<i64>)> = BTreeMap::new();
    for bucket in root["buckets"].objects() {
        let (Some(model), Some(fraction)) = (bucket["modelId"].str(), bucket["remainingFraction"].f64()) else { continue };
        if lowest.get(model).is_none_or(|(current, _)| fraction < *current) {
            lowest.insert(model, (fraction, bucket["resetTime"].str().and_then(parse_date)));
        }
    }
    let windows: Vec<UsageWindow> =
        lowest.into_iter().map(|(model, (fraction, reset))| UsageWindow::new(model, model, (1.0 - fraction) * 100.0, reset)).collect();
    if windows.is_empty() {
        return Err(UsageIssue::failed(msg!("Gemini 응답에 한도 정보가 없어요.")));
    }
    Ok(UsageSnapshot {
        provider: ProviderId::Gemini,
        source: "Gemini CLI".into(),
        plan: plan.map(str::to_owned),
        windows,
        notes: Vec::new(),
        fetched_at: now,
    })
}

/// Antigravity `RetrieveUserQuotaSummary`: 모델 그룹 × (5시간, 주간).
pub fn from_antigravity_summary(data: &[u8], plan: Option<&str>, now: i64) -> Result<UsageSnapshot, UsageIssue> {
    let unreadable = || UsageIssue::failed(msg!("Antigravity 응답을 읽지 못했어요."));
    let root = Json::parse_object(data).ok_or_else(unreadable)?;
    let body = if root["response"].is_object() { &root["response"] } else { &root };
    if body["groups"].as_array().is_none() {
        return Err(unreadable());
    }
    let mut windows = Vec::new();
    for group in body["groups"].objects() {
        let name = group["displayName"].str().unwrap_or_default();
        let lower = name.to_lowercase();
        // "Gemini 4 Argon"은 이름에 Gemini가 들어 있지만 따로 세는 한도라 먼저 가른다
        let short_name = if lower.contains("argon") {
            "Argon"
        } else if lower.contains("gemini") {
            "Gemini"
        } else if lower.contains("claude") {
            "Claude·GPT"
        } else {
            name
        };
        let model = if short_name.is_empty() { TitlePart::Model } else { TitlePart::Name(short_name.to_owned()) };
        for bucket in group["buckets"].objects() {
            if bucket["disabled"].bool() == Some(true) {
                continue;
            }
            let reset = bucket["resetTime"].str().and_then(parse_date);
            let remaining = bucket["remainingFraction"].f64().or_else(|| bucket.path(&["remaining", "remainingFraction"]).f64());
            // proto3 JSON은 0인 값을 빼고 보낸다: 리셋 시각은 있는데 남은 비율이 없으면 다 쓴 것(0)
            let Some(fraction) = remaining.or(reset.map(|_| 0.0)) else { continue };
            let window = bucket["window"].str().or_else(|| bucket["displayName"].str());
            let length = match window {
                Some("5h") => TitlePart::Hours(5),
                Some("weekly") => TitlePart::Weekly,
                Some(other) => TitlePart::Name(other.to_owned()),
                None => TitlePart::Limit,
            };
            let id = bucket["bucketId"].str().map_or_else(|| format!("{short_name}.{}", window.unwrap_or("limit")), str::to_owned);
            windows.push(UsageWindow::new(id, [model.clone(), length], (1.0 - fraction) * 100.0, reset));
        }
    }
    if windows.is_empty() {
        return Err(UsageIssue::failed(msg!("Antigravity 응답에 한도 정보가 없어요.")));
    }
    Ok(UsageSnapshot {
        provider: ProviderId::Gemini,
        source: "Antigravity".into(),
        plan: plan.map(str::to_owned),
        windows,
        notes: Vec::new(),
        fetched_at: now,
    })
}

/// 설치된 Gemini CLI 소스(`oauth2.js`)에서 OAuth 클라이언트 ID·시크릿(공개 값)을 읽는다.
/// `OAUTH_CLIENT_ID\s*=\s*['"]([^'"]+)`
pub fn parse_oauth_client(text: &str) -> Option<(String, String)> {
    Some((quoted_assignment(text, "OAUTH_CLIENT_ID")?, quoted_assignment(text, "OAUTH_CLIENT_SECRET")?))
}

fn quoted_assignment(text: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = text[from..].find(name) {
        let start = from + found;
        from = start + name.len();
        let rest = text[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let Some(value) = rest.strip_prefix(['\'', '"']) else { continue };
        let end = value.find(['\'', '"']).unwrap_or(value.len());
        if end > 0 {
            return Some(value[..end].to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{fixture, now};

    #[test]
    fn antigravity_summary() {
        let snapshot = from_antigravity_summary(&fixture("antigravity_summary.json"), Some("Pro"), now()).unwrap();
        assert_eq!(snapshot.source, "Antigravity");
        let titles: Vec<String> = snapshot.windows.iter().map(|w| w.title.to_string()).collect();
        assert_eq!(titles, ["Gemini · 주간", "Gemini · 5시간", "Claude·GPT · 주간", "Claude·GPT · 5시간", "Argon · 주간"]);
        assert_eq!(snapshot.windows[1].used_percent, 25.0);
        assert_eq!(snapshot.most_constrained().map(|w| w.id.as_str()), Some("gemini-5h"));
    }

    #[test]
    fn antigravity_exhausted_bucket_has_no_fraction() {
        // proto3 JSON은 0인 값을 빼고 보낸다: 다 쓴 5시간 한도에는 remainingFraction이 없다
        let data = br#"{"response": {"groups": [{"displayName": "Gemini Models", "buckets": [
              {"bucketId": "gemini-5h", "window": "5h", "resetTime": "2026-10-15T05:36:49Z"},
              {"bucketId": "gemini-weekly", "window": "weekly", "remainingFraction": 0.5, "resetTime": "2026-10-22T00:36:49Z"},
              {"bucketId": "gemini-off", "window": "weekly", "disabled": true, "resetTime": "2026-10-22T00:36:49Z"}]}]}}"#;
        let snapshot = from_antigravity_summary(data, None, now()).unwrap();
        assert_eq!(snapshot.windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["gemini-5h", "gemini-weekly"]);
        assert_eq!(snapshot.windows.iter().map(|w| w.used_percent).collect::<Vec<_>>(), [100.0, 50.0]);
        assert_eq!(snapshot.most_constrained().map(|w| w.id.as_str()), Some("gemini-5h"));
    }

    #[test]
    fn unsupported_client_detected() {
        let root = Json::parse_object(&fixture("gemini_load_unsupported.json")).unwrap();
        assert!(is_unsupported(&root), "지원 종료");
        let tier = Json::parse_str(r#"{"currentTier": {"id": "free-tier"}, "ineligibleTiers": [{"reasonCode": "UNSUPPORTED_CLIENT"}]}"#).unwrap();
        assert!(!is_unsupported(&tier), "등급 있음");
        assert!(!is_unsupported(&Json::parse_str(r#"{"paidTier": null}"#).unwrap()), "null이어도 키가 있으면 등급 있음");
    }

    #[test]
    fn cli_quota_uses_lowest_bucket_per_model() {
        let snapshot = from_quota(&fixture("gemini_quota.json"), None, now()).unwrap();
        assert_eq!(snapshot.windows.iter().map(|w| w.title.to_string()).collect::<Vec<_>>(), ["gemini-2.5-flash", "gemini-2.5-pro"]);
        assert!((snapshot.windows[1].used_percent - 40.0).abs() < 0.001);
        assert!(from_quota(br#"{"buckets": []}"#, None, now()).is_err());
        assert!(from_quota(br#"{}"#, None, now()).is_err());
    }

    #[test]
    fn oauth_client_from_cli_source() {
        // 지어낸 값
        let client = parse_oauth_client(
            "const OAUTH_CLIENT_ID = '123-abc.apps.googleusercontent.com';\nconst OAUTH_CLIENT_SECRET = \"test-secret\";",
        )
        .unwrap();
        assert_eq!(client.0, "123-abc.apps.googleusercontent.com");
        assert_eq!(client.1, "test-secret");
        assert_eq!(parse_oauth_client("const OAUTH_CLIENT_ID = 'x';"), None);
        assert_eq!(
            parse_oauth_client("OAUTH_CLIENT_ID_NOTE; OAUTH_CLIENT_ID='a' OAUTH_CLIENT_SECRET=\"b\""),
            Some(("a".into(), "b".into())),
            "앞에 다른 글이 있어도 찾음"
        );
    }
}
