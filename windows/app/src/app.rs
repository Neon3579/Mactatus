//! 앱 본체. 보이지 않는 메시지 창 하나가 알림 영역 아이콘, 작업 스레드의 결과, 화면 잠금·꺼짐·절전, 테마 변경을 받는다.
//! 사용량 조회와 시스템 측정은 작업 스레드에서 하고, 결과는 채널로 받아 이 창의 스레드(UI 스레드)에서 반영한다.
//! 다이나믹 아일랜드 창도 같은 스레드에 있고, 그 메시지는 앱 상태를 빌려 [`Island`]에 넘긴다.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use mactatus_core::fmt::round_away;
use mactatus_core::hotkey::Hotkey;
use mactatus_core::metrics::{SystemSnapshot, format};
use mactatus_core::settings::{Settings, SettingsFile, SystemIconStyle};
use mactatus_core::settings_ui::{self, Environment, Item, Page, RowId};
use mactatus_core::usage::alerts::{UsageAlertPlanner, service_name};
use mactatus_core::usage::store::UsageStore;
use mactatus_core::usage::{ProviderId, UsageResult, UsageSnapshot};
use mactatus_core::{log, t, time};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, UnregisterPowerSettingNotification};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW, GetSystemMetrics, IDOK, KillTimer, MA_NOACTIVATE, MB_DEFBUTTON2, MB_ICONWARNING,
    MB_OKCANCEL, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW, TPM_TOPALIGN,
    PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SM_MENUDROPALIGNMENT, SW_SHOWNORMAL, SetForegroundWindow, SetTimer, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, TranslateMessage, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_MOUSEACTIVATE, WM_NULL,
    WM_HOTKEY, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};
use windows::core::{PCWSTR, w};

use crate::gfx::Gfx;
use crate::island::{self, Flash, Island, IslandData, Tab, Target, WM_ISLAND_ACTIVATE};
use crate::metrics::Metrics;
use crate::modules::{ModuleEvent, Modules, Signal};
use crate::settings_window::{Modal, Request, Response, SettingsWindow};
use crate::theme::{self, Look};
use crate::tray::{TrayEvent, TrayIcon};
use crate::tray_icons::IconPainter;
use crate::usage::Fetchers;
use crate::win::{own, wide};

/// 메시지 창 제목. 두 번째로 실행된 Mactatus가 이 이름으로 찾는다(옛 버전도 같은 이름을 쓴다).
const WINDOW_TITLE: PCWSTR = w!("Mactatus.MessageWindow");
const WINDOW_CLASS: PCWSTR = w!("Mactatus.MessageWindow");
const INSTANCE_NAME: PCWSTR = w!("Local\\Mactatus.Windows.Instance");

/// 두 번째로 실행된 Mactatus가 보내는 "열어 줘".
const WM_SHOW_REQUEST: u32 = WM_APP + 1;
/// 알림 영역 아이콘 콜백.
const WM_TRAY: u32 = WM_APP + 2;
/// 작업 스레드가 결과를 보냈음(채널에서 꺼낸다).
const WM_EVENTS: u32 = WM_APP + 3;
/// 두 번째로 실행된 Mactatus(`--settings`)가 보내는 "설정 창을 열어 줘".
const WM_SETTINGS_REQUEST: u32 = WM_APP + 4;

const USAGE_ICON_ID: u32 = 1;
const SYSTEM_ICON_ID: u32 = 2;

const TIMER_USAGE: usize = 1;
const TIMER_APPEARANCE: usize = 2;

/// 아일랜드를 맨 위로 올리는 단축키
const HOTKEY_ISLAND: i32 = 1;

const MENU_REFRESH: usize = 1;
const MENU_QUIT: usize = 2;
const MENU_ISLAND: usize = 3;
const MENU_SETTINGS: usize = 4;
/// 아일랜드 목록 항목 메뉴의 번호(모듈이 정한 번호 + 이것)
const MENU_ITEM_BASE: usize = 100;

/// 작업 스레드가 보내는 결과.
enum Event {
    Usage(ProviderId, UsageResult),
    Metrics(SystemSnapshot, bool),
    Module(ModuleEvent),
}

/// 작업 스레드에서 UI 스레드로 결과를 보낸다.
#[derive(Clone)]
struct Poster {
    sender: Sender<Event>,
    /// 메시지 창(HWND는 스레드 사이로 못 넘겨서 숫자로 들고 있다)
    window: usize,
}

impl Poster {
    fn post(&self, event: Event) {
        if self.sender.send(event).is_ok() {
            unsafe {
                let _ = PostMessageW(HWND(self.window as *mut _), WM_EVENTS, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// 화면 잠김·꺼짐·절전(셋 중 하나라도 있으면 재지도 조회하지도 않는다).
/// 따로 기억해서 잠긴 채 화면만 켜질 때 다시 재지 않게 한다.
#[derive(Default)]
struct Idle {
    locked: bool,
    display_off: bool,
    suspended: bool,
}

impl Idle {
    fn any(&self) -> bool {
        self.locked || self.display_off || self.suspended
    }
}

/// 메시지를 처리한 뒤 할 일.
enum Outcome {
    Handled(LRESULT),
    /// DefWindowProc에 넘긴다
    Default,
    /// 메뉴를 띄운다. 메뉴가 떠 있는 동안에도 메시지가 들어오므로 앱 상태를 놓은 채로 띄운다
    Menu(i32, i32, Option<Target>),
    /// 파일을 끌어서 꺼낸다(놓을 때까지 돌아오지 않으므로 앱 상태를 놓은 채로)
    Drag(Vec<String>),
}

struct App {
    hwnd: HWND,
    gfx: Gfx,
    settings: SettingsFile,
    events: Receiver<Event>,
    poster: Poster,
    usage: UsageStore,
    fetchers: Fetchers,
    /// 주기적으로 조회 중(화면이 잠기면 멈춘다)
    usage_running: bool,
    /// 다음 조회를 기다리는 중(타이머가 걸려 있음)
    usage_sleeping: bool,
    alerts: UsageAlertPlanner,
    metrics: Metrics,
    painter: IconPainter,
    usage_icon: TrayIcon,
    system_icon: TrayIcon,
    look: Look,
    icon_size: i32,
    usage_icon_key: String,
    system_icon_key: String,
    taskbar_created: u32,
    idle: Idle,
    session_registered: bool,
    display_notification: Option<HPOWERNOTIFY>,
    /// 다이나믹 아일랜드(설정에서 껐거나 창을 못 만들었으면 없음)
    island: Option<Island>,
    /// 아일랜드 메시지를 처리하다 메뉴를 띄우거나 끌기를 시작해야 함(앱 상태를 놓은 뒤에 한다)
    pending_menu: Option<(i32, i32, Option<Target>)>,
    pending_drag: Option<Vec<String>>,
    /// 아일랜드 기능 모듈(알림·음악·상태 알림 등)
    modules: Modules,
    /// `--metrics-detail`: 늘 1초마다 전부 잰다
    force_detail: bool,
    /// 아일랜드의 시스템 탭이 보이는 중(1초마다 자세히 잰다)
    island_system_visible: bool,
    /// 등록한 단축키(다른 앱이 쓰고 있어 못 했으면 `None`)
    hotkey: Option<Hotkey>,
    /// 단축키를 등록하지 못함(설정 창에 안내)
    hotkey_failed: bool,
    /// 설정 창이 새 단축키를 받는 중(그동안 등록을 풀어 둔다)
    capturing_hotkey: bool,
    settings_window: Option<SettingsWindow>,
    /// 시작 프로그램 등록·해제에 실패함(설정 창에 안내)
    autostart_failed: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(action: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(action)))
}

/// 앱을 띄우고 끝날 때까지 메시지를 돌린다.
pub fn run(args: &[String]) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // `--settings`: 설정 창을 연다(이미 켜져 있으면 그쪽에서)
    let open_settings = args.iter().any(|arg| arg == "--settings");
    // 한 번만 실행
    let mutex = unsafe { CreateMutexW(None, false, INSTANCE_NAME) };
    let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let _instance = mutex.ok().and_then(own);
    if already_running {
        // 이미 켜져 있으면 그쪽에 알리고 끝낸다
        if let Ok(existing) = unsafe { FindWindowW(PCWSTR::null(), WINDOW_TITLE) } {
            unsafe {
                // 지금 앞에 있는 것은 이 프로세스이므로, 켜져 있는 쪽이 창을 앞으로 띄울 수 있게 허락한다
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let request = if open_settings { WM_SETTINGS_REQUEST } else { WM_SHOW_REQUEST };
                let _ = PostMessageW(existing, request, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }

    unsafe {
        // 끌어 놓기(OLE)도 쓰므로 COM 대신 OLE로 켠다(단일 스레드 아파트)
        let _ = OleInitialize(None);
    }
    // 오른쪽 클릭 메뉴가 Windows의 다크·라이트 설정을 따르게 한다
    crate::menu_theme::follow_app_mode();
    let Some(hwnd) = create_window() else {
        log::error("app", "메시지 창을 만들지 못했어요.");
        return;
    };
    let gfx = match Gfx::new() {
        Ok(gfx) => gfx,
        Err(_) => {
            log::error("app", "그리기 도구(Direct2D)를 만들지 못했어요.");
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return;
        }
    };
    let force_detail = args.iter().any(|arg| arg == "--metrics-detail");
    let app = App::new(hwnd, gfx, force_detail);
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    with_app(App::start);
    if open_settings {
        with_app(|app| app.open_settings(None));
    }

    let mut message = MSG::default();
    // GetMessage는 오류면 -1이다
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_CLOSE {
            // 밖에서 큐로 보낸(PostMessage) WM_CLOSE는 어느 창에 오든 앱을 끄라는 요청으로 받는다(taskkill 등)
            unsafe { PostQuitMessage(0) };
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    // 알림 영역 아이콘을 지우고 측정 스레드를 멈춘다
    let app = APP.with(|cell| cell.borrow_mut().take());
    drop(app);
    island::shutdown_blur();
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// 보이지 않는 최상위 창. 최상위 창이어야 브로드캐스트(TaskbarCreated, WM_SETTINGCHANGE)를 받는다.
fn create_window() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return None;
        }
        CreateWindowExW(WS_EX_TOOLWINDOW, WINDOW_CLASS, WINDOW_TITLE, WS_POPUP, -32000, -32000, 0, 0, HWND::default(), None, instance, None).ok()
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match with_app(|app| app.handle(message, wparam, lparam)).unwrap_or(Outcome::Default) {
        Outcome::Handled(result) => result,
        Outcome::Menu(x, y, _) => {
            let island = with_app(|app| app.island.is_some()).unwrap_or(false);
            if let Some(command) = show_menu(hwnd, x, y, island, &[]) {
                with_app(|app| app.menu_command(command));
            }
            LRESULT(0)
        }
        Outcome::Drag(_) => LRESULT(0),
        Outcome::Default => match message {
            // 창만 닫히지 않게 직접 받아서 앱을 끈다
            WM_CLOSE | WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        },
    }
}

/// 아일랜드 창의 메시지.
unsafe extern "system" fn island_wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // Alt+F4 등으로 아일랜드만 닫히지 않게 한다(앱을 끄는 WM_CLOSE는 메시지 루프가 먼저 받는다)
        WM_CLOSE => return LRESULT(0),
        // 눌러도 앞으로 나오지 않는다(키보드를 빼앗지 않음)
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // 활성화는 SetForegroundWindow 도중(앱 상태를 빌린 채)에 올 수 있어서 나중에 처리한다
        WM_ACTIVATE => unsafe {
            let _ = PostMessageW(hwnd, WM_ISLAND_ACTIVATE, wparam, lparam);
            return DefWindowProcW(hwnd, message, wparam, lparam);
        },
        _ => {}
    }
    match with_app(|app| app.island_message(message, wparam, lparam)).unwrap_or(Outcome::Default) {
        Outcome::Handled(result) => result,
        Outcome::Menu(x, y, target) => {
            // 메뉴가 열린 동안은 접지 않고, 닫히면 원래 앱에 키보드를 돌려준다
            let Some((owner, items)) = with_app(|app| {
                if let Some(island) = app.island.as_mut() {
                    island.menu_opening();
                }
                (app.hwnd, target.map(|target| app.modules.menu_items(target)).unwrap_or_default())
            }) else {
                return LRESULT(0);
            };
            let command = show_menu(owner, x, y, true, &items);
            let item = match (command, target) {
                (Some(command), Some(target)) if command >= MENU_ITEM_BASE => Some((target, command - MENU_ITEM_BASE)),
                _ => None,
            };
            // 휴지통으로 보내기는 Windows가 확인 창을 띄울 수 있어서, 메뉴가 아직 열린 것으로 두고 앱 상태를 놓은 채 한다
            if let Some((target, command)) = item
                && let Some(path) = with_app(|app| app.modules.recycle_path(target, command as u32)).flatten()
            {
                crate::shell::recycle(hwnd, &path);
            }
            with_app(|app| {
                if let Some(island) = app.island.as_mut() {
                    island.menu_closed(owner);
                }
                match (command, item) {
                    (_, Some((target, command))) => app.item_menu_command(target, command),
                    (Some(command), None) => app.menu_command(command),
                    _ => {}
                }
            });
            LRESULT(0)
        }
        Outcome::Drag(paths) => {
            // 끄는 동안은 접지 않고, 자기가 끌어 낸 것을 다시 받지 않는다
            with_app(|app| {
                if let Some(island) = app.island.as_mut() {
                    island.menu_opening();
                    island.set_dragging_out(true);
                }
            });
            crate::shell::drag(hwnd, &paths);
            with_app(|app| {
                let owner = app.hwnd;
                if let Some(island) = app.island.as_mut() {
                    island.set_dragging_out(false);
                    island.menu_closed(owner);
                }
            });
            LRESULT(0)
        }
        Outcome::Default => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// 설정 창의 메시지. 고르기 목록·확인 창은 앱 상태를 놓은 채로 띄운다.
unsafe extern "system" fn settings_wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // 창을 만드는 중(앱이 아직 창을 들고 있지 않음)이면 기본 처리
    let Some(response) = with_app(|app| app.settings_message(hwnd, message, wparam, lparam)).flatten() else {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    if response.close {
        // 앱을 빌린 범위 밖에서 닫아 WM_DESTROY가 설정 창 상태를 정리하게 한다.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    match response.modal {
        Some(Modal::Menu { row, x, y, options, selected }) => {
            if let Some(index) = choice_menu(hwnd, x, y, &options, selected) {
                with_app(|app| app.settings_request(Request::Choose(row, index)));
            }
        }
        Some(Modal::ColorPicker(row)) => {
            use windows::Win32::Foundation::COLORREF;
            use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CHOOSECOLORW, CC_FULLOPEN, CC_RGBINIT};
            let current = with_app(|app| {
                let s = app.settings.get();
                if row == RowId::Background { s.island_background } else { s.island_accent }
            }).unwrap_or_default();
            let mut colors = [COLORREF(0xffffff); 16];
            let mut picker = CHOOSECOLORW {
                lStructSize: size_of::<CHOOSECOLORW>() as u32, hwndOwner: hwnd,
                rgbResult: COLORREF((current as u32).swap_bytes() >> 8),
                lpCustColors: colors.as_mut_ptr(), Flags: CC_FULLOPEN | CC_RGBINIT, ..Default::default()
            };
            if unsafe { ChooseColorW(&mut picker) }.as_bool() {
                let rgb = (picker.rgbResult.0.swap_bytes() >> 8) as i32;
                with_app(|app| app.change_settings(|s| {
                    if row == RowId::Background { s.island_background = rgb; s.island_theme = 5; }
                    else { s.island_accent = rgb; }
                }));
            }
        }
        Some(Modal::Confirm(row)) => {
            let question = wide(t!("클립보드 기록을 모두 지울까요? 고정한 항목도 지워지고 되돌릴 수 없어요."));
            let answer = unsafe { MessageBoxW(hwnd, PCWSTR(question.as_ptr()), w!("Mactatus"), MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) };
            if answer == IDOK && row == RowId::ClearClipboard {
                with_app(App::clear_clipboard);
            }
        }
        None => {}
    }
    response.result.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

/// 설정 창의 고르기 목록(지금 값에 체크). 고른 번호를 돌려준다.
fn choice_menu(hwnd: HWND, x: i32, y: i32, options: &[String], selected: usize) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (index, option) in options.iter().enumerate() {
            let label = wide(option);
            let flags = if index == selected { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, flags, index + 1, PCWSTR(label.as_ptr()));
        }
        let command = TrackPopupMenuEx(menu, TPM_RETURNCMD.0 | TPM_LEFTALIGN.0 | TPM_TOPALIGN.0, x, y, hwnd, None);
        let _ = DestroyMenu(menu);
        usize::try_from(command.0).ok().filter(|command| *command != 0).map(|command| command - 1)
    }
}

/// 설정 창이 쪽마다 항목을 만들 때 쓰는 것. 시작 프로그램 상태는 일반 쪽에서만 레지스트리로 읽는다.
fn settings_source(settings: &Settings, autostart_failed: bool, hotkey_failed: bool) -> impl Fn(Page) -> Vec<Item> + '_ {
    move |page| {
        let autostart = if page == Page::General { crate::autostart::state() } else { crate::autostart::State::default() };
        let environment = Environment {
            autostart: autostart.enabled,
            autostart_blocked: autostart.blocked,
            autostart_elsewhere: autostart.elsewhere,
            autostart_failed,
            hotkey_failed,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        settings_ui::page(page, settings, &environment)
    }
}

/// 오른쪽 클릭 메뉴(알림 영역 아이콘과 아일랜드가 같이 쓴다). 고른 항목 번호를 돌려준다.
/// `items`가 있으면(아일랜드 목록 항목) 그 항목의 메뉴만 띄우고, 번호는 [`MENU_ITEM_BASE`]부터 붙인다.
fn show_menu(hwnd: HWND, x: i32, y: i32, island: bool, items: &[(u32, &str)]) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        // 이름이 비어 있으면 구분선
        let add = |id: usize, label: &str| {
            let text = wide(label);
            let _ = if label.is_empty() { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) } else { AppendMenuW(menu, MF_STRING, id, PCWSTR(text.as_ptr())) };
        };
        for (id, label) in items {
            add(MENU_ITEM_BASE + *id as usize, label);
        }
        if items.is_empty() {
            if island {
                add(MENU_ISLAND, t!("다이나믹 아일랜드 펼치기"));
            }
            add(MENU_REFRESH, t!("지금 새로 고침"));
            add(MENU_SETTINGS, t!("설정…"));
            add(0, "");
            add(MENU_QUIT, t!("Mactatus 종료"));
        }
        // 메뉴 밖을 누르면 닫히도록 먼저 앞으로 가져온다(알림 영역 메뉴의 정해진 방식)
        let _ = SetForegroundWindow(hwnd);
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        let command = TrackPopupMenuEx(menu, TPM_RIGHTBUTTON.0 | TPM_RETURNCMD.0 | align.0, x, y, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        usize::try_from(command.0).ok().filter(|command| *command != 0)
    }
}

impl App {
    fn new(hwnd: HWND, gfx: Gfx, force_detail: bool) -> App {
        let settings = SettingsFile::load_default();
        crate::language::apply(settings.get());
        let (sender, events) = mpsc::channel();
        let poster = Poster { sender, window: hwnd.0 as usize };
        let current = settings.get();
        let metrics = {
            let poster = poster.clone();
            // 요약은 창이 만들어진 뒤 실제로 보이는 항목을 기준으로 측정을 시작한다.
            let visible = current.system_icon_enabled;
            Metrics::start(current.process_count.clamp(0, 10) as usize, visible, move |snapshot, detailed| {
                poster.post(Event::Metrics(snapshot, detailed));
            })
        };
        if force_detail {
            // 성능 확인용: 펼쳐 본 것처럼 1초마다 전부 잰다
            metrics.set_detailed(true);
        }
        let modules = {
            let poster = poster.clone();
            Modules::new(hwnd, Arc::new(move |event| poster.post(Event::Module(event))))
        };
        App {
            hwnd,
            gfx,
            settings,
            events,
            poster,
            usage: UsageStore::default(),
            fetchers: Fetchers::new(),
            usage_running: false,
            usage_sleeping: false,
            alerts: UsageAlertPlanner::default(),
            metrics,
            painter: IconPainter::default(),
            usage_icon: TrayIcon::new(hwnd, USAGE_ICON_ID, WM_TRAY),
            system_icon: TrayIcon::new(hwnd, SYSTEM_ICON_ID, WM_TRAY),
            look: Look::current(),
            icon_size: theme::icon_size(),
            usage_icon_key: String::new(),
            system_icon_key: String::new(),
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            idle: Idle::default(),
            session_registered: false,
            display_notification: None,
            island: None,
            pending_menu: None,
            pending_drag: None,
            modules,
            force_detail,
            island_system_visible: false,
            hotkey: None,
            hotkey_failed: false,
            capturing_hotkey: false,
            settings_window: None,
            autostart_failed: false,
        }
    }

    fn start(&mut self) {
        crate::modules::banners::restore();
        self.update_usage_icon(true);
        self.update_system_icon(true);
        let settings = self.settings.get();
        if settings.usage_icon_enabled {
            self.usage_icon.show();
        }
        if settings.system_icon_enabled {
            self.system_icon.show();
        }
        self.modules.apply(settings);
        if settings.island_enabled {
            self.island = Island::create(Some(island_wndproc), island_options(settings));
            if self.island.is_none() {
                log::error("island", "아일랜드 창을 만들지 못했어요.");
            }
            self.island_call(|island, gfx, data| island.start(gfx, data));
            if let Some(island) = &self.island {
                island.set_drop_enabled(self.modules.has(Tab::FileTray));
            }
            self.update_metrics_visibility();
            self.update_hotkey();
            if self.settings.is_first_run() {
                self.show_guide();
            }
        }
        unsafe {
            self.session_registered = WTSRegisterSessionNotification(self.hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
            self.display_notification =
                RegisterPowerSettingNotification(HANDLE(self.hwnd.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE).ok();
        }
        self.start_usage();
    }

    fn handle(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Outcome {
        match message {
            WM_EVENTS => {
                while let Ok(event) = self.events.try_recv() {
                    match event {
                        Event::Usage(id, result) => self.usage_result(id, result),
                        Event::Metrics(snapshot, detailed) => {
                            self.metrics.publish(snapshot, detailed);
                            self.update_system_icon(false);
                            self.island_call(|island, gfx, data| island.data_changed(gfx, data));
                        }
                        Event::Module(event) => self.modules.handle(event),
                    }
                }
                self.module_signals();
            }
            WM_TRAY => {
                // NOTIFYICON_VERSION_4: lParam 아래 16비트 = 이벤트, 위 16비트 = 아이콘 ID, wParam = 화면 좌표
                let event = (lparam.0 & 0xFFFF) as u32;
                let id = ((lparam.0 >> 16) & 0xFFFF) as u32;
                let x = i32::from(wparam.0 as u16 as i16);
                let y = i32::from((wparam.0 >> 16) as u16 as i16);
                let (icon, tab) = match id {
                    USAGE_ICON_ID => (&mut self.usage_icon, Tab::Usage),
                    SYSTEM_ICON_ID => (&mut self.system_icon, Tab::System),
                    _ => return Outcome::Handled(LRESULT(0)),
                };
                match icon.handle(event, x, y) {
                    Some(TrayEvent::ContextMenu(x, y)) => return Outcome::Menu(x, y, None),
                    // 왼쪽 클릭: 그 아이콘의 탭으로 아일랜드를 펼친다(열려 있으면 접는다)
                    Some(TrayEvent::Activated) => {
                        self.island_call(|island, gfx, data| island.toggle(gfx, data, tab));
                    }
                    // 한도 알림을 누름: AI 사용량 탭
                    Some(TrayEvent::BalloonClicked) => {
                        self.island_call(|island, gfx, data| island.open_with_keyboard(gfx, data, Some(Tab::Usage)));
                    }
                    None => {}
                }
            }
            _ if self.modules.message(message, wparam, lparam) => {
                self.module_signals();
                return Outcome::Handled(LRESULT(0));
            }
            WM_HOTKEY if wparam.0 == HOTKEY_ISLAND as usize => {
                self.island_call(|island, gfx, data| island.hotkey(gfx, data));
            }
            WM_SETTINGS_REQUEST => self.open_settings(None),
            // 두 번째 실행: 아일랜드를 펼친다(아일랜드를 꺼 두었으면 설정 창)
            WM_SHOW_REQUEST => {
                if self.island.is_some() {
                    self.island_call(|island, gfx, data| island.open_with_keyboard(gfx, data, None));
                } else {
                    self.open_settings(None);
                }
            }
            WM_TIMER => match wparam.0 {
                TIMER_USAGE => {
                    self.cancel_usage_sleep();
                    self.refresh(false);
                }
                TIMER_APPEARANCE => self.appearance_changed(),
                _ => return Outcome::Default,
            },
            WM_WTSSESSION_CHANGE => match wparam.0 as u32 {
                WTS_SESSION_LOCK => self.set_idle(|idle| idle.locked = true),
                WTS_SESSION_UNLOCK => self.set_idle(|idle| idle.locked = false),
                _ => {}
            },
            WM_POWERBROADCAST => {
                self.power(wparam.0 as u32, lparam);
                return Outcome::Handled(LRESULT(1));
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                self.schedule_appearance();
                return Outcome::Default;
            }
            _ if message == self.taskbar_created && message != 0 => {
                // 탐색기가 다시 시작됨: 아이콘을 다시 등록하고 크기·색도 다시 본다
                self.usage_icon.taskbar_created();
                self.system_icon.taskbar_created();
                self.schedule_appearance();
            }
            _ => return Outcome::Default,
        }
        Outcome::Handled(LRESULT(0))
    }

    fn menu_command(&mut self, command: usize) {
        match command {
            MENU_ISLAND => {
                self.island_call(|island, gfx, data| island.open_with_keyboard(gfx, data, None));
            }
            MENU_REFRESH => self.refresh(true),
            MENU_SETTINGS => self.open_settings(None),
            MENU_QUIT => unsafe { PostQuitMessage(0) },
            _ => {}
        }
    }

    // 다이나믹 아일랜드

    /// 아일랜드에 앱 상태를 빌려 주고 부른 뒤, 아일랜드가 부탁한 일을 처리한다. 아일랜드가 없으면 `None`.
    fn island_call<R>(&mut self, action: impl FnOnce(&mut Island, &Gfx, &IslandData) -> R) -> Option<R> {
        let island = self.island.as_mut()?;
        let data = IslandData {
            usage: &self.usage,
            settings: self.settings.get(),
            snapshot: self.metrics.latest.as_ref(),
            history: &self.metrics.history,
            modules: &self.modules,
            hotkey_failed: self.hotkey_failed,
            now: time::now_ms(),
        };
        let result = action(island, &self.gfx, &data);
        for command in island.take_commands() {
            self.island_command(command);
        }
        Some(result)
    }

    /// 사용 안내를 펼친다(처음 켰을 때 · 설정 → 일반).
    fn show_guide(&mut self) {
        self.island_call(|island, gfx, data| island.show_guide(gfx, data));
    }

    /// 아일랜드 창의 메시지.
    fn island_message(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Outcome {
        if message == island::OUTSIDE_CLICK {
            let (x, y) = (wparam.0 as i32, lparam.0 as i32);
            if self.usage_icon.contains(x, y) || self.system_icon.contains(x, y) {
                return Outcome::Handled(LRESULT(0));
            }
        }
        let handled = self.island_call(|island, gfx, data| island.handle(gfx, data, message, wparam, lparam)).flatten();
        if let Some((x, y, target)) = self.pending_menu.take() {
            return Outcome::Menu(x, y, target);
        }
        if let Some(paths) = self.pending_drag.take() {
            return Outcome::Drag(paths);
        }
        handled.map_or(Outcome::Default, Outcome::Handled)
    }

    fn island_command(&mut self, command: island::Command) {
        match command {
            island::Command::RefreshUsage => self.refresh(true),
            island::Command::OpenTaskManager => open_task_manager(),
            island::Command::OpenSettings(tab) => {
                // 보고 있던 탭에 맞는 쪽으로
                let page = match tab {
                    Some(Tab::Usage) => Page::Usage,
                    Some(Tab::System) => Page::System,
                    Some(Tab::Notifications | Tab::Bluetooth) => Page::Notifications,
                    Some(Tab::Clipboard) => Page::Clipboard,
                    Some(Tab::Downloads | Tab::FileTray | Tab::Screenshots | Tab::Media) => Page::Files,
                    Some(Tab::Guide) | None => Page::Island,
                };
                self.open_settings(Some(page));
            }
            island::Command::OpenNotification { id, app_id, app_name } => {
                self.modules.open_notification(id, &app_id, &app_name);
                self.module_signals();
            }
            island::Command::Menu(x, y, target) => self.pending_menu = Some((x, y, target)),
            island::Command::Activate(Target::Action(Tab::Clipboard, 1)) => {
                self.change_settings(|s| s.clipboard_grid = !s.clipboard_grid);
            }
            island::Command::Activate(target) => {
                let response = self.modules.activate(target);
                if response.collapse {
                    self.island_call(|island, gfx, data| island.collapse(gfx, data, true));
                }
                self.module_signals();
            }
            island::Command::Seek(fraction) => self.modules.seek(fraction),
            island::Command::Drag(target) => {
                let paths = self.modules.drag_paths(target);
                if !paths.is_empty() {
                    self.pending_drag = Some(paths);
                }
            }
            island::Command::DropFiles => {
                let paths = self.island.as_ref().map(Island::take_dropped).unwrap_or_default();
                self.modules.drop_files(paths);
            }
            island::Command::TabChanged(tab) => {
                self.modules.tab_shown(tab);
                self.module_signals();
                self.island_system_visible = tab == Some(Tab::System);
                self.update_detail();
                // AI 사용량 탭을 열 때 1분 넘게 지났으면 바로 새로 고친다(물을 때가 된 서비스만)
                if tab == Some(Tab::Usage) && self.usage.last_refresh().is_none_or(|last| time::now_ms() - last > time::MINUTE) {
                    self.refresh(false);
                }
            }
            island::Command::GuideClosed => self.settings.finish_first_run(),
            island::Command::VisibilityChanged => self.update_metrics_visibility(),
        }
    }

    /// 모듈이 남긴 것을 아일랜드에 넘긴다(다시 그리기·바뀐 내용 보여주기·잠깐 알림).
    fn module_signals(&mut self) {
        let signals = self.modules.take_signals();
        if signals.is_empty() {
            return;
        }
        let mut changed = false;
        for signal in signals {
            match signal {
                Signal::Changed => changed = true,
                Signal::Glance(tab) => {
                    self.island_call(|island, gfx, data| island.glance(gfx, data, tab));
                }
                Signal::Flash(flash) => {
                    self.island_call(|island, gfx, data| island.flash(gfx, data, flash));
                }
            }
        }
        if changed {
            self.island_call(|island, gfx, data| island.data_changed(gfx, data));
        }
    }

    /// 아일랜드 목록 항목 메뉴에서 고름.
    fn item_menu_command(&mut self, target: Target, command: usize) {
        let response = self.modules.menu_command(target, command as u32);
        if response.collapse {
            self.island_call(|island, gfx, data| island.collapse(gfx, data, true));
        }
        self.module_signals();
    }

    // 설정 창

    /// 설정 창을 띄운다(열려 있으면 앞으로). `page`가 없으면 처음엔 일반 쪽.
    fn open_settings(&mut self, page: Option<Page>) {
        let source = settings_source(self.settings.get(), self.autostart_failed, self.hotkey_failed);
        if let Some(window) = self.settings_window.as_mut() {
            window.focus(&self.gfx, &source, page);
            return;
        }
        self.settings_window = SettingsWindow::open(&self.gfx, Some(settings_wndproc), &source, page.unwrap_or(Page::General));
        if let Some(window) = self.settings_window.as_mut() {
            window.set_accent(&self.gfx, self.settings.get().island_accent);
        } else {
            log::error("settings", "설정 창을 만들지 못했어요.");
        }
    }

    fn settings_message(&mut self, hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Response> {
        let window = self.settings_window.as_mut().filter(|window| window.hwnd() == hwnd)?;
        let source = settings_source(self.settings.get(), self.autostart_failed, self.hotkey_failed);
        let response = window.handle(&self.gfx, &source, message, wparam, lparam);
        let requests = window.take_requests();
        drop(source);
        for request in requests {
            self.settings_request(request);
        }
        Some(response)
    }

    fn settings_request(&mut self, request: Request) {
        match request {
            Request::Toggle(RowId::Autostart, value) => {
                self.autostart_failed = !crate::autostart::set(value);
                self.refresh_settings_window();
            }
            Request::Toggle(id, value) => self.change_settings(|settings| {
                settings_ui::set_toggle(id, value, settings);
            }),
            Request::Choose(id, index) => self.change_settings(|settings| {
                settings_ui::choose(id, index, settings);
            }),
            Request::Button(RowId::ResetTheme) => self.change_settings(|s| {
                let defaults = Settings::default();
                s.island_theme = defaults.island_theme;
                s.island_background = defaults.island_background;
                s.island_accent = defaults.island_accent;
                s.island_opacity = defaults.island_opacity;
            }),
            Request::Button(RowId::OpenStartupApps) => crate::autostart::open_startup_settings(),
            Request::Button(RowId::Guide) => self.show_guide(),
            Request::Button(RowId::OpenNotificationSettings) => crate::shell::open_uri("ms-settings:notifications"),
            Request::Button(_) => {}
            Request::Hotkey(hotkey) => self.change_settings(|settings| settings.island_hotkey = hotkey),
            Request::Capturing(capturing) => {
                self.capturing_hotkey = capturing;
                self.update_hotkey();
                self.refresh_settings_window();
            }
            Request::Closed => {
                if let Some(window) = self.settings_window.as_mut() {
                    window.mark_destroyed();
                }
                self.settings_window = None;
                if self.capturing_hotkey {
                    self.capturing_hotkey = false;
                    self.update_hotkey();
                }
            }
        }
    }

    /// 설정을 바꾸고(저장) 바로 적용한 뒤 설정 창을 다시 그린다.
    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        if let Some(previous) = self.settings.update(change) {
            self.apply_settings(&previous);
        }
        self.refresh_settings_window();
    }

    fn refresh_settings_window(&mut self) {
        let source = settings_source(self.settings.get(), self.autostart_failed, self.hotkey_failed);
        if let Some(window) = self.settings_window.as_mut() {
            window.set_accent(&self.gfx, self.settings.get().island_accent);
            window.refresh(&self.gfx, &source);
        }
    }

    /// 바뀐 설정을 알림 영역 아이콘·조회·측정·아일랜드·모듈에 반영한다.
    fn apply_settings(&mut self, previous: &Settings) {
        let current = self.settings.get().clone();
        if crate::language::apply(&current) {
            // 아이콘의 도구 설명. 아일랜드는 아래에서, 설정 창은 부른 쪽에서 다시 그린다
            self.update_usage_icon(true);
            self.update_system_icon(true);
        }
        // AI 사용량
        if previous.usage_icon_enabled != current.usage_icon_enabled {
            if current.usage_icon_enabled {
                self.update_usage_icon(true);
                self.usage_icon.show();
            } else {
                self.usage_icon.hide();
            }
        }
        let providers_changed = ProviderId::ALL.iter().any(|id| previous.is_enabled(*id) != current.is_enabled(*id));
        if previous.usage_icon_enabled && (providers_changed || previous.usage_icon_style != current.usage_icon_style) {
            self.update_usage_icon(true);
        }
        if providers_changed {
            // 새로 켠 서비스는 아직 조회한 적이 없어서 바로 조회된다
            self.refresh(false);
            self.usage_changed();
        }
        if previous.refresh_minutes != current.refresh_minutes && self.usage_sleeping {
            self.cancel_usage_sleep();
            self.refresh_finished();
        }
        // 시스템 리소스
        if previous.system_icon_enabled != current.system_icon_enabled {
            if current.system_icon_enabled {
                self.update_system_icon(true);
                self.system_icon.show();
            } else {
                self.system_icon.hide();
            }
        }
        if previous.system_icon_enabled && previous.system_icon_style != current.system_icon_style {
            self.update_system_icon(true);
        }
        if previous.process_count != current.process_count {
            self.metrics.set_process_limit(current.process_count.clamp(0, 10) as usize);
        }
        // 아일랜드와 기능
        if previous.island_enabled != current.island_enabled {
            if current.island_enabled {
                self.modules.apply(&current);
                self.island = Island::create(Some(island_wndproc), island_options(&current));
                if self.island.is_none() {
                    log::error("island", "아일랜드 창을 만들지 못했어요.");
                }
                self.island_call(|island, gfx, data| island.start(gfx, data));
            } else {
                self.island = None;
                self.island_system_visible = false;
                self.update_detail();
                self.modules.apply(&current);
            }
        } else {
            self.modules.apply(&current);
            let options = island_options(&current);
            self.island_call(|island, gfx, data| island.set_options(gfx, data, options));
        }
        if let Some(island) = &self.island {
            island.set_drop_enabled(self.modules.has(Tab::FileTray));
        }
        self.update_metrics_visibility();
        self.update_hotkey();
        self.module_signals();
    }

    /// 설정의 "클립보드 기록 모두 지우기".
    fn clear_clipboard(&mut self) {
        self.modules.clear_clipboard();
        self.module_signals();
    }

    /// 아일랜드의 시스템 탭이 보이는 동안(또는 `--metrics-detail`)만 1초마다 자세히 잰다.
    fn update_detail(&self) {
        self.metrics.set_detailed(self.force_detail || self.island_system_visible);
    }

    /// CPU를 보여주는 곳(시스템 아이콘·아일랜드 미니)이 있을 때만 잰다.
    fn update_metrics_visibility(&self) {
        let island = self.island.as_ref().is_some_and(Island::summary_visible);
        let summary = if island { self.settings.get().island_slots } else { [0; 4] };
        self.metrics.set_icon_visible(self.settings.get().system_icon_enabled || mactatus_core::settings::summary_needs_metrics(summary), summary);
    }

    /// 아일랜드가 있으면 설정의 단축키를 등록한다(바뀌었으면 다시). 설정 창이 새 단축키를 받는 동안은 풀어 둔다.
    fn update_hotkey(&mut self) {
        let wanted = (self.island.is_some() && !self.capturing_hotkey).then(|| self.settings.get().island_hotkey);
        if wanted.is_some() && wanted == self.hotkey {
            return;
        }
        unsafe {
            if self.hotkey.take().is_some() {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_ISLAND);
            }
            let Some(hotkey) = wanted else {
                // 받는 중이면 실패 안내는 새 단축키를 고를 때까지 둔다
                if !self.capturing_hotkey {
                    self.hotkey_failed = false;
                }
                return;
            };
            let mut modifiers = MOD_NOREPEAT;
            for (on, flag) in [(hotkey.ctrl, MOD_CONTROL), (hotkey.alt, MOD_ALT), (hotkey.shift, MOD_SHIFT), (hotkey.win, MOD_WIN)] {
                if on {
                    modifiers |= flag;
                }
            }
            if RegisterHotKey(self.hwnd, HOTKEY_ISLAND, modifiers, u32::from(hotkey.key)).is_ok() {
                self.hotkey = Some(hotkey);
                self.hotkey_failed = false;
            } else {
                self.hotkey_failed = true;
                log::error("island", &format!("단축키 {hotkey}를 등록하지 못했어요(다른 앱이 쓰는 중일 수 있어요)."));
            }
        }
    }

    /// 사용량이 바뀜: 아일랜드 미니·탭을 다시 그린다.
    fn usage_changed(&mut self) {
        self.update_usage_icon(false);
        self.island_call(|island, gfx, data| island.data_changed(gfx, data));
    }

    // 사용량

    fn start_usage(&mut self) {
        if !self.usage_running {
            self.usage_running = true;
            self.refresh(false);
        }
    }

    fn stop_usage(&mut self) {
        self.usage_running = false;
        self.cancel_usage_sleep();
    }

    /// 다음 주기를 기다리지 않고 바로 한 번 더 돈다(조회 중이면 그대로 둔다).
    fn wake_usage(&mut self) {
        if self.usage_running && self.usage_sleeping {
            self.cancel_usage_sleep();
            self.refresh(false);
        }
    }

    fn cancel_usage_sleep(&mut self) {
        if self.usage_sleeping {
            self.usage_sleeping = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_USAGE);
            }
        }
    }

    /// 켜진 서비스를 모두 조회한다. `force`면(직접 새로 고침) 실패 뒤 늘려 둔 간격도 무시한다.
    fn refresh(&mut self, force: bool) {
        if self.usage.is_refreshing() {
            return;
        }
        let settings = self.settings.get();
        let interval = i64::from(settings.refresh_minutes.max(1)) * time::MINUTE;
        let targets = self.usage.begin_refresh(time::now_ms(), interval, force, |id| settings.is_enabled(id));
        let allow_cli = settings.claude_cli_refresh;
        for id in &targets {
            let poster = self.poster.clone();
            self.fetchers.start(*id, allow_cli, move |id, result| poster.post(Event::Usage(id, result)));
        }
        self.usage_changed();
        if targets.is_empty() {
            self.refresh_finished();
        }
    }

    fn usage_result(&mut self, id: ProviderId, result: UsageResult) {
        let fresh = result.is_ok();
        self.usage.finish(id, result, time::now_ms());
        self.usage_changed();
        if fresh
            && let Some(snapshot) = self.usage.state(id).snapshot.clone()
        {
            self.send_alerts(&snapshot);
        }
        if !self.usage.is_refreshing() {
            self.refresh_finished();
        }
    }

    /// 조회가 끝나면 다음 조회까지 기다린다(조회 간격은 끝난 때부터 센다).
    fn refresh_finished(&mut self) {
        if self.usage_running && !self.usage_sleeping {
            let minutes = self.settings.get().refresh_minutes.clamp(1, 24 * 60) as u32;
            self.usage_sleeping = unsafe { SetTimer(self.hwnd, TIMER_USAGE, minutes * 60_000, None) } != 0;
        }
    }

    /// 한도 알림. 리셋 알림만 있으면 정보, 한도 알림이 있으면 경고 아이콘.
    /// 아일랜드에 잠깐 보여주고, 아일랜드에 띄울 수 없으면(꺼짐·전체 화면·이미 펼침·자동 알림 끔) Windows 알림으로 보낸다.
    fn send_alerts(&mut self, snapshot: &UsageSnapshot) {
        let alerts = self.alerts.handle(snapshot, self.settings.get().alerts(), time::now_ms());
        if alerts.is_empty() {
            return;
        }
        let warning = alerts.iter().any(|alert| !alert.id.ends_with(".reset"));
        let (title, body) = match alerts.as_slice() {
            [alert] => (alert.title.clone(), alert.body.clone()),
            _ => (t!("한도 알림 {count}개", count = alerts.len()), alerts.iter().map(|alert| alert.title.as_str()).collect::<Vec<_>>().join("\n")),
        };
        let flash = Flash::usage(warning, title.clone());
        let shown = self.island_call(|island, gfx, data| island.flash(gfx, data, flash)).unwrap_or(false)
            // 사용량 아이콘을 꺼 두었으면 시스템 아이콘으로 보낸다(방해 금지 중에는 Windows가 조용히 넘긴다)
            || self.usage_icon.show_balloon(&title, &body, warning)
            || self.system_icon.show_balloon(&title, &body, warning);
        if !shown {
            // 보여줄 곳이 없으면 알린 것으로 치지 않고 다음 조회 때 다시 알린다
            self.alerts.forget(&alerts);
        }
    }

    fn update_usage_icon(&mut self, force: bool) {
        let settings = self.settings.get();
        if !settings.usage_icon_enabled { return; }
        let style = settings.usage_icon_style;
        let percent = self.usage.headline(|id| settings.is_enabled(id)).map(|(_, window)| window.used_percent);
        let tooltip = usage_tooltip(&self.usage, settings);
        let key = format!("{style:?}|{}|{:?}|{}|{tooltip}", percent.map_or(-1, round_away), self.look, self.icon_size);
        if !force && key == self.usage_icon_key {
            return;
        }
        if let Some(icon) = self.painter.usage(&self.gfx, style, percent, &self.look, self.icon_size) {
            self.usage_icon_key = key;
            self.usage_icon.set_icon(icon, &tooltip);
        }
    }

    // 시스템 리소스

    fn update_system_icon(&mut self, force: bool) {
        if !self.settings.get().system_icon_enabled { return; }
        let style = self.settings.get().system_icon_style;
        let latest = self.metrics.latest.as_ref();
        let cpu = latest.and_then(|snapshot| snapshot.cpu.as_ref()).map(|cpu| cpu.total);
        let history = &self.metrics.history.cpu;
        let tooltip = system_tooltip(latest);
        // 그림이 바뀔 때만 아이콘을 새로 만든다
        let shape = match style {
            SystemIconStyle::Graph => format!("{}:{:.3}", history.len(), history.back().copied().unwrap_or(-1.0)),
            SystemIconStyle::Number => cpu.map_or_else(|| "-".to_owned(), |value| round_away(value * 100.0).to_string()),
            SystemIconStyle::Icon => String::new(),
        };
        let key = format!("{style:?}|{shape}|{:?}|{}|{tooltip}", self.look, self.icon_size);
        if !force && key == self.system_icon_key {
            return;
        }
        if let Some(icon) = self.painter.system(&self.gfx, style, cpu, history, &self.look, self.icon_size) {
            self.system_icon_key = key;
            self.system_icon.set_icon(icon, &tooltip);
        }
    }

    // 전원·세션·모양

    fn power(&mut self, kind: u32, data: LPARAM) {
        match kind {
            PBT_APMSUSPEND => self.set_idle(|idle| idle.suspended = true),
            PBT_APMRESUMEAUTOMATIC => {
                self.set_idle(|idle| idle.suspended = false);
                self.wake_usage();
            }
            PBT_POWERSETTINGCHANGE if data.0 != 0 => {
                // POWERBROADCAST_SETTING: GUID(16) · DataLength(4) · Data
                let setting = data.0 as *const POWERBROADCAST_SETTING;
                let (guid, length) = unsafe { ((*setting).PowerSetting, (*setting).DataLength) };
                if guid == GUID_CONSOLE_DISPLAY_STATE && length >= 4 {
                    // 0 꺼짐 · 1 켜짐 · 2 어두워짐
                    let state = unsafe { std::ptr::addr_of!((*setting).Data).cast::<u32>().read_unaligned() };
                    self.set_idle(|idle| idle.display_off = state == 0);
                } else {
                    self.modules.power_setting(setting);
                    self.module_signals();
                }
            }
            PBT_APMPOWERSTATUSCHANGE => {
                self.modules.power_changed();
                self.module_signals();
            }
            _ => {}
        }
    }

    /// 화면이 잠기거나 꺼지거나 절전이면 재지도 조회하지도 않는다.
    fn set_idle(&mut self, change: impl FnOnce(&mut Idle)) {
        let before = self.idle.any();
        change(&mut self.idle);
        let idle = self.idle.any();
        if idle == before {
            return;
        }
        self.metrics.set_paused(idle);
        self.island_call(|island, gfx, data| island.set_idle(gfx, data, idle));
        if idle {
            self.stop_usage();

        } else {
            self.start_usage();
        }
    }

    /// 테마·배율이 바뀌면 메시지가 여러 번 오므로 잠깐(0.5초) 모았다가 아이콘을 다시 그린다.
    fn schedule_appearance(&self) {
        unsafe {
            SetTimer(self.hwnd, TIMER_APPEARANCE, 500, None);
        }
    }

    fn appearance_changed(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_APPEARANCE);
        }
        self.look = Look::current();
        self.icon_size = theme::icon_size();
        crate::menu_theme::refresh();
        self.update_usage_icon(true);
        self.update_system_icon(true);
        // 해상도·배율·작업 표시줄 위치·고대비·애니메이션 설정이 바뀌었을 수 있다
        self.island_call(|island, gfx, data| island.reposition(gfx, data));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_USAGE);
            let _ = KillTimer(self.hwnd, TIMER_APPEARANCE);
            if self.session_registered {
                let _ = WTSUnRegisterSessionNotification(self.hwnd);
            }
            if let Some(notification) = self.display_notification.take() {
                let _ = UnregisterPowerSettingNotification(notification);
            }
        }
    }
}

/// 설정의 아일랜드 동작 방식.
fn island_options(settings: &Settings) -> island::Options {
    island::Options {
        hover_expand: settings.island_hover_expand,
        hotzone: settings.island_hotzone,
        hide_in_full_screen: settings.island_hide_in_full_screen,
        on_desktop: settings.island_on_desktop,
        raise_ms: settings.island_raise_seconds.clamp(2, 60) as u32 * 1000,
    }
}

/// 작업 관리자(관리자 권한으로 저절로 올라가는 프로그램이라 ShellExecute로 연다).
fn open_task_manager() {
    let result = unsafe { ShellExecuteW(HWND::default(), w!("open"), w!("taskmgr.exe"), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // 32 이하면 실패
    if result.0 as usize <= 32 {
        log::error("app", "작업 관리자를 열지 못했어요.");
    }
}

/// "AI 사용량" + 서비스마다 가장 많이 쓴 한도(알림 영역 도구 설명은 127자까지). 서비스 이름은 한도 알림과 같은 규칙
/// (Gemini 할당량은 읽은 곳: "Antigravity Gemini · 주간").
pub(crate) fn usage_tooltip(usage: &UsageStore, settings: &Settings) -> String {
    let mut lines = vec![t!("AI 사용량").to_owned()];
    for id in usage.visible_providers(|id| settings.is_enabled(id)) {
        let state = usage.state(id);
        if let Some(snapshot) = &state.snapshot
            && let Some(window) = snapshot.most_constrained()
        {
            lines.push(format!("{} {} {}%", service_name(snapshot), window.title, round_away(window.used_percent)));
        } else if state.issue.is_some() {
            lines.push(t!("{name} 확인 필요", name = id.display_name()));
        }
    }
    truncate_utf16(&lines.join("\n"), 127)
}

/// "시스템 리소스\nCPU 12% · 메모리 48%"
pub(crate) fn system_tooltip(snapshot: Option<&SystemSnapshot>) -> String {
    let mut parts = Vec::new();
    if let Some(cpu) = snapshot.and_then(|snapshot| snapshot.cpu.as_ref()) {
        parts.push(format!("CPU {}", format::percent(cpu.total)));
    }
    if let Some(memory) = snapshot.and_then(|snapshot| snapshot.memory.as_ref()) {
        parts.push(t!("메모리 {percent}", percent = format::percent(memory.used_fraction())));
    }
    let title = t!("시스템 리소스");
    if parts.is_empty() { title.to_owned() } else { format!("{title}\n{}", parts.join(" · ")) }
}

/// UTF-16 글자 수로 자른다(글자 중간에서 자르지 않는다).
fn truncate_utf16(text: &str, limit: usize) -> String {
    let mut length = 0;
    text.chars()
        .take_while(|character| {
            length += character.len_utf16();
            length <= limit
        })
        .collect()
}
