//! 테스트 도우미. 샘플은 macOS 버전과 같은 것(`Packages/UsageKit/Tests/UsageKitTests/Fixtures`)을 쓴다.

use std::path::PathBuf;

use crate::usage::format::parse_date;

pub fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Packages/UsageKit/Tests/UsageKitTests/Fixtures").join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("샘플 {name}: {error}"))
}

pub fn fixture_text(name: &str) -> String {
    String::from_utf8(fixture(name)).expect("UTF-8 샘플")
}

/// ISO-8601 → 밀리초(테스트용, 틀리면 멈춘다).
pub fn date(text: &str) -> i64 {
    parse_date(text).unwrap_or_else(|| panic!("날짜 {text}"))
}

/// macOS 테스트와 같은 기준 시각(2026-10-15T01:00:00Z).
pub fn now() -> i64 {
    date("2026-10-15T01:00:00Z")
}

/// 테스트마다 따로 쓰는 빈 임시 폴더.
pub fn temp_dir(prefix: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("mactatus-{prefix}-{}", crate::uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&folder).expect("임시 폴더");
    folder
}
