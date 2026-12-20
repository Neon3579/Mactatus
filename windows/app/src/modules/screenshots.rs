//! 스크린샷(맥 버전 ScreenshotModule). 스크린샷 폴더(캡처 도구·Win+PrtScn이 저장하는 곳)에 새 그림이 생기면
//! 미리보기를 잠깐 띄우고, 탭에는 최근 8장. 누르면 열고, 끌어서 다른 앱에 놓고, 오른쪽 클릭으로 복사·편집·휴지통.
//! 목록의 미리보기는 탐색기 축소판을 쓴다(OneDrive에만 있는 파일도 받지 않고 보인다).

use std::path::PathBuf;

use mactatus_core::{fmt, log};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_FILE_NAME;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::FOLDERID_Screenshots;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::watch::{Change, FileEntry, FolderWatch, recent_files};
use super::{ModuleEvent, Post, Signal, Source, TIMER_SCREENSHOT_FOLDER, TIMER_SCREENSHOT_SETTLE};
use crate::image::{self, Image};
use crate::island::{Flash, FlashIcon, Tab, Tint};

const EXTENSIONS: [&str; 6] = [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp"];
pub const RECENT_COUNT: usize = 8;
/// 새 파일이 다 써질 때까지 기다리는 시간
const SETTLE_MS: u32 = 400;
/// 아직 한 번도 찍지 않아 폴더가 없으면 가끔 다시 본다(폴더를 만들지는 않는다)
const FOLDER_CHECK_MS: u32 = 5 * 60_000;
const GLYPH: char = '\u{E9A6}';

pub fn is_image(path: &str) -> bool {
    EXTENSIONS.iter().any(|extension| extension.eq_ignore_ascii_case(fmt::extension(path)))
}

pub struct Screenshots {
    hwnd: HWND,
    post: Post,
    pub folder: Option<PathBuf>,
    watch: Option<FolderWatch>,
    pending: Option<String>,
    pub recent: Vec<FileEntry>,
    checked: Vec<FileEntry>,
    pub hashes: std::collections::VecDeque<(String, String)>,
}

impl Screenshots {
    pub fn start(hwnd: HWND, post: Post) -> Screenshots {
        let mut screenshots = Screenshots { hwnd, post, folder: None, watch: None, pending: None, recent: Vec::new(), checked: Vec::new(), hashes: Default::default() };
        screenshots.watch_folder();
        screenshots
    }

    /// 스냅숏용 예시(미리보기 없이 빈 칸).
    pub fn sample(post: Post, now: i64) -> Screenshots {
        let recent = (0..6).map(|index| FileEntry {
            path: format!("C:\\Sample\\스크린샷 {index}.png"),
            name: format!("스크린샷 {index}.png"),
            size: 0,
            time: now - index * 37 * 60_000,
        }).collect();
        Screenshots { hwnd: HWND::default(), post, folder: None, watch: None, pending: None, recent, checked: Vec::new(), hashes: Default::default() }
    }

    /// 스크린샷 폴더를 지켜본다. 폴더가 없으면 가끔 다시 본다.
    pub fn watch_folder(&mut self) {
        if self.watch.is_some() {
            return;
        }
        self.folder = crate::shell::known_folder(&FOLDERID_Screenshots);
        let Some(folder) = self.folder.clone().filter(|folder| folder.is_dir()) else {
            unsafe { SetTimer(self.hwnd, TIMER_SCREENSHOT_FOLDER, FOLDER_CHECK_MS, None) };
            return;
        };
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_SCREENSHOT_FOLDER);
        }
        let post = self.post.clone();
        self.watch = FolderWatch::start(&folder, FILE_NOTIFY_CHANGE_FILE_NAME, move |changes| post(ModuleEvent::Folder(Source::Screenshots, changes)));
        if self.watch.is_none() {
            log::error("screenshots", "스크린샷 폴더를 지켜보지 못해요.");
        }
        self.scan_recent();
    }

    pub fn changed(&mut self, changes: Vec<Change>) {
        let mut rescan = false;
        for change in changes {
            match change {
                Change::Added(path) | Change::Renamed(_, path) if is_image(&path) => {
                    // 여러 장이 한꺼번에 오면 마지막 것만 알린다
                    self.pending = Some(path);
                    unsafe { SetTimer(self.hwnd, TIMER_SCREENSHOT_SETTLE, SETTLE_MS, None) };
                }
                Change::Removed(_) | Change::Renamed(..) | Change::Overflow => rescan = true,
                _ => {}
            }
        }
        if rescan {
            self.scan_recent();
        }
    }

    /// 다 써졌을 때: 그림을 작게 읽어서(작업 스레드) 알린다.
    pub fn settled(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_SCREENSHOT_SETTLE);
        }
        let Some(path) = self.pending.take().filter(|path| std::path::Path::new(path).is_file()) else { return };
        let post = self.post.clone();
        let _ = std::thread::Builder::new().name("Mactatus 스크린샷 미리보기".into()).spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            let bytes = read_image(&path);
            let hash = bytes.as_deref().and_then(crate::clip::sha256_hex);
            let preview = bytes.as_deref().and_then(|bytes| image::decode(bytes, 96));
            if initialized {
                unsafe { CoUninitialize() };
            }
            post(ModuleEvent::Screenshot(path, hash, preview));
        });
        self.scan_recent();
    }

    /// 미리보기를 읽음: 알린다.
    pub fn preview_ready(&self, preview: Option<Image>, signals: &mut Vec<Signal>) {
        let icon = preview.map_or(FlashIcon::Glyph(GLYPH, Tint::Primary), FlashIcon::Image);
        signals.push(Signal::Flash(Flash { icon, title: "스크린샷 저장됨".into(), detail: None, level: None, tab: Some(Tab::Clipboard), duration_ms: 4_000 }));
    }

    /// 재실행 후에도 복사 시각과 가까운 로컬 원본만 백그라운드에서 확인한다.
    pub fn check_originals(&mut self, clipboard: &super::clipboard::Clipboard) {
        self.checked.retain(|file| self.recent.contains(file));
        let mut batch = Vec::new();
        for file in &self.recent {
            if self.checked.contains(file) || !clipboard.items.iter().any(|item|
                item.image_hash.is_some() && item.date.abs_diff(file.time) < 10_000) {
                continue;
            }
            self.checked.push(file.clone());
            self.hashes.retain(|(path, _)| path != &file.path);
            batch.push(file.clone());
        }
        if batch.is_empty() { return; }
        let post = self.post.clone();
        let _ = std::thread::Builder::new().name("Mactatus 원본 확인".into()).spawn(move || {
            use std::os::windows::fs::MetadataExt;
            use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN};
            for file in batch {
                let Ok(meta) = std::fs::metadata(&file.path) else { continue };
                let cloud = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN;
                if meta.file_attributes() & cloud.0 != 0 || meta.len() != file.size { continue; }
                if let Some(hash) = read_image(&file.path).as_deref().and_then(crate::clip::sha256_hex) {
                    post(ModuleEvent::OriginalHash(file, hash));
                }
            }
        });
    }

    pub fn original(&self, hash: &str, date: i64) -> Option<&str> {
        self.recent.iter().find(|file| date.abs_diff(file.time) < 10_000 &&
            self.hashes.iter().any(|(path, value)| path == &file.path && value == hash))
            .map(|file| file.path.as_str())
    }

    pub fn remember_hash(&mut self, path: String, hash: Option<String>) {
        self.hashes.retain(|(known, _)| known != &path);
        if let Some(hash) = hash {
            self.hashes.push_front((path, hash));
            self.hashes.truncate(RECENT_COUNT);
        }
    }

    pub fn scan_recent(&self) {
        let Some(folder) = self.folder.clone().filter(|folder| folder.is_dir()) else { return };
        let post = self.post.clone();
        let _ = std::thread::Builder::new().name("Mactatus 스크린샷 목록".into()).spawn(move || {
            let files = recent_files(&folder, RECENT_COUNT, |path| !is_image(path));
            post(ModuleEvent::Recent(Source::Screenshots, files));
        });
    }

    pub fn path(&self, index: u16) -> Option<&str> {
        self.recent.get(usize::from(index)).map(|file| file.path.as_str())
    }
}

impl Drop for Screenshots {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_SCREENSHOT_SETTLE);
            let _ = KillTimer(self.hwnd, TIMER_SCREENSHOT_FOLDER);
        }
    }
}

fn read_image(path: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    const LIMIT: u64 = 64 << 20;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > LIMIT { return None; }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= LIMIT).then_some(bytes)
}

/// 그림 파일 자체를 클립보드에 넣는다(작업 스레드에서 읽고, 넣기는 UI 스레드에서).
pub fn copy_image(path: &str, post: &Post) {
    let path = path.to_owned();
    let post = post.clone();
    let _ = std::thread::Builder::new().name("Mactatus 그림 복사".into()).spawn(move || {
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let result = read_image(&path).and_then(|bytes| {
            let image = image::decode(&bytes, 0)?;
            // PNG 파일이면 그대로, 아니면 PNG로 바꾼다
            let png = if fmt::extension(&path).eq_ignore_ascii_case(".png") { bytes } else { image::encode_png(image.width, image.height, &image.pixels).ok()? };
            Some((png, image))
        });
        if initialized {
            unsafe { CoUninitialize() };
        }
        match result {
            Some((png, image)) => post(ModuleEvent::WriteImage(png, image, None)),
            None => log::error("screenshots", "그림을 읽지 못했어요."),
        }
    });
}

#[test]
fn original_link_is_rebuilt_without_a_new_alert() {
    use std::sync::{Arc, mpsc};
    let (tx, rx) = mpsc::channel();
    let post: Post = Arc::new(move |event| { let _ = tx.send(event); });
    let mut shots = Screenshots::sample(post.clone(), 100_000);
    let mut clipboard = super::clipboard::Clipboard::sample(post, 100_000);
    let path = std::env::temp_dir().join(format!("mactatus-original-{}.png", std::process::id()));
    let bytes = b"local screenshot fixture";
    let mut file = std::fs::File::create_new(&path).unwrap();
    std::io::Write::write_all(&mut file, bytes).unwrap();
    drop(file);
    let hash = crate::clip::sha256_hex(bytes).unwrap();
    clipboard.items = vec![mactatus_core::island::clipboard::ClipboardItem::from_image("a.png", hash.clone(), 100_001)];
    shots.recent.truncate(1);
    shots.recent[0].path = path.to_string_lossy().into_owned();
    shots.recent[0].size = bytes.len() as u64;
    shots.check_originals(&clipboard);
    let result = rx.recv_timeout(std::time::Duration::from_secs(3));
    std::fs::remove_file(&path).unwrap();
    let Ok(ModuleEvent::OriginalHash(file, digest)) = result else { panic!("expected a silent hash result") };
    shots.remember_hash(file.path, Some(digest));
    assert_eq!(shots.original(&hash, 100_001), path.to_str());
    assert_eq!(shots.original(&hash, 110_000), None);
    assert_eq!(shots.original("other", 100_001), None);
}
