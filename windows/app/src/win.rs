//! 작은 Win32 도우미: UTF-16 문자열, 닫아야 하는 핸들, 레지스트리 값, 디버그 출력.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::Registry::{HKEY, RRF_NOEXPAND, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows::core::PCWSTR;

/// 끝에 0을 붙인 UTF-16.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// 창 제목(작업 표시줄·Alt+Tab·내레이터가 읽는 이름).
pub fn set_title(hwnd: HWND, title: &str) {
    let title = wide(title);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
    }
}

/// UTF-16 버퍼 → 문자열(첫 0에서 끝).
pub fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// 0으로 끝나는 UTF-16 포인터 → 문자열(최대 `limit` 글자).
///
/// # Safety
/// `pointer`는 null이거나, 0이 나오거나 `limit` 글자에 이를 때까지 읽을 수 있어야 한다.
pub unsafe fn from_wide_ptr(pointer: *const u16, limit: usize) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    let mut length = 0;
    while length < limit && unsafe { *pointer.add(length) } != 0 {
        length += 1;
    }
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pointer, length) }))
}

/// Win32 핸들을 닫아 주는 소유자로 바꾼다(잘못된 핸들이면 `None`).
pub fn own(handle: HANDLE) -> Option<OwnedHandle> {
    if handle.is_invalid() {
        return None;
    }
    // SAFETY: 방금 받은 유효한 핸들이고, 여기서부터 이 값만 닫는다
    Some(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

pub fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// 디버그 출력(DebugView 등으로 본다). 파일에는 남기지 않는다.
pub fn debug_log(line: &str) {
    let text = wide(format!("{line}\n"));
    unsafe { OutputDebugStringW(PCWSTR(text.as_ptr())) };
}

/// 레지스트리 문자열 값(환경 변수 `%…%`는 펼치지 않은 그대로).
pub fn registry_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let key = wide(key);
    let value = wide(value);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    for _ in 0..3 {
        let mut size = 0u32;
        let status = unsafe { RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), flags, None, None, Some(&mut size)) };
        if status.0 != 0 || size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut size = (buffer.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), flags, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size))
        };
        match status.0 {
            0 => return Some(from_wide(&buffer)),
            // 그사이 값이 길어짐
            234 => continue,
            _ => return None,
        }
    }
    None
}

/// 레지스트리 DWORD 값.
pub fn registry_dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let key = wide(key);
    let value = wide(value);
    let mut data = 0u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), RRF_RT_REG_DWORD, None, Some((&raw mut data).cast()), Some(&mut size))
    };
    (status.0 == 0).then_some(data)
}

/// `C:\Windows\System32`
pub fn system_directory() -> PathBuf {
    let mut buffer = [0u16; 260];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return PathBuf::from(r"C:\Windows\System32");
    }
    PathBuf::from(String::from_utf16_lossy(&buffer[..length]))
}
