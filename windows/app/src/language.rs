//! 화면 언어 정하기: 설정에서 고른 것, 고르지 않았으면 Windows의 표시 언어.

use mactatus_core::i18n::{self, Lang};
use mactatus_core::settings::Settings;
use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::core::PWSTR;

/// 설정에 맞는 화면 언어로 바꾼다. 달라졌으면 true.
pub fn apply(settings: &Settings) -> bool {
    let lang = settings.language.unwrap_or_else(|| Lang::preferred(windows_languages()));
    let changed = lang != i18n::lang();
    i18n::set_lang(lang);
    changed
}

/// Windows의 표시 언어("ko-KR" 등). 사용자가 고른 것부터 차례대로.
fn windows_languages() -> Vec<String> {
    let (mut count, mut length) = (0, 0);
    // 처음에는 길이만 묻는다. 결과는 이름마다 0으로 끝나고, 마지막에 0이 하나 더 붙는다
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, PWSTR::null(), &mut length) }.is_err() {
        return Vec::new();
    }
    let mut buffer = vec![0u16; length as usize];
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, PWSTR(buffer.as_mut_ptr()), &mut length) }.is_err() {
        return Vec::new();
    }
    buffer.split(|unit| *unit == 0).filter(|name| !name.is_empty()).map(String::from_utf16_lossy).collect()
}

#[test]
fn windows_reports_at_least_one_display_language() {
    let languages = windows_languages();
    assert!(!languages.is_empty() && languages.iter().all(|name| name.is_ascii()), "{languages:?}");
}
