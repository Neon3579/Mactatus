//! 파일 트레이(맥 버전 FileTrayModule): 아일랜드로 끌어 온 파일을 잠깐 담아 두었다가 끌어서 꺼낸다.
//! 목록은 이 PC(`%LOCALAPPDATA%\Mactatus\Tray`)에만 저장한다. 설정에 따라 복사본을 만들고, 정한 시간이 지나면 비운다.

use mactatus_core::island::tray::{self, TrayDisk, TrayItem};
use mactatus_core::{fmt, log, t, time};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::{ModuleEvent, Post, Signal, TIMER_TRAY_EXPIRY};
use crate::island::{Flash, FlashIcon, Tab, Tint};

const EXPIRY_CHECK_MS: u32 = 10 * 60_000;
const GLYPH: char = '\u{E7B8}';

pub struct Tray {
    hwnd: HWND,
    post: Post,
    disk: TrayDisk,
    pub items: Vec<TrayItem>,
    pub keeps_copies: bool,
    clear_hours: i32,
}

impl Tray {
    pub fn start(hwnd: HWND, post: Post, keeps_copies: bool, clear_hours: i32) -> Tray {
        let disk = TrayDisk::default_location();
        let items = disk.load().into_iter().filter(TrayDisk::exists).collect();
        unsafe { SetTimer(hwnd, TIMER_TRAY_EXPIRY, EXPIRY_CHECK_MS, None) };
        let mut tray = Tray { hwnd, post, disk, items, keeps_copies, clear_hours };
        tray.remove_expired();
        tray
    }

    /// 스냅숏용 예시(목록을 저장하지 않는다).
    pub fn sample(post: Post, now: i64) -> Tray {
        let names = [t!("보고서 초안.docx"), t!("예산 2027.xlsx"), t!("로고.png"), t!("발표 자료.pptx"), "notes.txt"];
        let items = names
            .iter()
            .map(|name| TrayItem { id: mactatus_core::uuid::Uuid::new_v4(), path: format!("C:\\Sample\\{name}"), is_copy: false, added_at: now })
            .collect();
        Tray { hwnd: HWND::default(), post, disk: TrayDisk::new(std::env::temp_dir()), items, keeps_copies: false, clear_hours: 0 }
    }

    pub fn configure(&mut self, keeps_copies: bool, clear_hours: i32) {
        self.keeps_copies = keeps_copies;
        if self.clear_hours != clear_hours {
            self.clear_hours = clear_hours;
            self.remove_expired();
        }
    }

    /// 끌어 놓은 파일을 담는다(복사는 오래 걸릴 수 있어 작업 스레드에서).
    pub fn drop_files(&self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let (disk, copy, post) = (self.disk.clone(), self.keeps_copies, self.post.clone());
        let _ = std::thread::Builder::new().name("Mactatus 파일 트레이".into()).spawn(move || {
            let now = time::now_ms();
            let added: Vec<TrayItem> = paths.iter().filter_map(|path| disk.make_item(path, copy, now)).collect();
            post(ModuleEvent::TrayAdded(added));
        });
    }

    /// 작업 스레드가 담을 항목을 만들었음.
    pub fn added(&mut self, added: Vec<TrayItem>, signals: &mut Vec<Signal>) {
        if added.is_empty() {
            return;
        }
        // 같은 원본을 다시 담으면 예전 복사본은 지운다
        let replaced: Vec<TrayItem> =
            self.items.iter().filter(|existing| added.iter().any(|item| fmt::eq_ignore_case(&item.path, &existing.path))).cloned().collect();
        self.items = tray::adding(&added, &self.items);
        self.disk.save(&self.items);
        for item in replaced.iter().filter(|item| !self.items.contains(item)) {
            self.disk.discard(item);
        }
        let label = t!("{count}개 담음", count = added.len());
        signals.push(Signal::Flash(Flash { icon: FlashIcon::Glyph(GLYPH, Tint::Primary), title: label, detail: None, level: None, tab: Some(Tab::FileTray), duration_ms: 2_000 }));
        signals.push(Signal::Changed);
    }

    pub fn remove_expired(&mut self) {
        let expired = tray::expired(&self.items, self.clear_hours, time::now_ms());
        if !expired.is_empty() {
            self.remove(&expired);
        }
    }

    /// 그사이 옮겨지거나 지워진 파일은 뺀다(탭을 열 때).
    pub fn remove_missing(&mut self) {
        let missing: Vec<TrayItem> = self.items.iter().filter(|item| !TrayDisk::exists(item)).cloned().collect();
        if !missing.is_empty() {
            self.remove(&missing);
        }
    }

    pub fn remove(&mut self, removed: &[TrayItem]) {
        self.items.retain(|item| !removed.contains(item));
        self.disk.save(&self.items);
        for item in removed {
            self.disk.discard(item);
        }
    }

    pub fn remove_all(&mut self) {
        let all = std::mem::take(&mut self.items);
        self.remove(&all);
        log::info("tray", "파일 트레이를 비웠어요.");
    }

    pub fn item(&self, index: u16) -> Option<&TrayItem> {
        self.items.get(usize::from(index))
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TRAY_EXPIRY);
        }
    }
}
