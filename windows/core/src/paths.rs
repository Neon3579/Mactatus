//! 사용자 폴더 위치. 다른 앱의 폴더(`.claude`, `.codex`, `.gemini`)는 읽기만 한다.

use std::path::{Path, PathBuf};

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// `%USERPROFILE%`(없으면 `HOME`).
pub fn home() -> PathBuf {
    env_path("USERPROFILE").or_else(|| env_path("HOME")).unwrap_or_else(|| PathBuf::from("."))
}

/// `%APPDATA%`
pub fn roaming_app_data() -> PathBuf {
    env_path("APPDATA").unwrap_or_else(|| home().join("AppData").join("Roaming"))
}

/// `%LOCALAPPDATA%`
pub fn local_app_data() -> PathBuf {
    env_path("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData").join("Local"))
}

/// Mactatus 설정 폴더(`%APPDATA%\Mactatus`).
pub fn mactatus_data() -> PathBuf {
    roaming_app_data().join("Mactatus")
}

/// 이 PC에만 두는 Mactatus 폴더(`%LOCALAPPDATA%\Mactatus`: 클립보드 기록, 트레이, claude 실행 폴더).
pub fn mactatus_local() -> PathBuf {
    local_app_data().join("Mactatus")
}

/// `CLAUDE_CONFIG_DIR` 또는 `%USERPROFILE%\.claude`
pub fn claude_config_dir() -> PathBuf {
    env_path("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home().join(".claude"))
}

/// `CODEX_HOME` 또는 `%USERPROFILE%\.codex`
pub fn codex_home() -> PathBuf {
    env_path("CODEX_HOME").unwrap_or_else(|| home().join(".codex"))
}

/// `%USERPROFILE%\.gemini`
pub fn gemini_home() -> PathBuf {
    home().join(".gemini")
}

/// 다른 프로그램이 쓰는 중인 파일도 막지 않고 읽는다(Windows의 `std::fs`는 읽기·쓰기·삭제를 모두 허용한 채로 연다).
pub fn read_file(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// 쓰는 도중에 꺼져도 파일이 깨지지 않게 임시 파일에 쓴 뒤 바꿔 넣는다.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}
