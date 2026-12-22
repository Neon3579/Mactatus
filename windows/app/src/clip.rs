//! Windows 클립보드 읽기·쓰기(공식 API). 클립보드는 한 번에 한 프로그램만 열 수 있어서 열기를 몇 번 다시 해 본다.
//! 글(CF_UNICODETEXT) · 파일(CF_HDROP) · 그림(앱이 넣은 "PNG" 또는 비트맵 CF_DIB)을 다룬다.

use std::time::Duration;

use mactatus_core::log;
use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, SetLastError, GlobalFree, HANDLE, HGLOBAL, HLOCAL, HWND, LocalFree, POINT};
use windows::Win32::Security::Cryptography::{
    BCRYPT_SHA256_ALG_HANDLE, BCryptHash, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::core::{HSTRING, PCWSTR};

use crate::image::{self, Image};

/// 열어 둔 클립보드(놓으면 닫는다).
pub struct Opened;

impl Opened {
    /// `owner`는 쓸 때 클립보드 주인이 될 창(읽기만 하면 비워 둬도 된다).
    pub fn open(owner: HWND, attempts: u32) -> Option<Opened> {
        for attempt in 0..attempts.max(1) {
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Some(Opened);
            }
            if attempt + 1 < attempts {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        None
    }

    /// 들어 있는 형식 번호들.
    pub fn formats(&self) -> Vec<u32> {
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            unsafe { SetLastError(ERROR_SUCCESS); }
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                if unsafe { GetLastError() } != ERROR_SUCCESS { return Vec::new(); }
                break;
            }
            // 일부만 읽으면 제외 표시를 놓칠 수 있어 이번 기록 전체를 건너뛴다.
            if formats.len() >= 4096 { return Vec::new(); }
            formats.push(format);
        }
        formats
    }

    /// 형식의 원본 바이트. 64 MiB를 넘는 형식은 통째로 버린다(클립보드 한 번에
    /// 메모리를 통째로 복사하지 않기 위함).
    pub fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        self.bytes_up_to(format, 64 << 20)
    }

    fn bytes_up_to(&self, format: u32, limit: usize) -> Option<Vec<u8>> {
        unsafe {
            let handle = GetClipboardData(format).ok()?;
            let memory = HGLOBAL(handle.0);
            let size = GlobalSize(memory);
            if size == 0 || size > limit { return None; }
            let pointer = GlobalLock(memory);
            if pointer.is_null() { return None; }
            let bytes = std::slice::from_raw_parts(pointer.cast::<u8>(), size).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    pub fn text(&self) -> Option<String> {
        let bytes = self.bytes_up_to(u32::from(CF_UNICODETEXT.0), 4 << 20)?;
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|unit| *unit != 0).collect();
        Some(String::from_utf16_lossy(&units))
    }

    pub fn files(&self) -> Option<Vec<String>> {
        unsafe {
            let handle = GetClipboardData(u32::from(CF_HDROP.0)).ok()?;
            let drop = HDROP(handle.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            let mut paths = Vec::new();
            for index in 0..count.min(10_000) {
                let length = DragQueryFileW(drop, index, None) as usize;
                if length == 0 || length > 32_767 { continue; }
                let mut buffer = vec![0u16; length + 1];
                let copied = DragQueryFileW(drop, index, Some(&mut buffer)) as usize;
                if copied > 0 && copied <= length {
                    paths.push(String::from_utf16_lossy(&buffer[..copied]));
                }
            }
            (!paths.is_empty()).then_some(paths)
        }
    }

    /// 숫자(DWORD) 형식("CanIncludeInClipboardHistory" 등).
    pub fn number(&self, format: u32) -> Option<u32> {
        let bytes = self.bytes_up_to(format, 64)?;
        Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
    }

    fn clear(&self) -> bool {
        unsafe { EmptyClipboard() }.is_ok()
    }

    /// 형식 하나를 넣는다. 넣으면 메모리는 클립보드 것이 된다.
    fn put(&self, format: u32, data: &[u8]) -> bool {
        unsafe {
            let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return false };
            let pointer = GlobalLock(memory);
            if pointer.is_null() {
                let _ = GlobalFree(memory);
                return false;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), pointer.cast::<u8>(), data.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(format, HANDLE(memory.0)).is_err() {
                let _ = GlobalFree(memory);
                return false;
            }
            true
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// 등록된 형식 이름(앱이 정한 형식만, 기본 형식은 `None`).
pub fn format_name(format: u32) -> Option<String> {
    if format < 0xC000 {
        return None;
    }
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClipboardFormatNameW(format, &mut buffer) };
    (length > 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
}

/// 이름으로 형식 번호(없으면 등록한다).
pub fn register(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

/// 클립보드가 바뀔 때마다 늘어나는 번호(내가 넣은 것을 알아볼 때).
pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn write_text(owner: HWND, text: &str) -> bool {
    let Some(clipboard) = Opened::open(owner, 5) else { return failed() };
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.push(0);
    let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    (clipboard.clear() && clipboard.put(u32::from(CF_UNICODETEXT.0), &bytes)) || failed()
}

/// 그림: PNG(투명도를 아는 앱용)와 비트맵(나머지 앱용)을 함께 넣는다.
pub fn write_image(owner: HWND, png: &[u8], image: &Image) -> bool {
    let Some(clipboard) = Opened::open(owner, 5) else { return failed() };
    if !clipboard.clear() {
        return failed();
    }
    let png_ok = clipboard.put(register("PNG"), png);
    let dib_ok = dib(image).is_some_and(|data| clipboard.put(u32::from(CF_DIB.0), &data));
    (png_ok || dib_ok) || failed()
}

/// 파일 목록(탐색기에 붙여넣으면 복사된다).
pub fn write_files(owner: HWND, paths: &[String]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let Some(clipboard) = Opened::open(owner, 5) else { return failed() };
    // DROPFILES 다음에 NUL로 나눈 경로들, 끝에 NUL 하나 더
    let header = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, pt: POINT::default(), fNC: false.into(), fWide: true.into() };
    let mut bytes = unsafe { std::slice::from_raw_parts((&raw const header).cast::<u8>(), size_of::<DROPFILES>()) }.to_vec();
    for path in paths {
        bytes.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    let effect = DROPEFFECT_COPY.0.to_le_bytes();
    (clipboard.clear() && clipboard.put(u32::from(CF_HDROP.0), &bytes) && clipboard.put(register("Preferred DropEffect"), &effect)) || failed()
}

fn failed() -> bool {
    log::error("clipboard", "클립보드에 넣지 못했어요.");
    false
}

/// 알파를 곱한 BGRA 그림 → 32비트 비트맵(CF_DIB: 머리 + 아래에서 위로 쌓은 줄).
fn dib(image: &Image) -> Option<Vec<u8>> {
    let (width, height) = (image.width as usize, image.height as usize);
    let (stride, total) = image::pixel_layout(image.width, image.height)?;
    if image.pixels.len() < total { return None; }
    let row_bytes = stride as usize;
    let mut bytes = Vec::with_capacity(40 + total);
    bytes.extend(40u32.to_le_bytes());
    bytes.extend((width as i32).to_le_bytes());
    bytes.extend((height as i32).to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(32u16.to_le_bytes());
    // BI_RGB, 크기, 해상도 2개, 색 수 2개
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(((row_bytes * height) as u32).to_le_bytes());
    bytes.extend([0u8; 16]);
    for row in (0..height).rev() {
        for pixel in image.pixels[row * row_bytes..(row + 1) * row_bytes].as_chunks::<4>().0 {
            let alpha = u32::from(pixel[3]);
            let channel = |value: u8| if alpha == 0 || alpha == 255 { value } else { (u32::from(value) * 255 / alpha).min(255) as u8 };
            bytes.extend([channel(pixel[0]), channel(pixel[1]), channel(pixel[2]), pixel[3]]);
        }
    }
    Some(bytes)
}

/// 비트맵(CF_DIB) → PNG. 파일 머리(BITMAPFILEHEADER)를 붙여 그림 읽기 도구(WIC)로 읽는다. COM이 켜진 스레드에서.
pub fn dib_to_png(dib: &[u8]) -> Option<(Vec<u8>, Image)> {
    let read_u32 = |offset: usize| dib.get(offset..offset.checked_add(4)?).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap_or_default()));
    let header_size = read_u32(0)? as usize;
    if header_size < 40 || header_size > dib.len() { return None; }
    let bit_count = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = read_u32(16)?;
    let colors_used = read_u32(32)? as usize;
    let mut colors = if colors_used > 0 {
        colors_used.checked_mul(4)?
    } else if bit_count <= 8 {
        (1usize << bit_count).checked_mul(4)?
    } else {
        0
    };
    // BI_BITFIELDS(3)인데 머리가 기본 크기면 색 마스크 3개가 뒤에 붙는다
    if compression == 3 && header_size == 40 {
        colors = colors.checked_add(12)?;
    }
    let pixel_start = header_size.checked_add(colors)?;
    if pixel_start >= dib.len() { return None; }
    let offset = 14 + pixel_start;
    let mut file = Vec::with_capacity(14 + dib.len());
    file.extend(b"BM");
    file.extend((14u32.checked_add(dib.len() as u32)?).to_le_bytes());
    file.extend([0u8; 4]);
    file.extend((offset as u32).to_le_bytes());
    file.extend_from_slice(dib);
    let image = image::decode(&file, 0)?;
    let png = image::encode_png(image.width, image.height, &image.pixels).ok()?;
    Some((png, image))
}

/// SHA-256(대문자 16진수, 저장된 기록과 같은 모양).
pub fn sha256_hex(bytes: &[u8]) -> Option<String> {
    let mut digest = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut digest) };
    status.is_ok().then(|| digest.iter().map(|byte| format!("{byte:02X}")).collect())
}

/// Windows 데이터 보호(DPAPI): 이 PC의 이 사용자만 풀 수 있게 암호화한다.
pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
    transform(plain, true)
}

pub fn unprotect(stored: &[u8]) -> Option<Vec<u8>> {
    transform(stored, false)
}

fn transform(input: &[u8], protect: bool) -> Option<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB { cbData: u32::try_from(input.len()).ok()?, pbData: input.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let result = unsafe {
        if protect {
            CryptProtectData(&blob, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        }
    };
    if result.is_err() || output.pbData.is_null() {
        log::error("dpapi", if protect { "암호화하지 못했어요." } else { "암호를 풀지 못했어요." });
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
    }
    Some(bytes)
}

#[test]
fn small_dib_round_trip() {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    assert!(dib_to_png(&[0; 40]).is_none());
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap(); }
    let original = Image::new(1, 1, vec![1, 2, 3, 255]).unwrap();
    let bytes = dib(&original).unwrap();
    assert_eq!(bytes.len(), 44);
    assert!(dib_to_png(&bytes[..40]).is_none());
    let (_, decoded) = dib_to_png(&bytes).unwrap();
    assert_eq!(decoded.pixels, original.pixels);
    unsafe { CoUninitialize(); }
}
