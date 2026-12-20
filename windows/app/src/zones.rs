//! 시간대. 이 PC의 시간대는 Win32(동적 서머타임 포함)로, IANA 이름("Asia/Seoul")은 Windows에 들어 있는 ICU(icu.dll)로 찾는다.
//! icu.dll은 Windows 10 1903부터 있어 실행 중에 불러온다. 없으면 이름으로 찾지 못하고 이 PC의 시간대로 본다.

use std::ffi::c_void;
use std::sync::OnceLock;

use mactatus_core::time::Zone;
use mactatus_core::usage::claude::ZoneLookup;
use windows::Win32::Foundation::{FILETIME, HANDLE, SYSTEMTIME};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, FileTimeToSystemTime, GetDynamicTimeZoneInformation, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
};
use windows::core::{PCSTR, s, w};

/// 유닉스 시각 0과 FILETIME 기준(1601-01-01)의 차이(밀리초).
const FILETIME_EPOCH_MS: i64 = 11_644_473_600_000;

/// claude CLI 출력의 시간대 이름을 찾을 때 쓴다.
pub struct Zones {
    local: LocalZone,
}

impl Zones {
    pub fn new() -> Zones {
        Zones { local: LocalZone::current() }
    }
}

impl ZoneLookup for Zones {
    fn local(&self) -> &dyn Zone {
        &self.local
    }

    fn find(&self, name: &str) -> Option<Box<dyn Zone + '_>> {
        IanaZone::open(name).map(|zone| Box::new(zone) as Box<dyn Zone>)
    }
}

/// 이 PC의 시간대(설정에서 바꾸면 다음에 만들 때부터 반영).
pub struct LocalZone {
    info: Option<DYNAMIC_TIME_ZONE_INFORMATION>,
    /// 변환이 안 될 때 쓸 지금의 오프셋
    fallback: i32,
}

impl LocalZone {
    pub fn current() -> LocalZone {
        let mut info = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // TIME_ZONE_ID_INVALID
        let valid = unsafe { GetDynamicTimeZoneInformation(&mut info) } != u32::MAX;
        let info = valid.then_some(info);
        let fallback = info.as_ref().and_then(|info| offset_at(info, mactatus_core::time::now_ms())).unwrap_or(0);
        LocalZone { info, fallback }
    }
}

impl Zone for LocalZone {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        self.info.as_ref().and_then(|info| offset_at(info, utc_ms)).unwrap_or(self.fallback)
    }
}

fn offset_at(info: &DYNAMIC_TIME_ZONE_INFORMATION, utc_ms: i64) -> Option<i32> {
    let ticks = utc_ms.checked_add(FILETIME_EPOCH_MS)?.checked_mul(10_000).filter(|ticks| *ticks >= 0)?;
    let utc_file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut local_file = FILETIME::default();
    unsafe {
        FileTimeToSystemTime(&utc_file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(Some(info), &utc, &mut local).ok()?;
        SystemTimeToFileTime(&local, &mut local_file).ok()?;
    }
    let local_ticks = (i64::from(local_file.dwHighDateTime) << 32) | i64::from(local_file.dwLowDateTime);
    let difference_ms = (local_ticks - ticks) / 10_000;
    i32::try_from((difference_ms as f64 / 60_000.0).round() as i64).ok()
}

// ICU C API(icu.dll은 버전 꼬리표 없는 이름으로 내보낸다)
type UcalOpen = unsafe extern "C" fn(zone: *const u16, length: i32, locale: *const u8, kind: i32, status: *mut i32) -> *mut c_void;
type UcalClose = unsafe extern "C" fn(calendar: *mut c_void);
type UcalSetMillis = unsafe extern "C" fn(calendar: *mut c_void, date: f64, status: *mut i32);
type UcalGet = unsafe extern "C" fn(calendar: *const c_void, field: i32, status: *mut i32) -> i32;
type UcalCanonical =
    unsafe extern "C" fn(id: *const u16, length: i32, result: *mut u16, capacity: i32, is_system: *mut i8, status: *mut i32) -> i32;

const UCAL_GREGORIAN: i32 = 1;
const UCAL_ZONE_OFFSET: i32 = 15;
const UCAL_DST_OFFSET: i32 = 16;

struct Icu {
    open: UcalOpen,
    close: UcalClose,
    set_millis: UcalSetMillis,
    get: UcalGet,
    canonical: UcalCanonical,
}

fn icu() -> Option<&'static Icu> {
    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    ICU.get_or_init(|| unsafe {
        let module = LoadLibraryExW(w!("icu.dll"), HANDLE::default(), LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let symbol = |name: PCSTR| GetProcAddress(module, name);
        // SAFETY: icu.dll이 내보내는 C 함수들의 실제 모양과 같은 함수 포인터 타입으로만 바꾼다
        Some(Icu {
            open: std::mem::transmute::<unsafe extern "system" fn() -> isize, UcalOpen>(symbol(s!("ucal_open"))?),
            close: std::mem::transmute::<unsafe extern "system" fn() -> isize, UcalClose>(symbol(s!("ucal_close"))?),
            set_millis: std::mem::transmute::<unsafe extern "system" fn() -> isize, UcalSetMillis>(symbol(s!("ucal_setMillis"))?),
            get: std::mem::transmute::<unsafe extern "system" fn() -> isize, UcalGet>(symbol(s!("ucal_get"))?),
            canonical: std::mem::transmute::<unsafe extern "system" fn() -> isize, UcalCanonical>(symbol(s!("ucal_getCanonicalTimeZoneID"))?),
        })
    })
    .as_ref()
}

/// IANA 이름으로 찾은 시간대(한 스레드에서만 쓴다).
struct IanaZone {
    icu: &'static Icu,
    calendar: *mut c_void,
}

impl IanaZone {
    fn open(name: &str) -> Option<IanaZone> {
        let icu = icu()?;
        let id: Vec<u16> = name.encode_utf16().collect();
        let length = i32::try_from(id.len()).ok()?;
        let mut canonical = [0u16; 128];
        let mut is_system = 0i8;
        let mut status = 0;
        unsafe { (icu.canonical)(id.as_ptr(), length, canonical.as_mut_ptr(), canonical.len() as i32, &mut is_system, &mut status) };
        // 모르는 이름이면 ICU가 GMT로 열어 버리므로 먼저 확인한다
        if status > 0 || is_system == 0 {
            return None;
        }
        let mut status = 0;
        let calendar = unsafe { (icu.open)(id.as_ptr(), length, std::ptr::null(), UCAL_GREGORIAN, &mut status) };
        if calendar.is_null() {
            return None;
        }
        let zone = IanaZone { icu, calendar };
        (status <= 0).then_some(zone)
    }
}

impl Zone for IanaZone {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        let mut status = 0;
        let (zone, dst) = unsafe {
            (self.icu.set_millis)(self.calendar, utc_ms as f64, &mut status);
            ((self.icu.get)(self.calendar, UCAL_ZONE_OFFSET, &mut status), (self.icu.get)(self.calendar, UCAL_DST_OFFSET, &mut status))
        };
        if status > 0 { 0 } else { (zone + dst) / 60_000 }
    }
}

impl Drop for IanaZone {
    fn drop(&mut self) {
        unsafe { (self.icu.close)(self.calendar) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_iana_zones() {
        let zones = Zones::new();
        // 2026-01-15T00:00Z
        let winter = 1_768_435_200_000;
        // 2026-07-15T00:00Z
        let summer = 1_784_073_600_000;
        let seoul = zones.find("Asia/Seoul").expect("icu.dll");
        assert_eq!(seoul.offset_minutes(winter), 9 * 60);
        let new_york = zones.find("America/New_York").unwrap();
        assert_eq!(new_york.offset_minutes(winter), -5 * 60);
        assert_eq!(new_york.offset_minutes(summer), -4 * 60, "서머타임");
        assert!(zones.find("Mars/Olympus").is_none(), "모르는 이름");
        let local = zones.local().offset_minutes(winter);
        assert!((-12 * 60..=14 * 60).contains(&local));
    }
}
