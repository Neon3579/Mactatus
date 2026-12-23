//! 비공식: Antigravity 앱의 로컬 language_server(RetrieveUserQuotaSummary·GetUserStatus).
//! 요청 형식은 macOS 27.0.1에서 확인했고, Windows 11(10.0.26300)에서도 같은 요청으로 한도를 읽었다(2026-12-18).
//! - 접속 정보 파일 %USERPROFILE%\.gemini\antigravity\daemon\hub_<포트>.json(pid·httpsPort·httpPort·lsVersion·csrfToken)은
//!   Windows 11에서 확인했다(2026-12-18). 명령줄에는 --csrf_token이 없어 이 파일로 접속한다.
//! - 다른 프로세스의 명령줄은 문서에 없는 NtQueryInformationProcess(ProcessCommandLineInformation = 60)로 읽는다
//!   (Windows 8.1부터 있는 값. 같은 사용자의 프로세스만 읽힌다).
//! - 그 프로세스가 기다리는 포트는 GetExtendedTcpTable(TCP_TABLE_OWNER_PID_LISTENER)로 찾는다.
//!
//! Antigravity 앱(IDE·CLI 아님)이 띄운 서버에만 묻는다. 접속 토큰(CSRF)은 메모리에서만 쓰고,
//! 토큰을 가진 그 프로세스의 루프백 포트로만 보낸다.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use mactatus_core::msg;
use mactatus_core::paths;
use mactatus_core::usage::antigravity::{self as rules, Address, DaemonEntry};
use mactatus_core::usage::gemini as parser;
use mactatus_core::usage::{UsageIssue, UsageResult};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{FALSE, UNICODE_STRING};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

use super::now;
use crate::http;
use crate::win::{from_wide, own, raw};

/// 실행 중인 Antigravity 앱 language_server(토큰을 못 찾았으면 `csrf`가 `None`). 토큰은 `Debug`에 넣지 않는다.
struct Candidate {
    pid: u32,
    csrf: Option<String>,
    known: Vec<Address>,
}

pub fn fetch() -> UsageResult {
    let candidates = find_candidates();
    if candidates.is_empty() {
        return Err(UsageIssue::needs_action(msg!("Antigravity 앱을 켜면 사용량을 볼 수 있어요.")));
    }
    let body = rules::request_body().to_compact();
    let (mut token_found, mut port_found) = (false, false);
    let mut statuses: Vec<u16> = Vec::new();
    let mut unreadable = None;
    for candidate in &candidates {
        let Some(csrf) = candidate.csrf.as_deref() else { continue };
        token_found = true;
        let addresses = rules::merge_addresses(&listening(candidate.pid), &candidate.known);
        port_found |= !addresses.is_empty();
        let headers = [("X-Codeium-Csrf-Token", csrf), ("Connect-Protocol-Version", "1")];
        // 2.34 이후는 실행 때 정한 HTTPS 포트에서 답한다는 보고가 있다. 예전 버전을 위해 HTTP도 묻는다
        for scheme in ["https", "http"] {
            for address in &addresses {
                let Ok(response) = http::post_local(&rpc_url(scheme, address, "RetrieveUserQuotaSummary"), &headers, &body) else { continue };
                if response.status != 200 {
                    statuses.push(response.status);
                    continue;
                }
                match parser::from_antigravity_summary(&response.body, None, now()) {
                    Ok(mut snapshot) => {
                        snapshot.plan = plan_name(scheme, address, &headers, &body);
                        return Ok(snapshot);
                    }
                    // 다른 서버가 200으로 답했을 수도 있으니 나머지 포트도 묻는다
                    Err(issue) => {
                        unreadable.get_or_insert(issue);
                    }
                }
            }
        }
    }
    Err(unreadable.unwrap_or_else(|| rules::diagnose(token_found, port_found, &statuses)))
}

fn rpc_url(scheme: &str, address: &Address, method: &str) -> String {
    format!("{scheme}://{}:{}/exa.language_server_pb.LanguageServerService/{method}", address.host, address.port)
}

fn plan_name(scheme: &str, address: &Address, headers: &[(&str, &str)], body: &str) -> Option<String> {
    let response = http::post_local(&rpc_url(scheme, address, "GetUserStatus"), headers, body).ok()?;
    (response.status == 200).then(|| rules::plan_from_user_status(&response.body)).flatten()
}

/// 이름이 language_server로 시작하는 프로세스 가운데 앱이 띄운 것.
/// daemon 파일에 적힌 pid이거나, 명령줄의 `--app_data_dir`가 앱 폴더인 것만 쓴다.
fn find_candidates() -> Vec<Candidate> {
    let daemon = daemon_entries();
    language_server_pids()
        .into_iter()
        .filter_map(|pid| {
            let arguments = command_line(pid).map(|line| rules::split_command_line(&line));
            let entry = daemon.get(&pid);
            if entry.is_none() && !arguments.as_deref().is_some_and(rules::is_app_server) {
                return None;
            }
            let csrf = arguments
                .as_deref()
                .and_then(|arguments| rules::non_empty(rules::option("--csrf_token", arguments)))
                .or_else(|| entry.map(|entry| entry.csrf.clone()));
            Some(Candidate { pid, csrf, known: entry.map(|entry| entry.addresses.clone()).unwrap_or_default() })
        })
        .collect()
}

/// `%USERPROFILE%\.gemini\antigravity\daemon\*.json`(읽기만 한다).
/// Antigravity는 끝날 때 이 파일을 지우지 않아 몇 주 치가 쌓이고, 프로세스 번호가 다시 쓰이면 같은 번호의 파일이 여럿일 수 있다.
/// 그때는 가장 최근에 쓴 파일을 쓴다.
fn daemon_entries() -> HashMap<u32, DaemonEntry> {
    let folder = paths::gemini_home().join("antigravity").join("daemon");
    let Ok(listing) = std::fs::read_dir(folder) else { return HashMap::new() };
    let mut files: Vec<(SystemTime, PathBuf)> = listing
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json")))
        .filter_map(|entry| {
            let metadata = entry.metadata().ok().filter(|metadata| metadata.is_file())?;
            Some((metadata.modified().ok()?, entry.path()))
        })
        .collect();
    files.sort_by_key(|(modified, _)| *modified);
    let mut entries = HashMap::new();
    for (_, path) in files {
        if let Some(entry) = paths::read_file(&path).and_then(|data| rules::parse_daemon(&data)) {
            entries.insert(entry.pid, entry);
        }
    }
    entries
}

fn language_server_pids() -> Vec<u32> {
    let Some(snapshot) = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok().and_then(own) else { return Vec::new() };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut pids = Vec::new();
    let mut more = unsafe { Process32FirstW(raw(&snapshot), &mut entry) }.is_ok();
    while more {
        if mactatus_core::fmt::starts_with_ignore_case(&from_wide(&entry.szExeFile), "language_server") {
            pids.push(entry.th32ProcessID);
        }
        more = unsafe { Process32NextW(raw(&snapshot), &mut entry) }.is_ok();
    }
    pids
}

/// 다른 프로세스의 명령줄(문서에 없는 NtQueryInformationProcess 정보 클래스 60).
fn command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    const MAX_LENGTH: u32 = 1 << 20;
    let process = own(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) }.ok()?)?;
    // 처음에는 크기만 묻는다(STATUS_INFO_LENGTH_MISMATCH와 함께 필요한 크기가 돌아온다)
    let mut needed = 0u32;
    let _ = unsafe { NtQueryInformationProcess(raw(&process), PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut needed) };
    if (needed as usize) < size_of::<UNICODE_STRING>() || needed > MAX_LENGTH {
        return None;
    }
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    let capacity = buffer.len() * 8;
    let mut written = 0u32;
    let status = unsafe {
        NtQueryInformationProcess(raw(&process), PROCESS_COMMAND_LINE_INFORMATION, buffer.as_mut_ptr().cast(), capacity as u32, &mut written)
    };
    if status.is_err() {
        return None;
    }
    let base = buffer.as_ptr() as usize;
    // SAFETY: 버퍼 맨 앞이 UNICODE_STRING이고 버퍼는 8바이트 정렬이다
    let text = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    let start = text.Buffer.0 as usize;
    let length = usize::from(text.Length);
    // 문자열은 같은 버퍼 안(구조체 바로 뒤)에 있어야 한다
    if length == 0 || length % 2 != 0 || start < base + size_of::<UNICODE_STRING>() || start + length > base + capacity {
        return None;
    }
    let units = unsafe { std::slice::from_raw_parts(text.Buffer.0.cast_const(), length / 2) };
    Some(String::from_utf16_lossy(units))
}

/// 그 프로세스가 루프백(또는 모든 주소)에서 기다리는 포트.
fn listening(pid: u32) -> Vec<Address> {
    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;
    let mut addresses = rules::parse_tcp4(&tcp_table(AF_INET), pid);
    addresses.extend(rules::parse_tcp6(&tcp_table(AF_INET6), pid));
    addresses
}

fn tcp_table(family: u32) -> Vec<u8> {
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    for _ in 0..4 {
        let mut size = 0u32;
        let result = unsafe { GetExtendedTcpTable(None, &mut size, FALSE, family, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if result != ERROR_INSUFFICIENT_BUFFER || size == 0 {
            return Vec::new();
        }
        // 그사이 소켓이 늘어날 수 있어 조금 넉넉하게 잡는다
        let mut buffer = vec![0u8; size as usize + 1024];
        let mut size = buffer.len() as u32;
        let result = unsafe { GetExtendedTcpTable(Some(buffer.as_mut_ptr().cast()), &mut size, FALSE, family, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        match result {
            0 => return buffer,
            ERROR_INSUFFICIENT_BUFFER => continue,
            _ => return Vec::new(),
        }
    }
    Vec::new()
}
