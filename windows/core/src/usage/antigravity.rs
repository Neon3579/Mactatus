//! 비공식: Antigravity 앱의 로컬 language_server를 찾는 규칙(접속 정보 파일, 명령줄, TCP 대기 표).
//! Windows 11(10.0.26300)에서 확인했다(2026-12-18). 실제 Win32 호출(NtQueryInformationProcess 등)은 앱이 하고,
//! 여기서는 받은 바이트·문자열을 읽기만 한다.
//! - 접속 정보 파일 `%USERPROFILE%\.gemini\antigravity\daemon\*.json`(pid·httpsPort·httpPort·lsVersion·csrfToken)
//! - 예전 버전은 명령줄 `--csrf_token`

use super::UsageIssue;
use crate::json::Json;
use crate::msg;

/// 접속할 루프백 주소. `host`는 URL에 그대로 넣는 형태("127.0.0.1", "[::1]").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    pub port: u16,
    pub host: &'static str,
}

impl Address {
    pub fn v4(port: u16) -> Address {
        Address { port, host: "127.0.0.1" }
    }

    pub fn v6(port: u16) -> Address {
        Address { port, host: "[::1]" }
    }
}

/// daemon 파일 한 개. 토큰은 `Debug`에 넣지 않는다.
#[derive(Clone)]
pub struct DaemonEntry {
    pub pid: u32,
    pub csrf: String,
    pub addresses: Vec<Address>,
}

impl std::fmt::Debug for DaemonEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DaemonEntry({})", self.pid)
    }
}

/// daemon 파일(pid·httpsPort·httpPort·lsVersion·csrfToken). 토큰이 없으면 `None`.
pub fn parse_daemon(data: &[u8]) -> Option<DaemonEntry> {
    let root = Json::parse_object(data)?;
    let pid = whole_number(&root["pid"]).filter(|pid| *pid > 0)?;
    let csrf = non_empty(root["csrfToken"].str())?;
    let addresses = ["httpsPort", "httpPort"]
        .into_iter()
        .filter_map(|key| whole_number(&root[key]))
        .filter_map(|port| u16::try_from(port).ok().filter(|port| *port >= 1))
        .map(Address::v4)
        .collect();
    Some(DaemonEntry { pid: pid as u32, csrf, addresses })
}

/// 정수로 딱 떨어지는 숫자(숫자 문자열도 받는다), i32 범위.
fn whole_number(node: &Json) -> Option<i64> {
    let number = node.f64()?;
    (number.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&number)).then_some(number as i64)
}

/// 비었거나 공백뿐이면 `None`, 아니면 앞뒤 공백을 뗀 값.
pub fn non_empty(text: Option<&str>) -> Option<String> {
    let trimmed = text?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// `--name value` 또는 `--name=value`의 값. 값이 비었거나 다음 옵션이 오면 `None`.
pub fn option<'a>(name: &str, arguments: &'a [String]) -> Option<&'a str> {
    for (index, argument) in arguments.iter().enumerate() {
        let value = if argument == name {
            arguments.get(index + 1).map(String::as_str)
        } else if let Some(value) = argument.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')) {
            Some(value)
        } else {
            continue;
        };
        return value.filter(|value| !value.is_empty() && !value.starts_with("--"));
    }
    None
}

/// 앱이 띄운 서버만(IDE는 `--app_data_dir antigravity-ide`, CLI는 별도 폴더라 빠진다).
pub fn is_app_server(arguments: &[String]) -> bool {
    let Some(folder) = option("--app_data_dir", arguments) else { return false };
    let folder = folder.trim_end_matches(['/', '\\']).to_lowercase();
    folder == "antigravity" || folder.ends_with("/antigravity") || folder.ends_with("\\antigravity")
}

/// TCP 표의 주소 다음에 daemon 파일의 포트를 붙이고(중복 제외), 포트 순으로 정렬한다.
pub fn merge_addresses(listening: &[Address], known: &[Address]) -> Vec<Address> {
    let mut merged: Vec<Address> = listening.iter().chain(known).copied().filter(|address| address.port >= 1).collect();
    merged.sort();
    merged.dedup();
    merged
}

/// Windows 명령줄을 인자로 나눈다(Microsoft C 런타임 규칙: 따옴표, 따옴표 앞 역슬래시).
pub fn split_command_line(line: &str) -> Vec<String> {
    let characters: Vec<char> = line.chars().collect();
    let length = characters.len();
    let is_space = |c: char| c == ' ' || c == '\t';
    let mut arguments = Vec::new();
    let mut index = 0;

    // 실행 파일 이름: 따옴표만 벗기고 역슬래시는 그대로 둔다
    let mut current = String::new();
    let mut quoted = false;
    while index < length && (quoted || !is_space(characters[index])) {
        if characters[index] == '"' {
            quoted = !quoted;
        } else {
            current.push(characters[index]);
        }
        index += 1;
    }
    arguments.push(current);

    loop {
        while index < length && is_space(characters[index]) {
            index += 1;
        }
        if index >= length {
            break;
        }
        let mut current = String::new();
        let mut quoted = false;
        while index < length {
            let character = characters[index];
            if !quoted && is_space(character) {
                break;
            }
            if character == '\\' {
                let start = index;
                while index < length && characters[index] == '\\' {
                    index += 1;
                }
                let slashes = index - start;
                if index < length && characters[index] == '"' {
                    // 역슬래시 2n개 + " → 역슬래시 n개(따옴표는 구분자), 2n+1개 + " → 역슬래시 n개 + 따옴표 글자
                    current.extend(std::iter::repeat_n('\\', slashes / 2));
                    if slashes % 2 == 1 {
                        current.push('"');
                        index += 1;
                    }
                } else {
                    current.extend(std::iter::repeat_n('\\', slashes));
                }
                continue;
            }
            if character == '"' {
                // 따옴표 안의 "" → 따옴표 글자 하나
                if quoted && index + 1 < length && characters[index + 1] == '"' {
                    current.push('"');
                    index += 2;
                    continue;
                }
                quoted = !quoted;
                index += 1;
                continue;
            }
            current.push(character);
            index += 1;
        }
        arguments.push(current);
    }
    arguments
}

const IPV4_ROW: usize = 24;
const IPV6_ROW: usize = 56;

/// `MIB_TCPTABLE_OWNER_PID`: 개수(4바이트) 뒤에 24바이트 행(state·localAddr·localPort·remoteAddr·remotePort·pid).
/// 그 프로세스가 루프백(또는 모든 주소)에서 기다리는 포트.
pub fn parse_tcp4(table: &[u8], pid: u32) -> Vec<Address> {
    rows(table, IPV4_ROW)
        .filter(|row| u32_le(&row[20..]) == pid)
        .filter(|row| matches!(row[4..8], [127, 0, 0, 1] | [0, 0, 0, 0]))
        .filter_map(|row| network_port(&row[8..]))
        .map(Address::v4)
        .collect()
}

/// `MIB_TCP6TABLE_OWNER_PID`: 개수(4바이트) 뒤에 56바이트 행(localAddr 16·scope·localPort·remoteAddr 16·scope·remotePort·state·pid).
pub fn parse_tcp6(table: &[u8], pid: u32) -> Vec<Address> {
    rows(table, IPV6_ROW)
        .filter(|row| u32_le(&row[52..]) == pid)
        // ::1(루프백) 또는 ::(모든 주소)
        .filter(|row| row[..15].iter().all(|&byte| byte == 0) && row[15] <= 1)
        .filter_map(|row| network_port(&row[20..]))
        .map(Address::v6)
        .collect()
}

/// 온전한 행들(표가 잘려 있으면 온전한 행까지만).
fn rows(table: &[u8], size: usize) -> impl Iterator<Item = &[u8]> {
    let count = if table.len() >= 4 { u32_le(table) as usize } else { 0 };
    let body = table.get(4..).unwrap_or(&[]);
    body.chunks_exact(size).take(count)
}

fn u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// DWORD에 네트워크 바이트 순서(빅 엔디언)로 든 포트.
fn network_port(bytes: &[u8]) -> Option<u16> {
    let port = u16::from_be_bytes([bytes[0], bytes[1]]);
    (port >= 1).then_some(port)
}

/// 어디서 막혔는지 화면에 알린다(토큰 값은 넣지 않는다).
pub fn diagnose(token_found: bool, port_found: bool, statuses: &[u16]) -> UsageIssue {
    if !token_found {
        return UsageIssue::failed(msg!("Antigravity는 켜져 있지만 접속 정보를 찾지 못했어요. Antigravity 업데이트로 방식이 바뀐 것 같아요."));
    }
    if !port_found {
        return UsageIssue::failed(msg!("Antigravity 한도 서버의 포트를 찾지 못했어요."));
    }
    if statuses.contains(&401) || statuses.contains(&403) {
        return UsageIssue::failed(msg!("Antigravity가 한도 요청을 거부했어요(접속 정보가 맞지 않아요)."));
    }
    if statuses.contains(&404) {
        return UsageIssue::failed(msg!("Antigravity가 한도 요청을 알아듣지 못했어요(HTTP 404). 업데이트로 요청 방식이 바뀐 것 같아요."));
    }
    // 400은 HTTPS 포트에 HTTP로 물었을 때 나오는 답이라 원인으로 보지 않는다
    if let Some(status) = statuses.iter().find(|status| **status != 400) {
        return UsageIssue::failed(msg!("Antigravity에서 한도 정보를 받지 못했어요(HTTP {status}).", status));
    }
    UsageIssue::failed(msg!("Antigravity 한도 서버에 연결하지 못했어요."))
}

/// 한도 요청 본문.
pub fn request_body() -> Json {
    Json::object([(
        "metadata",
        Json::object([
            ("ideName", Json::from("antigravity")),
            ("extensionName", Json::from("antigravity")),
            ("locale", Json::from("en")),
            ("ideVersion", Json::from("unknown")),
        ]),
    )])
}

/// `GetUserStatus` 응답의 요금제 이름.
pub fn plan_from_user_status(data: &[u8]) -> Option<String> {
    Json::parse_object(data)?.path(&["userStatus", "planStatus", "planInfo", "planName"]).str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn command_line_splits_like_windows() {
        let line = r#""C:\Users\me\AppData\Local\Programs\Antigravity\resources\bin\language_server_windows_x64.exe" --standalone --csrf_token arg-token --app_data_dir antigravity --path "C:\a b\" next"#;
        assert_eq!(
            split_command_line(line),
            strings(&[
                r"C:\Users\me\AppData\Local\Programs\Antigravity\resources\bin\language_server_windows_x64.exe",
                "--standalone",
                "--csrf_token",
                "arg-token",
                "--app_data_dir",
                "antigravity",
                "--path",
                "C:\\a b\" next",
            ])
        );
        // 역슬래시는 따옴표 앞에서만 특별하다: a\\b → 그대로, c\"d → c"d, "e\\\"f" → e\"f
        assert_eq!(split_command_line(r#"a.exe a\\b c\"d "e\\\"f""#), strings(&["a.exe", r"a\\b", "c\"d", r#"e\"f"#]));
        assert_eq!(split_command_line("a.exe   \"x y\"\tz  "), strings(&["a.exe", "x y", "z"]));
        assert_eq!(split_command_line("prog"), strings(&["prog"]));
        assert_eq!(split_command_line(""), strings(&[""]));
        assert_eq!(split_command_line(r#"a.exe "say ""hi""""#), strings(&["a.exe", "say \"hi\""]));
    }

    #[test]
    fn token_from_arguments() {
        let token = |values: &[&str]| option("--csrf_token", &strings(values)).map(str::to_owned);
        assert_eq!(token(&["ls", "--csrf_token", "arg-token", "--app_data_dir", "antigravity"]).as_deref(), Some("arg-token"));
        assert_eq!(token(&["ls", "--csrf_token=eq-token"]).as_deref(), Some("eq-token"));
        // 값 없는 옵션 뒤의 다른 옵션을 토큰으로 착각하지 않는다
        assert_eq!(token(&["ls", "--csrf_token", "--app_data_dir", "antigravity"]), None);
        assert_eq!(token(&["ls", "--csrf_token", ""]), None);
        assert_eq!(token(&["ls", "--csrf_token"]), None);
        assert_eq!(token(&["ls", "--csrf_tokens=x"]), None);
    }

    #[test]
    fn only_the_desktop_app_server() {
        let app = |values: &[&str]| is_app_server(&strings(values));
        assert!(app(&["ls", "--app_data_dir", "antigravity"]), "이름");
        assert!(app(&["ls", "--app_data_dir=antigravity"]), "=");
        assert!(app(&["ls", "--app_data_dir", r"C:\Users\me\.gemini\antigravity\"]), "Windows 경로");
        assert!(app(&["ls", "--app_data_dir", "/Users/me/.gemini/antigravity"]), "macOS 경로");
        assert!(!app(&["ls", "--app_data_dir", "antigravity-ide"]), "IDE");
        assert!(!app(&["ls", "--app_data_dir", r"C:\x\antigravity-ide"]), "IDE 경로");
        assert!(!app(&["ls", "--csrf_token", "x"]), "폴더 없음");
    }

    #[test]
    fn daemon_file() {
        let entry = parse_daemon(br#"{"pid": 4242, "httpsPort": 58653, "httpPort": 58654, "lsVersion": "1.0", "csrfToken": "file-token"}"#).unwrap();
        assert_eq!(entry.pid, 4242);
        assert_eq!(entry.csrf, "file-token");
        assert_eq!(entry.addresses, [Address::v4(58653), Address::v4(58654)]);
        assert!(!format!("{entry:?}").contains("file-token"), "Debug에 토큰이 없음");
        assert!(parse_daemon(br#"{"pid": 4242}"#).is_none(), "토큰 없음");
        assert!(parse_daemon(br#"{"pid": 0, "csrfToken": "t"}"#).is_none(), "pid 0");
        assert!(parse_daemon(br#"{"pid": 1.5, "csrfToken": "t"}"#).is_none(), "pid 소수");
        let text_pid = parse_daemon(br#"{"pid": "4242", "csrfToken": "t", "httpsPort": 70000}"#).unwrap();
        assert_eq!(text_pid.pid, 4242);
        assert!(text_pid.addresses.is_empty(), "범위 밖 포트");
    }

    fn ipv4_table(rows: &[([u8; 4], u16, u32)]) -> Vec<u8> {
        let mut table = (rows.len() as u32).to_le_bytes().to_vec();
        for (address, port, pid) in rows {
            let mut row = [0u8; IPV4_ROW];
            row[..4].copy_from_slice(&2u32.to_le_bytes()); // LISTEN
            row[4..8].copy_from_slice(address);
            row[8..10].copy_from_slice(&port.to_be_bytes());
            row[20..24].copy_from_slice(&pid.to_le_bytes());
            table.extend_from_slice(&row);
        }
        table
    }

    fn ipv6_table(rows: &[([u8; 16], u16, u32)]) -> Vec<u8> {
        let mut table = (rows.len() as u32).to_le_bytes().to_vec();
        for (address, port, pid) in rows {
            let mut row = [0u8; IPV6_ROW];
            row[..16].copy_from_slice(address);
            row[20..22].copy_from_slice(&port.to_be_bytes());
            row[48..52].copy_from_slice(&2u32.to_le_bytes()); // LISTEN
            row[52..56].copy_from_slice(&pid.to_le_bytes());
            table.extend_from_slice(&row);
        }
        table
    }

    #[test]
    fn listening_ports_from_tcp_tables() {
        let v4 = ipv4_table(&[
            ([127, 0, 0, 1], 58653, 4242),
            ([0, 0, 0, 0], 58600, 4242),
            ([192, 168, 0, 10], 58700, 4242), // 루프백이 아니면 뺀다
            ([127, 0, 0, 1], 9000, 77),       // 다른 프로세스
        ]);
        assert_eq!(parse_tcp4(&v4, 4242), [Address::v4(58653), Address::v4(58600)]);

        let mut loopback = [0u8; 16];
        loopback[15] = 1;
        let mut link_local = [0u8; 16];
        link_local[0] = 0xfe;
        link_local[1] = 0x80;
        let v6 = ipv6_table(&[(loopback, 58654, 4242), ([0; 16], 58655, 4242), (link_local, 58656, 4242)]);
        assert_eq!(parse_tcp6(&v6, 4242), [Address::v6(58654), Address::v6(58655)]);

        // 잘린 표는 온전한 행까지만 읽는다
        assert_eq!(parse_tcp4(&v4[..4 + 24 + 10], 4242), [Address::v4(58653)]);
        assert!(parse_tcp4(&[], 4242).is_empty());
    }

    #[test]
    fn addresses_are_merged_and_sorted() {
        let merged = merge_addresses(
            &[Address::v4(58653), Address::v6(58654), Address::v4(58600)],
            &[Address::v4(58653), Address::v4(58654)],
        );
        assert_eq!(merged, [Address::v4(58600), Address::v4(58653), Address::v4(58654), Address::v6(58654)]);
    }

    #[test]
    fn diagnosis() {
        let message = |has_token, has_port, statuses: &[u16]| diagnose(has_token, has_port, statuses).message.to_string();
        assert!(message(false, false, &[]).contains("접속 정보를 찾지 못했어요"), "토큰 없음");
        assert!(message(true, false, &[]).contains("포트"), "포트 없음");
        assert!(message(true, true, &[400, 401]).contains("거부"), "401");
        assert!(message(true, true, &[400, 404]).contains("404"), "404");
        assert_eq!(message(true, true, &[400, 500]), "Antigravity에서 한도 정보를 받지 못했어요(HTTP 500).");
        assert_eq!(message(true, true, &[400]), "Antigravity 한도 서버에 연결하지 못했어요.");
    }
}
