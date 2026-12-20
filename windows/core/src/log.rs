//! 디버그 출력으로만 남기는 기록(앱이 OutputDebugString으로 연결한다). 파일로 쓰지 않는다.
//! 토큰·이메일 같은 값은 넣지 않는다.

use std::sync::OnceLock;

static SINK: OnceLock<fn(&str)> = OnceLock::new();

/// 기록을 받을 곳(앱이 시작할 때 한 번).
pub fn set_sink(sink: fn(&str)) {
    let _ = SINK.set(sink);
}

pub fn info(area: &str, message: &str) {
    if let Some(sink) = SINK.get() {
        sink(&format!("[Mactatus/{area}] {message}"));
    }
}

pub fn error(area: &str, message: &str) {
    if let Some(sink) = SINK.get() {
        sink(&format!("[Mactatus/{area}] 오류: {message}"));
    }
}
