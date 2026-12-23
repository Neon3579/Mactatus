//! 화면 글자의 번역(한국어·영어·일본어·중국어 간체).
//!
//! 코드에는 한국어 문장을 그대로 적고 [`t!`](crate::t)로 감싼다. 번역은 [`tables`]에 네 언어를 한 줄에 나란히 적는다.
//! 번역표에 없는 문장, 이름이 다른 자리 표시는 컴파일할 때 오류가 난다.
//!
//! - `t!("새로 고침")`: 지금 언어의 글자(`&'static str`)
//! - `t!("{count}개", count = files.len())`: 자리 표시를 채운 글자(`String`)
//! - `t!("고정" @ "분류")`: 같은 한국어를 자리마다 다르게 옮길 때 붙이는 이름(화면에는 안 나온다)
//! - 번역표의 `{count|item|items}`: 영어의 단수·복수. 값이 1이면 앞의 것, 아니면 뒤의 것
//!
//! 나중에 보여줄 글자를 간직할 때는 [`msg!`](crate::msg)를 쓴다. 그릴 때 글자로 바꾸므로 언어를 바꾸면 함께 바뀐다.

#[cfg(test)]
mod source_check;
mod tables;

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};

/// 화면 언어.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Ko,
    En,
    Ja,
    Zh,
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::Ko, Lang::En, Lang::Ja, Lang::Zh];

    /// 설정 파일에 적는 이름.
    pub const fn key(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::Zh => "zh-Hans",
        }
    }

    pub fn from_key(key: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|lang| lang.key() == key)
    }

    /// 그 언어로 적은 이름. 모르는 언어로 바뀌어 있어도 알아볼 수 있게 번역하지 않는다.
    pub const fn own_name(self) -> &'static str {
        match self {
            Lang::Ko => "한국어",
            Lang::En => "English",
            Lang::Ja => "日本語",
            Lang::Zh => "简体中文",
        }
    }

    /// 글꼴을 고를 때 쓰는 로캘 이름. 같은 한자도 언어마다 모양이 다르다.
    pub const fn locale(self) -> &'static str {
        match self {
            Lang::Ko => "ko-KR",
            Lang::En => "en-US",
            Lang::Ja => "ja-JP",
            Lang::Zh => "zh-CN",
        }
    }

    /// 사용자가 고른 순서대로 적힌 언어("ko-KR", "en-US" 등) 가운데 처음으로 지원하는 것. 하나도 없으면 영어.
    pub fn preferred<T: AsRef<str>>(tags: impl IntoIterator<Item = T>) -> Lang {
        tags.into_iter().find_map(|tag| Lang::from_tag(tag.as_ref())).unwrap_or(Lang::En)
    }

    fn from_tag(tag: &str) -> Option<Lang> {
        let tag = tag.to_ascii_lowercase();
        let mut parts = tag.split(['-', '_']);
        match parts.next()? {
            "ko" => Some(Lang::Ko),
            "en" => Some(Lang::En),
            "ja" => Some(Lang::Ja),
            // 번체(대만·홍콩·마카오)는 없으므로 다음 언어로 넘어간다
            "zh" if !parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo")) => Some(Lang::Zh),
            _ => None,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::Ko as u8);

thread_local! {
    static OVERRIDE: Cell<Option<Lang>> = const { Cell::new(None) };
}

/// 지금 화면 언어. 앱이 켜질 때 [`set_lang`]으로 정하고, 그 전에는 한국어다.
pub fn lang() -> Lang {
    OVERRIDE.get().unwrap_or_else(|| Lang::ALL[usize::from(CURRENT.load(Ordering::Relaxed))])
}

pub fn set_lang(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

/// `action`을 하는 동안만 이 스레드에서 다른 언어를 쓴다(테스트용: 테스트는 여러 스레드에서 함께 돈다).
pub fn with_lang<T>(lang: Lang, action: impl FnOnce() -> T) -> T {
    struct Restore(Option<Lang>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OVERRIDE.set(self.0);
        }
    }
    let _restore = Restore(OVERRIDE.replace(Some(lang)));
    action()
}

/// 번역표의 한 줄.
#[derive(Debug, PartialEq, Eq)]
pub struct Text {
    ko: &'static str,
    en: &'static str,
    ja: &'static str,
    zh: &'static str,
    /// 같은 한국어를 다르게 옮기는 자리의 이름. 보통은 비어 있다.
    place: &'static str,
}

/// 번역표의 한 줄: 한국어, 영어, 일본어, 중국어(간체).
const fn text(ko: &'static str, en: &'static str, ja: &'static str, zh: &'static str) -> Text {
    Text { ko, en, ja, zh, place: "" }
}

impl Text {
    /// 같은 한국어를 자리마다 다르게 옮길 때 붙이는 이름. 코드에서는 `t!("고정" @ "분류")`로 찾는다.
    const fn at(self, place: &'static str) -> Text {
        Text { place, ..self }
    }

    pub const fn in_lang(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Ko => self.ko,
            Lang::En => self.en,
            Lang::Ja => self.ja,
            Lang::Zh => self.zh,
        }
    }

    /// 지금 언어의 글자.
    pub fn get(&self) -> &'static str {
        self.in_lang(lang())
    }

    /// 지금 언어의 글자에서 자리 표시(`{name}`, `{count|item|items}`)를 채운다.
    pub fn fill(&self, args: &[(&'static str, String)]) -> String {
        fill(self.get(), args)
    }
}

fn fill(template: &str, args: &[(&'static str, String)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((slot, after)) = after.split_once('}') else { break };
        out.push_str(before);
        let mut parts = slot.split('|');
        let name = parts.next().unwrap_or_default();
        let value = args.iter().find(|(key, _)| *key == name).map_or("", |(_, value)| value.as_str());
        match (parts.next(), parts.next()) {
            (Some(one), Some(many)) => out.push_str(if value == "1" { one } else { many }),
            _ => out.push_str(value),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// 번역표에서 한국어 문장을 찾는다. [`t!`](crate::t) 등이 컴파일할 때 부르고, 없으면 컴파일 오류가 난다.
pub const fn find(ko: &str, place: &str) -> &'static Text {
    let mut table = 0;
    while table < tables::ALL.len() {
        let rows = tables::ALL[table];
        let mut row = 0;
        while row < rows.len() {
            if same(rows[row].ko.as_bytes(), ko.as_bytes()) && same(rows[row].place.as_bytes(), place.as_bytes()) {
                return &rows[row];
            }
            row += 1;
        }
        table += 1;
    }
    panic!("번역표(windows/core/src/i18n/tables)에 없는 문장이에요. 네 언어를 함께 적어 주세요.");
}

/// 문장의 자리 표시 이름이 `names`와 같은지 확인한다(다르면 컴파일 오류).
pub const fn checked(text: &'static Text, names: &[&str]) -> &'static Text {
    let ko = text.ko.as_bytes();
    let mut found = 0;
    let mut index = 0;
    while index < ko.len() {
        if ko[index] == b'{' {
            let start = index + 1;
            while ko[index] != b'}' {
                index += 1;
            }
            let mut name = 0;
            while name < names.len() && !same_part(ko, start, index, names[name].as_bytes()) {
                name += 1;
            }
            assert!(name < names.len(), "이 문장의 자리 표시에 넣을 값이 없어요.");
            found += 1;
        }
        index += 1;
    }
    assert!(found == names.len(), "이 문장에 없는 자리 표시예요.");
    text
}

const fn same(left: &[u8], right: &[u8]) -> bool {
    same_part(left, 0, left.len(), right)
}

const fn same_part(text: &[u8], start: usize, end: usize, other: &[u8]) -> bool {
    if end - start != other.len() {
        return false;
    }
    let mut index = 0;
    while index < other.len() {
        if text[start + index] != other[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// 번역표의 한 줄(`&'static Text`). 상수 표처럼 글자를 바로 만들 수 없는 곳에서 쓴다.
#[macro_export]
macro_rules! text {
    ($ko:literal) => {
        const { $crate::i18n::checked($crate::i18n::find($ko, ""), &[]) }
    };
    ($ko:literal @ $place:literal) => {
        const { $crate::i18n::checked($crate::i18n::find($ko, $place), &[]) }
    };
}

/// 지금 언어의 글자. 쓰는 법은 [`i18n`](crate::i18n)에 있다.
#[macro_export]
macro_rules! t {
    ($ko:literal $(@ $place:literal)?) => {
        $crate::text!($ko $(@ $place)?).get()
    };
    ($ko:literal $(@ $place:literal)?, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        const { $crate::i18n::checked($crate::i18n::find($ko, concat!($($place)?)), &[$(stringify!($name)),+]) }
            .fill(&[$((stringify!($name), $crate::t!(= $name $(= $value)?).to_string())),+])
    };
    (= $name:ident) => { $name };
    (= $name:ident = $value:expr) => { $value };
}

/// 그릴 때 글자로 바꾸는 문장([`Message`](crate::i18n::Message)). 쓰는 법은 `t!`와 같다.
#[macro_export]
macro_rules! msg {
    ($ko:literal $(@ $place:literal)?) => {
        $crate::i18n::Message::new($crate::text!($ko $(@ $place)?), Vec::new())
    };
    ($ko:literal $(@ $place:literal)?, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::i18n::Message::new(
            const { $crate::i18n::checked($crate::i18n::find($ko, concat!($($place)?)), &[$(stringify!($name)),+]) },
            vec![$((stringify!($name), $crate::t!(= $name $(= $value)?).to_string())),+],
        )
    };
}

/// 나중에 보여줄 문장. 글자는 보여줄 때 만들어서, 간직한 뒤에 언어를 바꿔도 새 언어로 나온다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Text { text: &'static Text, args: Vec<(&'static str, String)> },
    /// 다른 프로그램이 준 글처럼 번역하지 않는 글자
    Raw(String),
}

impl Message {
    pub fn new(text: &'static Text, args: Vec<(&'static str, String)>) -> Message {
        Message::Text { text, args }
    }
}

impl std::fmt::Display for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Message::Text { text, args } => f.write_str(&text.fill(args)),
            Message::Raw(text) => f.write_str(text),
        }
    }
}

impl From<String> for Message {
    fn from(text: String) -> Message {
        Message::Raw(text)
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Message {
        Message::Raw(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_follows_the_windows_list() {
        let first = |tags: &[&str]| Lang::preferred(tags);
        assert_eq!(first(&["ko-KR", "en-US"]), Lang::Ko);
        assert_eq!(first(&["fr-FR", "ja-JP", "en-US"]), Lang::Ja, "지원하지 않는 언어는 건너뜀");
        assert_eq!(first(&["zh-Hans-CN"]), Lang::Zh);
        assert_eq!(first(&["zh-CN"]), Lang::Zh);
        assert_eq!(first(&["zh-Hant-TW", "ko-KR"]), Lang::Ko, "번체는 없음");
        assert_eq!(first(&["zh-HK"]), Lang::En);
        assert_eq!(first(&["EN_gb"]), Lang::En, "대소문자와 밑줄");
        assert_eq!(first(&[]), Lang::En, "아무것도 모르면 영어");
        for lang in Lang::ALL {
            assert_eq!(Lang::from_key(lang.key()), Some(lang));
            assert_eq!(first(&[lang.locale()]), lang);
        }
        assert_eq!(Lang::from_key("fr"), None);
    }

    #[test]
    fn slots_are_filled_in_each_language() {
        let files = |count: usize| t!("{count}개 담음", count);
        assert_eq!(files(2), "2개 담음");
        with_lang(Lang::En, || {
            assert_eq!(files(1), "Added 1 file");
            assert_eq!(files(2), "Added 2 files");
        });
        with_lang(Lang::Ja, || assert_eq!(files(1), "1個のファイルを入れました"));
        with_lang(Lang::Zh, || assert_eq!(files(1), "已放入 1 个文件"));
        assert_eq!(files(1), "1개 담음", "끝나면 원래 언어");
        // 값에 중괄호가 있어도 다시 채우지 않는다
        assert_eq!(fill("{name}: {rate}", &[("name", "{rate}".into()), ("rate", "3".into())]), "{rate}: 3");
    }

    #[test]
    fn same_korean_can_differ_by_place() {
        with_lang(Lang::En, || assert_eq!((t!("고정"), t!("고정" @ "분류")), ("Pin", "Pinned")));
    }

    #[test]
    fn message_follows_the_language_when_shown() {
        let message = msg!("Claude 사용량 API 오류(HTTP {status})", status = 500);
        assert_eq!(message.to_string(), "Claude 사용량 API 오류(HTTP 500)");
        with_lang(Lang::En, || assert_eq!(message.to_string(), "Claude usage API error (HTTP 500)"));
        with_lang(Lang::En, || assert_eq!(Message::from("그대로").to_string(), "그대로"));
    }
}
