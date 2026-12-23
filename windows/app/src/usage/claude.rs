//! 비공식: Claude Code OAuth 사용량 API와 `claude -p /usage` 출력.
//! 형식은 macOS 27.0.1 · Claude Code 2.1.294에서 확인했다. Windows의 로그인 정보 위치(%USERPROFILE%\.claude\.credentials.json)는
//! Claude Code 문서·외부 보고를 근거로 했다.
//!
//! 1) 로그인 정보 파일의 토큰으로 사용량 API 조회
//! 2) 토큰이 만료됐으면 `claude -p /usage`(모델 요청 없음)로 읽는다. 이때 Claude Code가 토큰도 갱신한다.
//!
//! 토큰은 직접 갱신하지 않는다(Claude Code가 refresh token을 교체하므로 로그인이 풀릴 수 있음).

use std::time::Duration;

use mactatus_core::json::Json;
use mactatus_core::msg;
use mactatus_core::paths;
use mactatus_core::time::MINUTE;
use mactatus_core::usage::claude::{self as parser, ClaudeOAuth, ZoneLookup};
use mactatus_core::usage::local_usage::ClaudeLocalUsage;
use mactatus_core::usage::{UsageIssue, UsageResult, UsageSnapshot};

use super::now;
use crate::zones::Zones;
use crate::{http, process};

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
/// `claude -p /usage`는 30분에 한 번까지만 실행한다.
const CLI_INTERVAL: i64 = 30 * MINUTE;

pub struct Claude {
    local_usage: ClaudeLocalUsage,
    last_cli_run: Option<i64>,
}

impl Claude {
    pub fn new() -> Claude {
        Claude { local_usage: ClaudeLocalUsage::with_default_roots(), last_cli_run: None }
    }

    pub fn fetch(&mut self, allow_cli: bool) -> UsageResult {
        let zones = Zones::new();
        let mut oauth = read_credentials().ok_or_else(|| UsageIssue::not_configured(msg!("Claude Code에 로그인돼 있지 않아요.")))?;
        let mut cli_snapshot = None;

        if oauth.is_expired(now()) {
            cli_snapshot = self.run_cli(oauth.plan.as_deref(), allow_cli, &zones)?;
            if let Some(fresh) = read_credentials() {
                oauth = fresh;
            }
        }

        if !oauth.is_expired(now()) {
            let authorization = format!("Bearer {}", oauth.access_token);
            let headers = [("Authorization", authorization.as_str()), ("anthropic-beta", "oauth-2025-04-20"), ("Accept", "application/json")];
            let response = http::get(USAGE_URL, &headers)?;
            match response.status {
                200 => {
                    let time = now();
                    let snapshot = parser::snapshot(&response.body, oauth.plan.as_deref(), time)?;
                    return Ok(snapshot.adding_notes(self.local_usage.today_notes(time, zones.local())));
                }
                401 | 403 => {
                    if cli_snapshot.is_none() {
                        cli_snapshot = self.run_cli(oauth.plan.as_deref(), allow_cli, &zones)?;
                    }
                }
                status => return Err(UsageIssue::failed(msg!("Claude 사용량 API 오류(HTTP {status})", status))),
            }
        }

        let snapshot = cli_snapshot
            .ok_or_else(|| UsageIssue::needs_action(msg!("Claude Code 로그인이 만료됐어요. 터미널에서 claude를 한 번 실행해 주세요.")))?;
        Ok(snapshot.adding_notes(self.local_usage.today_notes(now(), zones.local())))
    }

    /// 30분 안에 이미 실행했으면 `Ok(None)`.
    fn run_cli(&mut self, plan: Option<&str>, allow_cli: bool, zones: &Zones) -> Result<Option<UsageSnapshot>, UsageIssue> {
        if !allow_cli {
            return Err(UsageIssue::needs_action(msg!(
                "Claude Code 토큰이 만료됐어요. 터미널에서 claude를 한 번 실행하거나, 설정에서 자동 갱신을 켜 주세요."
            )));
        }
        let time = now();
        if self.last_cli_run.is_some_and(|last| (0..CLI_INTERVAL).contains(&(time - last))) {
            return Ok(None);
        }
        self.last_cli_run = Some(time);
        cli_usage(plan, zones).map(Some)
    }
}

/// `.credentials.json`의 `claudeAiOauth`(읽기만 한다).
fn read_credentials() -> Option<ClaudeOAuth> {
    paths::read_file(&paths::claude_config_dir().join(".credentials.json")).and_then(|data| parser::parse_credentials(&data))
}

fn cli_usage(plan: Option<&str>, zones: &Zones) -> UsageResult {
    let extra = [paths::home().join(".local").join("bin"), paths::roaming_app_data().join("npm")];
    let claude = process::find("claude", &extra).ok_or_else(|| UsageIssue::not_configured(msg!("claude 명령을 찾지 못했어요.")))?;
    let folder = paths::mactatus_local().join("ClaudeProbe");
    // 훅을 끈 설정 파일. 상대 경로로 넘겨 cmd 따옴표 처리를 피한다
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(folder.join("settings.json"), r#"{"disableAllHooks":true}"#))
        .map_err(|_| UsageIssue::failed(msg!("claude를 실행할 작업 폴더를 만들지 못했어요.")))?;
    let arguments = ["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--strict-mcp-config", "--settings", "settings.json"];
    let output = process::run(&claude, &arguments, Duration::from_secs(60), Some(&folder));
    let text = Some(&output)
        .filter(|output| output.exit_code == Some(0))
        .and_then(|output| Json::parse_object(&output.stdout))
        .and_then(|root| root["result"].str().map(str::to_owned));
    let Some(text) = text else {
        return Err(UsageIssue::failed(if output.timed_out { msg!("claude /usage 응답이 너무 늦어요.") } else { msg!("claude /usage 실행에 실패했어요.") }));
    };
    parser::snapshot_from_cli_text(&text, plan, now(), zones)
}
