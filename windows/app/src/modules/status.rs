//! 상태 알림(맥 버전 StatusModule): 미니에 잠깐 Caps Lock 켬/끔, 충전 시작/배터리 사용, 에너지 절약 켬/끔,
//! (설정에서 켜면) 볼륨.
//! - Caps Lock: 키보드 원시 입력에서 Caps Lock 키만 본다(다른 키는 읽지 않고 버린다). 켜짐 상태는 GetKeyState로 읽는다
//! - 충전: WM_POWERBROADCAST(PBT_APMPOWERSTATUSCHANGE). 배터리가 없는 PC는 알리지 않는다
//! - 에너지 절약: 전원 설정 알림(GUID_POWER_SAVING_STATUS). 등록하자마자 오는 첫 값은 바뀐 것이 아니라 넘긴다
//! - 볼륨: 기본 출력 장치의 볼륨 바뀜 알림(IAudioEndpointVolumeCallback). 기본 장치가 바뀌면 다시 건다

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mactatus_core::{log, t};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, S_OK, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Vtbl};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Vtbl,
    MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Power::{GetSystemPowerStatus, HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, SYSTEM_POWER_STATUS, UnregisterPowerSettingNotification};
use windows::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_WINDOW_HANDLE, PostMessageW, RI_KEY_BREAK};
use windows::core::{HRESULT, PCWSTR};

use super::{ModuleEvent, Post, Signal, WM_MODULE};
use crate::com::Object;
use crate::island::{Flash, FlashIcon, Tint};

const SHORT_MS: u32 = 1_500;
const LONG_MS: u32 = 3_000;

const GLYPH_CHARGING: char = '\u{EA93}';
const GLYPH_BATTERY: char = '\u{E83F}';
const GLYPH_LEAF: char = '\u{EC0A}';
const GLYPH_MUTE: char = '\u{E74F}';
const GLYPH_VOLUME: [char; 3] = ['\u{E993}', '\u{E994}', '\u{E995}'];

/// WM_MODULE의 wParam: Caps Lock 키를 누름(키 처리가 끝난 뒤 상태를 읽으려고 한 번 미룬다)
pub const CHECK_CAPS: usize = 1;

pub struct Status {
    hwnd: HWND,
    raw_input: bool,
    saving: Option<HPOWERNOTIFY>,
    saving_first: bool,
    ac_line: Option<u8>,
    volume: Option<Volume>,
}

impl Status {
    pub fn start(hwnd: HWND, shows_volume: bool, post: &Post) -> Status {
        let device = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x06, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
        let raw_input = unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok();
        if !raw_input {
            log::error("status", "Caps Lock 알림을 받지 못해요.");
        }
        let saving = unsafe { RegisterPowerSettingNotification(HANDLE(hwnd.0), &GUID_POWER_SAVING_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE) }.ok();
        let mut status = Status { hwnd, raw_input, saving, saving_first: true, ac_line: power_status().map(|power| power.ACLineStatus), volume: None };
        status.set_volume(shows_volume, post);
        status
    }

    pub fn set_volume(&mut self, shows: bool, post: &Post) {
        if shows && self.volume.is_none() {
            self.volume = Volume::start(post.clone());
        } else if !shows {
            self.volume = None;
        }
    }

    /// WM_INPUT: Caps Lock 키를 눌렀는지만 본다.
    pub fn raw_input(&self, lparam: LPARAM) {
        let mut input = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let read = unsafe {
            GetRawInputData(HRAWINPUT(lparam.0 as _), RID_INPUT, Some(std::ptr::addr_of_mut!(input).cast()), &mut size, size_of::<RAWINPUTHEADER>() as u32)
        };
        if read == u32::MAX || input.header.dwType != RIM_TYPEKEYBOARD.0 {
            return;
        }
        let keyboard = unsafe { input.data.keyboard };
        if keyboard.VKey == VK_CAPITAL.0 && u32::from(keyboard.Flags) & RI_KEY_BREAK == 0 {
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_MODULE, WPARAM(CHECK_CAPS), LPARAM(0));
            }
        }
    }

    pub fn check_caps_lock(&self, signals: &mut Vec<Signal>) {
        let on = unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0;
        let tint = if on { Tint::Success } else { Tint::Secondary };
        signals.push(Signal::Flash(Flash {
            icon: FlashIcon::Text("⇪".into(), tint),
            title: "Caps Lock".into(),
            detail: Some(if on { t!("켬") } else { t!("끔") }.into()),
            level: None,
            tab: None,
            duration_ms: SHORT_MS,
        }));
    }

    /// 전원이 바뀜(PBT_APMPOWERSTATUSCHANGE).
    pub fn power_changed(&mut self, signals: &mut Vec<Signal>) {
        let Some(power) = power_status() else { return };
        // 배터리가 없는 PC(데스크톱)는 알리지 않는다
        if power.BatteryFlag & 128 != 0 || power.ACLineStatus == 255 || Some(power.ACLineStatus) == self.ac_line {
            return;
        }
        self.ac_line = Some(power.ACLineStatus);
        let charging = power.ACLineStatus == 1;
        signals.push(Signal::Flash(Flash {
            icon: FlashIcon::Glyph(if charging { GLYPH_CHARGING } else { GLYPH_BATTERY }, if charging { Tint::Success } else { Tint::Primary }),
            title: if charging { t!("충전 중") } else { t!("배터리 사용") }.into(),
            detail: (power.BatteryLifePercent <= 100).then(|| format!("{}%", power.BatteryLifePercent)),
            level: None,
            tab: None,
            duration_ms: LONG_MS,
        }));
    }

    /// 전원 설정이 바뀜(PBT_POWERSETTINGCHANGE).
    pub fn setting_changed(&mut self, setting: *const POWERBROADCAST_SETTING, signals: &mut Vec<Signal>) {
        let (guid, length) = unsafe { ((*setting).PowerSetting, (*setting).DataLength) };
        if guid != GUID_POWER_SAVING_STATUS || length < 4 {
            return;
        }
        let on = unsafe { std::ptr::addr_of!((*setting).Data).cast::<u32>().read_unaligned() } != 0;
        // 등록하자마자 지금 값을 한 번 보내 준다(바뀐 것이 아니다)
        if std::mem::replace(&mut self.saving_first, false) {
            return;
        }
        signals.push(Signal::Flash(Flash {
            icon: FlashIcon::Glyph(GLYPH_LEAF, if on { Tint::Caution } else { Tint::Primary }),
            title: t!("에너지 절약").into(),
            detail: Some(if on { t!("켬") } else { t!("끔") }.into()),
            level: None,
            tab: None,
            duration_ms: LONG_MS,
        }));
    }

    /// 볼륨 바뀜(오디오 스레드에서 모아 둔 마지막 값).
    pub fn volume_changed(&mut self, signals: &mut Vec<Signal>) {
        let Some(volume) = &self.volume else { return };
        if volume.shared.device_changed.swap(false, Ordering::AcqRel) {
            // 기본 출력 장치가 바뀜: 새 장치에 다시 건다(이때는 알리지 않는다)
            let post = volume.post.clone();
            self.volume = Volume::start(post);
            return;
        }
        let Some((level, muted)) = volume.shared.take() else { return };
        let silent = muted || level <= 0.001;
        let glyph = if silent {
            GLYPH_MUTE
        } else if level < 0.34 {
            GLYPH_VOLUME[0]
        } else if level < 0.67 {
            GLYPH_VOLUME[1]
        } else {
            GLYPH_VOLUME[2]
        };
        signals.push(Signal::Flash(Flash {
            icon: FlashIcon::Glyph(glyph, Tint::Primary),
            title: String::new(),
            detail: Some(if muted { t!("음소거").into() } else { format!("{}", (level * 100.0).round() as i32) }),
            level: Some(if silent { 0.0 } else { f64::from(level) }),
            tab: None,
            duration_ms: SHORT_MS,
        }));
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        unsafe {
            if self.raw_input {
                let device = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x06, dwFlags: RIDEV_REMOVE, hwndTarget: HWND::default() };
                let _ = RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32);
            }
            if let Some(saving) = self.saving.take() {
                let _ = UnregisterPowerSettingNotification(saving);
            }
        }
    }
}

fn power_status() -> Option<SYSTEM_POWER_STATUS> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok().map(|_| power)
}

// 볼륨

/// 오디오 스레드와 UI 스레드가 같이 보는 값. 슬라이더를 끌면 아주 자주 오므로 마지막 값만 남기고, UI에는 한 번만 알린다.
#[derive(Default)]
struct Shared {
    latest: Mutex<Option<(f32, bool)>>,
    queued: AtomicBool,
    device_changed: AtomicBool,
}

impl Shared {
    fn take(&self) -> Option<(f32, bool)> {
        self.queued.store(false, Ordering::Release);
        self.latest.lock().ok()?.take()
    }
}

struct Volume {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    shared: Arc<Shared>,
    post: Post,
}

impl Volume {
    fn start(post: Post) -> Option<Volume> {
        let shared = Arc::new(Shared::default());
        let result = unsafe {
            (|| -> windows::core::Result<Volume> {
                let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
                let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                let callback: IAudioEndpointVolumeCallback =
                    Object::create(std::ptr::addr_of!(VOLUME_VTABLE).cast(), VolumeCallback { shared: shared.clone(), post: post.clone() });
                endpoint.RegisterControlChangeNotify(&callback)?;
                let client: IMMNotificationClient =
                    Object::create(std::ptr::addr_of!(DEVICE_VTABLE).cast(), DeviceCallback { shared: shared.clone(), post: post.clone() });
                enumerator.RegisterEndpointNotificationCallback(&client)?;
                Ok(Volume { endpoint, callback, enumerator, client, shared, post })
            })()
        };
        match result {
            Ok(volume) => Some(volume),
            Err(_) => {
                log::error("status", "볼륨 알림을 받지 못해요(출력 장치가 없을 수 있어요).");
                None
            }
        }
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        unsafe {
            let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback);
            let _ = self.enumerator.UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

struct VolumeCallback {
    shared: Arc<Shared>,
    post: Post,
}

static VOLUME_VTABLE: IAudioEndpointVolumeCallback_Vtbl =
    IAudioEndpointVolumeCallback_Vtbl { base__: Object::<VolumeCallback>::unknown(), OnNotify: on_notify };

unsafe extern "system" fn on_notify(this: *mut c_void, notify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> HRESULT {
    if notify.is_null() {
        return S_OK;
    }
    let callback = unsafe { Object::<VolumeCallback>::value(this) };
    let (level, muted) = unsafe { ((*notify).fMasterVolume, (*notify).bMuted.as_bool()) };
    if let Ok(mut latest) = callback.shared.latest.lock() {
        *latest = Some((level, muted));
    }
    if !callback.shared.queued.swap(true, Ordering::AcqRel) {
        (callback.post)(ModuleEvent::Volume);
    }
    S_OK
}

struct DeviceCallback {
    shared: Arc<Shared>,
    post: Post,
}

static DEVICE_VTABLE: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
    base__: Object::<DeviceCallback>::unknown(),
    OnDeviceStateChanged: ignore_state,
    OnDeviceAdded: ignore_device,
    OnDeviceRemoved: ignore_device,
    OnDefaultDeviceChanged: default_changed,
    OnPropertyValueChanged: ignore_property,
};

unsafe extern "system" fn ignore_state(_: *mut c_void, _: PCWSTR, _: DEVICE_STATE) -> HRESULT {
    S_OK
}

unsafe extern "system" fn ignore_device(_: *mut c_void, _: PCWSTR) -> HRESULT {
    S_OK
}

unsafe extern "system" fn ignore_property(_: *mut c_void, _: PCWSTR, _: PROPERTYKEY) -> HRESULT {
    S_OK
}

unsafe extern "system" fn default_changed(this: *mut c_void, flow: EDataFlow, role: ERole, _: PCWSTR) -> HRESULT {
    if flow == eRender && role == eConsole {
        let callback = unsafe { Object::<DeviceCallback>::value(this) };
        callback.shared.device_changed.store(true, Ordering::Release);
        (callback.post)(ModuleEvent::Volume);
    }
    S_OK
}
