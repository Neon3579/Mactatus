//! 마우스 휠만 처리한다. 훅은 설치한 UI 스레드에서 불리며 창 작업은 메시지로 넘긴다.
use std::cell::Cell;
use mactatus_core::island::layout::PixelRect;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, MSLLHOOKSTRUCT, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_MOUSEWHEEL,
};

pub const MESSAGE: u32 = WM_APP + 14;
thread_local! {
    static ZONE: Cell<Option<(HWND, PixelRect, bool)>> = const { Cell::new(None) };
}

pub struct WheelHook(HHOOK);

impl WheelHook {
    pub fn install() -> Option<Self> {
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(wheel), module, 0) } {
            Ok(handle) => Some(Self(handle)),
            Err(_) => {
                mactatus_core::log::error("island", "상단 휠 호출을 등록하지 못했어요.");
                None
            }
        }
    }

    pub fn update(&self, hwnd: HWND, rect: PixelRect, expanded: bool) {
        ZONE.set(Some((hwnd, rect, expanded)));
    }
}

impl Drop for WheelHook {
    fn drop(&mut self) {
        ZONE.set(None);
        unsafe { let _ = UnhookWindowsHookEx(self.0); }
    }
}

unsafe extern "system" fn wheel(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == 0 && wparam.0 == WM_MOUSEWHEEL as usize && lparam.0 != 0
        && let Some((hwnd, zone, expanded)) = ZONE.get()
    {
        let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let delta = (event.mouseData >> 16) as i16;
        if handles(zone, event.pt.x, event.pt.y, delta, expanded)
            && ![VK_CONTROL, VK_MENU, VK_SHIFT, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_LWIN, VK_RWIN]
                .iter().any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
            && unsafe { PostMessageW(hwnd, MESSAGE, WPARAM(usize::from(delta < 0)), LPARAM(0)) }.is_ok()
        {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn handles(zone: PixelRect, x: i32, y: i32, delta: i16, expanded: bool) -> bool {
    zone.contains(x, y) && delta != 0 && (delta > 0) == expanded
}

#[test]
fn consumes_only_the_matching_direction_at_the_edge() {
    let zone = mactatus_core::island::layout::wheel_zone(960, 0, 1.0);
    assert!(handles(zone, 960, 0, -120, false));
    assert!(handles(zone, 960, 0, 120, true));
    assert!(!handles(zone, 960, 0, 120, false));
    assert!(!handles(zone, 960, 0, -120, true));
    assert!(!handles(zone, 960, 4, -120, false));
    assert!(!handles(zone, 400, 0, -120, false));
    assert!(!handles(zone, 960, 0, 0, false));
}
