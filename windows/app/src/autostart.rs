//! Windows를 시작할 때 실행(현재 사용자 Run 레지스트리, 관리자 권한이 필요 없다). C#판과 같은 값 이름을 쓴다.
//! 사용자가 작업 관리자나 설정 → 앱 → 시작 프로그램에서 끈 것(StartupApproved)은 읽기만 하고 바꾸지 않는다.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_BINARY, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegGetValueW, RegSetValueExW,
};
use windows::core::PCWSTR;

use crate::win::{registry_string, wide};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const VALUE_NAME: &str = "Mactatus";

/// 등록 상태.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub enabled: bool,
    /// 등록은 돼 있지만 사용자가 시작 프로그램 목록에서 꺼 둠
    pub blocked: bool,
    /// 다른 위치의 Mactatus(C#판·옛 빌드)가 등록돼 있음
    pub elsewhere: bool,
}

pub fn state() -> State {
    let registered = registry_string(HKEY_CURRENT_USER, RUN_KEY, VALUE_NAME).filter(|value| !value.trim().is_empty());
    let elsewhere = registered.as_deref().is_some_and(|value| {
        let path = value.trim().trim_matches('"');
        current_exe().is_none_or(|exe| !path.eq_ignore_ascii_case(&exe))
    });
    State { enabled: registered.is_some(), blocked: registered.is_some() && blocked(), elsewhere }
}

/// 첫 바이트가 홀수면 꺼짐(작업 관리자·설정 앱이 쓰는 값).
fn blocked() -> bool {
    let key = wide(APPROVED_KEY);
    let value = wide(VALUE_NAME);
    let mut data = [0u8; 16];
    let mut size = data.len() as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size))
    };
    status.0 == 0 && size > 0 && data[0] & 1 == 1
}

fn current_exe() -> Option<String> {
    std::env::current_exe().ok().map(|path| path.to_string_lossy().into_owned())
}

/// 켜거나 끈다(켜면 지금 실행 파일로 등록). 실패하면 `false`.
pub fn set(enabled: bool) -> bool {
    let key_name = wide(RUN_KEY);
    let value_name = wide(VALUE_NAME);
    let mut key = HKEY::default();
    let access = if enabled { KEY_SET_VALUE } else { KEY_SET_VALUE | KEY_QUERY_VALUE };
    let created = unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(key_name.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, access, None, &mut key, None)
    };
    if created.0 != 0 {
        mactatus_core::log::error("autostart", &format!("시작 프로그램 키를 열지 못했어요({}).", created.0));
        return false;
    }
    let status = if enabled {
        match current_exe() {
            Some(exe) => {
                let data = wide(format!("\"{exe}\""));
                let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
                unsafe { RegSetValueExW(key, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes)) }
            }
            None => windows::Win32::Foundation::ERROR_FILE_NOT_FOUND,
        }
    } else {
        let status = unsafe { RegDeleteValueW(key, PCWSTR(value_name.as_ptr())) };
        if status == ERROR_FILE_NOT_FOUND { windows::Win32::Foundation::WIN32_ERROR(0) } else { status }
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if status.0 != 0 {
        mactatus_core::log::error("autostart", &format!("시작 프로그램 등록을 바꾸지 못했어요({}).", status.0));
    }
    status.0 == 0
}

/// 설정 → 앱 → 시작 프로그램 화면.
pub fn open_startup_settings() {
    crate::shell::open_uri("ms-settings:startupapps");
}
