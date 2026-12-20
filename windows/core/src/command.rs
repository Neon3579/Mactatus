//! 외부 명령(claude, codex, gemini)을 찾고 cmd.exe로 넘길 명령줄을 만드는 규칙. 실행은 앱이 한다.

use std::path::{Path, PathBuf};

/// 따옴표 없이 넘겨도 되는 인자(`^[A-Za-z0-9_\-./:=,@+\\]+$`).
fn is_simple_argument(argument: &str) -> bool {
    !argument.is_empty()
        && argument.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-./:=,@+\\".contains(&byte))
}

/// cmd가 다르게 해석할 여지가 없게 감싼다. 따옴표·`%`·`!`·줄바꿈이 든 인자는 받지 않는다(`None`).
pub fn quote_for_cmd(argument: &str) -> Option<String> {
    if is_simple_argument(argument) {
        return Some(argument.to_owned());
    }
    if argument.contains(['"', '%', '!', '\r', '\n']) {
        return None;
    }
    Some(format!("\"{argument}\""))
}

/// npm으로 깐 명령(.cmd·.bat)은 cmd.exe로 실행해야 한다.
pub fn is_batch_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".cmd") || lower.ends_with(".bat")
}

/// `cmd.exe` 뒤에 붙일 인자: `/d /s /c ""실행 파일" 인자…"`. 넘길 수 없는 인자가 있으면 `None`.
pub fn batch_arguments(executable: &str, arguments: &[&str]) -> Option<String> {
    if executable.contains(['"', '%', '!', '\r', '\n']) {
        return None;
    }
    let mut line = format!("/d /s /c \"\"{executable}\"");
    for argument in arguments {
        line.push(' ');
        line.push_str(&quote_for_cmd(argument)?);
    }
    line.push('"');
    Some(line)
}

/// 실행 파일(.exe)에 넘길 인자 하나(Microsoft C 런타임 규칙: 공백·따옴표가 있으면 따옴표로 감싸고,
/// 따옴표 앞과 끝의 역슬래시는 두 배로).
pub fn quote_argument(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '\n', '\x0B', '"']) {
        return argument.to_owned();
    }
    let mut out = String::with_capacity(argument.len() + 2);
    out.push('"');
    let mut backslashes = 0;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(character);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// 실행 파일(따옴표로 감쌈) + 인자. 실행 파일 경로에 따옴표가 있으면 `None`.
pub fn command_line(executable: &str, arguments: &[&str]) -> Option<String> {
    if executable.contains('"') {
        return None;
    }
    let mut line = format!("\"{executable}\"");
    for argument in arguments {
        line.push(' ');
        line.push_str(&quote_argument(argument));
    }
    Some(line)
}

/// 실행할 수 있는 확장자. 스크립트 호스트용(.VBS, .JS …)은 빼고 .EXE·.CMD·.BAT·.COM만.
pub fn executable_extensions(pathext: Option<&str>) -> Vec<String> {
    let known: Vec<String> = match pathext.filter(|value| !value.trim().is_empty()) {
        Some(value) => value.split(';').map(str::trim).filter(|part| !part.is_empty()).map(str::to_owned).collect(),
        None => [".COM", ".EXE", ".BAT", ".CMD"].map(str::to_owned).to_vec(),
    };
    known
        .into_iter()
        .filter(|extension| matches!(extension.to_ascii_uppercase().as_str(), ".EXE" | ".CMD" | ".BAT" | ".COM"))
        .collect()
}

/// `%NAME%`를 환경 변수 값으로 바꾼다(없는 변수는 그대로 둔다).
pub fn expand_environment(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match lookup(&after[..end]) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// PATH 값들(이 프로세스, 사용자·시스템 설정의 최신 값)을 폴더 목록으로 나눈다. 같은 폴더는 한 번만.
pub fn search_directories(path_values: &[Option<String>], extra: &[PathBuf]) -> Vec<PathBuf> {
    let lookup = |name: &str| std::env::var(name).ok();
    let mut directories: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let parts = path_values.iter().flatten().flat_map(|value| value.split(';'));
    let candidates = parts
        .map(|part| expand_environment(part.trim().trim_matches('"'), lookup))
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .chain(extra.iter().cloned());
    for directory in candidates {
        let key = directory.to_string_lossy().to_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            directories.push(directory);
        }
    }
    directories
}

/// 폴더들에서 `name` + 확장자인 파일을 찾는다(npm이 함께 두는 확장자 없는 sh 스크립트는 보지 않는다).
pub fn find_executable(name: &str, directories: &[PathBuf], extensions: &[String]) -> Option<PathBuf> {
    for directory in directories {
        for extension in extensions {
            let candidate = directory.join(format!("{name}{extension}"));
            if is_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn is_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_arguments_are_quoted_strictly() {
        assert_eq!(quote_for_cmd("-p").as_deref(), Some("-p"));
        assert_eq!(quote_for_cmd("settings.json").as_deref(), Some("settings.json"));
        assert_eq!(quote_for_cmd("/usage list").as_deref(), Some("\"/usage list\""));
        assert_eq!(quote_for_cmd("").as_deref(), Some("\"\""));
        assert_eq!(quote_for_cmd("a\"b"), None);
        assert_eq!(quote_for_cmd("%PATH%"), None);
        assert_eq!(quote_for_cmd("a!b"), None);
        assert!(is_batch_file(r"C:\Users\me\AppData\Roaming\npm\codex.CMD"));
        assert!(!is_batch_file(r"C:\Users\me\.local\bin\claude.exe"));
        assert_eq!(
            batch_arguments(r"C:\npm\codex.cmd", &["-s", "read-only", "app-server"]).as_deref(),
            Some(r#"/d /s /c ""C:\npm\codex.cmd" -s read-only app-server""#)
        );
        assert_eq!(batch_arguments(r"C:\npm\codex.cmd", &["a%b"]), None);
    }

    #[test]
    fn exe_arguments_follow_crt_rules() {
        assert_eq!(quote_argument("-p"), "-p");
        assert_eq!(quote_argument(""), "\"\"");
        assert_eq!(quote_argument("a b"), "\"a b\"");
        assert_eq!(quote_argument(r#"x"y"#), r#""x\"y""#);
        assert_eq!(quote_argument(r"C:\dir\"), r"C:\dir\", "공백이 없으면 그대로");
        assert_eq!(quote_argument(r"C:\my dir\"), r#""C:\my dir\\""#, "끝의 역슬래시는 두 배");
        assert_eq!(quote_argument(r#"a\"b c"#), r#""a\\\"b c""#);
        let arguments = ["-p", "/usage", "a b", "", r#"x"y"#, r"C:\my dir\", "한글 인자"];
        let line = command_line(r"C:\Program Files\x\claude.exe", &arguments).unwrap();
        assert!(line.starts_with(r#""C:\Program Files\x\claude.exe" -p /usage "a b" """#), "{line}");
        // 명령줄을 나누는 쪽(antigravity)과 서로 맞는지
        let split = crate::usage::antigravity::split_command_line(&line);
        assert_eq!(split[0], r"C:\Program Files\x\claude.exe");
        assert_eq!(&split[1..], arguments);
        assert_eq!(command_line("a\"b.exe", &[]), None);
    }

    #[test]
    fn extensions_and_paths() {
        assert_eq!(executable_extensions(Some(".COM;.EXE;.BAT;.CMD;.VBS;.JS;.PY")), [".COM", ".EXE", ".BAT", ".CMD"]);
        assert_eq!(executable_extensions(None), [".COM", ".EXE", ".BAT", ".CMD"]);
        let lookup = |name: &str| (name == "HOME_X").then(|| r"C:\Users\me".to_owned());
        assert_eq!(expand_environment(r"%HOME_X%\bin;%NOPE%\x;50%", lookup), r"C:\Users\me\bin;%NOPE%\x;50%");
        let directories = search_directories(
            &[Some(r#"C:\a; "C:\b" ;;C:\A"#.to_owned()), None, Some(r"C:\c".to_owned())],
            &[PathBuf::from(r"C:\b")],
        );
        assert_eq!(directories, [PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b"), PathBuf::from(r"C:\c")]);
    }

    #[test]
    fn finds_only_listed_extensions() {
        let folder = crate::testing::temp_dir("command");
        std::fs::write(folder.join("tool"), "sh").unwrap();
        std::fs::write(folder.join("tool.cmd"), "@echo off").unwrap();
        let extensions = [".exe".to_owned(), ".cmd".to_owned()];
        let directories = [folder.clone()];
        assert_eq!(find_executable("tool", &directories, &extensions), Some(folder.join("tool.cmd")));
        assert_eq!(find_executable("none", &directories, &extensions), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
