//! 비공식: ChatGPT 백엔드 사용량 API와 `codex app-server` JSON-RPC.
//! 형식은 macOS 27.0.1 · codex 0.159에서 확인했다.
//!
//! 1) `%USERPROFILE%\.codex\auth.json` 토큰으로 `wham/usage` 조회
//! 2) 토큰이 만료됐거나 실패하면 `codex app-server`의 `account/rateLimits/read`(Codex가 직접 토큰을 관리)
//!
//! 토큰은 직접 갱신하지 않는다(OpenAI refresh token은 교체되므로 Codex 로그인이 풀릴 수 있음).

use std::time::{Duration, Instant};

use mactatus_core::json::Json;
use mactatus_core::msg;
use mactatus_core::paths;
use mactatus_core::usage::codex as parser;
use mactatus_core::usage::{UsageIssue, UsageResult};

use super::now;
use crate::{http, process};

const WHAM_URL: &str = "https://chatgpt.com/backend-api/wham/usage";

pub fn fetch() -> UsageResult {
    let auth = paths::read_file(&paths::codex_home().join("auth.json")).and_then(|data| parser::parse_auth(&data));
    let mut api_issue = None;
    if let Some(auth) = auth.as_ref().filter(|auth| !auth.is_expired(now())) {
        let authorization = format!("Bearer {}", auth.access_token);
        let mut headers = vec![("Authorization", authorization.as_str())];
        if let Some(account) = auth.account_id.as_deref() {
            headers.push(("ChatGPT-Account-Id", account));
        }
        match http::get(WHAM_URL, &headers) {
            Ok(response) if response.status == 200 => match parser::from_wham(&response.body, now()) {
                Ok(snapshot) => return Ok(snapshot),
                Err(issue) => api_issue = Some(issue),
            },
            Ok(_) => {}
            Err(issue) => api_issue = Some(issue),
        }
    }
    match rate_limits(Duration::from_secs(20)) {
        Ok(result) => parser::from_app_server(&result, now()),
        Err(_) if auth.is_none() => Err(UsageIssue::not_configured(msg!("Codex에 로그인돼 있지 않아요."))),
        // 두 경로 모두 실패하면 처음 경로의 이유(대개 네트워크)를 보여준다
        Err(issue) => Err(api_issue.unwrap_or(issue)),
    }
}

/// `initialize` → `account/rateLimits/read` 응답의 `result`.
fn rate_limits(timeout: Duration) -> Result<Json, UsageIssue> {
    let codex = process::find("codex", &[paths::roaming_app_data().join("npm")]).ok_or_else(|| UsageIssue::not_configured(msg!("codex를 찾지 못했어요.")))?;
    let mut session =
        process::Session::start(&codex, &["-s", "read-only", "-a", "never", "app-server"]).ok_or_else(|| UsageIssue::failed(msg!("codex를 실행하지 못했어요.")))?;
    let no_answer = || UsageIssue::failed(msg!("codex가 사용량을 돌려주지 않았어요."));
    let messages = [
        concat!(r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"mactatus","version":""#, env!("CARGO_PKG_VERSION"), r#""}}}"#),
        r#"{"method":"initialized"}"#,
        r#"{"id":2,"method":"account/rateLimits/read"}"#,
    ];
    for message in messages {
        // codex가 먼저 끝나 파이프가 닫힘
        if !session.send(message) {
            return Err(no_answer());
        }
    }
    let deadline = Instant::now() + timeout;
    while let Some(line) = session.next_line(deadline) {
        let Some(message) = Json::parse_object(line.as_bytes()) else { continue };
        if message["id"].i64() != Some(2) {
            continue;
        }
        let result = &message["result"];
        if result.is_object() {
            return Ok(result.clone());
        }
        return Err(match message.path(&["error", "message"]).str() {
            Some(error) => UsageIssue::failed(msg!("codex 응답 오류: {error}", error)),
            None => no_answer(),
        });
    }
    Err(no_answer())
}
