//! 비공식: 오른쪽 클릭 메뉴(Win32 팝업 메뉴)를 Windows 앱 모드(다크·라이트)에 맞춘다. 따로 정하지 않으면 늘 밝은 색으로 뜬다.
//! uxtheme.dll이 이름 없이 서수로만 내보내는 함수를 쓴다: 135 `SetPreferredAppMode`(Windows 10 1903부터),
//! 104 `RefreshImmersiveColorPolicyState`, 136 `FlushMenuThemes`. Windows 11 26300에서 확인.
//! 1903보다 오래된 Windows이거나 함수가 없으면 아무것도 하지 않는다(메뉴가 밝은 색으로 뜰 뿐이다).

use std::sync::OnceLock;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::core::{PCSTR, w};

use crate::win::registry_string;

/// `PreferredAppMode::AllowDark`: 메뉴가 Windows의 앱 모드 설정을 따른다.
const ALLOW_DARK: i32 = 1;
/// `SetPreferredAppMode`가 생긴 빌드(Windows 10 1903).
const FIRST_BUILD: u32 = 18362;

type SetPreferredAppMode = unsafe extern "system" fn(mode: i32) -> i32;
type Refresh = unsafe extern "system" fn();

struct UxTheme {
    set_preferred_app_mode: SetPreferredAppMode,
    refresh_policy: Refresh,
    flush_menu_themes: Refresh,
}

fn uxtheme() -> Option<&'static UxTheme> {
    static UXTHEME: OnceLock<Option<UxTheme>> = OnceLock::new();
    UXTHEME
        .get_or_init(|| {
            let build: u32 = registry_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")?.parse().ok()?;
            if build < FIRST_BUILD {
                return None;
            }
            unsafe {
                let module = LoadLibraryExW(w!("uxtheme.dll"), HANDLE::default(), LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                let ordinal = |number: usize| GetProcAddress(module, PCSTR(std::ptr::without_provenance(number)));
                // SAFETY: 1903 이후 uxtheme.dll의 이 서수들이 내보내는 함수의 실제 모양과 같은 함수 포인터 타입으로만 바꾼다
                Some(UxTheme {
                    set_preferred_app_mode: std::mem::transmute::<unsafe extern "system" fn() -> isize, SetPreferredAppMode>(ordinal(135)?),
                    refresh_policy: std::mem::transmute::<unsafe extern "system" fn() -> isize, Refresh>(ordinal(104)?),
                    flush_menu_themes: std::mem::transmute::<unsafe extern "system" fn() -> isize, Refresh>(ordinal(136)?),
                })
            }
        })
        .as_ref()
}

/// 앱을 시작할 때(메뉴를 만들기 전에) 한 번 부른다.
pub fn follow_app_mode() {
    let Some(uxtheme) = uxtheme() else { return };
    unsafe {
        (uxtheme.set_preferred_app_mode)(ALLOW_DARK);
    }
    refresh();
}

/// Windows 설정(다크·라이트)이 바뀐 뒤에 부르면 다음에 여는 메뉴부터 새 색을 쓴다.
pub fn refresh() {
    let Some(uxtheme) = uxtheme() else { return };
    unsafe {
        (uxtheme.refresh_policy)();
        (uxtheme.flush_menu_themes)();
    }
}
