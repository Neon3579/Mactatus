//! 비공식: Gemini Code Assist(cloudcode-pa) 할당량 API. macOS 27.0.1에서 확인한 방식을 그대로 쓴다.
//! Windows의 Gemini CLI 파일 위치(%USERPROFILE%\.gemini, npm 전역 설치 폴더)는 아직 확인하지 못했다.
//! Antigravity 로컬 서버를 찾고 묻는 부분은 antigravity.rs.
//!
//! 1) Gemini CLI 할당량(`retrieveUserQuota`)을 먼저 시도
//! 2) 지원 종료(UNSUPPORTED_CLIENT, 403 SUBSCRIPTION_REQUIRED)거나 Gemini CLI가 없으면 Antigravity로 전환

use std::path::PathBuf;

use mactatus_core::json::Json;
use mactatus_core::msg;
use mactatus_core::paths;
use mactatus_core::time::{HOUR, MINUTE};
use mactatus_core::usage::gemini as parser;
use mactatus_core::usage::{IssueKind, UsageIssue, UsageResult, format, net};

use super::{antigravity, now};
use crate::{http, process};

const BASE: &str = "https://cloudcode-pa.googleapis.com/v1internal";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

#[derive(Default)]
pub struct Gemini {
    /// Gemini CLI가 지원 종료로 확인되면 12시간 동안 다시 묻지 않는다.
    cli_unsupported_until: Option<i64>,
    /// OAuth 클라이언트(설치된 Gemini CLI에 들어 있는 공개 값). 한 번 찾으면 기억한다.
    oauth_client: Option<(String, String)>,
}

impl Gemini {
    pub fn fetch(&mut self) -> UsageResult {
        if self.cli_unsupported_until.is_none_or(|until| until < now()) {
            match self.cli_quota() {
                Ok(snapshot) => return Ok(snapshot),
                Err(issue) => {
                    // 지원 종료면 12시간 동안 건너뛰고, 그 밖의 실패도 Antigravity로 넘어간다
                    if issue.kind == IssueKind::Unsupported {
                        self.cli_unsupported_until = Some(now() + 12 * HOUR);
                    }
                    mactatus_core::log::info("usage", &format!("Gemini CLI: {}", issue.message));
                }
            }
        }
        antigravity::fetch()
    }

    fn cli_quota(&mut self) -> UsageResult {
        let home = paths::gemini_home();
        let not_logged_in = || UsageIssue::not_configured(msg!("Gemini CLI에 로그인돼 있지 않아요."));
        let credentials = paths::read_file(&home.join("oauth_creds.json")).and_then(|data| Json::parse_object(&data)).ok_or_else(not_logged_in)?;
        let mut token = credentials["access_token"].str().filter(|token| !token.is_empty()).ok_or_else(not_logged_in)?.to_owned();
        if let Some(settings) = paths::read_file(&home.join("settings.json")).and_then(|data| Json::parse_object(&data)) {
            let auth = settings.path(&["security", "auth", "selectedType"]).str().or_else(|| settings["selectedAuthType"].str());
            if auth.is_some_and(|auth| auth != "oauth-personal") {
                return Err(UsageIssue::not_configured(msg!("Gemini CLI가 API 키 방식이에요.")));
            }
        }
        let expiry = format::epoch_date(credentials["expiry_date"].f64());
        if expiry.is_none_or(|expiry| expiry - now() < MINUTE) {
            token = self.refresh(credentials["refresh_token"].str())?;
        }

        let authorization = format!("Bearer {token}");
        let headers = [("Authorization", authorization.as_str())];
        let assist = http::post_json(&format!("{BASE}:loadCodeAssist"), &headers, r#"{"metadata":{"ideType":"GEMINI_CLI","pluginType":"GEMINI"}}"#)?;
        let assist = Json::parse_object(&assist.body).unwrap_or_else(|| Json::object(Vec::<(String, Json)>::new()));
        if parser::is_unsupported(&assist) {
            return Err(UsageIssue::unsupported(msg!("Gemini CLI 개인 무료 등급은 지원이 종료됐어요.")));
        }

        let project = assist["cloudaicompanionProject"].str().or_else(|| assist.path(&["cloudaicompanionProject", "id"]).str());
        let body = match project {
            Some(project) => Json::object([("project", Json::String(project.to_owned()))]).to_compact(),
            None => "{}".to_owned(),
        };
        let quota = http::post_json(&format!("{BASE}:retrieveUserQuota"), &headers, &body)?;
        if quota.status == 403 {
            return Err(UsageIssue::unsupported(msg!("Gemini CLI 할당량을 볼 수 있는 구독이 없어요.")));
        }
        if quota.status != 200 {
            return Err(UsageIssue::failed(msg!("Gemini 할당량 API 오류(HTTP {status})", status = quota.status)));
        }
        let tier = assist.path(&["paidTier", "name"]).str().or_else(|| assist.path(&["currentTier", "name"]).str());
        parser::from_quota(&quota.body, tier, now())
    }

    /// Google refresh token은 갱신해도 바뀌지 않으므로 메모리에서만 갱신한다(파일에 쓰지 않음).
    fn refresh(&mut self, refresh_token: Option<&str>) -> Result<String, UsageIssue> {
        let expired = || UsageIssue::needs_action(msg!("Gemini CLI 토큰이 만료됐어요. 터미널에서 gemini를 한 번 실행해 주세요."));
        let refresh_token = refresh_token.filter(|token| !token.is_empty()).ok_or_else(expired)?;
        let (id, secret) = self.oauth_client().ok_or_else(expired)?;
        let form = net::form_body(&[("client_id", &id), ("client_secret", &secret), ("refresh_token", refresh_token), ("grant_type", "refresh_token")]);
        let response = http::post_form(TOKEN_URL, &[], &form)?;
        Some(&response)
            .filter(|response| response.status == 200)
            .and_then(|response| Json::parse_object(&response.body))
            .and_then(|root| root["access_token"].str().filter(|token| !token.is_empty()).map(str::to_owned))
            .ok_or_else(|| UsageIssue::needs_action(msg!("Gemini CLI 토큰을 갱신하지 못했어요. 터미널에서 gemini를 한 번 실행해 주세요.")))
    }

    /// 설치된 Gemini CLI 패키지에서 OAuth 클라이언트 ID·시크릿(공개 값)을 읽는다.
    fn oauth_client(&mut self) -> Option<(String, String)> {
        if let Some(client) = &self.oauth_client {
            return Some(client.clone());
        }
        let client = oauth_source_files()
            .into_iter()
            .filter_map(|file| paths::read_file(&file))
            .find_map(|bytes| parser::parse_oauth_client(&String::from_utf8_lossy(&bytes)))?;
        self.oauth_client = Some(client.clone());
        Some(client)
    }
}

/// oauth2.js가 있을 만한 곳. npm 전역 설치는 `%APPDATA%\npm\node_modules\@google\gemini-cli`,
/// 다른 설치 방식은 gemini 명령 위치에서 `gemini-cli` 폴더를 찾아 올라간다.
fn oauth_source_files() -> Vec<PathBuf> {
    let npm = paths::roaming_app_data().join("npm");
    let mut packages = vec![npm.join("node_modules").join("@google").join("gemini-cli")];
    if let Some(gemini) = process::find("gemini", std::slice::from_ref(&npm)) {
        if let Some(bin) = gemini.parent() {
            packages.push(bin.join("node_modules").join("@google").join("gemini-cli"));
        }
        let resolved = std::fs::canonicalize(&gemini).unwrap_or(gemini);
        if let Some(package) = resolved.ancestors().skip(1).find(|folder| {
            folder.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("gemini-cli"))
        }) {
            packages.push(package.to_owned());
        }
    }
    let mut seen: Vec<String> = Vec::new();
    let mut files = Vec::new();
    for package in packages {
        let key = package.to_string_lossy().to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let core_file = |root: PathBuf| root.join("dist").join("src").join("code_assist").join("oauth2.js");
        files.push(core_file(package.join("node_modules").join("@google").join("gemini-cli-core")));
        if let Some(scope) = package.parent() {
            files.push(core_file(scope.join("gemini-cli-core")));
        }
    }
    files
}
