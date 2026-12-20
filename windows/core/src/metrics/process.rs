//! 비공식: `NtQuerySystemInformation(SystemProcessInformation = 5)` 결과의 프로세스별 CPU 시간.
//! UserTime(0x28)·KernelTime(0x30)은 공식 문서에서 "Reserved1"로 가려진 자리라 64비트 Windows 10·11의 알려진 배치를 쓴다.
//! 읽은 값이 이상하면 프로세스 목록만 비게 된다(C#판과 같은 규칙).

use std::collections::HashMap;

use super::cpu::{read_u16, read_u32, read_u64};

/// 프로세스 하나. `cpu_time`은 사용자 + 커널 시간(100ns 단위).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_time: i64,
}

/// 같은 실행 파일끼리 합친 CPU 사용량. `top_pid`는 그중 가장 많이 쓴 프로세스(경로·이름을 찾을 때 쓴다).
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessGroupUsage {
    pub image_name: String,
    pub cpu_percent: f64,
    pub process_count: usize,
    pub top_pid: u32,
}

pub const SYSTEM_PROCESS_INFORMATION: u32 = 5;

// SYSTEM_PROCESS_INFORMATION(64비트)
const USER_TIME_OFFSET: usize = 0x28;
const KERNEL_TIME_OFFSET: usize = 0x30;
/// UNICODE_STRING: Length(2) · MaximumLength(2) · 채움(4) · Buffer(8)
const IMAGE_NAME_OFFSET: usize = 0x38;
const PROCESS_ID_OFFSET: usize = 0x50;
const MINIMUM_ENTRY_SIZE: usize = 0x58;

/// 버퍼의 프로세스 목록(NextEntryOffset으로 이어진다). 이름 문자열은 버퍼 안을 가리키는 주소라
/// 버퍼가 놓인 주소(`base_address`)를 빼서 위치를 구한다. pid 0(유휴)은 뺀다.
pub fn parse_processes(buffer: &[u8], base_address: u64) -> Vec<ProcessEntry> {
    let mut entries = Vec::new();
    let mut offset = 0usize;
    while buffer.len() >= MINIMUM_ENTRY_SIZE && offset <= buffer.len() - MINIMUM_ENTRY_SIZE {
        let next = read_u32(buffer, offset) as usize;
        let pid = read_u64(buffer, offset + PROCESS_ID_OFFSET);
        let time = (read_u64(buffer, offset + USER_TIME_OFFSET) as i64).wrapping_add(read_u64(buffer, offset + KERNEL_TIME_OFFSET) as i64);
        let name_length = read_u16(buffer, offset + IMAGE_NAME_OFFSET) as usize;
        let name_pointer = read_u64(buffer, offset + IMAGE_NAME_OFFSET + 8);
        let mut name = String::new();
        if name_length > 0
            && name_length.is_multiple_of(2)
            && name_pointer >= base_address
            && buffer.len().checked_sub(name_length).is_some_and(|last| name_pointer - base_address <= last as u64)
        {
            let start = (name_pointer - base_address) as usize;
            let units: Vec<u16> = buffer[start..start + name_length].as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            name = String::from_utf16_lossy(&units);
        }
        if pid > 0 && pid <= u64::from(u32::MAX) && time >= 0 {
            entries.push(ProcessEntry { pid: pid as u32, name, cpu_time: time });
        }
        if next == 0 {
            break;
        }
        offset = match offset.checked_add(next) {
            Some(value) => value,
            None => break,
        };
    }
    entries
}

/// 두 번 읽은 CPU 시간의 차이로 프로그램별 사용률을 구한다.
#[derive(Default)]
pub struct ProcessCpuTracker {
    previous: HashMap<u32, ProcessEntry>,
    previous_timestamp: i64,
}

struct Group {
    name: String,
    delta: i64,
    count: usize,
    top_pid: u32,
    top_delta: i64,
}

impl ProcessCpuTracker {
    /// `timestamp`는 측정 시각(100ns 단위, 단조 증가하는 시계), `processor_count`는 논리 프로세서 수
    /// (작업 관리자처럼 전체 CPU 기준 %로 나눈다), `limit`은 돌려줄 최대 개수.
    pub fn update(&mut self, entries: &[ProcessEntry], timestamp: i64, processor_count: usize, limit: usize) -> Vec<ProcessGroupUsage> {
        let mut order: Vec<u32> = Vec::with_capacity(entries.len());
        let mut current: HashMap<u32, ProcessEntry> = HashMap::with_capacity(entries.len());
        for entry in entries {
            if current.insert(entry.pid, entry.clone()).is_none() {
                order.push(entry.pid);
            }
        }
        let elapsed = timestamp - self.previous_timestamp;
        let first = self.previous_timestamp == 0;
        let before = std::mem::take(&mut self.previous);
        self.previous_timestamp = timestamp;
        if first || elapsed <= 0 || processor_count == 0 {
            self.previous = current;
            return Vec::new();
        }

        let capacity = elapsed as f64 * processor_count as f64;
        let mut groups: Vec<Group> = Vec::new();
        let mut index_by_name: HashMap<String, usize> = HashMap::new();
        for pid in &order {
            let entry = &current[pid];
            if entry.name.is_empty() {
                continue;
            }
            // 같은 pid라도 이름이 다르면 그사이 새로 뜬 프로세스다
            let delta = match before.get(pid) {
                Some(old) if old.name == entry.name && entry.cpu_time >= old.cpu_time => entry.cpu_time - old.cpu_time,
                _ => 0,
            };
            let index = *index_by_name.entry(entry.name.to_lowercase()).or_insert_with(|| {
                groups.push(Group { name: entry.name.clone(), delta: 0, count: 0, top_pid: entry.pid, top_delta: -1 });
                groups.len() - 1
            });
            let group = &mut groups[index];
            group.delta += delta;
            group.count += 1;
            if delta > group.top_delta {
                group.top_pid = entry.pid;
                group.top_delta = delta;
            }
        }
        self.previous = current;

        let mut usages: Vec<ProcessGroupUsage> = groups
            .into_iter()
            .map(|group| ProcessGroupUsage {
                image_name: group.name,
                cpu_percent: group.delta as f64 / capacity * 100.0,
                process_count: group.count,
                top_pid: group.top_pid,
            })
            .filter(|usage| usage.cpu_percent >= 0.1)
            .collect();
        usages.sort_by(|a, b| {
            b.cpu_percent.total_cmp(&a.cpu_percent).then_with(|| a.image_name.to_lowercase().cmp(&b.image_name.to_lowercase()))
        });
        usages.truncate(limit);
        usages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SYSTEM_PROCESS_INFORMATION 항목들을 이어 붙인 버퍼(이름은 각 항목 뒤에 둔다).
    fn process_buffer(base: u64, processes: &[(u32, &str, i64, i64)]) -> Vec<u8> {
        let mut buffer = Vec::new();
        for (index, (pid, name, user, kernel)) in processes.iter().enumerate() {
            let name_bytes: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut entry = vec![0u8; 0x100 + name_bytes.len()];
            let start = buffer.len() as u64;
            let next = if index == processes.len() - 1 { 0 } else { entry.len() as u32 };
            entry[..4].copy_from_slice(&next.to_le_bytes());
            entry[0x28..0x30].copy_from_slice(&user.to_le_bytes());
            entry[0x30..0x38].copy_from_slice(&kernel.to_le_bytes());
            entry[0x38..0x3A].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            entry[0x3A..0x3C].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            let pointer = if name.is_empty() { 0 } else { base + start + 0x100 };
            entry[0x40..0x48].copy_from_slice(&pointer.to_le_bytes());
            entry[0x50..0x58].copy_from_slice(&u64::from(*pid).to_le_bytes());
            entry[0x100..].copy_from_slice(&name_bytes);
            buffer.extend_from_slice(&entry);
        }
        buffer
    }

    #[test]
    fn process_table_and_grouping() {
        const BASE: u64 = 0x7FF6_0000_0000;
        let first = parse_processes(
            &process_buffer(
                BASE,
                &[
                    (0, "", 0, 900_000_000),
                    (4, "System", 0, 1_000),
                    (100, "chrome.exe", 10_000, 0),
                    (101, "chrome.exe", 20_000, 0),
                    (200, "Code.exe", 5_000, 5_000),
                ],
            ),
            BASE,
        );
        assert_eq!(first.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["System", "chrome.exe", "chrome.exe", "Code.exe"], "유휴(pid 0) 제외");
        assert_eq!(first.iter().map(|p| p.pid).collect::<Vec<_>>(), [4, 100, 101, 200]);
        assert_eq!(first.iter().map(|p| p.cpu_time).collect::<Vec<_>>(), [1_000, 10_000, 20_000, 10_000], "사용자 + 커널 시간");

        let mut tracker = ProcessCpuTracker::default();
        assert!(tracker.update(&first, 10_000_000, 4, 5).is_empty(), "첫 측정은 비교 대상이 없음");

        // 1초(10,000,000 × 100ns) 동안: chrome 두 프로세스 합 0.6초, Code 0.2초, 새 프로세스는 비교하지 않음
        let second = parse_processes(
            &process_buffer(
                BASE,
                &[
                    (4, "System", 0, 1_000),
                    (100, "chrome.exe", 10_000 + 2_000_000, 0),
                    (101, "chrome.exe", 20_000 + 4_000_000, 0),
                    (200, "Code.exe", 5_000 + 1_000_000, 5_000 + 1_000_000),
                    (300, "new.exe", 9_000_000, 0),
                ],
            ),
            BASE,
        );
        let top = tracker.update(&second, 20_000_000, 4, 5);
        assert_eq!(top.iter().map(|p| p.image_name.as_str()).collect::<Vec<_>>(), ["chrome.exe", "Code.exe"]);
        assert!((top[0].cpu_percent - 15.0).abs() < 1e-9, "chrome %"); // 0.6초 / (1초 × 4코어)
        assert_eq!(top[0].process_count, 2);
        assert_eq!(top[0].top_pid, 101);
        assert!((top[1].cpu_percent - 5.0).abs() < 1e-9, "Code %");
        assert!(tracker.update(&second, 30_000_000, 4, 5).is_empty(), "변화 없으면 목록 없음");
    }

    #[test]
    fn broken_process_buffer_is_safe() {
        assert!(parse_processes(&[0u8; 0x20], 0).is_empty());
        let mut buffer = process_buffer(0x1000, &[(7, "a.exe", 1, 1)]);
        // 이름 주소가 버퍼 밖이면 이름 없이 읽는다
        buffer[0x40..0x48].copy_from_slice(&0xFFFF_FFFF_0000u64.to_le_bytes());
        assert_eq!(parse_processes(&buffer, 0x1000).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), [""]);
        // 이름 길이가 버퍼보다 길어도 멈추지 않는다
        let mut long_name = process_buffer(0x1000, &[(7, "a.exe", 1, 1)]);
        long_name[0x38..0x3A].copy_from_slice(&0xFFFEu16.to_le_bytes());
        assert_eq!(parse_processes(&long_name, 0x1000).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), [""]);
        // 다음 항목 위치가 버퍼 밖이면 멈춘다
        let mut looping = process_buffer(0x1000, &[(7, "a.exe", 1, 1)]);
        looping[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse_processes(&looping, 0x1000).len(), 1);
    }
}
