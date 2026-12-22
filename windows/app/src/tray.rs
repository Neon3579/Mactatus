//! 알림 영역 아이콘 하나(Shell_NotifyIcon, NOTIFYICON_VERSION_4).
//! GUID 대신 창 + ID로 구분한다(GUID는 실행 파일 경로에 묶여서 빌드 폴더를 옮기면 등록이 실패한다).

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    NOTIFYICONDATAW_0, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, WM_CONTEXTMENU};

/// Enter·스페이스로 고름(NIN_SELECT | NINF_KEY). windows 크레이트에 이름이 없다.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

pub enum TrayEvent {
    /// 왼쪽 클릭·Enter
    Activated,
    /// 오른쪽 클릭·Shift+F10(메뉴를 띄울 화면 좌표)
    ContextMenu(i32, i32),
    BalloonClicked,
}

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    callback: u32,
    icon: HICON,
    tooltip: String,
    added: bool,
    last_activation: Option<Instant>,
}

impl TrayIcon {
    /// `callback`은 아이콘 이벤트를 받을 창 메시지.
    pub fn new(hwnd: HWND, id: u32, callback: u32) -> TrayIcon {
        TrayIcon { hwnd, id, callback, icon: HICON::default(), tooltip: "Mactatus".into(), added: false, last_activation: None }
    }

    /// 아이콘을 바꾼다(이전 아이콘은 셸이 복사해 간 뒤에 지운다).
    pub fn set_icon(&mut self, icon: HICON, tooltip: &str) {
        let old = std::mem::replace(&mut self.icon, icon);
        tooltip.clone_into(&mut self.tooltip);
        if self.added {
            self.send(NIM_MODIFY, NIF_ICON | NIF_TIP | NIF_SHOWTIP);
        }
        if !old.is_invalid() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }

    /// 아이콘 클릭은 기존 탭 전환·토글 동작이 처리한다.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        if !self.added { return false; }
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            ..Default::default()
        };
        unsafe { Shell_NotifyIconGetRect(&id) }.is_ok_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    }

    pub fn show(&mut self) {
        if self.added || self.icon.is_invalid() {
            return;
        }
        self.added = self.send(NIM_ADD, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);
        if self.added {
            self.send(NIM_SETVERSION, NOTIFY_ICON_DATA_FLAGS(0));
        }
    }

    pub fn hide(&mut self) {
        if !self.added {
            return;
        }
        self.send(NIM_DELETE, NOTIFY_ICON_DATA_FLAGS(0));
        self.added = false;
    }

    /// 알림(Windows 10·11에서는 알림 센터 알림으로 뜬다). 방해 금지 시간에는 조용히 넘어간다.
    /// Windows에 넘겼으면 true, 아이콘이 없거나 넘기지 못했으면 false.
    pub fn show_balloon(&self, title: &str, text: &str, warning: bool) -> bool {
        if !self.added {
            return false;
        }
        let mut data = self.data(NIF_INFO);
        copy(title, &mut data.szInfoTitle);
        copy(text, &mut data.szInfo);
        data.dwInfoFlags = (if warning { NIIF_WARNING } else { NIIF_INFO }) | NIIF_RESPECT_QUIET_TIME;
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool()
    }

    /// 이 아이콘의 콜백. `event`는 lParam의 아래 16비트, (x, y)는 wParam에 담긴 화면 좌표.
    pub fn handle(&mut self, event: u32, x: i32, y: i32) -> Option<TrayEvent> {
        match event {
            NIN_SELECT | NIN_KEYSELECT => {
                // Enter는 NIN_KEYSELECT가 두 번 올 수 있어 짧은 간격의 반복은 무시한다
                let now = Instant::now();
                if self.last_activation.is_some_and(|last| now.duration_since(last) < Duration::from_millis(200)) {
                    return None;
                }
                self.last_activation = Some(now);
                Some(TrayEvent::Activated)
            }
            WM_CONTEXTMENU => Some(TrayEvent::ContextMenu(x, y)),
            NIN_BALLOONUSERCLICK => Some(TrayEvent::BalloonClicked),
            _ => None,
        }
    }

    /// 탐색기가 다시 시작되면 아이콘을 다시 등록한다.
    pub fn taskbar_created(&mut self) {
        if self.added {
            self.added = false;
            self.show();
        }
    }

    fn data(&self, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            uFlags: flags,
            uCallbackMessage: self.callback,
            hIcon: self.icon,
            Anonymous: NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 },
            ..Default::default()
        };
        copy(&self.tooltip, &mut data.szTip);
        data
    }

    fn send(&self, message: NOTIFY_ICON_MESSAGE, flags: NOTIFY_ICON_DATA_FLAGS) -> bool {
        let data = self.data(flags);
        unsafe { Shell_NotifyIconW(message, &data) }.as_bool()
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.hide();
        if !self.icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// 고정 길이 UTF-16 칸에 넣는다(넘치면 글자 단위로 자르고 끝에 0).
fn copy(text: &str, target: &mut [u16]) {
    let mut length = 0;
    for character in text.chars() {
        let mut buffer = [0u16; 2];
        let units = character.encode_utf16(&mut buffer);
        if length + units.len() >= target.len() {
            break;
        }
        target[length..length + units.len()].copy_from_slice(units);
        length += units.len();
    }
    if let Some(end) = target.get_mut(length) {
        *end = 0;
    }
}
