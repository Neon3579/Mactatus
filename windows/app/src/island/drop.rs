//! 파일을 아일랜드로 끌어 오기(OLE 끌어 놓기 대상) → 파일 트레이.
//! 끌어 오는 동안 Windows가 부르는 콜백은 아일랜드 창에 메시지만 보내고, 실제 처리는 창 메시지에서 한다
//! (콜백이 앱 상태를 빌린 도중에 올 수도 있어서).

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, POINTL, S_OK, WPARAM};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, IDropTarget_Vtbl, RegisterDragDrop, ReleaseStgMedium,
    RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HRESULT, Interface};

use crate::com::Object;

/// 아일랜드 창에 보내는 끌어 오기 소식(wParam: 0 들어옴 · 1 나감 · 2 놓음).
pub const DROP_ENTER: usize = 0;
pub const DROP_LEAVE: usize = 1;
pub const DROP_DROP: usize = 2;

struct State {
    hwnd: HWND,
    message: u32,
    /// 파일 트레이가 켜져 있음
    enabled: AtomicBool,
    /// 아일랜드에서 끌어 내는 중(자기 것을 다시 받지 않는다)
    dragging_out: AtomicBool,
    /// 지금 끌고 있는 것이 파일임
    accepted: AtomicBool,
    dropped: Mutex<Vec<String>>,
}

// HWND는 창 번호일 뿐이라 어느 스레드에서 메시지를 보내도 된다
unsafe impl Send for State {}
unsafe impl Sync for State {}

static VTABLE: IDropTarget_Vtbl = IDropTarget_Vtbl {
    base__: Object::<State>::unknown(),
    DragEnter: drag_enter,
    DragOver: drag_over,
    DragLeave: drag_leave,
    Drop: on_drop,
};

/// 아일랜드 창에 등록한 놓기 대상. 놓으면 등록을 지운다.
pub struct DropTarget {
    hwnd: HWND,
    target: IDropTarget,
}

impl DropTarget {
    /// OLE가 켜진(OleInitialize) 스레드에서 부른다.
    pub fn register(hwnd: HWND, message: u32) -> Option<DropTarget> {
        let state = State {
            hwnd,
            message,
            enabled: AtomicBool::new(false),
            dragging_out: AtomicBool::new(false),
            accepted: AtomicBool::new(false),
            dropped: Mutex::new(Vec::new()),
        };
        let target: IDropTarget = unsafe { Object::create(std::ptr::from_ref(&VTABLE).cast(), state) };
        unsafe { RegisterDragDrop(hwnd, &target) }.ok()?;
        Some(DropTarget { hwnd, target })
    }

    fn state(&self) -> &State {
        unsafe { Object::<State>::value(self.target.as_raw()) }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.state().enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_dragging_out(&self, dragging: bool) {
        self.state().dragging_out.store(dragging, Ordering::Relaxed);
    }

    /// 놓은 파일을 가져간다.
    pub fn take_dropped(&self) -> Vec<String> {
        self.state().dropped.lock().map(|mut dropped| std::mem::take(&mut *dropped)).unwrap_or_default()
    }
}

impl Drop for DropTarget {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
        }
    }
}

fn format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn has_files(data: *mut c_void) -> bool {
    let Some(data) = (unsafe { IDataObject::from_raw_borrowed(&data) }) else { return false };
    let result = unsafe { data.QueryGetData(&format()) };
    result == S_OK
}

fn files(data: *mut c_void) -> Vec<String> {
    let Some(data) = (unsafe { IDataObject::from_raw_borrowed(&data) }) else { return Vec::new() };
    let mut paths = Vec::new();
    unsafe {
        let Ok(mut medium) = data.GetData(&format()) else { return paths };
        // `HGLOBAL`이 아닌 매체(파일·스트림 등)는 `hGlobal` 자리와 무관하다.
        if medium.tymed != TYMED_HGLOBAL.0 as u32 || medium.u.hGlobal.is_invalid() {
            ReleaseStgMedium(&mut medium);
            return paths;
        }
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None).min(1_000);
        for index in 0..count {
            let length = DragQueryFileW(drop, index, None) as usize;
            if length == 0 || length > 32_767 {
                continue;
            }
            let mut buffer = vec![0u16; length + 1];
            let copied = DragQueryFileW(drop, index, Some(&mut buffer)) as usize;
            if copied > 0 && copied <= length {
                paths.push(String::from_utf16_lossy(&buffer[..copied]));
            }
        }
        ReleaseStgMedium(&mut medium);
    }
    paths
}

/// 원본이 허락하는 것 중 복사(안 되면 바로 가기).
fn effect_for(state: &State, allowed: DROPEFFECT) -> DROPEFFECT {
    if !state.accepted.load(Ordering::Relaxed) {
        DROPEFFECT_NONE
    } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else if allowed.0 & DROPEFFECT_LINK.0 != 0 {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    }
}

fn notify(state: &State, what: usize) {
    unsafe {
        let _ = PostMessageW(state.hwnd, state.message, WPARAM(what), LPARAM(0));
    }
}

unsafe extern "system" fn drag_enter(this: *mut c_void, data: *mut c_void, _keys: MODIFIERKEYS_FLAGS, _point: POINTL, effect: *mut DROPEFFECT) -> HRESULT {
    let state = unsafe { Object::<State>::value(this) };
    let accepted = state.enabled.load(Ordering::Relaxed) && !state.dragging_out.load(Ordering::Relaxed) && has_files(data);
    state.accepted.store(accepted, Ordering::Relaxed);
    if !effect.is_null() {
        unsafe { *effect = effect_for(state, *effect) };
    }
    if accepted {
        notify(state, DROP_ENTER);
    }
    S_OK
}

unsafe extern "system" fn drag_over(this: *mut c_void, _keys: MODIFIERKEYS_FLAGS, _point: POINTL, effect: *mut DROPEFFECT) -> HRESULT {
    let state = unsafe { Object::<State>::value(this) };
    if !effect.is_null() {
        unsafe { *effect = effect_for(state, *effect) };
    }
    S_OK
}

unsafe extern "system" fn drag_leave(this: *mut c_void) -> HRESULT {
    let state = unsafe { Object::<State>::value(this) };
    if state.accepted.swap(false, Ordering::Relaxed) {
        notify(state, DROP_LEAVE);
    }
    S_OK
}

unsafe extern "system" fn on_drop(this: *mut c_void, data: *mut c_void, _keys: MODIFIERKEYS_FLAGS, _point: POINTL, effect: *mut DROPEFFECT) -> HRESULT {
    let state = unsafe { Object::<State>::value(this) };
    if !effect.is_null() {
        unsafe { *effect = effect_for(state, *effect) };
    }
    if state.accepted.swap(false, Ordering::Relaxed) {
        let paths = files(data);
        if let Ok(mut dropped) = state.dropped.lock() {
            dropped.extend(paths);
            let excess = dropped.len().saturating_sub(1_000);
            if excess > 0 {
                dropped.drain(..excess);
            }
        }
        notify(state, DROP_DROP);
    }
    S_OK
}
