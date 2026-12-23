//! 시스템 리소스를 한 번 잰다. 측정 스레드 하나에서만 쓴다.
//! 자세히 보기(아일랜드가 펼쳐짐)가 아니면 CPU·메모리만 잰다.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use mactatus_core::fmt;
use mactatus_core::metrics::cadence::Refresher;
use mactatus_core::metrics::cpu::{self, CoreTopology, ProcessorId, SystemTimes};
use mactatus_core::metrics::process::{ProcessCpuTracker, ProcessEntry, SYSTEM_PROCESS_INFORMATION, parse_processes};
use mactatus_core::metrics::{BatteryReading, CpuReading, DiskReading, MemoryReading, ProcessReading, SystemSnapshot};
use mactatus_core::{t, time};
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetFileVersionInfoSizeW, GetFileVersionInfoW, GetVolumeInformationW, VerQueryValueW};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, GlobalMemoryStatusEx, MEMORYSTATUSEX, RelationProcessorCore};
use windows::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetSystemTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::{PCWSTR, PWSTR};

use super::battery::{self, Details};
use super::network::NetworkMeter;
use super::pdh::Query;
use crate::win::{from_wide, from_wide_ptr, own, raw, wide};

const CPU_UTILITY: &str = r"\Processor Information(*)\% Processor Utility";
const CPU_PRIVILEGED: &str = r"\Processor Information(_Total)\% Privileged Utility";
const DISK_READ: &str = r"\PhysicalDisk(_Total)\Disk Read Bytes/sec";
const DISK_WRITE: &str = r"\PhysicalDisk(_Total)\Disk Write Bytes/sec";
const VRAM: &str = r"\GPU Adapter Memory(*)\Dedicated Usage";
const GPU_UTILIZATION: &str = r"\GPU Engine(*)\Utilization Percentage";

const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

pub struct Sampler {
    clock: Instant,
    cpu: Option<Query>,
    last_times: Option<SystemTimes>,
    topology: HashMap<ProcessorId, CoreTopology>,
    processes: ProcessCpuTracker,
    names: ProcessNames,
    network: NetworkMeter,
    /// GPU 엔진 카운터는 시스템 탭 또는 GPU 요약이 보일 때만 필요하다.
    vram: Option<Query>,
    detail: Option<Query>,
    detail_opened: bool,
    process_buffer: Vec<u64>,
    /// 배터리 상세(장치에 직접 묻기)는 10초, 볼륨 이름은 1분마다만 다시 읽는다
    battery_timer: Refresher,
    volume_timer: Refresher,
    battery_detail: Option<Details>,
    /// 드라이브에 붙인 이름(없으면 빈 글자)
    volume_label: Option<String>,
}

impl Sampler {
    pub fn new() -> Sampler {
        Sampler {
            clock: Instant::now(),
            cpu: Query::open(&[CPU_UTILITY, CPU_PRIVILEGED]),
            last_times: None,
            topology: read_topology(),
            processes: ProcessCpuTracker::default(),
            names: ProcessNames::default(),
            network: NetworkMeter::new(),
            vram: None,
            detail: None,
            detail_opened: false,
            process_buffer: Vec::new(),
            battery_timer: Refresher::new(Duration::from_secs(10)),
            volume_timer: Refresher::new(Duration::from_secs(60)),
            battery_detail: None,
            volume_label: None,
        }
    }

    /// 비율(CPU 시간 차이·초당 바이트)의 기준점만 잡는다. 오래 쉬었다가 자세히 재기 시작할 때 부르고,
    /// 잠깐 뒤에 [`Sampler::sample`]을 부르면 그 사이의 값이 나온다.
    pub fn prime(&mut self, process_limit: usize) {
        self.sample_cpu();
        if let Some(detail) = self.open_detail() {
            detail.collect();
        }
        self.network.sample(self.clock.elapsed(), true);
        if process_limit > 0 {
            self.sample_processes(process_limit);
        }
    }

    pub fn sample(&mut self, detailed: bool, process_limit: usize, summary: [i32; 4]) -> SystemSnapshot {
        let date = time::now_ms();
        let cpu = self.sample_cpu();
        let memory = sample_memory();
        let mut gpu = None;
        let (mut read_rate, mut write_rate) = (0.0, 0.0);
        if (detailed || summary.contains(&3)) && let Some(detail) = self.open_detail() {
            detail.collect();
            if detail.has(GPU_UTILIZATION) {
                gpu = detail.read(GPU_UTILIZATION).and_then(|engines| cpu::gpu_utilization(engines.iter().map(|(name, value)| (name.as_str(), *value))));
            }
            if detailed {
                read_rate = detail.read_single(DISK_READ).unwrap_or(0.0);
                write_rate = detail.read_single(DISK_WRITE).unwrap_or(0.0);
            }
        }
        let vram = if detailed || summary.contains(&10) {
            if self.vram.is_none() { self.vram = Query::open(&[VRAM]); }
            self.vram.as_mut().and_then(|query| {
                if !query.collect() { return None; }
                let values = query.read(VRAM)?;
                let mut adapters = values.iter().filter(|(name, bytes)| !name.eq_ignore_ascii_case("_Total") && bytes.is_finite() && **bytes >= 0.0);
                adapters.next().map(|(_, first)| (*first + adapters.map(|(_, bytes)| bytes).sum::<f64>()) as u64)
            })
        } else {
            self.vram = None;
            None
        };
        if !detailed {
            let disk = if summary.contains(&11) { self.sample_disk(0.0, 0.0) } else { None };
            let network = if summary.contains(&12) { self.network.sample(self.clock.elapsed(), false) } else { None };
            let battery = if summary.contains(&7) { self.sample_battery() } else { None };
            return SystemSnapshot { date, cpu, memory, gpu, vram, disk, network, battery, ..SystemSnapshot::default() };
        }
        SystemSnapshot {
            date,
            cpu,
            memory,
            gpu,
            vram,
            disk: self.sample_disk(read_rate, write_rate),
            network: self.network.sample(self.clock.elapsed(), false),
            battery: self.sample_battery(),
            processes: if process_limit > 0 { self.sample_processes(process_limit) } else { Vec::new() },
        }
    }

    pub fn release_process_data(&mut self) {
        if self.process_buffer.capacity() > 0 {
            self.process_buffer = Vec::new();
            self.processes = ProcessCpuTracker::default();
            self.names = ProcessNames::default();
        }
    }

    pub fn prime_gpu(&mut self) {
        if let Some(query) = self.open_detail() { query.collect(); }
    }

    /// 펼침을 닫아 자세히 잴 일이 없으면 무거운 카운터를 닫는다.
    pub fn close_detail(&mut self) {
        self.release_process_data();
        self.detail = None;
        self.detail_opened = false;
    }

    fn open_detail(&mut self) -> Option<&mut Query> {
        if !self.detail_opened {
            self.detail_opened = true;
            self.detail = Query::open(&[DISK_READ, DISK_WRITE, GPU_UTILIZATION]);
        }
        self.detail.as_mut()
    }

    // CPU

    fn sample_cpu(&mut self) -> Option<CpuReading> {
        // 카운터를 못 읽는 PC에서 바로 바꿔 쓸 수 있게 누적 시간은 늘 받아 둔다(호출 한 번이라 가볍다)
        let previous = self.last_times;
        self.last_times = system_times();
        if let Some(query) = self.cpu.as_mut()
            && query.collect()
            && let Some(utility) = query.read(CPU_UTILITY)
        {
            let privileged = query.read_single(CPU_PRIVILEGED);
            if let Some(reading) = cpu::reading_with_kernel_total(&utility, privileged, &self.topology) {
                return Some(reading);
            }
        }
        cpu::reading_from_times(previous?, self.last_times?)
    }

    // 디스크

    fn sample_disk(&mut self, read_rate: f64, write_rate: f64) -> Option<DiskReading> {
        let root = system_root()?;
        let root_wide = wide(&root);
        let (mut available, mut total) = (0u64, 0u64);
        unsafe { GetDiskFreeSpaceExW(PCWSTR(root_wide.as_ptr()), Some(&mut available), Some(&mut total), None) }.ok()?;
        if self.volume_timer.is_due(self.clock.elapsed()) || self.volume_label.is_none() {
            let mut name = [0u16; 261];
            let label = match unsafe { GetVolumeInformationW(PCWSTR(root_wide.as_ptr()), Some(&mut name), None, None, None, None) } {
                Ok(()) => from_wide(&name),
                Err(_) => String::new(),
            };
            self.volume_label = Some(label.trim().to_owned());
        }
        // 탐색기처럼 이름이 없으면 "로컬 디스크 (C:)"
        let letter = root.trim_end_matches('\\');
        let volume_name = match self.volume_label.as_deref() {
            Some(label) if !label.is_empty() => format!("{label} ({letter})"),
            _ => t!("로컬 디스크 ({letter})", letter),
        };
        Some(DiskReading { volume_name, total, available, read_rate, write_rate })
    }

    // 배터리

    fn sample_battery(&mut self) -> Option<BatteryReading> {
        let basic = battery::basic()?;
        if self.battery_timer.is_due(self.clock.elapsed()) {
            self.battery_detail = battery::details();
        }
        let detail = self.battery_detail.unwrap_or_default();
        Some(BatteryReading {
            percent: basic.percent,
            is_charging: basic.charging,
            on_ac: basic.on_ac,
            minutes_remaining: basic.minutes,
            cycle_count: detail.cycle_count,
            health: detail.health,
            watts: detail.watts,
            battery_saver: basic.saver,
        })
    }

    // 프로세스

    fn sample_processes(&mut self, limit: usize) -> Vec<ProcessReading> {
        let Some(entries) = self.read_process_table() else { return Vec::new() };
        let processor_count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
        let timestamp = (self.clock.elapsed().as_nanos() / 100) as i64 + 1;
        let usages = self.processes.update(&entries, timestamp, processor_count, limit);
        self.names.forget(&entries);
        usages
            .into_iter()
            .map(|usage| {
                let path = self.names.path_for(usage.top_pid, &usage.image_name);
                let name = self.names.display_name(path.as_deref(), &usage.image_name);
                ProcessReading {
                    key: usage.image_name.to_lowercase(),
                    name,
                    cpu_percent: usage.cpu_percent,
                    process_count: usage.process_count,
                    executable_path: path,
                }
            })
            .collect()
    }

    /// NtQuerySystemInformation(SystemProcessInformation). 작업 관리자와 같은 출처다.
    fn read_process_table(&mut self) -> Option<Vec<ProcessEntry>> {
        for _ in 0..4 {
            if self.process_buffer.is_empty() {
                self.process_buffer = vec![0u64; 512 * 1024 / 8];
            }
            let size = (self.process_buffer.len() * 8) as u32;
            let mut needed = 0u32;
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_INFORMATION_CLASS(SYSTEM_PROCESS_INFORMATION as i32),
                    self.process_buffer.as_mut_ptr().cast(),
                    size,
                    &mut needed,
                )
            };
            if status.0 == STATUS_INFO_LENGTH_MISMATCH {
                // 그사이 프로세스가 늘 수 있으니 넉넉하게 잡는다
                let grown = needed.max(size) as usize + 64 * 1024;
                self.process_buffer = vec![0u64; grown.div_ceil(8)];
                continue;
            }
            if status.0 < 0 {
                return None;
            }
            let length = needed.min(size) as usize;
            // SAFETY: 버퍼 앞쪽 `length`바이트를 방금 채웠다
            let bytes = unsafe { std::slice::from_raw_parts(self.process_buffer.as_ptr().cast::<u8>(), length) };
            return Some(parse_processes(bytes, self.process_buffer.as_ptr() as u64));
        }
        None
    }
}

fn system_times() -> Option<SystemTimes> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let value = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Some(SystemTimes { idle: value(idle), kernel: value(kernel), user: value(user) })
}

fn read_topology() -> HashMap<ProcessorId, CoreTopology> {
    let mut length = 0u32;
    let _ = unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut length) };
    if length == 0 || length > 1 << 20 {
        return HashMap::new();
    }
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    if unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, Some(buffer.as_mut_ptr().cast()), &mut length) }.is_err() {
        return HashMap::new();
    }
    let length = (length as usize).min(buffer.len() * 8);
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), length) };
    cpu::parse_topology(bytes)
}

fn sample_memory() -> Option<MemoryReading> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    let mut performance = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    let (mut committed, mut commit_limit, mut cached) = (0, 0, 0);
    if unsafe { GetPerformanceInfo(&mut performance, performance.cb) }.is_ok() {
        let page = performance.PageSize as u64;
        committed = performance.CommitTotal as u64 * page;
        commit_limit = performance.CommitLimit as u64 * page;
        cached = performance.SystemCache as u64 * page;
    }
    Some(MemoryReading { total: status.ullTotalPhys, available: status.ullAvailPhys, committed, commit_limit, cached })
}

/// 시스템 드라이브 루트("C:\").
fn system_root() -> Option<String> {
    let directory = crate::win::system_directory().to_string_lossy().into_owned();
    let bytes = directory.as_bytes();
    (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\').then(|| directory[..3].to_owned())
}

/// 프로세스 번호 → 실행 파일 경로, 경로 → 보여줄 이름(파일 설명). 측정 스레드에서만 쓴다.
#[derive(Default)]
struct ProcessNames {
    paths: HashMap<u32, (String, Option<String>)>,
    /// 소문자 경로 → 이름
    descriptions: HashMap<String, String>,
}

impl ProcessNames {
    fn path_for(&mut self, pid: u32, image_name: &str) -> Option<String> {
        if let Some((name, path)) = self.paths.get(&pid)
            && name == image_name
        {
            return path.clone();
        }
        let path = process_path(pid);
        self.paths.insert(pid, (image_name.to_owned(), path.clone()));
        path
    }

    /// 작업 관리자처럼 파일 설명을 쓰고, 없으면 실행 파일 이름에서 .exe를 뺀다.
    fn display_name(&mut self, path: Option<&str>, image_name: &str) -> String {
        let fallback = fmt::strip_suffix_ignore_ascii_case(image_name, ".exe").unwrap_or(image_name);
        let Some(path) = path else { return fallback.to_owned() };
        let key = path.to_lowercase();
        if let Some(known) = self.descriptions.get(&key) {
            return known.clone();
        }
        let name = file_description(path).filter(|description| !description.is_empty()).unwrap_or_else(|| fallback.to_owned());
        if self.descriptions.len() > 512 {
            self.descriptions.clear();
        }
        self.descriptions.insert(key, name.clone());
        name
    }

    /// 끝난 프로세스의 기록을 지운다.
    fn forget(&mut self, alive: &[ProcessEntry]) {
        if self.paths.len() < 256 {
            return;
        }
        let live: HashSet<u32> = alive.iter().map(|entry| entry.pid).collect();
        self.paths.retain(|pid, _| live.contains(pid));
    }
}

fn process_path(pid: u32) -> Option<String> {
    // System Idle Process · System
    if pid <= 4 {
        return None;
    }
    let process = own(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?)?;
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    unsafe { QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size) }.ok()?;
    Some(String::from_utf16_lossy(&buffer[..(size as usize).min(buffer.len())]))
}

/// 실행 파일의 FileDescription(버전 정보). 첫 번째 언어로 찾고, 없으면 탐색기처럼 영어 코드 페이지 몇 개를 더 본다.
fn file_description(path: &str) -> Option<String> {
    let path = wide(path);
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None) };
    if size == 0 || size > 16 << 20 {
        return None;
    }
    let mut data = vec![0u64; (size as usize).div_ceil(8)];
    unsafe { GetFileVersionInfoW(PCWSTR(path.as_ptr()), 0, size, data.as_mut_ptr().cast()) }.ok()?;
    let block = data.as_ptr().cast::<std::ffi::c_void>();

    let mut languages = Vec::with_capacity(4);
    let translation = wide(r"\VarFileInfo\Translation");
    let mut value = std::ptr::null_mut();
    let mut length = 0u32;
    if unsafe { VerQueryValueW(block, PCWSTR(translation.as_ptr()), &mut value, &mut length) }.as_bool() && !value.is_null() && length >= 4 {
        let pair = value.cast::<u16>();
        let (language, code_page) = unsafe { (pair.read_unaligned(), pair.add(1).read_unaligned()) };
        languages.push((u32::from(language) << 16) | u32::from(code_page));
    }
    for fallback in [0x0409_04B0, 0x0409_04E4, 0x0409_0000] {
        if !languages.contains(&fallback) {
            languages.push(fallback);
        }
    }
    for language in languages {
        let query = wide(format!(r"\StringFileInfo\{language:08X}\FileDescription"));
        let mut value = std::ptr::null_mut();
        let mut length = 0u32;
        if !unsafe { VerQueryValueW(block, PCWSTR(query.as_ptr()), &mut value, &mut length) }.as_bool() || value.is_null() {
            continue;
        }
        let text = unsafe { from_wide_ptr(value.cast::<u16>(), length as usize) }.unwrap_or_default();
        let text = text.trim();
        if !text.is_empty() {
            return Some(text.to_owned());
        }
    }
    None
}

/// 실제 Windows 성능 카운터가 있는 환경에서만 실행한다.
#[test]
#[ignore]
fn scalar_counters_match_wildcard_totals() {
    const ALL_KERNEL: &str = r"\Processor Information(*)\% Privileged Utility";
    let mut query = Query::open(&[CPU_PRIVILEGED, ALL_KERNEL, DISK_READ, DISK_WRITE]).unwrap();
    assert!(query.collect());
    std::thread::sleep(Duration::from_millis(500));
    assert!(query.collect());
    let total = query.read(ALL_KERNEL).unwrap()["_Total"];
    let single = query.read_single(CPU_PRIVILEGED).unwrap();
    assert!((total - single).abs() < 0.01, "{total} != {single}");
    for path in [DISK_READ, DISK_WRITE] {
        assert!(query.read_single(path).unwrap().is_finite());
    }
}
