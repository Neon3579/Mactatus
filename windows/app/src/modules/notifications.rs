//! 다른 앱의 Windows 알림을 아일랜드에도 보여준다(알림 센터 읽기, UserNotificationListener).
//! 비공식 사용: 이 API는 원래 패키지(MSIX) 앱용인데, 패키지 없이 실행한 프로그램에서도 사용자가
//! "알림 접근"을 허용해 두면 목록을 읽을 수 있다(Windows 11 10.0.26300에서 확인). 바뀜 알림(NotificationChanged)은
//! 패키지 없이는 오지 않는다(같은 버전에서 확인). 목록 읽기는 알림 센터의 알림 XML을 모두 읽어 한 번에 수십 ms가 들어서
//! 몇 초마다 읽지 않고, 알림 배너가 화면에 나올 때(ShellExperienceHost의 CoreWindow가 가려짐에서 풀림,
//! EVENT_OBJECT_UNCLOAKED) 읽는다. 방해 금지 중처럼 배너 없이 쌓인 것은 알림 탭을 열 때와 5분마다 읽어서 맞춘다.
//! 알림 내용은 메모리에만 두고 로그·파일에 남기지 않는다.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use mactatus_core::log;
use windows::ApplicationModel::AppInfo;
use windows::Foundation::{Size, TypedEventHandler};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_UNCLOAKED, GetClassNameW, GetWindowThreadProcessId, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};
use windows::core::{Interface, PWSTR};

use super::{ModuleEvent, Post, Signal};
use crate::image::{self, Image};
use crate::island::{Flash, FlashIcon, Tab};
use crate::win::{from_wide, own, raw};

/// 바뀜 알림을 못 받을 때 배너 없이 쌓인 알림을 맞추려고 다시 읽는 간격
const SLOW_POLL: Duration = Duration::from_secs(5 * 60);
/// 배너가 나온 뒤 목록에 들어올 때까지 기다리는 시간, 그래도 없으면 한 번 더 보는 시간
const SETTLE: Duration = Duration::from_millis(250);
const RECHECK: Duration = Duration::from_millis(1_500);
/// 이보다 오래된 알림은 새로 찾았어도 띄우지 않는다(방해 금지가 끝난 뒤 늦게 읽은 것 등)
const FRESH_MS: i64 = 60_000;
/// 탭에 남겨 두는 수
const KEEP: usize = 30;
const FLASH_MS: u32 = 5_000;

/// 알림 하나(알림 센터에 있는 것).
#[derive(Clone, Debug)]
pub struct Notice {
    pub id: u32,
    pub app: String,
    /// 앱을 다시 열 때 쓰는 앱 ID(AppUserModelID)
    pub app_id: String,
    pub title: String,
    pub body: String,
    /// UTC 밀리초
    pub time: i64,
    pub logo: Option<Image>,
}

pub enum Update {
    /// 알림 접근이 막혀 있음
    Unavailable,
    /// 지금 알림 센터의 알림(새것부터)과 이번에 새로 온 것
    List { notices: Vec<Notice>, arrived: Vec<u32> },
}

enum Request {
    /// 알림이 바뀐 것 같음(배너가 나옴)
    Changed,
    /// 바로 다시 읽기(알림 탭을 엶)
    Refresh,
    Remove(u32),
    Clear,
    Stop,
}

pub struct Notifications {
    pub notices: Vec<Notice>,
    pub unavailable: bool,
    requests: Sender<Request>,
    hook: HWINEVENTHOOK,
}

thread_local! {
    /// 배너 훅이 알릴 곳(훅은 설치한 UI 스레드에서 불린다)
    static WAKE: RefCell<Option<Sender<Request>>> = const { RefCell::new(None) };
}
/// 알림 배너를 띄우는 ShellExperienceHost의 프로세스 번호(한 번 찾으면 기억)
static BANNER_HOST: AtomicU32 = AtomicU32::new(0);

impl Notifications {
    pub fn start(post: Post) -> Notifications {
        let (requests, receiver) = mpsc::channel();
        let sender = requests.clone();
        let spawned = std::thread::Builder::new().name("Mactatus 알림".into()).spawn(move || worker(&post, &sender, &receiver));
        if spawned.is_err() {
            log::error("notifications", "알림 스레드를 만들지 못했어요.");
        }
        // 화면에 나오는 창이 가려짐에서 풀릴 때만 불린다(드물다)
        WAKE.with(|wake| *wake.borrow_mut() = Some(requests.clone()));
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_UNCLOAKED,
                EVENT_OBJECT_UNCLOAKED,
                None,
                Some(uncloaked),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_invalid() {
            log::error("notifications", "알림 배너를 지켜볼 수 없어요.");
        }
        Notifications { notices: Vec::new(), unavailable: false, requests, hook }
    }

    /// 알림 탭이 보일 때 바로 다시 읽는다.
    pub fn refresh(&self) {
        let _ = self.requests.send(Request::Refresh);
    }

    pub fn handle(&mut self, update: Update, signals: &mut Vec<Signal>) {
        match update {
            Update::Unavailable => self.unavailable = true,
            Update::List { notices, arrived } => {
                self.unavailable = false;
                self.notices = notices;
                // 여러 개가 한꺼번에 오면 가장 새것만 띄운다. 방해 금지·전체 화면 발표 중에는 띄우지 않는다
                if let Some(notice) = self.notices.iter().find(|notice| arrived.contains(&notice.id))
                    && accepts_notifications()
                {
                    let count = self.notices.iter().filter(|n| n.app == notice.app && arrived.contains(&n.id)).count();
                    signals.push(Signal::Flash(flash(notice, count)));
                }
            }
        }
        signals.push(Signal::Changed);
    }

    /// 알림 센터에서도 지운다.
    pub fn remove(&mut self, index: usize) {
        if let Some(notice) = self.notices.get(index) {
            let _ = self.requests.send(Request::Remove(notice.id));
            self.notices.remove(index);
        }
    }

    pub fn clear(&mut self) {
        self.notices.clear();
        let _ = self.requests.send(Request::Clear);
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        if !self.hook.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(self.hook);
            }
        }
        WAKE.with(|wake| *wake.borrow_mut() = None);
        let _ = self.requests.send(Request::Stop);
    }
}

/// 어떤 창이 가려짐에서 풀림. 알림 배너(ShellExperienceHost의 CoreWindow)면 알림 스레드를 깨운다.
unsafe extern "system" fn uncloaked(_hook: HWINEVENTHOOK, _event: u32, hwnd: HWND, object: i32, _child: i32, _thread: u32, _time: u32) {
    if object != OBJID_WINDOW.0 || hwnd.is_invalid() || !is_banner(hwnd) {
        return;
    }
    WAKE.with(|wake| {
        if let Some(wake) = wake.borrow().as_ref() {
            let _ = wake.send(Request::Changed);
        }
    });
}

fn is_banner(hwnd: HWND) -> bool {
    let mut name = [0u16; 64];
    let length = unsafe { GetClassNameW(hwnd, &mut name) }.max(0) as usize;
    if from_wide(&name[..length.min(name.len())]) != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return false;
    }
    if pid == BANNER_HOST.load(Ordering::Relaxed) {
        return true;
    }
    let host = process_name(pid).is_some_and(|path| path.to_ascii_lowercase().ends_with("\\shellexperiencehost.exe"));
    if host {
        BANNER_HOST.store(pid, Ordering::Relaxed);
    }
    host
}

fn process_name(pid: u32) -> Option<String> {
    let process = own(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?)?;
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    unsafe { QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size) }.ok()?;
    Some(String::from_utf16_lossy(&buffer[..(size as usize).min(buffer.len())]))
}

fn flash(notice: &Notice, count: usize) -> Flash {
    Flash {
        icon: FlashIcon::Notice { logo: notice.logo.clone(), body: notice.body.chars().take(1024).collect(), time: notice.time, count },
        title: notice.title.clone(),
        detail: Some(notice.app.clone()),
        level: None,
        tab: Some(Tab::Notifications),
        duration_ms: FLASH_MS,
    }
}

/// Windows가 지금 알림 배너를 띄우는지(방해 금지·발표 모드·전체 화면 앱이면 아니다).
fn accepts_notifications() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| state == QUNS_ACCEPTS_NOTIFICATIONS || state == QUNS_APP)
}

fn worker(post: &Post, sender: &Sender<Request>, receiver: &Receiver<Request>) {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
    run(post, sender, receiver);
    if initialized {
        unsafe { RoUninitialize() };
    }
}

fn run(post: &Post, sender: &Sender<Request>, receiver: &Receiver<Request>) {
    let Ok(listener) = UserNotificationListener::Current() else {
        log::error("notifications", "알림 센터를 읽을 수 없는 Windows예요.");
        post(ModuleEvent::Notifications(Update::Unavailable));
        return;
    };
    let mut status = listener.GetAccessStatus().unwrap_or(UserNotificationListenerAccessStatus::Denied);
    if status == UserNotificationListenerAccessStatus::Unspecified {
        status = listener.RequestAccessAsync().and_then(|operation| operation.get()).unwrap_or(UserNotificationListenerAccessStatus::Denied);
    }
    if status != UserNotificationListenerAccessStatus::Allowed {
        log::info("notifications", "알림 접근이 허용되지 않았어요.");
        post(ModuleEvent::Notifications(Update::Unavailable));
        return;
    }
    // 바뀔 때 알려 주면 그때만 읽고, 안 되면 배너 훅·알림 탭·느린 확인으로 읽는다
    let changed = sender.clone();
    let token = listener
        .NotificationChanged(&TypedEventHandler::new(move |_, _| {
            let _ = changed.send(Request::Changed);
            Ok(())
        }))
        .ok();
    if token.is_none() {
        log::info("notifications", "알림 바뀜을 받을 수 없어 알림 배너가 나올 때 확인해요.");
    }
    let idle = if token.is_some() { Duration::MAX } else { SLOW_POLL };

    let mut reader = Reader::default();
    // 켜기 전부터 있던 알림은 새로 온 것으로 보지 않는다
    let mut known: Option<HashSet<u32>> = None;
    // 배너가 나왔는데 아직 목록에 없을 때 한 번 더 볼 시각
    let mut recheck: Option<Instant> = None;
    let mut read = true;
    loop {
        if read && let Some(notices) = reader.read(&listener) {
            let ids: HashSet<u32> = notices.iter().map(|notice| notice.id).collect();
            let oldest = mactatus_core::time::now_ms() - FRESH_MS;
            let arrived: Vec<u32> = match &known {
                Some(known) => notices.iter().filter(|notice| !known.contains(&notice.id) && notice.time >= oldest).map(|notice| notice.id).collect(),
                None => Vec::new(),
            };
            if !arrived.is_empty() {
                recheck = None;
            }
            let changed = known.as_ref() != Some(&ids);
            known = Some(ids);
            if changed {
                post(ModuleEvent::Notifications(Update::List { notices, arrived }));
            }
        }
        let wait = recheck.map_or(idle, |at| at.saturating_duration_since(Instant::now()));
        read = match receiver.recv_timeout(wait) {
            Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Request::Remove(id)) => {
                let _ = listener.RemoveNotification(id);
                false
            }
            Ok(Request::Clear) => {
                let _ = listener.ClearNotifications();
                false
            }
            Ok(Request::Refresh) => true,
            Ok(Request::Changed) => {
                recheck = Some(Instant::now() + RECHECK);
                // 한꺼번에 여러 번 바뀌면 한 번만 읽는다
                std::thread::sleep(SETTLE);
                while let Ok(request) = receiver.try_recv() {
                    match request {
                        Request::Stop => return finish(&listener, token),
                        Request::Remove(id) => {
                            let _ = listener.RemoveNotification(id);
                        }
                        Request::Clear => {
                            let _ = listener.ClearNotifications();
                        }
                        Request::Changed | Request::Refresh => {}
                    }
                }
                true
            }
            Err(RecvTimeoutError::Timeout) => {
                recheck = None;
                true
            }
        };
    }
    finish(&listener, token);
}

fn finish(listener: &UserNotificationListener, token: Option<windows::Foundation::EventRegistrationToken>) {
    if let Some(token) = token {
        let _ = listener.RemoveNotificationChanged(token);
    }
}

/// 이미 읽은 알림·앱 로고는 다시 읽지 않는다.
#[derive(Default)]
struct Reader {
    cache: HashMap<u32, Notice>,
    logos: HashMap<String, Option<Image>>,
}

impl Reader {
    fn read(&mut self, listener: &UserNotificationListener) -> Option<Vec<Notice>> {
        let list = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|operation| operation.get()).ok()?;
        let mut notices = Vec::new();
        for notification in &list {
            let Ok(id) = notification.Id() else { continue };
            let notice = match self.cache.get(&id) {
                Some(notice) => notice.clone(),
                None => match self.make(id, &notification) {
                    Some(notice) => {
                        self.cache.insert(id, notice.clone());
                        notice
                    }
                    None => continue,
                },
            };
            notices.push(notice);
        }
        let ids: HashSet<u32> = notices.iter().map(|notice| notice.id).collect();
        self.cache.retain(|id, _| ids.contains(id));
        notices.sort_by(|a, b| b.time.cmp(&a.time));
        notices.truncate(KEEP);
        Some(notices)
    }

    fn make(&mut self, id: u32, notification: &UserNotification) -> Option<Notice> {
        let info = notification.AppInfo().ok();
        let app = info.as_ref().and_then(|info| info.DisplayInfo().ok()).and_then(|display| display.DisplayName().ok()).map(|name| name.to_string());
        let app_id = info.as_ref().and_then(|info| info.AppUserModelId().ok()).map(|id| id.to_string()).unwrap_or_default();
        let app = app.filter(|name| !name.is_empty()).unwrap_or_else(|| mactatus_core::island::media::app_name(&app_id));
        // Mactatus가 보낸 알림(한도 알림)은 이미 아일랜드에 보였다
        if app.eq_ignore_ascii_case("Mactatus") || app_id.to_ascii_lowercase().contains("mactatus") {
            return None;
        }
        // 보통은 ToastGeneric, 옛 형식(ToastText02 등)이면 첫 모양
        let texts: Vec<String> = notification
            .Notification()
            .and_then(|content| content.Visual())
            .and_then(|visual| {
                visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?).or_else(|_| visual.Bindings()?.GetAt(0))
            })
            .and_then(|binding| binding.GetTextElements())
            .map(|elements| elements.into_iter().filter_map(|element| element.Text().ok()).map(|text| text.to_string()).collect())
            .unwrap_or_default();
        let mut texts = texts.into_iter().map(|text| one_line(&text)).filter(|text| !text.is_empty());
        let title = texts.next().unwrap_or_default();
        let body = texts.collect::<Vec<_>>().join(" ");
        let time = notification.CreationTime().map(|time| ticks_to_ms(time.UniversalTime)).unwrap_or_else(|_| mactatus_core::time::now_ms());
        let logo = match self.logos.get(&app_id) {
            Some(logo) => logo.clone(),
            None => {
                let logo = info.as_ref().and_then(read_logo);
                self.logos.insert(app_id.clone(), logo.clone());
                logo
            }
        };
        Some(Notice { id, app, app_id, title, body, time, logo })
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// WinRT 시각(1601년부터 100나노초) → UTC 밀리초.
pub fn ticks_to_ms(ticks: i64) -> i64 {
    (ticks - 116_444_736_000_000_000) / 10_000
}

fn read_logo(info: &AppInfo) -> Option<Image> {
    let reference = info.DisplayInfo().ok()?.GetLogo(Size { Width: 32.0, Height: 32.0 }).ok()?;
    image::decode(&read_stream(&reference.cast().ok()?)?, 32)
}

/// 스트림 내용(앨범아트·앱 로고). 4MB를 넘으면 읽지 않는다.
pub fn read_stream(reference: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}
