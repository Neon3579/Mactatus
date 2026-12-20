//! 상단 휠 호출과 펼친 아일랜드 바깥 클릭을 감지한다. 훅은 설치한 UI 스레드에서 불리며 창 작업은 메시지로 넘긴다.
use std::cell::Cell;
use mactatus_core::island::layout::PixelRect;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, MSLLHOOKSTRUCT, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_MOUSEWHEEL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN, WindowFromPoint,
};

pub const MESSAGE: u32 = WM_APP + 14;
pub const OUTSIDE_CLICK: u32 = WM_APP + 15;

#[derive(Clone, Copy)]
struct Watch {
    hwnd: HWND,
    zone: Option<PixelRect>,
    raised: bool,
    expanded: bool,
}

thread_local! {
    static WATCH: Cell<Option<Watch>> = const { Cell::new(None) };
}

pub struct MouseHook(HHOOK);

impl MouseHook {
    pub fn install() -> Option<Self> {
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0) } {
            Ok(handle) => Some(Self(handle)),
            Err(_) => {
                mactatus_core::log::error("island", "마우스 훅을 등록하지 못했어요.");
                None
            }
        }
    }

    pub fn update(&self, hwnd: HWND, zone: Option<PixelRect>, expanded: bool, preview: bool) {
        WATCH.set(Some(Watch { hwnd, zone, raised: expanded || preview, expanded }));
    }
}

impl Drop for MouseHook {
    fn drop(&mut self) {
        WATCH.set(None);
        unsafe { let _ = UnhookWindowsHookEx(self.0); }
    }
}

fn notify_outside_click(watch: Watch, point: POINT) {
    if watch.expanded && unsafe { WindowFromPoint(point) } != watch.hwnd {
        // 클릭은 그대로 대상 창에 전달한다. 접기와 포커스 처리는 메시지 루프에서 한다.
        unsafe { let _ = PostMessageW(watch.hwnd, OUTSIDE_CLICK, WPARAM(point.x as usize), LPARAM(point.y as isize)); }
    }
}

#[cfg(test)]
pub fn test_click(point: POINT) {
    notify_outside_click(WATCH.get().unwrap(), point);
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == 0 && lparam.0 != 0 && let Some(watch) = WATCH.get() {
        let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let (x, y) = (event.pt.x, event.pt.y);
        match wparam.0 as u32 {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => notify_outside_click(watch, event.pt),
            WM_MOUSEWHEEL => {
                let delta = (event.mouseData >> 16) as i16;
                if watch.zone.is_some_and(|zone| handles(zone, x, y, delta, watch.raised))
                    && ![VK_CONTROL, VK_MENU, VK_SHIFT, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_LWIN, VK_RWIN]
                        .iter().any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
                    && unsafe { PostMessageW(watch.hwnd, MESSAGE, WPARAM(usize::from(delta < 0)), LPARAM(0)) }.is_ok()
                {
                    return LRESULT(1);
                }
            }
            _ => {}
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
