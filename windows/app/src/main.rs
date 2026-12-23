//! Mactatus Windows판. 알림 영역 아이콘(AI 사용량·시스템 리소스)과 화면 위쪽 가운데의 다이나믹 아일랜드.
#![windows_subsystem = "windows"]

mod app;
mod autostart;
mod clip;
mod com;
mod gfx;
mod http;
mod image;
mod island;
mod language;
mod menu_theme;
mod metrics;
mod modules;
mod process;
mod settings_window;
mod shell;
mod snapshot;
mod spring;
mod theme;
mod tray;
mod tray_icons;
mod usage;
mod win;
mod zones;

use mactatus_core::i18n::Lang;

fn main() {
    mactatus_core::log::set_sink(win::debug_log);
    std::panic::set_hook(Box::new(|info| {
        // 내용에는 경로·값이 들어 있을 수 있어서 위치만 남긴다
        let location = info.location().map_or_else(|| "?".to_owned(), |location| format!("{}:{}", location.file(), location.line()));
        mactatus_core::log::error("app", &format!("패닉: {location}"));
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(index) = args.iter().position(|arg| arg == "--snapshot") {
        // 한 번 조회·측정해서 파일로 남기고 끝낸다(이미 실행 중인 앱과 함께 돌아도 된다)
        let Some(folder) = args.get(index + 1) else {
            mactatus_core::log::error("app", "--snapshot 다음에 저장할 폴더를 적어 주세요.");
            std::process::exit(2);
        };
        // `--lang en`처럼 적으면 설정과 상관없이 그 언어로 그린다
        let lang = args.iter().position(|arg| arg == "--lang").map(|index| args.get(index + 1).and_then(|key| Lang::from_key(key)));
        if lang == Some(None) {
            mactatus_core::log::error("app", "--lang 다음에 ko, en, ja, zh-Hans 가운데 하나를 적어 주세요.");
            std::process::exit(2);
        }
        std::process::exit(if snapshot::run(std::path::Path::new(folder), lang.flatten()) { 0 } else { 1 });
    }
    app::run(&args);
}
