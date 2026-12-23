//! Claude Code 로컬 로그(JSONL)에서 오늘 쓴 토큰을 센다. 대화 내용은 보지 않고 `usage`만 읽는다.
//! 로그는 뒤에 붙기만 하므로 파일마다 어디까지 읽었는지 기억하고 새로 붙은 줄만 읽는다
//! (긴 세션의 로그는 수십 MB라 통째로 다시 읽으면 메모리를 많이 쓴다).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::format::{compact_number, parse_date};
use crate::i18n::Message;
use crate::json::Json;
use crate::msg;
use crate::time::{Zone, local_day_start, system_time_ms};

/// 처음 읽는 조각 크기. 한 줄이 더 길면 그때만 키운다(최대 `MAX_LINE_BYTES`까지).
const CHUNK_SIZE: usize = 64 * 1024;
/// 한 줄이 이보다 길면 버린다(줄바꿈이 없는 장문 한 줄이 메모리를 계속 키우지 않게).
const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// 파일 하나를 어디까지 읽었는지와 그때까지의 합계.
struct FileState {
    /// 이 합계가 센 날(지역 0시의 UTC 밀리초)
    day_start: i64,
    /// 다 읽은 줄의 끝(아직 다 쓰지 않은 마지막 줄은 다음에 다시 읽는다)
    offset: u64,
    skipping_line: bool,
    totals: Totals,
    seen: HashSet<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub output_tokens: i64,
    pub input_tokens: i64,
    pub messages: i64,
}

impl Totals {
    fn add(&mut self, other: Totals) {
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.messages = self.messages.saturating_add(other.messages);
    }
}

pub struct ClaudeLocalUsage {
    roots: Box<dyn Fn() -> Vec<PathBuf> + Send>,
    /// 경로(소문자) → 읽은 상태
    cache: HashMap<String, FileState>,
}

impl ClaudeLocalUsage {
    pub fn new(roots: impl Fn() -> Vec<PathBuf> + Send + 'static) -> ClaudeLocalUsage {
        ClaudeLocalUsage { roots: Box::new(roots), cache: HashMap::new() }
    }

    /// CLI(`.claude\projects`)와 데스크톱 앱 세션 로그.
    pub fn with_default_roots() -> ClaudeLocalUsage {
        ClaudeLocalUsage::new(default_roots)
    }

    /// "오늘: 응답 12개 · 입력 1.2M · 출력 34K 토큰". 오늘 응답이 없으면 비어 있다.
    pub fn today_notes(&mut self, now: i64, zone: &dyn Zone) -> Vec<Message> {
        let day_start = local_day_start(zone, now);
        let mut totals = Totals::default();
        let mut live = HashSet::new();
        for file in recent_log_files(&(self.roots)(), day_start) {
            let key = file.to_string_lossy().to_lowercase();
            let state = self.cache.entry(key.clone()).or_insert_with(|| FileState::new(day_start));
            if state.day_start != day_start {
                *state = FileState::new(day_start);
            }
            // 쓰는 중인 파일은 폴더 목록의 크기·시각이 늦게 바뀔 수 있어 매번 열어 본다(새로 붙은 게 없으면 바로 끝난다)
            update(&file, state);
            totals.add(state.totals);
            live.insert(key);
        }
        self.cache.retain(|key, _| live.contains(key));
        if totals.messages == 0 {
            return Vec::new();
        }
        vec![msg!(
            "오늘: 응답 {count}개 · 입력 {input} · 출력 {output} 토큰",
            count = totals.messages,
            input = compact_number(totals.input_tokens),
            output = compact_number(totals.output_tokens)
        )]
    }
}

impl FileState {
    fn new(day_start: i64) -> FileState {
        FileState { day_start, offset: 0, skipping_line: false, totals: Totals::default(), seen: HashSet::new() }
    }
}

/// 완성된 줄들에서 `day_start` 이후의 응답을 센다. 같은 응답(메시지 ID·요청 ID)은 `seen`으로 한 번만.
pub fn count(data: &[u8], day_start: i64, seen: &mut HashSet<String>) -> Totals {
    let mut totals = Totals::default();
    for line in data.split(|&byte| byte == b'\n') {
        // 빠른 걸러내기: usage가 없는 줄은 JSON을 풀지 않는다
        if line.len() <= 20 || !contains(line, b"\"usage\"") {
            continue;
        }
        let Some(row) = Json::parse_object(line) else { continue };
        let message = &row["message"];
        let usage = &message["usage"];
        if row["type"].str() != Some("assistant") || !usage.is_object() {
            continue;
        }
        if !row["timestamp"].str().and_then(parse_date).is_some_and(|stamp| stamp >= day_start) {
            continue;
        }
        let number = |name: &str| usage[name].i64().unwrap_or(0).max(0);
        let (input, output) = (number("input_tokens").saturating_add(number("cache_creation_input_tokens")), number("output_tokens"));
        // ID가 둘 다 없으면 타임스탬프·토큰으로 구분한다(키가 `"|"`로 겹치지 않게).
        let key = match (message["id"].str().filter(|s| !s.is_empty()), row["requestId"].str().filter(|s| !s.is_empty())) {
            (Some(id), Some(request)) => format!("{id}|{request}"),
            (Some(id), _) => format!("{id}|"),
            (_, Some(request)) => format!("|{request}"),
            (None, None) => format!("anon|{}|{}|{}", row["timestamp"].str().unwrap_or(""), input, output),
        };
        if !seen.insert(key) {
            continue;
        }
        totals.output_tokens = totals.output_tokens.saturating_add(output);
        totals.input_tokens = totals.input_tokens.saturating_add(input);
        totals.messages += 1;
    }
    totals
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// 지난번에 읽은 곳부터 끝까지 조각씩 읽어 센다. 파일이 줄었으면(새로 쓰임) 처음부터 다시 센다.
/// 끝에 아직 줄바꿈이 없는 줄은 세지 않고 남겨 둔다.
fn update(path: &Path, state: &mut FileState) {
    let Ok(mut file) = File::open(path) else { return };
    let Ok(length) = file.metadata().map(|metadata| metadata.len()) else { return };
    if length < state.offset {
        *state = FileState::new(state.day_start);
    }
    if length == state.offset || file.seek(SeekFrom::Start(state.offset)).is_err() {
        return;
    }
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut line = Vec::new();
    while let Ok(n) = file.read(&mut buffer) {
        if n == 0 {
            break;
        }
        for part in buffer[..n].split_inclusive(|&byte| byte == b'\n') {
            let complete = part.ends_with(b"\n");
            let content = &part[..part.len() - usize::from(complete)];
            if state.skipping_line || line.len() + content.len() > MAX_LINE_BYTES {
                // 버린 바이트도 위치에 반영하고 다음 읽기에서도 줄 끝까지 건너뛴다.
                state.offset += (line.len() + part.len()) as u64;
                state.skipping_line = !complete;
                line.clear();
                continue;
            }
            line.extend_from_slice(content);
            if complete {
                state.totals.add(count(&line, state.day_start, &mut state.seen));
                state.offset += line.len() as u64 + 1;
                line.clear();
            }
        }
    }
}

/// 루트 폴더들 아래에서 `day_start` 이후에 고친 `*.jsonl`. 연결 지점(심볼릭 링크·정션 등)은 따라가지 않는다.
fn recent_log_files(roots: &[PathBuf], day_start: i64) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack: Vec<PathBuf> = roots.iter().filter(|root| root.is_dir()).cloned().collect();
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else { continue };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else { continue };
            if is_link(&metadata) {
                continue;
            }
            let path = entry.path();
            if metadata.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("jsonl"))
                && metadata.modified().is_ok_and(|modified| system_time_ms(modified) >= day_start)
            {
                files.push(path);
            }
        }
    }
    files
}

#[cfg(windows)]
fn is_link(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn default_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        crate::paths::claude_config_dir().join("projects"),
        crate::paths::home().join(".config").join("claude").join("projects"),
    ];
    // 데스크톱 앱(Cowork 등) 세션. Windows 위치는 macOS 구조를 보고 짐작한 것이라 아직 확인하지 못했다
    let app_data = crate::paths::roaming_app_data().join("Claude");
    for sub in ["local-agent-mode-sessions", "claude-code-sessions"] {
        find_project_directories(&app_data.join(sub), 0, &mut roots);
    }
    roots
}

/// 데스크톱 앱 세션 폴더 안의 `.claude\projects`들.
fn find_project_directories(directory: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        // 심볼릭 링크·정션(reparse point)은 따라가지 않는다.
        if entry.file_type().is_ok_and(|kind| kind.is_symlink()) || entry.metadata().is_ok_and(|metadata| is_link(&metadata)) {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let child = entry.path();
        if entry.file_name() == "projects" && directory.file_name().is_some_and(|name| name == ".claude") {
            found.push(child);
            continue;
        }
        find_project_directories(&child, depth + 1, found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{DAY, FixedZone, HOUR, format_iso_utc, now_ms};

    fn row(id: &str, request: &str, stamp: &str, output: i64, padding: usize) -> String {
        Json::object([
            ("type", Json::from("assistant")),
            ("timestamp", Json::from(stamp)),
            ("requestId", Json::from(request)),
            (
                "message",
                Json::object([
                    ("id", Json::from(id)),
                    ("content", Json::from("가".repeat(padding))),
                    (
                        "usage",
                        Json::object([
                            ("input_tokens", Json::from(10)),
                            ("cache_creation_input_tokens", Json::from(5)),
                            ("cache_read_input_tokens", Json::from(100)),
                            ("output_tokens", Json::from(output)),
                        ]),
                    ),
                ]),
            ),
        ])
        .to_compact()
    }

    #[test]
    fn counts_today_once_each() {
        let zone = FixedZone(9 * 60);
        let day_start = local_day_start(&zone, crate::testing::now());
        let stamp = format_iso_utc(day_start + 10 * HOUR);
        let old = format_iso_utc(day_start - DAY + 10 * HOUR);
        let log = [
            row("m1", "r1", &stamp, 50, 0),
            row("m1", "r1", &stamp, 50, 0), // 같은 메시지가 두 번 기록돼도 한 번만 센다
            row("m2", "r2", &stamp, 7, 0),
            row("m3", "r3", &old, 1000, 0),
            r#"{"type":"user","timestamp":"x","message":{"content":"usage"}}"#.to_owned(),
            "깨진 줄 \"usage\" 깨진 줄 \"usage\"".to_owned(),
        ]
        .join("\n");
        let totals = count(log.as_bytes(), day_start, &mut HashSet::new());
        assert_eq!(totals.output_tokens, 57, "출력 토큰");
        assert_eq!(totals.messages, 2, "응답 수");
        assert_eq!(totals.input_tokens, 30, "입력 = 입력 + 캐시 만들기");
    }

    #[test]
    fn skips_entire_oversized_line_across_updates() {
        use std::io::Write;
        let root = crate::testing::temp_dir("large-line");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("session.jsonl");
        let mut state = FileState::new(0);
        std::fs::write(&path, vec![b'x'; MAX_LINE_BYTES + 1]).unwrap();
        update(&path, &mut state);
        assert_eq!(state.offset, MAX_LINE_BYTES as u64 + 1);
        let stamp = format_iso_utc(now_ms());
        let text = [row("", "", &stamp, 99, 0), row("", "", &stamp, 2, 0), row("", "", &stamp, 3, 0)].join("\n") + "\n";
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(text.as_bytes()).unwrap();
        update(&path, &mut state);
        assert_eq!(state.offset, path.metadata().unwrap().len());
        assert_eq!(state.totals.output_tokens, 5);
        assert_eq!(state.totals.messages, 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 로그 뒤에 붙은 줄만 읽고, 아직 다 쓰지 않은 줄은 다음에 센다. 파일이 줄면 처음부터 다시 센다.
    #[test]
    fn reads_only_appended_lines() {
        let zone = FixedZone(0);
        let stamp = format_iso_utc(now_ms());
        let root = crate::testing::temp_dir("claude");
        let file = root.join("project").join("session.jsonl");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let roots = vec![root.clone()];
        let mut usage = ClaudeLocalUsage::new(move || roots.clone());
        let mut note = || usage.today_notes(now_ms(), &zone).iter().map(ToString::to_string).collect::<String>();
        let append = |text: &str| {
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(text.as_bytes()).unwrap();
        };

        std::fs::write(&file, row("m1", "r-m1", &stamp, 50, 0) + "\n").unwrap();
        let text = note();
        assert!(text.contains("응답 1개") && text.contains("출력 50 "), "{text}");

        // 마지막 줄은 아직 쓰는 중(줄바꿈 없음). 읽는 조각(64KB)보다 긴 줄
        let long = row("m3", "r-m3", &stamp, 100, 70_000) + "\n";
        let cut = long.char_indices().nth(1000).unwrap().0;
        append(&(row("m2", "r-m2", &stamp, 7, 0) + "\n" + &long[..cut]));
        let text = note();
        assert!(text.contains("응답 2개") && text.contains("출력 57 "), "{text}");

        append(&(long[cut..].to_owned() + &row("m1", "r-m1", &stamp, 50, 0) + "\n"));
        let text = note();
        assert!(text.contains("응답 3개") && text.contains("출력 157 "), "{text}");

        std::fs::write(&file, row("m4", "r-m4", &stamp, 3, 0) + "\n").unwrap();
        let text = note();
        assert!(text.contains("응답 1개") && text.contains("출력 3 "), "{text}");

        std::fs::remove_file(&file).unwrap();
        assert_eq!(note(), "", "지운 파일은 세지 않음");
        std::fs::remove_dir_all(root).unwrap();
    }
}
