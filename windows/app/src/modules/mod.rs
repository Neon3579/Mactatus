//! 아일랜드의 기능 모듈(맥 버전 Modules): 알림·음악·상태 알림·다운로드·파일 트레이·스크린샷·클립보드·블루투스.
//! 모듈은 UI 스레드에서 앱이 들고 있고, 자료를 읽는 일은 각자 작업 스레드에서 해서 [`ModuleEvent`]로 보낸다.
//! 모듈이 바뀌면 [`Signal`]을 남기고, 앱이 그것을 아일랜드에 넘긴다(다시 그리기·잠깐 알림).

pub(crate) mod banners;
pub mod bluetooth;
pub mod clipboard;
pub mod downloads;
pub mod icons;
pub mod media;
pub mod notifications;
pub mod screenshots;
pub mod status;
pub mod tray;
pub mod watch;

use std::sync::Arc;

use mactatus_core::island::tray::TrayItem;
use mactatus_core::settings::Settings;
use mactatus_core::uuid::Uuid;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::POWERBROADCAST_SETTING;
use windows::Win32::UI::WindowsAndMessaging::{WM_APP, WM_DEVICECHANGE, WM_TIMER};

use crate::image::Image;
use crate::island::{Flash, Tab, Target};
use bluetooth::Bluetooth;
use clipboard::Clipboard;
use downloads::Downloads;
use icons::{Icons, Look};
use media::Media;
use notifications::Notifications;
use screenshots::Screenshots;
use status::Status;
use tray::Tray;
use watch::{Change, FileEntry};

/// 모듈이 메시지 창에 보내는 것(wParam은 모듈마다 정한 번호).
pub const WM_MODULE: u32 = WM_APP + 20;

// 메시지 창 타이머(앱 것은 100 아래)
pub const TIMER_DOWNLOADS: usize = 100;
pub const TIMER_SCREENSHOT_SETTLE: usize = 101;
pub const TIMER_SCREENSHOT_FOLDER: usize = 102;
pub const TIMER_TRAY_EXPIRY: usize = 103;
pub const TIMER_CLIPBOARD: usize = 104;
pub const TIMER_BLUETOOTH: usize = 105;

// 목록 항목 메뉴에서 "휴지통으로 보내기"의 번호
const RECYCLE_DOWNLOAD: u32 = 3;
const RECYCLE_SCREENSHOT: u32 = 4;

/// 작업 스레드에서 UI 스레드로 보내는 함수.
pub type Post = Arc<dyn Fn(ModuleEvent) + Send + Sync>;

/// 지켜보는 폴더.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Downloads,
    Screenshots,
}

/// 작업 스레드가 보내는 결과.
pub enum ModuleEvent {
    Notifications(notifications::Update),
    Media(media::Update),
    /// 볼륨이나 기본 출력 장치가 바뀜(값은 모듈이 모아 둔 것을 읽는다)
    Volume,
    /// 파일 아이콘·미리보기(키, 그림)
    Icon(String, Option<Image>),
    Folder(Source, Vec<Change>),
    Recent(Source, Vec<FileEntry>),
    OriginalHash(FileEntry, String),
    /// 새 스크린샷의 작은 미리보기
    Screenshot(String, Option<String>, Option<Image>),
    TrayAdded(Vec<TrayItem>),
    Clipboard(clipboard::Update),
    Bluetooth(bluetooth::Update),
    /// 그림을 클립보드에 넣는다(PNG, 그림, 클립보드 기록에서 다시 복사한 것이면 그 항목)
    WriteImage(Vec<u8>, Image, Option<Uuid>),
}

/// 모듈이 앱에 알리는 것.
pub enum Signal {
    /// 보이는 내용이 바뀜
    Changed,
    Flash(Flash),
}

/// 누른 결과 앱이 할 일.
#[derive(Default)]
pub struct Response {
    /// 아일랜드를 접는다(다른 앱으로 넘어가는 일: 파일 열기·복사 등)
    pub collapse: bool,
}

impl Response {
    fn collapse() -> Response {
        Response { collapse: true }
    }
}

pub struct Modules {
    hwnd: HWND,
    post: Post,
    pub notifications: Option<Notifications>,
    pub media: Option<Media>,
    pub status: Option<Status>,
    pub downloads: Option<Downloads>,
    pub screenshots: Option<Screenshots>,
    pub tray: Option<Tray>,
    pub clipboard: Option<Clipboard>,
    pub bluetooth: Option<Bluetooth>,
    shown: Option<Tab>,
    icons: Option<Icons>,
    signals: Vec<Signal>,
}

impl Modules {
    pub fn new(hwnd: HWND, post: Post) -> Modules {
        Modules {
            hwnd,
            post,
            notifications: None,
            media: None,
            status: None,
            downloads: None,
            screenshots: None,
            tray: None,
            clipboard: None,
            bluetooth: None,
            shown: None,
            icons: None,
            signals: Vec::new(),
        }
    }

    /// 스냅숏용: 파일 탭마다 예시 내용을 채운다(파일·클립보드·블루투스를 건드리지 않는다).
    pub fn sample(now: i64) -> Modules {
        let post: Post = Arc::new(|_| {});
        let mut modules = Modules::new(HWND::default(), post.clone());
        modules.downloads = Some(Downloads::sample(post.clone(), now));
        modules.screenshots = Some(Screenshots::sample(post.clone(), now));
        modules.tray = Some(Tray::sample(post.clone(), now));
        modules.clipboard = Some(Clipboard::sample(post.clone(), now));
        modules.bluetooth = Some(Bluetooth::sample(post));
        modules
    }

    /// 설정에 맞게 모듈을 켜고 끈다(아일랜드가 꺼져 있으면 모두 끈다).
    pub fn apply(&mut self, settings: &Settings) {
        let island = settings.island_enabled;
        let (hwnd, post) = (self.hwnd, self.post.clone());
        let quiet = settings.notifications_quiet_mode && settings.island_hotzone && settings.island_alerts;
        toggle(&mut self.notifications, island && settings.notifications_enabled, || {
            Notifications::start(post.clone(), quiet)
        });
        if let Some(notifications) = &mut self.notifications {
            notifications.set_quiet_mode(quiet);
        }
        toggle(&mut self.media, island && settings.media_enabled, || Media::start(post.clone()));
        toggle(&mut self.status, island && settings.status_enabled, || Status::start(hwnd, settings.status_volume, &post));
        if let Some(status) = &mut self.status {
            status.set_volume(settings.status_volume, &post);
        }
        if !island { self.shown = None; }
        toggle(&mut self.downloads, island && settings.downloads_enabled, || Downloads::start(hwnd, post.clone()));
        toggle(&mut self.screenshots, island && settings.screenshots_enabled, || Screenshots::start(hwnd, post.clone()));
        let clear_hours = settings.file_tray_clear_hours;
        toggle(&mut self.tray, island && settings.file_tray_enabled, || Tray::start(hwnd, post.clone(), settings.file_tray_keeps_copies, clear_hours));
        if let Some(tray) = &mut self.tray {
            tray.configure(settings.file_tray_keeps_copies, clear_hours);
        }
        let limit = settings.clipboard_limit.max(1) as usize;
        toggle(&mut self.clipboard, island && settings.clipboard_enabled, || Clipboard::start(hwnd, post.clone(), limit));
        if let Some(clipboard) = &mut self.clipboard {
            clipboard.set_limit(limit, &mut self.signals);
        }
        toggle(&mut self.bluetooth, island && settings.bluetooth_enabled, || Bluetooth::start(hwnd, post.clone()));
        self.sync_previews();
        self.signals.push(Signal::Changed);
    }

    /// 설정의 "클립보드 기록 모두 지우기"(기능을 꺼 두었으면 저장된 파일만 지운다).
    pub fn clear_clipboard(&mut self) {
        match &mut self.clipboard {
            Some(clipboard) => clipboard.clear_all(&mut self.signals),
            None => clipboard::delete_stored(),
        }
    }

    /// 펼친 화면에 이 탭이 있는지.
    pub fn has(&self, tab: Tab) -> bool {
        match tab {
            Tab::Usage | Tab::System | Tab::Guide => true,
            Tab::Notifications => self.notifications.is_some(),
            Tab::Media => self.media.is_some(),
            Tab::Downloads => self.downloads.is_some(),
            Tab::FileTray => self.tray.is_some(),
            Tab::Screenshots => self.screenshots.is_some(),
            Tab::Clipboard => self.clipboard.is_some() || self.screenshots.is_some(),
            Tab::Bluetooth => self.bluetooth.as_ref().is_some_and(Bluetooth::has_radio),
        }
    }

    /// 다운로드 중이면 미니에 보일 이름과 속도.
    pub fn download_summary(&self) -> Option<(String, String)> {
        self.downloads.as_ref().and_then(Downloads::summary)
    }

    /// 파일 아이콘·미리보기(읽어 둔 것만).
    pub fn icon(&self, path: &str, look: Look) -> Option<&Image> {
        self.icons.as_ref().and_then(|icons| icons.get(path, look))
    }

    // 파일 탭을 열 때만 탐색기 미리보기를 읽고, 닫으면 이미지 버퍼를 놓는다.
    fn sync_previews(&mut self) {
        let files = matches!(self.shown, Some(Tab::Downloads | Tab::FileTray | Tab::Screenshots | Tab::Clipboard));
        toggle(&mut self.icons, files, || Icons::start(self.post.clone()));
        if let Some(clipboard) = &mut self.clipboard {
            clipboard.set_showing(self.shown == Some(Tab::Clipboard));
        }
        self.request_icons();
    }

    /// 목록에 보이는 파일의 아이콘·미리보기를 읽어 달라고 한다(이미 있으면 그대로).
    fn request_icons(&mut self) {
        if self.shown == Some(Tab::Clipboard)
            && let (Some(shots), Some(clipboard)) = (&mut self.screenshots, &self.clipboard)
        {
            shots.check_originals(clipboard);
        }
        let Some(icons) = &mut self.icons else { return };
        if self.shown == Some(Tab::Downloads) && let Some(downloads) = &self.downloads {
            for file in &downloads.recent {
                icons.request(&file.path, Look::Icon);
            }
        }
        if matches!(self.shown, Some(Tab::Clipboard | Tab::Screenshots)) && let Some(screenshots) = &self.screenshots {
            for file in &screenshots.recent {
                icons.request(&file.path, Look::Thumbnail);
            }
        }
        if self.shown == Some(Tab::FileTray) && let Some(tray) = &self.tray {
            for item in &tray.items {
                icons.request(&item.path, Look::Icon);
            }
        }
        if self.shown == Some(Tab::Clipboard) && let Some(clipboard) = &self.clipboard {
            for item in clipboard.items.iter().take(clipboard::VISIBLE_ROWS * 2) {
                if let Some(first) = item.paths.as_ref().and_then(|paths| paths.first()) {
                    icons.request(first, Look::Icon);
                }
            }
        }
    }

    /// 목록 항목의 오른쪽 클릭 메뉴(번호, 이름). 이름이 비어 있으면 구분선.
    pub fn menu_items(&self, target: Target) -> Vec<(u32, String)> {
        let Target::Item(tab, index) = target else { return Vec::new() };
        let items: &[(u32, &str)] = match tab {
            Tab::Downloads if self.downloads.as_ref().and_then(|module| module.path(index)).is_some() => {
                &[(0, "열기"), (1, "폴더에서 보기"), (2, "복사"), (99, ""), (RECYCLE_DOWNLOAD, "휴지통으로 보내기")]
            }
            Tab::Screenshots if self.screenshots.as_ref().and_then(|module| module.path(index)).is_some() => {
                &[(0, "열기"), (1, "복사"), (2, "편집"), (3, "폴더에서 보기"), (99, ""), (RECYCLE_SCREENSHOT, "휴지통으로 보내기")]
            }
            Tab::FileTray if self.tray.as_ref().and_then(|module| module.item(index)).is_some() => {
                &[(0, "열기"), (1, "폴더에서 보기"), (2, "복사"), (99, ""), (3, "트레이에서 빼기")]
            }
            Tab::Clipboard => {
                let Some(item) = self.clipboard.as_ref().and_then(|module| module.items.get(usize::from(index))) else { return Vec::new() };
                let pin = if item.is_pinned { "고정 해제" } else { "고정" };
                let mut menu = vec![(0, "복사".into()), (1, pin.into())];
                if item.image_hash.as_deref().and_then(|hash| self.screenshots.as_ref()?.original(hash, item.date)).is_some() {
                    menu.push((3, "원본 폴더에서 보기".into()));
                }
                menu.extend([(99, String::new()), (2, "기록에서 지우기".into())]);
                return menu;
            }
            _ => return Vec::new(),
        };
        items.iter().map(|(id, label)| (*id, (*label).to_owned())).collect()
    }

    /// 목록 항목 메뉴에서 "휴지통으로 보내기"를 골랐으면 그 파일. Windows가 확인 창을 띄울 수 있어서
    /// 앱이 상태를 놓고 [`crate::shell::recycle`]을 부른 뒤 [`menu_command`](Self::menu_command)로 목록을 새로 읽는다.
    pub fn recycle_path(&self, target: Target, command: u32) -> Option<String> {
        let path = match (target, command) {
            (Target::Item(Tab::Downloads, index), RECYCLE_DOWNLOAD) => self.downloads.as_ref()?.path(index)?,
            (Target::Item(Tab::Screenshots, index), RECYCLE_SCREENSHOT) => self.screenshots.as_ref()?.path(index)?,
            _ => return None,
        };
        Some(path.to_owned())
    }

    /// 목록 항목 메뉴에서 고름. "휴지통으로 보내기"는 앱이 이미 보냈으므로([`recycle_path`](Self::recycle_path)) 목록만 다시 읽는다.
    pub fn menu_command(&mut self, target: Target, command: u32) -> Response {
        let Target::Item(tab, index) = target else { return Response::default() };
        let mut response = Response::default();
        match tab {
            Tab::Downloads if command == RECYCLE_DOWNLOAD => {
                if let Some(downloads) = &self.downloads {
                    downloads.scan_recent();
                }
            }
            Tab::Screenshots if command == RECYCLE_SCREENSHOT => {
                if let Some(screenshots) = &self.screenshots {
                    screenshots.scan_recent();
                }
            }
            Tab::Downloads => {
                let Some(path) = self.downloads.as_ref().and_then(|module| module.path(index)).map(str::to_owned) else { return response };
                response = self.file_command(&path, command, &[0, 1, 2]);
            }
            Tab::Screenshots => {
                let Some(path) = self.screenshots.as_ref().and_then(|module| module.path(index)).map(str::to_owned) else { return response };
                match command {
                    1 => screenshots::copy_image(&path, &self.post),
                    2 => {
                        crate::shell::edit_path(&path);
                        response = Response::collapse();
                    }
                    // 열기 · 폴더에서 보기(번호를 파일 공통 동작에 맞춘다)
                    0 => response = self.file_command(&path, 0, &[0]),
                    3 => response = self.file_command(&path, 1, &[1]),
                    _ => {}
                }
            }
            Tab::FileTray => {
                let Some(item) = self.tray.as_ref().and_then(|module| module.item(index)).cloned() else { return response };
                match command {
                    3 => {
                        if let Some(tray) = &mut self.tray {
                            tray.remove(std::slice::from_ref(&item));
                        }
                    }
                    _ => response = self.file_command(&item.path, command, &[0, 1, 2]),
                }
            }
            Tab::Clipboard => {
                let Some(clipboard) = &mut self.clipboard else { return response };
                let index = usize::from(index);
                match command {
                    0 => {
                        clipboard.copy(index, &mut self.signals);
                        response = Response::collapse();
                    }
                    1 => clipboard.toggle_pin(index, &mut self.signals),
                    2 => clipboard.delete(index, &mut self.signals),
                    3 => {
                        if let Some(item) = clipboard.items.get(index)
                            && let Some(hash) = item.image_hash.as_deref()
                            && let Some(path) = self.screenshots.as_ref().and_then(|shots| shots.original(hash, item.date)).map(str::to_owned)
                        {
                            response = self.file_command(&path, 1, &[1]);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        self.request_icons();
        self.signals.push(Signal::Changed);
        response
    }

    /// 파일 공통 동작: 0 열기 · 1 폴더에서 보기 · 2 복사. `allowed`에 없는 번호는 무시한다.
    fn file_command(&self, path: &str, command: u32, allowed: &[u32]) -> Response {
        if !allowed.contains(&command) {
            return Response::default();
        }
        match command {
            0 => {
                crate::shell::open_path(path);
                Response::collapse()
            }
            1 => {
                crate::shell::reveal(path);
                Response::collapse()
            }
            2 => {
                crate::clip::write_files(self.hwnd, &[path.to_owned()]);
                Response::default()
            }
            _ => Response::default(),
        }
    }

    /// 끌어서 꺼낼 파일.
    pub fn drag_paths(&self, target: Target) -> Vec<String> {
        let path = match target {
            Target::Item(Tab::Downloads, index) => self.downloads.as_ref().and_then(|module| module.path(index)),
            Target::Item(Tab::Screenshots, index) => self.screenshots.as_ref().and_then(|module| module.path(index)),
            Target::Item(Tab::FileTray, index) => self.tray.as_ref().and_then(|module| module.item(index)).map(|item| item.path.as_str()),
            _ => None,
        };
        path.map(|path| vec![path.to_owned()]).unwrap_or_default()
    }

    /// 아일랜드로 끌어 놓은 파일(파일 트레이에 담는다).
    pub fn drop_files(&mut self, paths: Vec<String>) {
        if let Some(tray) = &self.tray {
            tray.drop_files(paths);
        }
    }

    /// 펼친 화면의 탭이 바뀜(보일 때 새로 읽는 모듈).
    pub fn tab_shown(&mut self, tab: Option<Tab>) {
        self.shown = tab;
        self.sync_previews();
        match tab {
            Some(Tab::FileTray) => {
                if let Some(tray) = &mut self.tray {
                    tray.remove_missing();
                    self.signals.push(Signal::Changed);
                }
            }
            Some(Tab::Screenshots | Tab::Clipboard) => {
                if let Some(screenshots) = &mut self.screenshots {
                    screenshots.watch_folder();
                    screenshots.scan_recent();
                }
            }
            Some(Tab::Downloads) => {
                if let Some(downloads) = &self.downloads {
                    downloads.scan_recent();
                }
            }
            Some(Tab::Bluetooth) => {
                if let Some(bluetooth) = &mut self.bluetooth {
                    bluetooth.refresh();
                }
            }
            Some(Tab::Notifications) => {
                if let Some(notifications) = &self.notifications {
                    notifications.refresh();
                }
            }
            _ => {}
        }
    }

    pub fn take_signals(&mut self) -> Vec<Signal> {
        std::mem::take(&mut self.signals)
    }

    pub fn handle(&mut self, event: ModuleEvent) {
        let signals = &mut self.signals;
        match event {
            ModuleEvent::Notifications(update) => {
                if let Some(module) = &mut self.notifications {
                    module.handle(update, signals);
                }
            }
            ModuleEvent::Media(update) => {
                if let Some(module) = &mut self.media {
                    module.handle(update, signals);
                }
            }
            ModuleEvent::Volume => {
                if let Some(module) = &mut self.status {
                    module.volume_changed(signals);
                }
            }
            ModuleEvent::Icon(key, image) => {
                if let Some(icons) = &mut self.icons
                    && icons.received(key, image)
                {
                    signals.push(Signal::Changed);
                }
            }
            ModuleEvent::Folder(Source::Downloads, changes) => {
                if let Some(module) = &mut self.downloads {
                    module.changed(changes, signals);
                }
            }
            ModuleEvent::Folder(Source::Screenshots, changes) => {
                if let Some(module) = &mut self.screenshots {
                    module.changed(changes);
                }
            }
            ModuleEvent::Recent(source, files) => {
                let list = match source {
                    Source::Downloads => self.downloads.as_mut().map(|module| &mut module.recent),
                    Source::Screenshots => self.screenshots.as_mut().map(|module| &mut module.recent),
                };
                if let Some(list) = list
                    && *list != files
                {
                    *list = files;
                    signals.push(Signal::Changed);
                    self.request_icons();
                }
            }
            ModuleEvent::OriginalHash(file, hash) => {
                if let Some(shots) = &mut self.screenshots && shots.recent.contains(&file) {
                    shots.remember_hash(file.path, Some(hash));
                    signals.push(Signal::Changed);
                }
            }
            ModuleEvent::Screenshot(path, hash, preview) => {
                if let Some(module) = &mut self.screenshots {
                    module.remember_hash(path, hash);
                    module.preview_ready(preview, signals);
                }
            }
            ModuleEvent::TrayAdded(added) => match &mut self.tray {
                Some(tray) => {
                    tray.added(added, signals);
                    self.request_icons();
                }
                None => {
                    // 그사이 트레이를 껐으면 만든 복사본을 지운다
                    let disk = mactatus_core::island::tray::TrayDisk::default_location();
                    for item in &added {
                        disk.discard(item);
                    }
                }
            },
            ModuleEvent::Clipboard(update) => {
                if let Some(module) = &mut self.clipboard {
                    module.handle(update, signals);
                    self.request_icons();
                }
            }
            ModuleEvent::Bluetooth(update) => {
                if let Some(module) = &mut self.bluetooth {
                    module.handle(update, signals);
                }
            }
            ModuleEvent::WriteImage(png, image, from_history) => {
                if crate::clip::write_image(self.hwnd, &png, &image)
                    && let Some(id) = from_history
                    && let Some(clipboard) = &mut self.clipboard
                {
                    clipboard.copied(id, signals);
                }
            }
        }
    }

    /// 메시지 창의 메시지 중 모듈 것. 처리했으면 true.
    pub fn message(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        const WM_INPUT: u32 = 0x00FF;
        match message {
            WM_INPUT => {
                if let Some(status) = &self.status {
                    status.raw_input(lparam);
                }
                // 원시 입력은 DefWindowProc도 받아야 정리된다
                false
            }
            WM_MODULE => {
                if wparam.0 == status::CHECK_CAPS
                    && let Some(status) = &self.status
                {
                    status.check_caps_lock(&mut self.signals);
                }
                true
            }
            WM_TIMER if wparam.0 >= TIMER_DOWNLOADS => {
                self.timer(wparam.0);
                true
            }
            clipboard::WM_CLIPBOARDUPDATE => {
                if let Some(clipboard) = &mut self.clipboard {
                    clipboard.changed();
                }
                true
            }
            WM_DEVICECHANGE => {
                if let Some(bluetooth) = &mut self.bluetooth {
                    bluetooth.device_change(wparam, lparam, &mut self.signals);
                }
                // 장치 제거 확인 요청에도 0(허락)을 돌려준다
                true
            }
            _ => false,
        }
    }

    fn timer(&mut self, id: usize) {
        let signals = &mut self.signals;
        match id {
            TIMER_DOWNLOADS => {
                if let Some(downloads) = &mut self.downloads {
                    downloads.poll(signals);
                }
            }
            TIMER_SCREENSHOT_SETTLE => {
                if let Some(screenshots) = &mut self.screenshots {
                    screenshots.settled();
                }
            }
            TIMER_SCREENSHOT_FOLDER => {
                if let Some(screenshots) = &mut self.screenshots {
                    screenshots.watch_folder();
                }
            }
            TIMER_TRAY_EXPIRY => {
                if let Some(tray) = &mut self.tray {
                    tray.remove_expired();
                    signals.push(Signal::Changed);
                }
            }
            TIMER_CLIPBOARD => {
                if let Some(clipboard) = &mut self.clipboard {
                    clipboard.read();
                }
            }
            TIMER_BLUETOOTH => {
                if let Some(bluetooth) = &mut self.bluetooth {
                    bluetooth.open_radio();
                    signals.push(Signal::Changed);
                }
            }
            _ => unsafe {
                // 모르는(꺼진 모듈의) 타이머는 멈춘다
                let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd, id);
            },
        }
    }

    /// 전원 상태가 바뀜(PBT_APMPOWERSTATUSCHANGE).
    pub fn power_changed(&mut self) {
        if let Some(status) = &mut self.status {
            status.power_changed(&mut self.signals);
        }
    }

    /// 전원 설정이 바뀜(PBT_POWERSETTINGCHANGE).
    pub fn power_setting(&mut self, setting: *const POWERBROADCAST_SETTING) {
        if let Some(status) = &mut self.status {
            status.setting_changed(setting, &mut self.signals);
        }
    }

    /// 탭 머리 버튼·목록·줄 안 버튼을 누름.
    pub fn activate(&mut self, target: Target) -> Response {
        let mut response = Response::default();
        match target {
            Target::Action(Tab::Notifications, action) => match action {
                0 => {
                    if let Some(module) = &mut self.notifications {
                        module.clear();
                    }
                }
                _ => {
                    crate::shell::open_uri(if action == 1 { "ms-settings:notifications" } else { "ms-settings:privacy-notifications" });
                    response.collapse = true;
                }
            },
            Target::Item(Tab::Notifications, index) => {
                if let Some(module) = &mut self.notifications {
                    let idx = usize::from(index);
                    if let Some((app_id, app_name)) = module.notices.get(idx).map(|n| (n.app_id.clone(), n.app.clone())) {
                        module.remove(idx);
                        crate::shell::open_app(&app_id, &app_name);
                        response.collapse = true;
                    }
                }
            }
            // 최근 다운로드의 폴더에서 보기
            Target::ItemAction(Tab::Downloads, index, _) => {
                if let Some(path) = self.downloads.as_ref().and_then(|module| module.path(index)) {
                    crate::shell::reveal(path);
                    response.collapse = true;
                }
            }
            Target::ItemAction(Tab::Notifications, index, _) => {
                if let Some(module) = &mut self.notifications {
                    module.remove(usize::from(index));
                }
            }
            Target::Action(Tab::Media, action) => {
                if let Some(media) = &self.media {
                    media.control(match action {
                        0 => media::Control::Previous,
                        1 => media::Control::PlayPause,
                        _ => media::Control::Next,
                    });
                }
            }
            // 폴더 열기
            Target::Action(Tab::Downloads, _) => {
                if let Some(folder) = self.downloads.as_ref().and_then(|module| module.folder.as_ref()) {
                    crate::shell::open_path(&folder.to_string_lossy());
                    response.collapse = true;
                }
            }
            Target::Action(Tab::Screenshots, _) => {
                if let Some(folder) = self.screenshots.as_ref().and_then(|module| module.folder.as_ref()).filter(|folder| folder.is_dir()) {
                    crate::shell::open_path(&folder.to_string_lossy());
                    response.collapse = true;
                }
            }
            // 모두 비우기
            Target::Action(Tab::FileTray, _) => {
                if let Some(tray) = &mut self.tray {
                    tray.remove_all();
                }
            }
            // 고정하지 않은 기록 지우기(아일랜드가 먼저 묻고 "지우기"를 누른 것)
            Target::Action(Tab::Clipboard, 3) => {
                if let Some(clipboard) = &mut self.clipboard {
                    clipboard.clear_unpinned(&mut self.signals);
                }
            }
            Target::Action(Tab::Bluetooth, _) => {
                crate::shell::open_uri("ms-settings:bluetooth");
                response.collapse = true;
            }
            // 파일을 누르면 연다
            Target::Item(Tab::Screenshots, index) => {
                if let Some(path) = self.screenshots.as_ref().and_then(|s| s.path(index)) {
                    screenshots::copy_image(path, &self.post);
                    response.collapse = true;
                }
            }
            Target::Item(Tab::Downloads | Tab::FileTray, _) => {
                if let Some(path) = self.drag_paths(target).first() {
                    crate::shell::open_path(path);
                    response.collapse = true;
                }
            }
            // 클립보드 기록을 누르면 다시 복사한다
            Target::Item(Tab::Clipboard, index) => {
                if let Some(clipboard) = &mut self.clipboard {
                    clipboard.copy(usize::from(index), &mut self.signals);
                    response.collapse = true;
                }
            }
            _ => {}
        }
        self.request_icons();
        self.signals.push(Signal::Changed);
        response
    }

    /// 플래시 알림을 클릭했을 때 알림 목록·알림 센터에서 닫고 해당 앱을 앞으로 띄운다.
    pub fn open_notification(&mut self, id: u32, app_id: &str, app_name: &str) {
        if let Some(module) = &mut self.notifications {
            module.remove_by_id(id);
            self.signals.push(Signal::Changed);
        }
        crate::shell::open_app(app_id, app_name);
    }

    /// 재생 위치 막대를 누름(0~1).
    pub fn seek(&self, fraction: f64) {
        if let Some(media) = &self.media {
            media.control(media::Control::Seek(fraction));
        }
    }
}

/// 켜야 하면 만들고, 꺼야 하면 버린다.
fn toggle<T>(slot: &mut Option<T>, on: bool, make: impl FnOnce() -> T) {
    if on && slot.is_none() {
        *slot = Some(make());
    } else if !on {
        *slot = None;
    }
}

/// 예시 기록은 저장소에 이어져 있지 않아서 실제 기록 파일을 건드리지 않는다.
#[test]
fn clipboard_is_cleared_only_by_the_answer() {
    let mut modules = Modules::sample(0);
    let kept = |modules: &Modules| modules.clipboard.as_ref().unwrap().items.iter().map(|item| item.is_pinned).collect::<Vec<_>>();
    let before = kept(&modules);
    assert!(before.contains(&true) && before.contains(&false));
    for action in [0, 4] {
        modules.activate(Target::Action(Tab::Clipboard, action));
        assert_eq!(kept(&modules), before, "묻기·취소({action})로는 지워지지 않음");
    }
    modules.activate(Target::Action(Tab::Clipboard, 3));
    assert_eq!(kept(&modules), [true], "고정한 것만 남음");
}

#[test]
fn only_the_trash_item_is_recycled() {
    let modules = Modules::sample(0);
    let mut recycled = Vec::new();
    for tab in [Tab::Downloads, Tab::Screenshots, Tab::FileTray, Tab::Clipboard] {
        let target = Target::Item(tab, 0);
        let items = modules.menu_items(target);
        assert!(!items.is_empty(), "{tab:?} 메뉴가 비어 있음");
        for (id, label) in items {
            if modules.recycle_path(target, id).is_some() {
                recycled.push((tab, label));
            }
        }
    }
    let trash = || "휴지통으로 보내기".to_owned();
    assert_eq!(recycled, [(Tab::Downloads, trash()), (Tab::Screenshots, trash())]);
}
