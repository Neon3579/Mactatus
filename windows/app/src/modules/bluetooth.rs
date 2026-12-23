//! 블루투스(맥 버전 BluetoothModule). 기기가 연결되거나 끊기면 미니에 이름·배터리를 잠깐 보여주고,
//! 탭에는 지금 연결된 기기와 배터리. 블루투스 어댑터가 없으면 탭도 없다.
//! - 연결 목록(BluetoothFindFirstDevice)은 기본 블루투스(이어폰·스피커 등)만 보인다
//! - 연결·끊김 알림(GUID_BLUETOOTH_HCI_EVENT)은 저전력(LE) 기기도 오므로, 이름은 장치 관리자 정보에서 찾는다
//! - 배터리는 Windows 설정의 블루투스 화면이 쓰는 장치 속성({104EA319-…} 2)을 읽는다. 문서에 없는 값이라 **비공식**이다
//!   (Windows 11 10.0.26300, 이 PC에는 연결된 기기가 없어 실제 기기로는 확인하지 못했다)

use std::collections::HashSet;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mactatus_core::island::bluetooth::{BluetoothDevice, BluetoothKind, format_address, kind_from, valid_battery};
use mactatus_core::{log, t};
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BLUETOOTH_FIND_RADIO_PARAMS, BluetoothFindDeviceClose, BluetoothFindFirstDevice,
    BluetoothFindFirstRadio, BluetoothFindNextDevice, BluetoothFindRadioClose, BluetoothGetDeviceInfo, GUID_BLUETOOTH_HCI_EVENT,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROPKEY, DEVPROPTYPE};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DBT_CUSTOMEVENT, DBT_DEVNODES_CHANGED, DBT_DEVTYP_HANDLE, DEV_BROADCAST_HANDLE, DEVICE_NOTIFY_WINDOW_HANDLE, HDEVNOTIFY, KillTimer,
    RegisterDeviceNotificationW, SetTimer, UnregisterDeviceNotification,
};
use windows::core::{GUID, HSTRING};

use super::{ModuleEvent, Post, Signal, TIMER_BLUETOOTH};
use crate::island::{Flash, FlashIcon, Tab, Tint};

/// 켠 직후에 오는 연결 알림은 이미 연결돼 있던 것이라 보여주지 않는다.
const QUIET_START: Duration = Duration::from_secs(2);
/// BTH_HCI_EVENT_INFO.connectionType
const CONNECTION_ACL: u8 = 1;
const CONNECTION_LE: u8 = 3;
const BATTERY_KEY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
/// DEVPKEY_Device_FriendlyName · DEVPKEY_NAME
const FRIENDLY_NAME_KEY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
const NAME_KEY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9ebac0), pid: 10 };
const ENUMERATORS: [&str; 3] = ["BTHENUM", "BTHLE", "BTHLEDEVICE"];

pub enum Update {
    /// (읽기 번호, 연결된 기기)
    Devices(u32, Vec<BluetoothDevice>),
    /// 연결·끊김 알림을 받은 기기를 찾아봄. `later`면 배터리를 다시 본 것
    Described { generation: u32, address: u64, connected: bool, device: Option<BluetoothDevice>, later: bool, quiet: bool },
}

pub struct Bluetooth {
    hwnd: HWND,
    post: Post,
    /// 어댑터 핸들. 작업 스레드가 빌린 뒤 `close_radio`가 먼저 닫지 않게 `Arc`로 수명을 나눈다.
    radio: Option<Arc<OwnedHandle>>,
    notification: Option<HDEVNOTIFY>,
    pub devices: Vec<BluetoothDevice>,
    connected: HashSet<u64>,
    started: Instant,
    read_version: u32,
    generation: u32,
    /// 마지막으로 알린 기기와 때(배터리를 늦게 알려 주면 다시 보여준다)
    last_flash: Option<(u64, Instant)>,
    /// 스냅숏용 예시
    sample: bool,
}

impl Bluetooth {
    pub fn start(hwnd: HWND, post: Post) -> Bluetooth {
        let mut bluetooth = Bluetooth {
            hwnd,
            post,
            radio: None,
            notification: None,
            devices: Vec::new(),
            connected: HashSet::new(),
            started: Instant::now(),
            read_version: 0,
            generation: 0,
            last_flash: None,
            sample: false,
        };
        bluetooth.open_radio();
        bluetooth
    }

    /// 스냅숏용 예시(어댑터를 열지 않는다).
    pub fn sample(post: Post) -> Bluetooth {
        let device = |address, name: &str, kind, battery| BluetoothDevice { address, name: name.into(), kind, battery };
        Bluetooth {
            hwnd: HWND::default(),
            post,
            radio: None,
            notification: None,
            devices: vec![
                device(1, t!("홍길동의 Galaxy Buds3 Pro"), BluetoothKind::Headphones, Some(80)),
                device(2, "MX Keys", BluetoothKind::Keyboard, Some(15)),
                device(3, "JBL Flip 6", BluetoothKind::Speaker, None),
            ],
            connected: HashSet::new(),
            started: Instant::now(),
            read_version: 0,
            generation: 0,
            last_flash: None,
            sample: true,
        }
    }

    /// 블루투스 어댑터가 있는지(없으면 탭도 없다).
    pub fn has_radio(&self) -> bool {
        self.radio.is_some() || self.sample
    }

    /// 어댑터를 찾아 알림을 건다. 어댑터가 꺼져 있거나 없으면 장치가 바뀔 때 다시 본다.
    pub fn open_radio(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_BLUETOOTH);
        }
        if self.radio.is_some() {
            return;
        }
        let Some(radio) = find_radio() else { return };
        self.radio = Some(Arc::clone(&radio));
        let filter = DEV_BROADCAST_HANDLE {
            dbch_size: size_of::<DEV_BROADCAST_HANDLE>() as u32,
            dbch_devicetype: DBT_DEVTYP_HANDLE.0,
            dbch_handle: HANDLE(radio.as_raw_handle()),
            ..Default::default()
        };
        self.notification = unsafe { RegisterDeviceNotificationW(HANDLE(self.hwnd.0), std::ptr::from_ref(&filter).cast(), DEVICE_NOTIFY_WINDOW_HANDLE) }.ok();
        if self.notification.is_none() {
            log::error("bluetooth", "블루투스 연결 알림을 받지 못해요.");
        }
        self.refresh();
    }

    fn close_radio(&mut self) {
        if let Some(notification) = self.notification.take() {
            unsafe {
                let _ = UnregisterDeviceNotification(notification);
            }
        }
        // 마지막 `Arc`를 버리면 핸들이 닫힌다(작업 스레드가 아직 빌렸으면 그 스레드 끝까지 유지).
        self.radio = None;
        self.generation = self.generation.wrapping_add(1);
        self.read_version = self.read_version.wrapping_add(1);
        self.last_flash = None;
        self.connected.clear();
        self.devices.clear();
    }

    /// WM_DEVICECHANGE.
    pub fn device_change(&mut self, wparam: WPARAM, lparam: LPARAM, signals: &mut Vec<Signal>) {
        match wparam.0 as u32 {
            DBT_CUSTOMEVENT => {
                if let Some((address, kind, connected)) = read_event(lparam)
                    && (kind == CONNECTION_ACL || kind == CONNECTION_LE)
                {
                    self.device_changed(address, connected);
                }
            }
            DBT_DEVNODES_CHANGED => {
                if self.radio.is_none() {
                    // 어댑터를 켜거나 꽂았을 수 있다(잠깐 모아서 한 번 본다)
                    unsafe { SetTimer(self.hwnd, TIMER_BLUETOOTH, 1_000, None) };
                } else if find_radio().is_some() {
                    // 어댑터가 그대로 있다(새 `Arc`는 바로 버려 핸들이 닫힌다).
                } else {
                    self.close_radio();
                    signals.push(Signal::Changed);
                }
            }
            _ => {}
        }
    }

    fn device_changed(&mut self, address: u64, connected: bool) {
        let changed = if connected { self.connected.insert(address) } else { self.connected.remove(&address) };
        if !changed {
            return;
        }
        let quiet = self.started.elapsed() < QUIET_START;
        let generation = self.generation;
        self.read_version = self.read_version.wrapping_add(1);
        let radio = self.radio.clone();
        let post = self.post.clone();
        let _ = std::thread::Builder::new().name("Mactatus 블루투스".into()).spawn(move || {
            let device = describe(radio.as_deref(), address);
            post(ModuleEvent::Bluetooth(Update::Described { generation, address, connected, device, later: false, quiet }));
            if connected && !quiet {
                // 배터리는 연결되고 조금 뒤에 알려 주는 기기가 많다
                std::thread::sleep(Duration::from_secs(2));
                let device = describe(radio.as_deref(), address);
                post(ModuleEvent::Bluetooth(Update::Described { generation, address, connected, device, later: true, quiet }));
            }
        });
    }

    pub fn handle(&mut self, update: Update, signals: &mut Vec<Signal>) {
        match update {
            Update::Devices(version, devices) => {
                if version != self.read_version {
                    return;
                }
                self.connected = devices.iter().map(|device| device.address).collect();
                self.devices = devices;
                signals.push(Signal::Changed);
            }
            Update::Described { generation, address, connected, device, later, quiet } => {
                if generation != self.generation || self.connected.contains(&address) != connected {
                    return;
                }
                if later {
                    // 배터리를 새로 알게 됐고, 방금 그 기기를 알리던 중이면 다시 보여준다
                    let recent = self.last_flash.is_some_and(|(shown, at)| shown == address && at.elapsed() < Duration::from_secs(4));
                    if let Some(device) = device.filter(|device| device.battery.is_some())
                        && recent
                        && self.connected.contains(&address)
                    {
                        signals.push(Signal::Flash(flash(&device, true)));
                    }
                } else if !quiet {
                    let device = device.unwrap_or_else(|| BluetoothDevice { address, name: t!("블루투스 기기").into(), kind: BluetoothKind::Other, battery: None });
                    self.last_flash = Some((address, Instant::now()));
                    signals.push(Signal::Flash(flash(&device, connected)));
                }
                self.refresh();
            }
        }
    }

    /// 연결된 기기 목록을 뒤에서 다시 읽는다(배터리 읽기가 조금 걸린다).
    pub fn refresh(&mut self) {
        self.read_version = self.read_version.wrapping_add(1);
        let Some(radio) = self.radio.clone() else {
            self.devices.clear();
            return;
        };
        let (version, post) = (self.read_version, self.post.clone());
        let _ = std::thread::Builder::new().name("Mactatus 블루투스 목록".into()).spawn(move || {
            post(ModuleEvent::Bluetooth(Update::Devices(version, connected_devices(&radio))));
        });
    }
}

impl Drop for Bluetooth {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_BLUETOOTH);
        }
        self.close_radio();
    }
}

pub fn kind_glyph(kind: BluetoothKind) -> char {
    match kind {
        BluetoothKind::Headphones => '\u{E7F6}',
        BluetoothKind::Speaker => '\u{E7F5}',
        BluetoothKind::Keyboard => '\u{E765}',
        BluetoothKind::Mouse => '\u{E962}',
        BluetoothKind::Gamepad => '\u{E7FC}',
        BluetoothKind::Phone => '\u{E8EA}',
        BluetoothKind::Computer => '\u{E977}',
        BluetoothKind::Other => '\u{E702}',
    }
}

fn flash(device: &BluetoothDevice, connected: bool) -> Flash {
    let detail = match (connected, device.battery) {
        (true, Some(battery)) => format!("{battery}%"),
        (true, None) => t!("연결됨").into(),
        (false, _) => t!("연결 끊김").into(),
    };
    Flash {
        icon: FlashIcon::Glyph(kind_glyph(device.kind), if connected { Tint::Primary } else { Tint::Secondary }),
        title: device.short_name().to_owned(),
        detail: Some(detail),
        level: None,
        tab: Some(Tab::Bluetooth),
        duration_ms: if connected { 4_000 } else { 3_000 },
    }
}

/// 첫 번째 블루투스 어댑터(라디오). `Arc`로 공유해 작업 스레드가 빌린 뒤 닫아도 된다.
fn find_radio() -> Option<Arc<OwnedHandle>> {
    let parameters = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
    let mut radio = HANDLE::default();
    let find = unsafe { BluetoothFindFirstRadio(&parameters, &mut radio) }.ok()?;
    unsafe {
        let _ = BluetoothFindRadioClose(find);
    }
    if radio.is_invalid() {
        return None;
    }
    Some(Arc::new(unsafe { OwnedHandle::from_raw_handle(radio.0) }))
}

/// WM_DEVICECHANGE(DBT_CUSTOMEVENT)의 lParam이 블루투스 연결·끊김이면 (주소, 연결 종류, 연결됨).
/// BTH_HCI_EVENT_INFO(주소 8 · 연결 종류 1 · 연결됨 1)는 DEV_BROADCAST_HANDLE의 dbch_data 자리(52바이트)부터 있다.
fn read_event(lparam: LPARAM) -> Option<(u64, u8, bool)> {
    if lparam.0 == 0 {
        return None;
    }
    // 크기 칸을 먼저 읽어, 작은 버퍼를 통째로 참조하지 않게 한다.
    let offset = std::mem::offset_of!(DEV_BROADCAST_HANDLE, dbch_data);
    let size = unsafe { std::ptr::read_unaligned((lparam.0 as *const u8).cast::<u32>()) } as usize;
    if size < offset + 10 {
        return None;
    }
    let header = unsafe { std::ptr::read_unaligned(lparam.0 as *const DEV_BROADCAST_HANDLE) };
    if header.dbch_devicetype != DBT_DEVTYP_HANDLE.0 || header.dbch_eventguid != GUID_BLUETOOTH_HCI_EVENT {
        return None;
    }
    let payload = unsafe { std::slice::from_raw_parts((lparam.0 as *const u8).add(offset), 10) };
    let address = u64::from_le_bytes(payload[..8].try_into().ok()?);
    Some((address, payload[8], payload[9] != 0))
}

fn empty_info() -> BLUETOOTH_DEVICE_INFO {
    BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() }
}

/// 지금 연결된 기본 블루투스 기기(작업 스레드).
fn connected_devices(radio: &OwnedHandle) -> Vec<BluetoothDevice> {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnConnected: true.into(),
        hRadio: HANDLE(radio.as_raw_handle()),
        ..Default::default()
    };
    let mut info = empty_info();
    let mut devices = Vec::new();
    let Ok(find) = (unsafe { BluetoothFindFirstDevice(&search, &mut info) }) else { return devices };
    loop {
        if info.fConnected.as_bool() {
            devices.push(make(&info));
        }
        info = empty_info();
        if unsafe { BluetoothFindNextDevice(find, &mut info) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = BluetoothFindDeviceClose(find);
    }
    devices
}

/// 주소로 기기 정보(이름·종류·배터리). 기본 블루투스 정보가 없으면 장치 관리자 이름으로.
fn describe(radio: Option<&OwnedHandle>, address: u64) -> Option<BluetoothDevice> {
    let mut info = empty_info();
    info.Address.Anonymous.ullLong = address;
    if let Some(radio) = radio
        && unsafe { BluetoothGetDeviceInfo(HANDLE(radio.as_raw_handle()), &mut info) } == 0 {
        return Some(make(&info));
    }
    let name = device_name(address)?;
    Some(BluetoothDevice { address, kind: kind_from(0, &name), battery: battery(address), name })
}

fn make(info: &BLUETOOTH_DEVICE_INFO) -> BluetoothDevice {
    let address = unsafe { info.Address.Anonymous.ullLong };
    // 이름 칸(248자)은 NUL로 끝나지 않을 수도 있다
    let end = info.szName.iter().position(|unit| *unit == 0).unwrap_or(info.szName.len());
    let mut name = String::from_utf16_lossy(&info.szName[..end]).trim().to_owned();
    if name.is_empty() {
        name = format_address(address);
    }
    BluetoothDevice { address, kind: kind_from(info.ulClassofDevice, &name), battery: battery(address), name }
}

/// 기기 배터리(1~100). 기기가 알려 주지 않으면 `None`.
fn battery(address: u64) -> Option<u8> {
    let mut found = None;
    visit(address, |set, data| {
        let mut kind = DEVPROPTYPE::default();
        let mut value = [0u8; 1];
        if unsafe { SetupDiGetDevicePropertyW(set, data, &BATTERY_KEY, &mut kind, Some(&mut value), None, 0) }.is_ok() && kind == DEVPROP_TYPE_BYTE {
            found = valid_battery(Some(i32::from(value[0])));
        }
        found.is_some()
    });
    found
}

/// 장치 관리자에 보이는 이름(저전력 기기용).
fn device_name(address: u64) -> Option<String> {
    let mut found = None;
    visit(address, |set, data| {
        found = read_string(set, data, &FRIENDLY_NAME_KEY).or_else(|| read_string(set, data, &NAME_KEY));
        found.is_some()
    });
    found
}

fn read_string(set: HDEVINFO, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let mut kind = DEVPROPTYPE::default();
    let mut buffer = [0u8; 1024];
    unsafe { SetupDiGetDevicePropertyW(set, data, key, &mut kind, Some(&mut buffer), None, 0) }.ok()?;
    if kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let units: Vec<u16> = buffer.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|unit| *unit != 0).collect();
    let text = String::from_utf16_lossy(&units);
    (!text.trim().is_empty()).then_some(text)
}

/// 주소(16진수 12자리)가 장치 인스턴스 ID에 들어 있는 블루투스 장치마다 `visit`(true를 돌려주면 그만).
fn visit(address: u64, mut visit: impl FnMut(HDEVINFO, &SP_DEVINFO_DATA) -> bool) {
    let needle = format!("{address:012X}");
    for enumerator in ENUMERATORS {
        let Ok(set) = (unsafe { SetupDiGetClassDevsW(None, &HSTRING::from(enumerator), HWND::default(), DIGCF_PRESENT | DIGCF_ALLCLASSES) }) else {
            continue;
        };
        let mut index = 0;
        loop {
            let mut data = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if unsafe { SetupDiEnumDeviceInfo(set, index, &mut data) }.is_err() {
                break;
            }
            index += 1;
            let mut id = [0u16; 400];
            let mut length = 0u32;
            if unsafe { SetupDiGetDeviceInstanceIdW(set, &data, Some(&mut id), Some(&mut length)) }.is_ok() {
                let end = id.iter().position(|unit| *unit == 0).unwrap_or(id.len());
                let text = String::from_utf16_lossy(&id[..end]).to_ascii_uppercase();
                if text.contains(&needle) && visit(set, &data) {
                    unsafe {
                        let _ = SetupDiDestroyDeviceInfoList(set);
                    }
                    return;
                }
            }
        }
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(set);
        }
    }
}

#[test]
fn ignores_work_from_closed_radio() {
    let mut bluetooth = Bluetooth::sample(Arc::new(|_| {}));
    let old_devices = bluetooth.devices.clone();
    let version = bluetooth.read_version;
    let generation = bluetooth.generation;
    bluetooth.close_radio();
    let mut signals = Vec::new();
    bluetooth.handle(Update::Devices(version, old_devices), &mut signals);
    bluetooth.handle(Update::Described {
        generation, address: 1, connected: false, device: None, later: false, quiet: false,
    }, &mut signals);
    assert!(signals.is_empty());
    assert!(bluetooth.devices.is_empty());
}
