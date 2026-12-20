//! 배터리. 기본 정보는 `GetSystemPowerStatus`, 자세한 정보(설계 용량·완충 용량·충전 횟수·전력)는
//! 문서화된 배터리 IOCTL(IOCTL_BATTERY_QUERY_TAG·QUERY_INFORMATION·QUERY_STATUS)로 장치에 직접 묻는다.

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::core::{GUID, PCWSTR};

use crate::win::{from_wide_ptr, own, raw};

const BATTERY_CLASS: GUID = GUID::from_u128(0x72631E54_78A4_11D0_BCF7_00AA00B7B32A);

const IOCTL_BATTERY_QUERY_TAG: u32 = 0x29_4040;
const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x29_4044;
const IOCTL_BATTERY_QUERY_STATUS: u32 = 0x29_404C;
const BATTERY_CAPACITY_RELATIVE: u32 = 0x4000_0000;
const BATTERY_UNKNOWN_RATE: u32 = 0x8000_0000;

/// 장치에 직접 물은 값. 못 읽은 항목은 `None`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Details {
    pub cycle_count: Option<u32>,
    pub health: Option<f64>,
    pub watts: Option<f64>,
}

/// `GetSystemPowerStatus`로 읽는 기본 정보.
#[derive(Clone, Copy, Debug)]
pub struct Basic {
    pub percent: u32,
    pub charging: bool,
    pub on_ac: bool,
    pub minutes: Option<u32>,
    pub saver: bool,
}

fn power_status() -> Option<SYSTEM_POWER_STATUS> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    Some(status)
}

/// 배터리가 없으면 `None`.
pub fn basic() -> Option<Basic> {
    let status = power_status()?;
    // BatteryFlag 128 = 배터리 없음, 255 = 알 수 없음(이때 퍼센트도 255)
    if status.BatteryFlag == 128 || status.BatteryLifePercent > 100 {
        return None;
    }
    let on_ac = status.ACLineStatus == 1;
    let life = status.BatteryLifeTime;
    let minutes = (!on_ac && life != u32::MAX && life > 0).then_some(life / 60);
    Some(Basic {
        percent: u32::from(status.BatteryLifePercent),
        charging: status.BatteryFlag & 8 != 0,
        on_ac,
        minutes,
        saver: status.SystemStatusFlag == 1,
    })
}

/// 배터리 절약 모드(에너지 절약)가 켜져 있는지.
pub fn saver_on() -> bool {
    power_status().is_some_and(|status| status.SystemStatusFlag == 1)
}

/// 첫 번째 배터리의 자세한 정보. 노트북이 아니거나 못 읽으면 `None`.
pub fn details() -> Option<Details> {
    let set = unsafe { SetupDiGetClassDevsW(Some(&BATTERY_CLASS), PCWSTR::null(), HWND::default(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) }.ok()?;
    if set.is_invalid() {
        return None;
    }
    let path = (|| {
        let mut data = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        unsafe { SetupDiEnumDeviceInterfaces(set, None, &BATTERY_CLASS, 0, &mut data) }.ok()?;
        let mut required = 0u32;
        // 크기만 묻는 호출은 ERROR_INSUFFICIENT_BUFFER로 "실패"한다
        let _ = unsafe { SetupDiGetDeviceInterfaceDetailW(set, &data, None, 0, Some(&mut required), None) };
        if required <= 4 || required > 4096 {
            return None;
        }
        let mut buffer = vec![0u64; (required as usize).div_ceil(8)];
        let detail = buffer.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // cbSize는 구조체 고정 부분의 크기(64비트 8)
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        unsafe { SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), required, None, None) }.ok()?;
        let start = unsafe { std::ptr::addr_of!((*detail).DevicePath) }.cast::<u16>();
        unsafe { from_wide_ptr(start, (required as usize - 4) / 2) }
    })();
    let _ = unsafe { SetupDiDestroyDeviceInfoList(set) };
    query(&path?)
}

fn query(device_path: &str) -> Option<Details> {
    let path = crate::win::wide(device_path);
    let device = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            HANDLE::default(),
        )
    }
    .ok()?;
    let device = own(device)?;
    let handle = raw(&device);

    let wait = 0u32;
    let mut tag = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_TAG,
            Some(std::ptr::from_ref(&wait).cast()),
            4,
            Some(std::ptr::from_mut(&mut tag).cast()),
            4,
            None,
            None,
        )
    }
    .ok()?;
    if tag == 0 {
        return None;
    }

    // BATTERY_QUERY_INFORMATION: BatteryTag · InformationLevel(BatteryInformation = 0) · AtRate
    let request = [tag, 0, 0];
    // BATTERY_INFORMATION: Capabilities(0) · Technology(4) · Reserved(5) · Chemistry(8) · DesignedCapacity(12)
    //   · FullChargedCapacity(16) · DefaultAlert1(20) · DefaultAlert2(24) · CriticalBias(28) · CycleCount(32)
    let mut information = [0u32; 9];
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_INFORMATION,
            Some(request.as_ptr().cast()),
            12,
            Some(information.as_mut_ptr().cast()),
            36,
            None,
            None,
        )
    }
    .ok()?;
    let (capabilities, designed, full, cycles) = (information[0], information[3], information[4], information[8]);
    // 용량을 mWh가 아닌 비율로만 알려주는 배터리는 상태·전력을 계산하지 않는다
    let relative = capabilities & BATTERY_CAPACITY_RELATIVE != 0;
    let health = (!relative && designed > 0 && full > 0).then(|| (f64::from(full) / f64::from(designed)).min(1.0));
    let cycle_count = (cycles > 0).then_some(cycles);

    let mut watts = None;
    if !relative {
        // BATTERY_WAIT_STATUS: BatteryTag · Timeout · PowerState · LowCapacity · HighCapacity
        let wait_status = [tag, 0, 0, 0, 0];
        // BATTERY_STATUS: PowerState(0) · Capacity(4) · Voltage(8) · Rate(12, mW, 방전이면 음수)
        let mut status = [0u32; 4];
        let read = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_BATTERY_QUERY_STATUS,
                Some(wait_status.as_ptr().cast()),
                20,
                Some(status.as_mut_ptr().cast()),
                16,
                None,
                None,
            )
        };
        if read.is_ok() && status[3] != BATTERY_UNKNOWN_RATE {
            watts = Some(f64::from(status[3] as i32) / 1000.0);
        }
    }
    Some(Details { cycle_count, health, watts })
}
