//! 다운로드(맥 버전 DownloadsModule). 브라우저가 받는 중인 파일(.crdownload · .part 등)이 다운로드 폴더에 생기면
//! 미니에 이름과 속도를, 다 받아 원래 이름으로 바뀌면 잠깐 알린다. 탭에는 받는 중 목록과 최근 파일.
//! 전체 크기는 브라우저만 알아서 진행률(%)은 보여주지 못한다.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use mactatus_core::island::downloads::{DownloadItem, RateMeter, final_name, is_partial, is_worth_showing};
use mactatus_core::metrics::format;
use mactatus_core::{log, t};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE};
use windows::Win32::UI::Shell::FOLDERID_Downloads;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::watch::{Change, FileEntry, FolderWatch, recent_files};
use super::{ModuleEvent, Post, Signal, Source, TIMER_DOWNLOADS};
use crate::image;
use crate::island::{Flash, FlashIcon, Tab, Tint};

/// 이만큼 커지지 않으면 받기가 멈춘 것으로 보고 미니에서 뺀다.
const STALE_AFTER: Duration = Duration::from_secs(30);
/// 이만큼 멈춰 있으면 지켜보기도 그만둔다(폴더에 남은 받다 만 파일).
const FORGET_AFTER: Duration = Duration::from_secs(120);
const RECENT_COUNT: usize = 5;
const GLYPH_CHECK: char = '\u{E73E}';

struct Tracker {
    meter: RateMeter,
    bytes: u64,
    last_growth: Instant,
    started: Instant,
    /// 받기 시작한 것을 이미 보여줬는지(앱을 켜기 전부터 받던 것은 보여주지 않는다)
    shown: bool,
}

pub struct Downloads {
    hwnd: HWND,
    post: Post,
    pub folder: Option<PathBuf>,
    _watch: Option<FolderWatch>,
    partials: HashMap<String, Tracker>,
    pub active: Vec<DownloadItem>,
    pub recent: Vec<FileEntry>,
    clock: Instant,
    polling: bool,
}

impl Downloads {
    pub fn start(hwnd: HWND, post: Post) -> Downloads {
        let folder = crate::shell::known_folder(&FOLDERID_Downloads).filter(|folder| folder.is_dir());
        let watch = folder.as_deref().and_then(|folder| {
            let post = post.clone();
            let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            FolderWatch::start(folder, filter, move |changes| post(ModuleEvent::Folder(Source::Downloads, changes)))
        });
        if watch.is_none() {
            log::error("downloads", "다운로드 폴더를 지켜보지 못해요.");
        }
        let mut downloads =
            Downloads { hwnd, post, folder, _watch: watch, partials: HashMap::new(), active: Vec::new(), recent: Vec::new(), clock: Instant::now(), polling: false };
        // 켜기 전부터 받던 파일
        if let Some(folder) = downloads.folder.clone()
            && let Ok(entries) = std::fs::read_dir(folder)
        {
            for entry in entries.filter_map(Result::ok) {
                let fresh = entry.metadata().ok().and_then(|metadata| metadata.modified().ok()).and_then(|time| time.elapsed().ok()).is_some_and(|age| age < STALE_AFTER);
                let path = entry.path().to_string_lossy().into_owned();
                if fresh && is_partial(&path) {
                    downloads.seen(&path);
                }
            }
            downloads.partials.values_mut().for_each(|tracker| tracker.shown = true);
        }
        downloads.update();
        downloads.scan_recent();
        downloads
    }

    /// 스냅숏용 예시(파일·스레드 없음).
    pub fn sample(post: Post, now: i64) -> Downloads {
        let active = vec![DownloadItem {
            path: "C:\\Sample\\ubuntu.iso.crdownload".into(),
            name: Some("ubuntu-26.04-desktop-amd64.iso".into()),
            bytes: 1_234_567_890,
            bytes_per_second: Some(23_400_000.0),
        }];
        let recent = [
            (t!("회의록 2026-12-18.pdf"), 482_000, 3),
            ("Mactatus-design.fig", 12_400_000, 50),
            ("photo_0412.jpg", 3_100_000, 1560),
        ]
        .map(|(name, size, minutes)| FileEntry { path: format!("C:\\Sample\\{name}"), name: name.into(), size, time: now - minutes * 60_000 })
        .into();
        Downloads {
            hwnd: HWND::default(),
            post,
            folder: None,
            _watch: None,
            partials: HashMap::new(),
            active,
            recent,
            clock: Instant::now(),
            polling: false,
        }
    }

    /// 미니에 보일 이름과 속도.
    pub fn summary(&self) -> Option<(String, String)> {
        if self.active.is_empty() {
            return None;
        }
        let rate: f64 = self.active.iter().filter_map(|item| item.bytes_per_second).sum();
        let name = match self.active.as_slice() {
            [only] => only.name.clone().unwrap_or_else(|| t!("파일 받는 중").into()),
            items => t!("파일 {count}개 받는 중", count = items.len()),
        };
        Some((name, if rate > 0.0 { format::rate(rate) } else { t!("받는 중").into() }))
    }

    pub fn changed(&mut self, changes: Vec<Change>, signals: &mut Vec<Signal>) {
        for change in changes {
            match change {
                Change::Added(path) | Change::Modified(path) => self.seen(&path),
                Change::Removed(path) => {
                    // 지움 = 취소(다 받으면 지우지 않고 이름을 바꾼다)
                    self.partials.remove(&path);
                }
                Change::Renamed(old, new) => {
                    let tracker = self.partials.remove(&old);
                    if is_partial(&new) {
                        // "Unconfirmed 123.crdownload" → "이름.crdownload"처럼 받는 중에 이름만 정해짐
                        match tracker {
                            Some(tracker) => {
                                self.partials.insert(new, tracker);
                            }
                            None => self.seen(&new),
                        }
                    } else if is_partial(&old) && std::path::Path::new(&new).is_file() {
                        // 받는 중 이름에서 원래 이름으로 바뀜 = 다 받음
                        signals.push(Signal::Flash(finished(&new)));
                        self.scan_recent();
                    }
                }
                Change::Overflow => self.scan_recent(),
            }
        }
        self.update();
        signals.push(Signal::Changed);
    }

    fn seen(&mut self, path: &str) {
        if !is_partial(path) || self.partials.contains_key(path) {
            return;
        }
        let Some(bytes) = length(path) else { return };
        let now = Instant::now();
        let mut meter = RateMeter::new(Duration::from_secs(5));
        meter.add(now - self.clock, bytes);
        self.partials.insert(path.to_owned(), Tracker { meter, bytes, last_growth: now, started: now, shown: false });
        if !self.polling {
            self.polling = unsafe { SetTimer(self.hwnd, TIMER_DOWNLOADS, 1_000, None) } != 0;
        }
    }

    /// 1초마다 크기를 잰다(받는 중일 때만).
    pub fn poll(&mut self, signals: &mut Vec<Signal>) {
        let now = Instant::now();
        let elapsed = now - self.clock;
        self.partials.retain(|path, tracker| {
            let Some(bytes) = length(path) else { return false };
            if bytes != tracker.bytes {
                tracker.bytes = bytes;
                tracker.last_growth = now;
            }
            tracker.meter.add(elapsed, bytes);
            now - tracker.last_growth <= FORGET_AFTER
        });
        if self.partials.is_empty() && self.polling {
            self.polling = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DOWNLOADS);
            }
        }
        // 한동안 받고 있는 파일은 받기 시작한 것을 한 번 보여준다
        let mut started = false;
        for (path, tracker) in &mut self.partials {
            if !tracker.shown && is_worth_showing(path, now - tracker.started) {
                tracker.shown = true;
                started = true;
            }
        }
        self.update();
        if started { signals.push(Signal::Glance(Tab::Downloads)); }
        signals.push(Signal::Changed);
    }

    fn update(&mut self) {
        let now = Instant::now();
        let mut active: Vec<(&String, &Tracker)> = self.partials.iter().filter(|(_, tracker)| now - tracker.last_growth <= STALE_AFTER).collect();
        active.sort_by_key(|(_, tracker)| tracker.started);
        self.active = active
            .into_iter()
            .map(|(path, tracker)| DownloadItem { path: path.clone(), name: final_name(path), bytes: tracker.bytes, bytes_per_second: tracker.meter.bytes_per_second() })
            .collect();
    }

    /// 최근 파일을 다시 읽는다(작업 스레드에서).
    pub fn scan_recent(&self) {
        let Some(folder) = self.folder.clone() else { return };
        let post = self.post.clone();
        let _ = std::thread::Builder::new().name("Mactatus 다운로드 목록".into()).spawn(move || {
            let files = recent_files(&folder, RECENT_COUNT, |path| is_partial(path) || path.to_ascii_lowercase().ends_with(".tmp"));
            post(ModuleEvent::Recent(Source::Downloads, files));
        });
    }

    pub fn path(&self, index: u16) -> Option<&str> {
        self.recent.get(usize::from(index)).map(|file| file.path.as_str())
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        if self.polling {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DOWNLOADS);
            }
        }
    }
}

fn finished(path: &str) -> Flash {
    log::info("downloads", "다운로드 완료 알림");
    let name = mactatus_core::fmt::file_name(path).to_owned();
    let icon = image::shell_icon(path, 40).map_or(FlashIcon::Glyph(GLYPH_CHECK, Tint::Success), FlashIcon::Image);
    Flash { icon, title: name, detail: Some(t!("다 받음").into()), level: None, tab: Some(Tab::Downloads), duration_ms: 4_000 }
}

fn length(path: &str) -> Option<u64> {
    std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).map(|metadata| metadata.len())
}
