//! 전체 화면 앱 감지(C#판 IslandWindow와 같은 규칙).
//! 셸이 알려 주는 "전체 화면 앱 열림·닫힘"(앱바 알림 ABN_FULLSCREENAPP)과 앞 창이 바뀔 때(EVENT_SYSTEM_FOREGROUND) 다시 확인한다.
//! 앱바는 자리를 차지하지 않는다(ABM_SETPOS를 부르지 않음).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::{ABM_NEW, ABM_REMOVE, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_FOREGROUND, GetClassNameW, GetForegroundWindow, GetWindowRect, IsWindowVisible, IsZoomed, PostMessageW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS,
};

use crate::win::from_wide;

/// 앞 창이 바뀌었다고 알릴 창과 메시지(훅 콜백은 상태를 못 받아서 따로 둔다).
static TARGET: AtomicUsize = AtomicUsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);

pub struct FullScreenWatch {
    hwnd: HWND,
    appbar: bool,
    hook: HWINEVENTHOOK,
}

impl FullScreenWatch {
    /// `appbar_message`: 셸 알림을 받을 메시지, `foreground_message`: 앞 창이 바뀌면 창에 보낼 메시지.
    pub fn start(hwnd: HWND, appbar_message: u32, foreground_message: u32) -> FullScreenWatch {
        let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: appbar_message, ..Default::default() };
        let appbar = unsafe { SHAppBarMessage(ABM_NEW, &mut data) } != 0;
        TARGET.store(hwnd.0 as usize, Ordering::Relaxed);
        MESSAGE.store(foreground_message, Ordering::Relaxed);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        FullScreenWatch { hwnd, appbar, hook }
    }

    /// 앞에 있는 창이 `monitor` 전체를 덮고 바탕 화면·작업 표시줄이 아니면 전체 화면으로 본다.
    /// 최대화 표시가 있는 창은 작업 표시줄 자리까지 덮을 때만 전체 화면이다([`covers_screen`]).
    /// (작업 표시줄 자동 숨김이면 최대화한 창도 화면을 다 덮으므로 이때는 최대화를 전체 화면으로 보지 않는다.)
    pub fn is_full_screen(&self, monitor: HMONITOR) -> bool {
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground.is_invalid() || foreground == self.hwnd || monitor.is_invalid() {
                return false;
            }
            if MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST) != monitor {
                return false;
            }
            if !IsWindowVisible(foreground).as_bool() {
                return false;
            }
            let mut name = [0u16; 256];
            let length = GetClassNameW(foreground, &mut name).max(0) as usize;
            let class = from_wide(&name[..length.min(name.len())]);
            const SHELL: [&str; 6] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"];
            if SHELL.contains(&class.as_str()) {
                return false;
            }
            let mut rect = RECT::default();
            let framed = DwmGetWindowAttribute(foreground, DWMWA_EXTENDED_FRAME_BOUNDS, std::ptr::from_mut(&mut rect).cast(), size_of::<RECT>() as u32);
            if framed.is_err() && GetWindowRect(foreground, &mut rect).is_err() {
                return false;
            }
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return false;
            }
            covers_screen(rect, info.rcMonitor, info.rcWork, IsZoomed(foreground).as_bool())
        }
    }
}

// Chrome은 F11에서도 최대화 표시를 유지할 수 있다. 작업 표시줄 영역까지 덮는지 확인한다.
fn covers_screen(rect: RECT, area: RECT, work: RECT, zoomed: bool) -> bool {
    let covers = rect.left <= area.left && rect.top <= area.top && rect.right >= area.right && rect.bottom >= area.bottom;
    covers && (!zoomed || work != area)
}

#[test]
fn distinguishes_maximized_and_fullscreen() {
    let area = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    let work = RECT { bottom: 1032, ..area };
    assert!(!covers_screen(work, area, work, true));
    assert!(covers_screen(area, area, work, true));
    assert!(covers_screen(area, area, work, false));
    assert!(!covers_screen(area, area, area, true));
    assert!(covers_screen(area, area, area, false));
}

impl Drop for FullScreenWatch {
    fn drop(&mut self) {
        unsafe {
            if !self.hook.is_invalid() {
                let _ = UnhookWinEvent(self.hook);
            }
            if self.appbar {
                let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() };
                SHAppBarMessage(ABM_REMOVE, &mut data);
            }
        }
        let _ = TARGET.compare_exchange(self.hwnd.0 as usize, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// 앞 창이 바뀜(이 스레드의 메시지 처리 중에 불린다). 앱 상태를 빌리지 않도록 창에 메시지만 보낸다.
unsafe extern "system" fn foreground_changed(_hook: HWINEVENTHOOK, _event: u32, _hwnd: HWND, _object: i32, _child: i32, _thread: u32, _time: u32) {
    let target = TARGET.load(Ordering::Relaxed);
    if target != 0 {
        unsafe {
            let _ = PostMessageW(HWND(target as *mut _), MESSAGE.load(Ordering::Relaxed), WPARAM(0), LPARAM(0));
        }
    }
}
