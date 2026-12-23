//! Mactatus Windows 버전의 계산·파서. Windows API를 쓰지 않아 어느 OS에서나 `cargo test`로 확인한다.
//!
//! - 시각은 유닉스 밀리초(UTC, `i64`)로 다룬다. 지역 시간대는 앱이 [`time::Zone`]으로 알려 준다.
//! - 다른 앱의 폴더(`~/.claude`, `~/.codex`, `~/.gemini`)는 읽기만 한다.
//! - 토큰은 메모리에서만 쓴다. 토큰을 가진 타입은 `Debug`에 토큰을 넣지 않는다.

pub mod command;
pub mod fmt;
pub mod hotkey;
pub mod i18n;
pub mod island;
pub mod json;
pub mod log;
pub mod metrics;
pub mod paths;
pub mod settings;
pub mod settings_ui;
pub mod time;
pub mod usage;
pub mod uuid;

#[cfg(test)]
pub(crate) mod testing;
