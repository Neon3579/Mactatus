//! 클립보드 기록. 이 PC(`%LOCALAPPDATA%\Mactatus\Clipboard`)에만 저장하고, 글·그림은 앱이 준
//! 보호 함수(Windows 데이터 보호 API: 이 사용자만 풀 수 있음)로 암호화해서 쓴다.
//! 비밀번호 관리자 등이 "기록하지 말라"고 표시한 내용은 기록하지 않는다.
//! 기록 파일은 C#판과 같은 모양(키는 PascalCase, 종류는 "Text"·"Image"·"Files")이라 예전 기록을 그대로 읽는다.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use crate::fmt;
use crate::json::Json;
use crate::log;
use crate::paths;
use crate::t;
use crate::time;
use crate::usage::format::parse_date;
use crate::uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipboardKind {
    Text,
    Image,
    Files,
}

impl ClipboardKind {
    const ALL: [ClipboardKind; 3] = [ClipboardKind::Text, ClipboardKind::Image, ClipboardKind::Files];

    fn name(self) -> &'static str {
        match self {
            ClipboardKind::Text => "Text",
            ClipboardKind::Image => "Image",
            ClipboardKind::Files => "Files",
        }
    }

    /// 이름(대소문자 무시) 또는 순번.
    fn from_json(value: &Json) -> Option<ClipboardKind> {
        match value {
            Json::String(text) => ClipboardKind::ALL.into_iter().find(|kind| kind.name().eq_ignore_ascii_case(text.trim())),
            _ => usize::try_from(value.i64()?).ok().and_then(|index| ClipboardKind::ALL.get(index).copied()),
        }
    }
}

/// 클립보드 기록 하나.
#[derive(Clone, PartialEq)]
pub struct ClipboardItem {
    pub id: Uuid,
    pub kind: ClipboardKind,
    pub text: Option<String>,
    /// 기록 폴더에 저장한 그림 파일 이름(그림일 때)
    pub image_name: Option<String>,
    /// 같은 그림을 두 번 기록하지 않으려고 남기는 SHA-256(16진수)
    pub image_hash: Option<String>,
    pub paths: Option<Vec<String>>,
    pub date: i64,
    pub is_pinned: bool,
}

/// 기록 내용(글·파일 경로)은 디버그 출력에도 넣지 않는다.
impl std::fmt::Debug for ClipboardItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardItem")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("text_chars", &self.text.as_ref().map(|text| text.chars().count()))
            .field("image_name", &self.image_name)
            .field("paths", &self.paths.as_ref().map(Vec::len))
            .field("date", &self.date)
            .field("is_pinned", &self.is_pinned)
            .finish()
    }
}

impl ClipboardItem {
    fn new(kind: ClipboardKind, now: i64) -> ClipboardItem {
        ClipboardItem { id: Uuid::new_v4(), kind, text: None, image_name: None, image_hash: None, paths: None, date: now, is_pinned: false }
    }

    pub fn from_text(text: impl Into<String>, now: i64) -> ClipboardItem {
        ClipboardItem { text: Some(text.into()), ..ClipboardItem::new(ClipboardKind::Text, now) }
    }

    pub fn from_image(name: impl Into<String>, hash: impl Into<String>, now: i64) -> ClipboardItem {
        ClipboardItem { image_name: Some(name.into()), image_hash: Some(hash.into()), ..ClipboardItem::new(ClipboardKind::Image, now) }
    }

    pub fn from_files(paths: Vec<String>, now: i64) -> ClipboardItem {
        ClipboardItem { paths: Some(paths), ..ClipboardItem::new(ClipboardKind::Files, now) }
    }

    /// 목록에 보일 한 줄.
    pub fn summary(&self) -> String {
        match self.kind {
            ClipboardKind::Text => self.text.as_deref().unwrap_or("").split('\n').map(str::trim).find(|line| !line.is_empty()).unwrap_or("").to_owned(),
            ClipboardKind::Image => t!("이미지" @ "종류").to_owned(),
            ClipboardKind::Files => match self.paths.as_deref() {
                Some([only]) => fmt::display_name(only).to_owned(),
                Some([first, rest @ ..]) => t!("{name} 외 {count}개", name = fmt::display_name(first), count = rest.len()),
                _ => t!("파일" @ "종류").to_owned(),
            },
        }
    }

    /// 같은 내용인지(같은 글·같은 파일들·같은 그림).
    pub fn same_content(&self, other: &ClipboardItem) -> bool {
        self.kind == other.kind
            && match self.kind {
                ClipboardKind::Text => self.text == other.text,
                ClipboardKind::Image => self.image_hash.is_some() && self.image_hash == other.image_hash,
                ClipboardKind::Files => {
                    let (left, right) = (self.paths.as_deref().unwrap_or(&[]), other.paths.as_deref().unwrap_or(&[]));
                    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| fmt::eq_ignore_case(a, b))
                }
            }
    }

    pub(super) fn matches_query(&self, lowercase_query: &str) -> bool {
        lowercase_query.is_empty() || self.search_text().to_lowercase().contains(lowercase_query)
    }

    fn search_text(&self) -> Cow<'_, str> {
        match self.kind {
            ClipboardKind::Text => Cow::Borrowed(self.text.as_deref().unwrap_or("")),
            ClipboardKind::Image => Cow::Borrowed(t!("이미지 그림" @ "검색어")),
            ClipboardKind::Files => Cow::Owned(self.paths.as_deref().unwrap_or(&[]).join(" ")),
        }
    }

    fn to_json(&self) -> Json {
        Json::object([
            ("Id", Json::from(self.id.to_string())),
            ("Kind", Json::from(self.kind.name())),
            ("Text", Json::from(self.text.clone())),
            ("ImageName", Json::from(self.image_name.clone())),
            ("ImageHash", Json::from(self.image_hash.clone())),
            ("Paths", Json::from(self.paths.clone())),
            ("Date", Json::from(time::format_iso_utc(self.date))),
            ("IsPinned", Json::from(self.is_pinned)),
        ])
    }

    /// 기록 파일의 항목 하나. 종류를 모르거나 내용이 없으면 버린다.
    fn from_json(value: &Json) -> Option<ClipboardItem> {
        let text = |key: &str| value[key].str().map(str::to_owned);
        let kind = &value["Kind"];
        let item = ClipboardItem {
            id: value["Id"].str().and_then(Uuid::parse).unwrap_or_else(Uuid::new_v4),
            kind: if kind.is_null() { ClipboardKind::Text } else { ClipboardKind::from_json(kind)? },
            text: text("Text"),
            image_name: text("ImageName"),
            image_hash: text("ImageHash"),
            paths: value["Paths"].as_array().map(|paths| paths.iter().filter_map(Json::str).map(str::to_owned).collect()),
            date: value["Date"].str().and_then(parse_date).unwrap_or(0),
            is_pinned: value["IsPinned"].bool().unwrap_or(false),
        };
        let has_content = match item.kind {
            ClipboardKind::Text => item.text.is_some(),
            ClipboardKind::Image => item.image_name.is_some(),
            ClipboardKind::Files => item.paths.as_ref().is_some_and(|paths| !paths.is_empty()),
        };
        has_content.then_some(item)
    }
}

/// 비밀번호 관리자 등이 "기록하지 말라"고 표시하는 클립보드 형식(Windows 클립보드 기록·클라우드 동기화가 따르는 약속).
pub const EXCLUDE_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const VIEWER_IGNORE_FORMAT: &str = "Clipboard Viewer Ignore";
/// `CanIncludeInClipboardHistory`가 1(기록 허용)인 경우에만 기록한다.
/// 값이 읽히지 않거나(1바이트·빈 값 등) 다른 값이면 기록 금지로 본다(fail-closed).
pub const HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";

/// 기록하면 안 되는 내용인지. `formats`는 클립보드에 있는 등록 형식 이름들, `read_number`는 그 형식의 숫자 값.
pub fn should_skip<S: AsRef<str>>(formats: &[S], read_number: impl Fn(&str) -> Option<u32>) -> bool {
    let has = |name: &str| formats.iter().any(|format| format.as_ref().eq_ignore_ascii_case(name));
    if has(EXCLUDE_FORMAT) || has(VIEWER_IGNORE_FORMAT) {
        return true;
    }
    has(HISTORY_FORMAT) && read_number(HISTORY_FORMAT) != Some(1)
}

/// 새 항목을 맨 앞에 넣는다. 같은 내용은 하나만 남기고(고정 여부는 이어받음),
/// 고정하지 않은 항목이 `limit`개를 넘으면 오래된 것부터 뺀다. 빠진 항목도 돌려준다(그림 파일 정리용).
pub fn adding(item: ClipboardItem, mut items: Vec<ClipboardItem>, limit: usize) -> (Vec<ClipboardItem>, Vec<ClipboardItem>) {
    let mut added = item;
    let mut removed = Vec::new();
    if let Some(index) = items.iter().position(|existing| existing.same_content(&added)) {
        let duplicate = items.remove(index);
        added.is_pinned = duplicate.is_pinned;
        // 같은 그림이면 새로 저장한 파일 대신 예전 파일을 지운다
        if duplicate.image_name.is_some() && duplicate.image_name != added.image_name {
            removed.push(duplicate);
        }
    }
    items.insert(0, added);
    let (kept, trimmed) = trimmed(items, limit);
    removed.extend(trimmed);
    (kept, removed)
}

/// 고정하지 않은 항목을 앞에서부터 `limit`개만 남긴다(개수 설정을 줄였을 때). 남긴 것과 뺀 것.
pub fn trimmed(items: Vec<ClipboardItem>, limit: usize) -> (Vec<ClipboardItem>, Vec<ClipboardItem>) {
    let mut unpinned = 0;
    items.into_iter().partition(|entry| {
        if entry.is_pinned {
            return true;
        }
        unpinned += 1;
        unpinned <= limit
    })
}

/// 고정한 것을 먼저, 그다음 최신 순(목록 순서). 검색어가 있으면 글·파일 이름에 들어 있는 것만(대소문자 무시).
pub fn filtered<'a>(items: &'a [ClipboardItem], query: &str) -> Vec<&'a ClipboardItem> {
    let query = query.trim().to_lowercase();
    let (pinned, others): (Vec<_>, Vec<_>) = items
        .iter()
        .filter(|item| item.matches_query(&query))
        .partition(|item| item.is_pinned);
    pinned.into_iter().chain(others).collect()
}

/// 암호화·해독 함수(앱은 Windows 데이터 보호 API를 쓴다). 실패하면 `None`.
pub type Transform = Box<dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync>;

/// 기록 파일(`history.dat`)과 그림(`Images\*.dat`)을 두는 폴더. 둘 다 암호화해서 쓴다.
pub struct ClipboardDisk {
    folder: PathBuf,
    protect: Transform,
    unprotect: Transform,
}

impl ClipboardDisk {
    pub fn new(folder: impl Into<PathBuf>, protect: Transform, unprotect: Transform) -> ClipboardDisk {
        ClipboardDisk { folder: folder.into(), protect, unprotect }
    }

    /// `%LOCALAPPDATA%\Mactatus\Clipboard`
    pub fn default_folder() -> PathBuf {
        paths::mactatus_local().join("Clipboard")
    }

    fn list_path(&self) -> PathBuf {
        self.folder.join("history.dat")
    }

    fn images_folder(&self) -> PathBuf {
        self.folder.join("Images")
    }

    pub fn load(&self) -> Vec<ClipboardItem> {
        let Some(bytes) = paths::read_file(&self.list_path()).and_then(|stored| (self.unprotect)(&stored)) else { return Vec::new() };
        match Json::parse(&bytes) {
            Some(Json::Array(items)) => items.iter().filter_map(ClipboardItem::from_json).collect(),
            Some(Json::Null) => Vec::new(),
            _ => {
                log::error("clipboard", "클립보드 기록을 읽지 못했어요.");
                Vec::new()
            }
        }
    }

    pub fn save(&self, items: &[ClipboardItem]) -> bool {
        let json = Json::Array(items.iter().map(ClipboardItem::to_json).collect());
        self.write(&self.list_path(), json.to_compact().as_bytes())
    }

    /// 그림(PNG)을 저장하고 이름을 돌려준다.
    pub fn save_image(&self, png: &[u8]) -> Option<String> {
        let name = format!("{}.dat", Uuid::new_v4().simple());
        self.write(&self.images_folder().join(&name), png).then_some(name)
    }

    pub fn load_image(&self, name: &str) -> Option<Vec<u8>> {
        if !is_plain_name(name) {
            return None;
        }
        paths::read_file(&self.images_folder().join(name)).and_then(|stored| (self.unprotect)(&stored))
    }

    /// 빠진 항목의 그림 파일을 지운다.
    pub fn discard<'a>(&self, items: impl IntoIterator<Item = &'a ClipboardItem>) {
        for name in items.into_iter().filter_map(|item| item.image_name.as_deref()).filter(|name| is_plain_name(name)) {
            match std::fs::remove_file(self.images_folder().join(name)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    log::error("clipboard", &format!("그림 파일을 지우지 못했어요: {:?}", error.kind()));
                }
                _ => {}
            }
        }
    }

    fn write(&self, path: &Path, plain: &[u8]) -> bool {
        let Some(bytes) = (self.protect)(plain) else {
            log::error("clipboard", "클립보드 기록을 암호화하지 못했어요.");
            return false;
        };
        paths::write_atomic(path, &bytes)
            .inspect_err(|error| log::error("clipboard", &format!("클립보드 기록을 저장하지 못했어요: {:?}", error.kind())))
            .is_ok()
    }
}

/// 기록 파일에 적힌 이름이 폴더 밖을 가리키지 않게 한다.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && name == fmt::file_name(name) && !name.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn texts(items: &[ClipboardItem]) -> Vec<&str> {
        items.iter().map(|item| item.text.as_deref().unwrap_or("")).collect()
    }

    #[test]
    fn skips_secrets_and_keeps_limit() {
        assert!(should_skip(&[EXCLUDE_FORMAT, "UnicodeText"], |_| None), "비밀번호 관리자 표시");
        assert!(should_skip(&[VIEWER_IGNORE_FORMAT], |_| None), "Clipboard Viewer Ignore");
        assert!(should_skip(&[HISTORY_FORMAT], |_| Some(0)), "기록 금지(0)");
        assert!(should_skip(&[HISTORY_FORMAT], |_| None), "읽히지 않는 값도 기록 금지로 본다");
        assert!(should_skip(&[HISTORY_FORMAT], |_| Some(2)), "1이 아닌 값도 기록 금지로 본다");
        assert!(!should_skip(&[HISTORY_FORMAT], |_| Some(1)), "기록 허용(1)");
        assert!(!should_skip(&["UnicodeText"], |_| None), "보통 글");

        let now = testing::now();
        let pinned = ClipboardItem { is_pinned: true, ..ClipboardItem::from_text("고정", now) };
        let mut items = vec![pinned];
        for index in 0..3 {
            items = adding(ClipboardItem::from_text(format!("글 {index}"), now), items, 2).0;
        }
        assert_eq!(texts(&items), ["글 2", "글 1", "고정"], "고정 빼고 2개");

        let (again, _) = adding(ClipboardItem::from_text("고정", now), items.clone(), 2);
        assert_eq!(again[0].text.as_deref(), Some("고정"), "같은 글은 맨 앞으로");
        assert!(again[0].is_pinned, "고정 이어받기");
        assert_eq!(again.len(), 3, "하나만 남김");

        let image = ClipboardItem::from_image("a.dat", "abc", now);
        let same_image = ClipboardItem::from_image("b.dat", "abc", now);
        let (with_image, _) = adding(image, Vec::new(), 5);
        let (replaced, removed) = adding(same_image, with_image, 5);
        assert_eq!(replaced[0].image_name.as_deref(), Some("b.dat"), "같은 그림은 새것만");
        assert_eq!(removed.iter().map(|item| item.image_name.as_deref()).collect::<Vec<_>>(), [Some("a.dat")], "예전 그림 파일 지움");

        // 개수 설정을 줄이면 고정한 것은 남기고 오래된 것부터 뺀다
        let (kept, removed) = trimmed(items, 1);
        assert_eq!(texts(&kept), ["글 2", "고정"], "줄인 개수");
        assert_eq!(texts(&removed), ["글 1"], "뺀 항목");
    }

    #[test]
    fn summary_and_search() {
        let now = testing::now();
        assert_eq!(ClipboardItem::from_text("\n  \n 둘째 줄 \r\n셋째", now).summary(), "둘째 줄", "비어 있지 않은 첫 줄");
        assert_eq!(ClipboardItem::from_files(vec![r"C:\a.txt".into(), r"C:\b.txt".into()], now).summary(), "a.txt 외 1개", "파일 여러 개");
        assert_eq!(ClipboardItem::from_files(vec![r"C:\x\folder\".into()], now).summary(), "folder", "폴더 하나");
        assert_eq!(ClipboardItem::from_image("x.dat", "h", now).summary(), "이미지", "그림");
        assert!(
            ClipboardItem::from_files(vec![r"C:\A.txt".into()], now).same_content(&ClipboardItem::from_files(vec![r"c:\a.TXT".into()], now)),
            "파일 경로는 대소문자 무시"
        );
        assert!(!ClipboardItem::from_text("a", now).same_content(&ClipboardItem::from_text("A", now)), "글은 그대로 비교");

        let items = [ClipboardItem::from_text("Hello World", now), ClipboardItem { is_pinned: true, ..ClipboardItem::from_text("안녕", now) }];
        let found = |query: &str| filtered(&items, query).into_iter().map(|item| item.text.as_deref().unwrap_or("")).collect::<Vec<_>>();
        assert_eq!(found(""), ["안녕", "Hello World"], "고정 먼저");
        assert_eq!(found(" world "), ["Hello World"], "대소문자 무시 검색");
        assert!(found("없는 말").is_empty(), "없음");
    }

    /// 시험용 보호: 바이트를 뒤집는다(앱은 Windows 데이터 보호 API를 쓴다).
    fn flip() -> Transform {
        Box::new(|bytes: &[u8]| -> Option<Vec<u8>> { Some(bytes.iter().map(|value| !value).collect()) })
    }

    #[test]
    fn disk_protects_content() {
        let root = testing::temp_dir("clip");
        let now = testing::now();
        let disk = ClipboardDisk::new(&root, flip(), flip());
        let item = ClipboardItem::from_text("비밀 아닌 글", now);
        assert!(disk.save(std::slice::from_ref(&item)));
        let raw = std::fs::read(root.join("history.dat")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("비밀 아닌 글"), "파일에 글이 그대로 남지 않음");
        assert_eq!(disk.load(), [item], "다시 읽기");

        let name = disk.save_image(&[1, 2, 3]).expect("그림 저장");
        assert_eq!(disk.load_image(&name), Some(vec![1, 2, 3]), "그림 내용");
        assert_eq!(disk.load_image(r"..\settings.json"), None, "폴더 밖 이름은 거부");
        assert_eq!(disk.load_image("../settings.json"), None, "폴더 밖 이름은 거부(/)");
        disk.discard(&[ClipboardItem::from_image(name.clone(), "h", now)]);
        assert_eq!(disk.load_image(&name), None, "지운 그림");

        let failing = ClipboardDisk::new(&root, Box::new(|_: &[u8]| -> Option<Vec<u8>> { None }), flip());
        assert!(!failing.save(&[]), "암호화하지 못하면 쓰지 않음");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_csharp_history() {
        let root = testing::temp_dir("clip-cs");
        // C#판(System.Text.Json + JsonStringEnumConverter)이 쓴 모양. 마지막 항목은 모르는 종류.
        let text = r#"[{"Id":"0f8fad5b-d9cb-469f-a165-70867728950e","Kind":"Files","Text":null,"ImageName":null,"ImageHash":null,"Paths":["C:\\a.txt","C:\\b.txt"],"Date":"2026-12-19T21:15:30.1234567+09:00","IsPinned":true},{"Id":"7c9e6679-7425-40de-944b-e07fc1f90ae7","Kind":"Image","Text":null,"ImageName":"x.dat","ImageHash":"abc","Paths":null,"Date":"2026-12-19T21:15:31+09:00","IsPinned":false},{"Kind":"Oops","Text":"?"}]"#;
        let identity = || -> Transform { Box::new(|bytes: &[u8]| Some(bytes.to_vec())) };
        std::fs::write(root.join("history.dat"), text).unwrap();
        let items = ClipboardDisk::new(&root, identity(), identity()).load();
        assert_eq!(items.len(), 2, "모르는 종류는 건너뜀");
        assert_eq!(items[0].kind, ClipboardKind::Files);
        assert!(items[0].is_pinned);
        assert_eq!(items[0].summary(), "a.txt 외 1개");
        assert_eq!(items[0].date, testing::date("2026-12-19T12:15:30.123Z"));
        assert_eq!(items[1].image_hash.as_deref(), Some("abc"));

        // 다시 쓴 것도 같은 모양(PascalCase 키, 종류 이름)
        let disk = ClipboardDisk::new(&root, identity(), identity());
        assert!(disk.save(&items));
        let saved = String::from_utf8(std::fs::read(root.join("history.dat")).unwrap()).unwrap();
        assert!(saved.starts_with(r#"[{"Id":"0f8fad5b-d9cb-469f-a165-70867728950e","Kind":"Files","Text":null,"#), "{saved}");
        assert_eq!(disk.load(), items, "다시 읽기");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
