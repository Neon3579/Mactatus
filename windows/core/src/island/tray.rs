//! 파일 트레이: 잠깐 담아 두는 파일 목록. 목록은 이 PC(`%LOCALAPPDATA%\Mactatus\Tray`)에만 저장한다.
//! 목록 파일은 C#판과 같은 모양(`tray.json`, 키는 PascalCase)이라 예전 목록을 그대로 읽는다.

use std::path::{Component, Path, PathBuf};

use crate::fmt;
use crate::json::Json;
use crate::log;
use crate::paths;
use crate::time::{self, HOUR};
use crate::usage::format::parse_date;
use crate::uuid::Uuid;

/// 파일 트레이에 담긴 파일 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayItem {
    pub id: Uuid,
    /// 원본 또는 Mactatus가 보관한 복사본의 위치
    pub path: String,
    /// Mactatus가 복사해 보관하는 파일인지(트레이에서 빼거나 비우면 지운다)
    pub is_copy: bool,
    pub added_at: i64,
}

impl TrayItem {
    pub fn name(&self) -> &str {
        fmt::display_name(&self.path)
    }

    fn to_json(&self) -> Json {
        Json::object([
            ("Id", Json::from(self.id.to_string())),
            ("Path", Json::from(self.path.as_str())),
            ("IsCopy", Json::from(self.is_copy)),
            ("AddedAt", Json::from(time::format_iso_utc(self.added_at))),
        ])
    }

    fn from_json(value: &Json) -> Option<TrayItem> {
        Some(TrayItem {
            id: value["Id"].str().and_then(Uuid::parse).unwrap_or_else(Uuid::new_v4),
            path: value["Path"].str().filter(|path| !path.is_empty())?.to_owned(),
            is_copy: value["IsCopy"].bool().unwrap_or(false),
            added_at: value["AddedAt"].str().and_then(parse_date).unwrap_or(0),
        })
    }
}

/// 담기: 같은 파일은 다시 담지 않고 맨 앞으로 올린다.
pub fn adding(added: &[TrayItem], items: &[TrayItem]) -> Vec<TrayItem> {
    let mut result = items.to_vec();
    for item in added.iter().rev() {
        result.retain(|existing| !fmt::eq_ignore_case(&existing.path, &item.path));
        result.insert(0, item.clone());
    }
    result
}

/// 자동 비우기: 담은 지 `hours`시간이 지난 것(0이면 비우지 않음).
pub fn expired(items: &[TrayItem], hours: i32, now: i64) -> Vec<TrayItem> {
    if hours <= 0 {
        return Vec::new();
    }
    items.iter().filter(|item| now.saturating_sub(item.added_at) > i64::from(hours) * HOUR).cloned().collect()
}

/// 트레이 목록과 복사본을 두는 폴더.
#[derive(Clone, Debug)]
pub struct TrayDisk {
    folder: PathBuf,
}

impl TrayDisk {
    pub fn new(folder: impl Into<PathBuf>) -> TrayDisk {
        TrayDisk { folder: folder.into() }
    }

    /// `%LOCALAPPDATA%\Mactatus\Tray`
    pub fn default_location() -> TrayDisk {
        TrayDisk::new(paths::mactatus_local().join("Tray"))
    }

    fn list_path(&self) -> PathBuf {
        self.folder.join("tray.json")
    }

    fn files_folder(&self) -> PathBuf {
        self.folder.join("Files")
    }

    pub fn load(&self) -> Vec<TrayItem> {
        let Some(bytes) = paths::read_file(&self.list_path()) else { return Vec::new() };
        match Json::parse(&bytes) {
            Some(Json::Array(items)) => items.iter().filter_map(TrayItem::from_json).collect(),
            Some(Json::Null) => Vec::new(),
            _ => {
                log::error("tray", "트레이 목록을 읽지 못했어요.");
                Vec::new()
            }
        }
    }

    pub fn save(&self, items: &[TrayItem]) -> bool {
        let json = Json::Array(items.iter().map(TrayItem::to_json).collect());
        paths::write_atomic(&self.list_path(), json.to_pretty().as_bytes())
            .inspect_err(|error| log::error("tray", &format!("트레이 목록을 저장하지 못했어요: {:?}", error.kind())))
            .is_ok()
    }

    /// 담을 항목을 만든다. 복사 모드면 보관 폴더로 복사한다(폴더는 복사하지 않고 원본을 가리킨다).
    pub fn make_item(&self, path: &str, copy: bool, now: i64) -> Option<TrayItem> {
        let id = Uuid::new_v4();
        let source = Path::new(path);
        if !copy || source.is_dir() {
            return source.exists().then(|| TrayItem { id, path: path.to_owned(), is_copy: false, added_at: now });
        }
        let folder = self.files_folder().join(id.simple());
        let destination = folder.join(fmt::file_name(path));
        match std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(source, &destination)) {
            Ok(_) => Some(TrayItem { id, path: destination.to_string_lossy().into_owned(), is_copy: true, added_at: now }),
            Err(error) => {
                let _ = std::fs::remove_dir_all(&folder);
                log::error("tray", &format!("파일을 복사하지 못했어요: {:?}", error.kind()));
                None
            }
        }
    }

    /// 파일이 아직 있는지(옮겨지거나 지워졌으면 목록에서 뺀다).
    pub fn exists(item: &TrayItem) -> bool {
        Path::new(&item.path).exists()
    }

    /// 복사본이면 보관 폴더에서 지운다(원본은 건드리지 않는다).
    pub fn discard(&self, item: &TrayItem) {
        if !item.is_copy {
            return;
        }
        // 보관 폴더 안의 복사본만 지운다
        let Some(parent) = Path::new(&item.path).parent() else { return };
        if !is_inside(parent, &self.files_folder()) {
            return;
        }
        if let Err(error) = std::fs::remove_dir_all(parent) {
            log::error("tray", &format!("복사본을 지우지 못했어요: {:?}", error.kind()));
        }
    }
}

/// `path`가 `root` 폴더 안(같은 폴더는 아님)인지. `..`이 들어 있으면 믿지 않는다.
fn is_inside(path: &Path, root: &Path) -> bool {
    if path.components().any(|component| component == Component::ParentDir) {
        return false;
    }
    let (Ok(path), Ok(root)) = (std::path::absolute(path), std::path::absolute(root)) else { return false };
    let mut root = root.to_string_lossy().into_owned();
    if !root.ends_with(std::path::MAIN_SEPARATOR) {
        root.push(std::path::MAIN_SEPARATOR);
    }
    fmt::starts_with_ignore_case(&path.to_string_lossy(), &root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn item(path: &str, added_at: i64) -> TrayItem {
        TrayItem { id: Uuid::new_v4(), path: path.to_owned(), is_copy: false, added_at }
    }

    #[test]
    fn adds_to_front_and_expires() {
        let now = testing::now();
        let old = item(r"C:\a.txt", now - 30 * HOUR);
        let recent = item(r"C:\b.txt", now - HOUR);
        let again = item(r"c:\A.TXT", now);
        let items = adding(std::slice::from_ref(&again), &[old.clone(), recent.clone()]);
        assert_eq!(items.iter().map(|item| item.path.as_str()).collect::<Vec<_>>(), [r"c:\A.TXT", r"C:\b.txt"], "같은 파일은 맨 앞으로 하나만");
        assert_eq!(expired(&[old.clone(), recent.clone()], 24, now).iter().map(|item| item.id).collect::<Vec<_>>(), [old.id], "24시간 지난 것");
        assert!(expired(std::slice::from_ref(&old), 0, now).is_empty(), "0이면 안 비움");
        assert_eq!(old.name(), "a.txt", "이름");
        assert_eq!(item(r"C:\x\folder\", now).name(), "folder", "폴더 이름");
    }

    #[test]
    fn disk_copies_and_discards() {
        let root = testing::temp_dir("tray");
        let now = testing::now();
        let source = root.join("note.txt");
        std::fs::write(&source, "hello").unwrap();
        let source_text = source.to_str().unwrap();
        let disk = TrayDisk::new(root.join("Tray"));

        let copy = disk.make_item(source_text, true, now).expect("복사본");
        assert!(copy.is_copy && Path::new(&copy.path).is_file() && copy.path != source_text, "보관 폴더에 복사");
        let reference = disk.make_item(source_text, false, now).expect("원본 참조");
        assert_eq!(reference.path, source_text, "원본 경로");
        assert_eq!(disk.make_item(root.join("없음.txt").to_str().unwrap(), false, now), None, "없는 파일");
        assert_eq!(disk.make_item(root.join("없음.txt").to_str().unwrap(), true, now), None, "없는 파일 복사");

        assert!(disk.save(&[copy.clone(), reference.clone()]));
        assert_eq!(disk.load(), [copy.clone(), reference.clone()], "저장·불러오기");

        disk.discard(&reference);
        assert!(source.is_file(), "원본은 지우지 않음");
        disk.discard(&TrayItem { is_copy: true, ..reference.clone() });
        assert!(source.is_file(), "보관 폴더 밖은 복사본 표시가 있어도 지우지 않음");
        disk.discard(&copy);
        assert!(!Path::new(&copy.path).exists(), "복사본은 지움");
        assert_eq!(std::fs::read_dir(root.join("Tray").join("Files")).unwrap().count(), 0, "복사본 폴더도 지움");

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_csharp_list() {
        let root = testing::temp_dir("tray-cs");
        // C#판(System.Text.Json, WriteIndented)이 쓴 모양
        let text = r#"[
  {
    "Id": "0f8fad5b-d9cb-469f-a165-70867728950e",
    "Path": "C:\\Users\\a\\note.txt",
    "IsCopy": false,
    "AddedAt": "2026-12-19T21:15:30.1234567+09:00",
    "Name": "note.txt"
  },
  {
    "Id": "7c9e6679-7425-40de-944b-e07fc1f90ae7",
    "Path": "",
    "IsCopy": false,
    "AddedAt": "2026-12-19T21:15:30+09:00"
  }
]"#;
        std::fs::write(root.join("tray.json"), text).unwrap();
        let items = TrayDisk::new(&root).load();
        assert_eq!(items.len(), 1, "경로 없는 항목은 버림");
        assert_eq!(items[0].id.to_string(), "0f8fad5b-d9cb-469f-a165-70867728950e");
        assert_eq!(items[0].path, r"C:\Users\a\note.txt");
        assert_eq!(items[0].added_at, testing::date("2026-12-19T12:15:30.123Z"));

        std::fs::write(root.join("tray.json"), "{broken").unwrap();
        assert!(TrayDisk::new(&root).load().is_empty(), "깨진 목록");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
