//! Windows 11의 앱별 "알림 배너 표시" 설정(비공식, ShowBanner).
//! 원래 값이 없었는지도 같은 키에 먼저 기록한다. 비정상 종료 후에는 다음 시작 때 복구한다.
use std::collections::HashSet;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD,
    RRF_RT_REG_DWORD, RegCloseKey, RegDeleteValueW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::{PCWSTR, PWSTR, w};

const ROOT: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings");
const BANNER: PCWSTR = w!("ShowBanner");
const BACKUP: PCWSTR = w!("Mactatus.PreviousShowBanner");
const ABSENT: u32 = 2;

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    fn open(parent: HKEY, path: PCWSTR, write: bool) -> Option<Self> {
        let mut key = HKEY::default();
        let mut access = KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS;
        if write {
            access |= KEY_SET_VALUE;
        }
        unsafe { RegOpenKeyExW(parent, path, 0, access, &mut key) }
            .ok()
            .ok()?;
        Some(Self(key))
    }

    // 오류나 다른 형식을 "값 없음"으로 취급하지 않는다.
    fn read(&self, name: PCWSTR) -> Result<Option<u32>, ()> {
        let mut data = 0u32;
        let mut size = 4;
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                RRF_RT_REG_DWORD,
                None,
                Some(std::ptr::addr_of_mut!(data).cast()),
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        status.ok().map_err(|_| ())?;
        if size != 4 {
            return Err(());
        }
        Ok(Some(data))
    }

    fn set(&self, name: PCWSTR, value: Option<u32>) -> Result<(), ()> {
        let status = unsafe {
            match value {
                Some(n) => RegSetValueExW(self.0, name, 0, REG_DWORD, Some(&n.to_le_bytes())),
                None => RegDeleteValueW(self.0, name),
            }
        };
        status.ok().map_err(|_| ())
    }

    fn hide(&self) -> Result<(), ()> {
        if self.read(BACKUP)?.is_some()
            || self.read(w!("Enabled"))? == Some(0)
            || self.read(w!("ShowInActionCenter"))? == Some(0)
        {
            return Ok(());
        }
        let original = match self.read(BANNER)? {
            None => ABSENT,
            Some(1) => 1,
            _ => return Ok(()),
        };
        self.set(BACKUP, Some(original))?;
        self.set(BANNER, Some(0))
    }

    fn restore(&self) -> Result<(), ()> {
        let original = match self.read(BACKUP)? {
            Some(ABSENT) => None,
            Some(1) => Some(1),
            _ => return Ok(()),
        };
        // 실행 중 사용자가 직접 바꾼 값은 보존한다.
        if self.read(BANNER)? == Some(0) {
            self.set(BANNER, original)?;
        }
        self.set(BACKUP, None)
    }
}

fn eligible(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    !id.starts_with("windows.")
        && !id.starts_with("microsoft.windows.")
        && !id.starts_with("microsoft.sechealthui")
        && !id.starts_with("microsoft.windowsalarms")
        && !id.contains("mactatus")
}

fn visit(parent: &Key, prefix: &str, apply: &mut impl FnMut(&str, &Key)) -> bool {
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        let result = unsafe {
            RegEnumKeyExW(
                parent.0,
                index,
                PWSTR(name.as_mut_ptr()),
                &mut len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if result == ERROR_NO_MORE_ITEMS {
            return index > 0;
        }
        if result.is_err() {
            return true;
        }
        let Ok(part) = String::from_utf16(&name[..len as usize]) else {
            continue;
        };
        let path = format!("{prefix}{part}");
        let Some(key) = Key::open(parent.0, PCWSTR(name.as_ptr()), true) else {
            continue;
        };
        // 일부 데스크톱 앱은 실행 경로가 ID이므로 중간 폴더는 건너뛴다.
        if !visit(&key, &format!("{path}\\"), apply) {
            apply(&path, &key);
        }
    }
    true
}

pub fn restore() {
    if let Some(root) = Key::open(HKEY_CURRENT_USER, ROOT, false) {
        visit(&root, "", &mut |_, key| {
            if key.restore().is_err() {
                mactatus_core::log::error("notifications", "배너 설정 복원 실패");
            }
        });
    }
}

#[derive(Default)]
pub struct HiddenBanners {
    seen: HashSet<String>,
}

impl HiddenBanners {
    pub fn refresh(&mut self) {
        if let Some(root) = Key::open(HKEY_CURRENT_USER, ROOT, false) {
            visit(&root, "", &mut |id, key| {
                if eligible(id) && !self.seen.contains(id) {
                    if key.hide().is_ok() {
                        self.seen.insert(id.to_owned());
                    } else {
                        mactatus_core::log::error("notifications", "배너 설정 변경 실패");
                    }
                }
            });
        }
    }
}

impl Drop for HiddenBanners {
    fn drop(&mut self) {
        restore();
    }
}

#[test]
fn banner_settings_round_trip() {
    use windows::Win32::System::Registry::{
        REG_CREATED_NEW_KEY, REG_OPTION_VOLATILE, RegCreateKeyExW, RegDeleteKeyW,
    };
    let path = crate::win::wide(format!(
        "Software\\MactatusBannerTest-{}",
        std::process::id()
    ));
    let path = PCWSTR(path.as_ptr());
    let mut handle = HKEY::default();
    let mut created = Default::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path,
            0,
            PCWSTR::null(),
            REG_OPTION_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            None,
            &mut handle,
            Some(&mut created),
        )
        .ok()
        .unwrap();
    }
    let key = Key(handle);
    assert_eq!(created, REG_CREATED_NEW_KEY);
    for original in [None, Some(0), Some(1)] {
        if let Some(value) = original {
            key.set(BANNER, Some(value)).unwrap();
        }
        key.hide().unwrap();
        key.hide().unwrap();
        assert_eq!(key.read(BANNER), Ok(Some(0)));
        key.restore().unwrap();
        key.restore().unwrap();
        assert_eq!(key.read(BANNER), Ok(original));
        assert_eq!(key.read(BACKUP), Ok(None));
    }
    key.set(BANNER, None).unwrap();
    key.hide().unwrap();
    key.set(BANNER, Some(1)).unwrap();
    key.restore().unwrap();
    assert_eq!(key.read(BANNER), Ok(Some(1)));
    key.set(w!("ShowInActionCenter"), Some(0)).unwrap();
    key.hide().unwrap();
    assert_eq!(key.read(BANNER), Ok(Some(1)));
    drop(key);
    unsafe {
        RegDeleteKeyW(HKEY_CURRENT_USER, path).ok().unwrap();
    }
}

#[test]
fn skip_system_senders() {
    assert!(eligible("com.squirrel.Discord.Discord"));
    assert!(!eligible("Windows.Defender.SecurityCenter"));
    assert!(!eligible("Windows.SystemToast.StartupApp"));
    assert!(!eligible("Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"));
}
