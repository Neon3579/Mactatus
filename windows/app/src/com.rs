//! 콜백용 COM 객체를 직접 만든다(볼륨 바뀜·기본 출력 장치 바뀜·파일 끌어 놓기).
//! windows 크레이트의 `implement` 매크로는 windows-core를 직접 의존성으로 요구해서(외부 크레이트는 windows만 쓴다)
//! 가상 함수 표를 손으로 채운다. 객체는 참조 수가 0이 되면 스스로 지운다.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering, fence};

use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

/// 가상 함수 표 · 참조 수 · 내 값. `#[repr(C)]`라 첫 칸이 표다(COM 규칙).
#[repr(C)]
pub struct Object<T> {
    vtable: *const c_void,
    refs: AtomicU32,
    iid: GUID,
    value: T,
}

impl<T: Send + Sync + 'static> Object<T> {
    /// 새 객체를 만들어 인터페이스로 돌려준다. `vtable`은 `I`의 표(첫 칸이 [`Object::unknown`])여야 한다.
    ///
    /// # Safety
    /// `vtable`이 `I`의 가상 함수 표 모양이고 프로그램이 끝날 때까지 살아 있어야 한다.
    pub unsafe fn create<I: Interface>(vtable: *const c_void, value: T) -> I {
        let object = Box::new(Object { vtable, refs: AtomicU32::new(1), iid: I::IID, value });
        unsafe { I::from_raw(Box::into_raw(object).cast()) }
    }

    /// 콜백 안에서 내 값을 꺼낸다.
    ///
    /// # Safety
    /// `this`가 이 모듈이 만든 `Object<T>`여야 한다.
    pub unsafe fn value<'a>(this: *mut c_void) -> &'a T {
        unsafe { &(*this.cast::<Object<T>>()).value }
    }

    /// IUnknown 부분.
    pub const fn unknown() -> IUnknown_Vtbl {
        IUnknown_Vtbl { QueryInterface: Self::query_interface, AddRef: Self::add_ref, Release: Self::release }
    }

    unsafe extern "system" fn query_interface(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        unsafe {
            let object = this.cast::<Object<T>>();
            // 어느 스레드에서 불러도 되는 객체(IAgileObject)라서 그대로 넘겨도 된다
            const AGILE: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
            if *iid == IUnknown::IID || *iid == (*object).iid || *iid == AGILE {
                Self::add_ref(this);
                *out = this;
                S_OK
            } else {
                *out = std::ptr::null_mut();
                E_NOINTERFACE
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { (*this.cast::<Object<T>>()).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        unsafe {
            let object = this.cast::<Object<T>>();
            let left = (*object).refs.fetch_sub(1, Ordering::Release) - 1;
            if left == 0 {
                fence(Ordering::Acquire);
                drop(Box::from_raw(object));
            }
            left
        }
    }
}
