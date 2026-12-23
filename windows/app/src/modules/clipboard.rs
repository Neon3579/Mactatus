//! 클립보드 기록(맥 버전 ClipboardModule). 복사한 글·그림·파일을 이 PC에만 기록하고, 탭에서 누르면 다시 복사한다.
//! - 클립보드가 바뀔 때만 Windows가 알려 준다(AddClipboardFormatListener). 계속 확인하지 않는다
//! - 비밀번호 관리자가 "기록하지 말라"고 표시한 내용(ExcludeClipboardContentFromMonitorProcessing 등)은 저장하지 않는다
//! - 저장 파일은 Windows 데이터 보호 API로 암호화해서 이 사용자만 풀 수 있다(%LOCALAPPDATA%\Mactatus\Clipboard)
//! - 클립보드는 따로 스레드에서 읽는다. 내용을 달라고 할 때에야 만들어 주는 앱이 늦거나 멈춰도 아일랜드가 같이 멈추지 않게
//! - 기록 읽기·저장(암호화·파일 쓰기)은 저장 스레드에서 차례대로 한다

use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mactatus_core::island::clipboard::{self, ClipboardDisk, ClipboardItem, ClipboardKind};
use mactatus_core::uuid::Uuid;
use mactatus_core::{log, t, time};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::{ModuleEvent, Post, Signal, TIMER_CLIPBOARD};
use crate::clip;
use crate::image::{self, Image};

pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const MAX_TEXT_CHARS: usize = 1_000_000;
/// 탭에 보이는 줄 수
pub const VISIBLE_ROWS: usize = 40;
pub const THUMB_EDGE: u32 = 192;
/// 앱이 형식을 여러 번에 나눠 넣기도 해서 잠깐 기다렸다가 한 번 읽는다
const SETTLE_MS: u32 = 150;
/// 이보다 오래 읽고 있으면 멈춘 것으로 보고 새 스레드로 읽는다
const STUCK_AFTER: Duration = Duration::from_secs(10);

/// 클립보드 스레드에서 읽은 것(파일 목록 · PNG · 글 중 하나).
pub enum Captured {
    Files(Vec<String>),
    Image { png: Vec<u8>, hash: String },
    Text(String),
}

pub enum Update {
    Loaded(Vec<ClipboardItem>),
    /// (읽은 스레드 번호, 결과). `None`이면 기록할 것이 없음, `Err`면 다른 앱이 클립보드를 붙잡고 있음
    Read(u32, Result<Option<Captured>, ()>),
    /// 처음 보는 그림을 저장함(파일 이름, 해시, 복사한 때)
    ImageSaved(String, String, i64),
    Thumbnail(String, Option<Image>),
    /// 다시 복사할 파일 중 아직 있는 것
    CopyFiles(Uuid, Vec<String>),
}

type Job = Box<dyn FnOnce(&ClipboardDisk) + Send>;

pub struct Clipboard {
    hwnd: HWND,
    post: Post,
    pub items: Vec<ClipboardItem>,
    pub limit: usize,
    loaded: bool,
    discard_loaded: bool,
    listening: bool,
    own_sequence: u32,
    reader: Reader,
    reading_since: Option<Instant>,
    read_again: bool,
    retries: u32,
    storage: Option<Sender<Job>>,
    storage_thread: Option<JoinHandle<()>>,
    showing: bool,
    thumbnails: HashMap<String, Option<Image>>,
}

impl Clipboard {
    pub fn start(hwnd: HWND, post: Post, limit: usize) -> Clipboard {
        let (storage, jobs) = mpsc::channel::<Job>();
        let storage_thread = std::thread::Builder::new()
            .name("Mactatus 클립보드 저장".into())
            .spawn(move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let disk = ClipboardDisk::new(ClipboardDisk::default_folder(), Box::new(clip::protect), Box::new(clip::unprotect));
                while let Ok(job) = jobs.recv() {
                    job(&disk);
                }
                if initialized {
                    unsafe { CoUninitialize() };
                }
            })
            .ok();
        if storage_thread.is_none() {
            log::error("clipboard", "저장 스레드를 만들지 못했어요.");
        }
        let listening = unsafe { AddClipboardFormatListener(hwnd) }.is_ok();
        if !listening {
            log::error("clipboard", "클립보드 변경 알림을 받지 못해요.");
        }
        let clipboard = Clipboard {
            hwnd,
            reader: Reader::start(0, post.clone()),
            post,
            items: Vec::new(),
            limit,
            loaded: false,
            discard_loaded: false,
            listening,
            own_sequence: 0,
            reading_since: None,
            read_again: false,
            retries: 0,
            storage: Some(storage),
            storage_thread,
            showing: false,
            thumbnails: HashMap::new(),
        };
        let post = clipboard.post.clone();
        clipboard.store(move |disk| post(ModuleEvent::Clipboard(Update::Loaded(disk.load()))));
        clipboard
    }

    /// 스냅숏용 예시(클립보드를 지켜보지 않고, 저장하지 않는다).
    pub fn sample(post: Post, now: i64) -> Clipboard {
        let pinned = ClipboardItem { is_pinned: true, ..ClipboardItem::from_text("someone@example.com", now - 3 * 3_600_000) };
        let items = vec![
            ClipboardItem::from_text("cargo build -p mactatus --release", now - 60_000),
            ClipboardItem::from_files([t!("회의록.pdf"), t!("사진.jpg")].map(|name| format!("C:\\Sample\\{name}")).into(), now - 5 * 60_000),
            ClipboardItem::from_image("sample.png", "00", now - 40 * 60_000),
            pinned,
        ];
        Clipboard {
            hwnd: HWND::default(),
            reader: Reader { generation: 0, requests: mpsc::channel().0 },
            post,
            items,
            limit: 50,
            loaded: true,
            discard_loaded: false,
            listening: false,
            own_sequence: 0,
            reading_since: None,
            read_again: false,
            retries: 0,
            storage: None,
            storage_thread: None,
            showing: false,
            thumbnails: HashMap::new(),
        }
    }

    fn store(&self, job: impl FnOnce(&ClipboardDisk) + Send + 'static) {
        if let Some(storage) = &self.storage {
            let _ = storage.send(Box::new(job));
        }
    }

    /// 고정하지 않은 항목을 몇 개까지 남길지(설정).
    pub fn set_limit(&mut self, limit: usize, signals: &mut Vec<Signal>) {
        self.limit = limit;
        if !self.loaded {
            return;
        }
        let (kept, removed) = clipboard::trimmed(std::mem::take(&mut self.items), limit);
        self.items = kept;
        if !removed.is_empty() {
            self.save(removed);
            signals.push(Signal::Changed);
        }
    }

    /// WM_CLIPBOARDUPDATE: 잠깐 기다렸다가 읽는다.
    pub fn changed(&mut self) {
        self.retries = 0;
        self.schedule_read();
    }

    fn schedule_read(&self) {
        unsafe { SetTimer(self.hwnd, TIMER_CLIPBOARD, SETTLE_MS, None) };
    }

    /// 기다린 뒤: 클립보드 스레드에 읽어 달라고 한다.
    pub fn read(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CLIPBOARD);
        }
        if !self.loaded {
            self.read_again = true;
            return;
        }
        let sequence = clip::sequence();
        if sequence != 0 && sequence == self.own_sequence {
            return;
        }
        if let Some(since) = self.reading_since {
            // 앞의 읽기가 아직 안 끝남: 끝나면 한 번 더 읽는다. 너무 오래 걸리면 그 스레드는 놓아두고 새 스레드로
            if since.elapsed() < STUCK_AFTER {
                self.read_again = true;
                return;
            }
            log::error("clipboard", "클립보드를 읽다가 멈춰서 새 스레드로 읽어요.");
            self.reader = Reader::start(self.reader.generation + 1, self.post.clone());
        }
        self.reader.request();
        self.reading_since = Some(Instant::now());
    }

    pub fn handle(&mut self, update: Update, signals: &mut Vec<Signal>) {
        match update {
            Update::Loaded(stored) => {
                // 읽는 동안 "모두 지우기"를 눌렀으면 읽은 것은 버린다
                if !self.discard_loaded {
                    let (kept, _) = clipboard::trimmed(stored, self.limit);
                    self.items = kept;
                }
                self.loaded = true;
                self.request_thumbnails();
                signals.push(Signal::Changed);
                if std::mem::take(&mut self.read_again) {
                    self.schedule_read();
                }
            }
            Update::Read(generation, result) => {
                // 멈춘 것으로 보고 버린 읽기면 결과도 버린다
                if generation != self.reader.generation {
                    return;
                }
                self.reading_since = None;
                match result {
                    Err(()) => {
                        // 다른 앱이 클립보드를 붙잡고 있음: 조금 뒤에 다시
                        self.retries += 1;
                        if self.retries <= 3 {
                            self.schedule_read();
                        }
                        return;
                    }
                    Ok(captured) => {
                        self.retries = 0;
                        if let Some(captured) = captured {
                            self.add(captured, signals);
                        }
                    }
                }
                if std::mem::take(&mut self.read_again) {
                    self.schedule_read();
                }
            }
            Update::ImageSaved(name, hash, date) => self.insert(ClipboardItem::from_image(name, hash, date), signals),
            Update::Thumbnail(name, image) => {
                if self.thumbnails.contains_key(&name) && image.as_ref().is_some_and(|i| i.pixels.len() <= (THUMB_EDGE as usize).pow(2) * 4) {
                    self.thumbnails.insert(name, image);
                    signals.push(Signal::Changed);
                }
            }
            Update::CopyFiles(id, paths) => {
                if !paths.is_empty() && clip::write_files(self.hwnd, &paths) {
                    self.copied(id, signals);
                }
            }
        }
    }

    /// 읽은 내용을 기록 맨 앞에 넣는다. 처음 보는 그림은 저장하고 나서 넣는다.
    fn add(&mut self, captured: Captured, signals: &mut Vec<Signal>) {
        let now = time::now_ms();
        let item = match captured {
            Captured::Files(paths) => ClipboardItem::from_files(paths, now),
            Captured::Text(text) => ClipboardItem::from_text(text, now),
            Captured::Image { png, hash } => {
                let known = self.items.iter().find(|existing| existing.image_hash.as_deref() == Some(hash.as_str()));
                match known.and_then(|existing| existing.image_name.clone().map(|name| (name, existing.is_pinned))) {
                    Some((name, pinned)) => ClipboardItem { is_pinned: pinned, ..ClipboardItem::from_image(name, hash, now) },
                    None => {
                        let post = self.post.clone();
                        self.store(move |disk| {
                            if let Some(name) = disk.save_image(&png) {
                                post(ModuleEvent::Clipboard(Update::ImageSaved(name, hash, now)));
                            }
                        });
                        return;
                    }
                }
            }
        };
        self.insert(item, signals);
    }

    fn insert(&mut self, item: ClipboardItem, signals: &mut Vec<Signal>) {
        let (kept, removed) = clipboard::adding(item, std::mem::take(&mut self.items), self.limit);
        self.items = kept;
        self.save(removed);
        self.request_thumbnails();
        signals.push(Signal::Changed);
    }

    /// 지금 목록을 저장하고 빠진 것의 그림 파일을 지운다.
    fn save(&mut self, removed: Vec<ClipboardItem>) {
        let kept = self.items.clone();
        self.store(move |disk| {
            disk.discard(&removed);
            disk.save(&kept);
        });
        // 지워진 항목의 미리보기는 놓는다
        let items = &self.items;
        self.thumbnails.retain(|name, _| items.iter().any(|item| item.image_name.as_deref() == Some(name.as_str())));
    }

    pub fn set_showing(&mut self, showing: bool) {
        self.showing = showing;
        if showing {
            self.request_thumbnails();
        } else {
            self.thumbnails.clear();
        }
    }

    /// 보이는 그림 항목의 작은 미리보기를 저장 스레드에서 읽는다.
    fn request_thumbnails(&mut self) {
        if !self.showing { return; }
        // 80 × 192² × 4바이트 이내. 목록에서 밀린 항목의 미리보기는 버린다.
        self.thumbnails.retain(|name, _| self.items.iter().take(VISIBLE_ROWS * 2)
            .any(|item| item.image_name.as_ref() == Some(name)));
        for item in self.items.iter().take(VISIBLE_ROWS * 2) {
            let Some(name) = item.image_name.clone() else { continue };
            if self.thumbnails.contains_key(&name) {
                continue;
            }
            self.thumbnails.insert(name.clone(), None);
            let post = self.post.clone();
            if let Some(storage) = &self.storage {
                let _ = storage.send(Box::new(move |disk: &ClipboardDisk| {
                    let image = disk.load_image(&name).and_then(|bytes| image::decode(&bytes, THUMB_EDGE));
                    post(ModuleEvent::Clipboard(Update::Thumbnail(name, image)));
                }));
            }
        }
    }

    pub fn thumbnail(&self, name: &str) -> Option<&Image> {
        self.thumbnails.get(name).and_then(Option::as_ref)
    }

    pub fn index_of(&self, id: Uuid) -> Option<usize> {
        self.items.iter().position(|item| item.id == id)
    }

    // 동작

    /// 클립보드에 다시 넣는다(붙여넣기는 하지 않음). 글은 바로, 그림·파일은 저장 스레드에서 확인한 뒤.
    pub fn copy(&mut self, index: usize, signals: &mut Vec<Signal>) {
        let Some(item) = self.items.get(index).cloned() else { return };
        match item.kind {
            ClipboardKind::Text => {
                if clip::write_text(self.hwnd, item.text.as_deref().unwrap_or("")) {
                    self.copied(item.id, signals);
                }
            }
            ClipboardKind::Image => {
                let Some(name) = item.image_name.clone() else { return };
                let (post, id) = (self.post.clone(), item.id);
                self.store(move |disk| {
                    let Some(png) = disk.load_image(&name) else { return };
                    if let Some(image) = image::decode(&png, 0) {
                        post(ModuleEvent::WriteImage(png, image, Some(id)));
                    }
                });
            }
            ClipboardKind::Files => {
                // 네트워크 경로는 확인이 오래 걸릴 수 있다
                let (post, id, paths) = (self.post.clone(), item.id, item.paths.clone().unwrap_or_default());
                self.store(move |_| {
                    let existing: Vec<String> = paths.into_iter().filter(|path| std::path::Path::new(path).exists()).collect();
                    post(ModuleEvent::Clipboard(Update::CopyFiles(id, existing)));
                });
            }
        }
    }

    /// 다시 복사함: 내가 넣은 것은 기록하지 않고, 그 항목을 맨 앞으로 올린다.
    pub fn copied(&mut self, id: Uuid, signals: &mut Vec<Signal>) {
        self.own_sequence = clip::sequence();
        let Some(index) = self.index_of(id) else { return };
        let item = ClipboardItem { date: time::now_ms(), ..self.items[index].clone() };
        self.insert(item, signals);
    }

    pub fn toggle_pin(&mut self, index: usize, signals: &mut Vec<Signal>) {
        let Some(item) = self.items.get_mut(index) else { return };
        item.is_pinned = !item.is_pinned;
        self.save(Vec::new());
        signals.push(Signal::Changed);
    }

    pub fn delete(&mut self, index: usize, signals: &mut Vec<Signal>) {
        if index >= self.items.len() {
            return;
        }
        let removed = self.items.remove(index);
        self.save(vec![removed]);
        signals.push(Signal::Changed);
    }

    pub fn clear_unpinned(&mut self, signals: &mut Vec<Signal>) {
        let (kept, removed): (Vec<_>, Vec<_>) = std::mem::take(&mut self.items).into_iter().partition(|item| item.is_pinned);
        self.items = kept;
        self.save(removed);
        signals.push(Signal::Changed);
    }

    /// 설정의 "기록 모두 지우기"(고정한 것까지).
    pub fn clear_all(&mut self, signals: &mut Vec<Signal>) {
        if !self.loaded {
            self.discard_loaded = true;
        }
        self.items.clear();
        self.thumbnails.clear();
        self.store(|_| delete_stored());
        signals.push(Signal::Changed);
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CLIPBOARD);
            if self.listening {
                let _ = RemoveClipboardFormatListener(self.hwnd);
            }
        }
        // 남은 저장을 마치게 한다
        self.storage = None;
        if let Some(thread) = self.storage_thread.take() {
            let _ = thread.join();
        }
    }
}

/// 모듈이 꺼져 있을 때도 저장된 기록을 지울 수 있게.
pub fn delete_stored() {
    let folder = ClipboardDisk::default_folder();
    if folder.exists()
        && let Err(error) = std::fs::remove_dir_all(&folder)
    {
        log::error("clipboard", &format!("기록을 지우지 못했어요: {:?}", error.kind()));
    }
}

/// 클립보드를 읽는 스레드. 멈추면 버리고 새로 만든다(번호로 결과를 구분한다).
struct Reader {
    generation: u32,
    requests: Sender<()>,
}

impl Reader {
    fn start(generation: u32, post: Post) -> Reader {
        let (requests, receiver) = mpsc::channel::<()>();
        let spawned = std::thread::Builder::new().name("Mactatus 클립보드".into()).spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            while receiver.recv().is_ok() {
                // 쌓인 요청은 한 번으로
                while receiver.try_recv().is_ok() {}
                post(ModuleEvent::Clipboard(Update::Read(generation, read_clipboard())));
            }
            if initialized {
                unsafe { CoUninitialize() };
            }
        });
        if spawned.is_err() {
            log::error("clipboard", "클립보드 스레드를 만들지 못했어요.");
        }
        Reader { generation, requests }
    }

    fn request(&self) {
        let _ = self.requests.send(());
    }
}

/// 파일 > 그림 > 글 순서로 읽는다. 기록하지 말라는 표시가 있거나 읽을 것이 없으면 `None`.
fn read_clipboard() -> Result<Option<Captured>, ()> {
    let Some(opened) = clip::Opened::open(HWND::default(), 1) else { return Err(()) };
    let formats = opened.formats();
    if formats.is_empty() {
        return Ok(None);
    }
    let Some(names) = formats.iter().filter(|&&id| id >= 0xC000).map(|&id| clip::format_name(id)).collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    if clipboard::should_skip(&names, |name| opened.number(clip::register(name))) {
        return Ok(None);
    }
    let has = |format: u32| formats.contains(&format);
    if has(u32::from(CF_HDROP.0))
        && let Some(paths) = opened.files()
    {
        return Ok(Some(Captured::Files(paths)));
    }
    let png_format = clip::register("PNG");
    let png = if has(png_format) { opened.bytes(png_format) } else { None };
    let dib = if png.is_none() && has(u32::from(CF_DIB.0)) { opened.bytes(u32::from(CF_DIB.0)) } else { None };
    let text = if png.is_none() && dib.is_none() && has(u32::from(CF_UNICODETEXT.0)) { opened.text() } else { None };
    // 그림을 바꾸는 일은 클립보드를 닫고 나서 한다(다른 앱이 기다리지 않게)
    drop(opened);
    let png = png.filter(|bytes| !bytes.is_empty()).or_else(|| dib.and_then(|dib| clip::dib_to_png(&dib)).map(|(png, _)| png));
    if let Some(png) = png
        && let Some(hash) = clip::sha256_hex(&png)
    {
        return Ok(Some(Captured::Image { png, hash }));
    }
    Ok(text.filter(|text| text.chars().count() <= MAX_TEXT_CHARS && !text.trim().is_empty()).map(Captured::Text))
}
