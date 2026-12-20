//! CPU·GPU 사용률과 코어 배치 계산.
//! - 성능 카운터 `\Processor Information(*)\% Processor Utility`(작업 관리자가 쓰는 값). 인스턴스 이름은 "그룹,번호"
//! - 카운터를 못 읽을 때는 `GetSystemTimes` 누적 시간의 차이
//! - `\GPU Engine(*)\Utilization Percentage`는 엔진마다 프로세스 값을 더한 뒤 가장 바쁜 엔진

use std::collections::HashMap;

use super::{CoreKind, CoreReading, CpuReading};

/// 논리 프로세서 위치(프로세서 그룹, 그룹 안의 번호).
pub type ProcessorId = (u16, u32);

/// "0,3" → (0, 3). 합계 인스턴스("_Total", "0,_Total")는 `None`.
pub fn parse_instance(instance: &str) -> Option<ProcessorId> {
    let (group, number) = instance.split_once(',')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(group) || !digits(number) {
        return None;
    }
    Some((group.parse().ok()?, number.parse().ok()?))
}

/// 논리 프로세서가 속한 물리 코어(나온 차례대로 0부터 매긴 번호)와 그 코어의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoreTopology {
    pub kind: CoreKind,
    pub core: u32,
}

/// % → 0~1(터보로 100을 넘는 값은 작업 관리자처럼 100으로 자른다).
fn fraction(percent: f64) -> f64 {
    if percent.is_nan() { 0.0 } else { (percent / 100.0).clamp(0.0, 1.0) }
}

/// 카운터 값(%)으로 CPU 사용률을 만든다. 효율·성능 코어와 물리 코어 번호는 `topology`에서 읽는다.
/// `privileged`는 `% Privileged Utility`(커널 모드, 없으면 사용자·시스템을 나누지 않음).
pub fn reading(
    utility: &HashMap<String, f64>,
    privileged: Option<&HashMap<String, f64>>,
    topology: &HashMap<ProcessorId, CoreTopology>,
) -> Option<CpuReading> {
    reading_with_kernel_total(utility, privileged.and_then(|values| values.get("_Total")).copied(), topology)
}

/// 시스템 비율은 전체 값 하나만 필요하므로 코어별 커널 카운터를 수집하지 않아도 된다.
pub fn reading_with_kernel_total(
    utility: &HashMap<String, f64>,
    kernel_percent: Option<f64>,
    topology: &HashMap<ProcessorId, CoreTopology>,
) -> Option<CpuReading> {
    let mut parsed: Vec<(ProcessorId, f64)> =
        utility.iter().filter_map(|(instance, value)| Some((parse_instance(instance)?, *value))).collect();
    parsed.sort_by_key(|(id, _)| *id);
    let cores: Vec<CoreReading> = parsed
        .into_iter()
        .enumerate()
        .map(|(index, (id, value))| match topology.get(&id) {
            Some(place) => CoreReading { index, kind: place.kind, usage: fraction(value), core: Some(place.core) },
            None => CoreReading { index, kind: CoreKind::Unknown, usage: fraction(value), core: None },
        })
        .collect();
    let total_percent = match utility.get("_Total") {
        Some(total) => *total,
        None if !cores.is_empty() => cores.iter().map(|core| core.usage).sum::<f64>() / cores.len() as f64 * 100.0,
        None => return None,
    };
    if total_percent.is_nan() {
        return None;
    }
    let total = fraction(total_percent);
    let system = kernel_percent.map_or(0.0, |kernel| fraction(kernel).min(total));
    Some(CpuReading { total, user: total - system, system, cores })
}

/// `GetSystemTimes`가 주는 모든 프로세서의 누적 시간(100ns). 커널 시간에 유휴 시간이 들어 있다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

/// 성능 카운터를 못 읽을 때(카운터가 꺼졌거나 망가진 PC)의 대체 계산. 코어별 값과 클럭 보정은 없다.
pub fn reading_from_times(previous: SystemTimes, current: SystemTimes) -> Option<CpuReading> {
    let idle = current.idle.checked_sub(previous.idle)?;
    let kernel = current.kernel.checked_sub(previous.kernel)?;
    let user = current.user.checked_sub(previous.user)?;
    let elapsed = kernel + user;
    if elapsed == 0 || idle > kernel {
        return None;
    }
    let system = (kernel - idle) as f64 / elapsed as f64;
    let user = user as f64 / elapsed as f64;
    Some(CpuReading { total: system + user, user, system, cores: Vec::new() })
}

/// GPU 엔진 인스턴스("pid_1234_luid_0x00000000_0x0000D1C2_phys_0_eng_3_engtype_3D")에서 엔진 이름
/// (`luid_0x[0-9a-f]+_0x[0-9a-f]+_phys_\d+_eng_\d+`, 소문자).
pub fn engine_key(instance: &str) -> Option<String> {
    let lower = instance.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(found) = lower[from..].find("luid_0x") {
        let start = from + found;
        from = start + 1;
        let mut position = start + "luid_0x".len();
        let take = |predicate: fn(&u8) -> bool, position: &mut usize| {
            let count = bytes[*position..].iter().take_while(|&byte| predicate(byte)).count();
            *position += count;
            count > 0
        };
        let literal = |text: &str, position: &mut usize| {
            let matched = lower[*position..].starts_with(text);
            if matched {
                *position += text.len();
            }
            matched
        };
        let matched = take(u8::is_ascii_hexdigit, &mut position)
            && literal("_0x", &mut position)
            && take(u8::is_ascii_hexdigit, &mut position)
            && literal("_phys_", &mut position)
            && take(u8::is_ascii_digit, &mut position)
            && literal("_eng_", &mut position)
            && take(u8::is_ascii_digit, &mut position);
        if matched {
            return Some(lower[start..position].to_owned());
        }
    }
    None
}

/// 0~1. 엔진 카운터가 없으면(가상 머신 등) `None`.
pub fn gpu_utilization<'a>(values: impl IntoIterator<Item = (&'a str, f64)>) -> Option<f64> {
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (instance, value) in values {
        if value.is_nan() {
            continue;
        }
        let Some(key) = engine_key(instance) else { continue };
        *engines.entry(key).or_default() += value.max(0.0);
    }
    let busiest = engines.values().copied().fold(None, |best: Option<f64>, value| Some(best.map_or(value, |best| best.max(value))))?;
    Some((busiest / 100.0).clamp(0.0, 1.0))
}

pub const RELATION_PROCESSOR_CORE: u32 = 0;

// SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX: Relationship(4) · Size(4) · PROCESSOR_RELATIONSHIP
// PROCESSOR_RELATIONSHIP: Flags(1) · EfficiencyClass(1) · Reserved(20) · GroupCount(2) · GROUP_AFFINITY[GroupCount]
// GROUP_AFFINITY: Mask(8) · Group(2) · Reserved(6) = 16바이트
const EFFICIENCY_OFFSET: usize = 9;
const GROUP_COUNT_OFFSET: usize = 30;
const GROUP_MASK_OFFSET: usize = 32;
const GROUP_AFFINITY_SIZE: usize = 16;

/// `GetLogicalProcessorInformationEx(RelationProcessorCore)` 결과에서 코어 배치를 읽는다.
/// 항목 하나가 물리 코어 하나이고(SMT면 논리 프로세서 2개), EfficiencyClass가 클수록 성능 코어다.
/// 모든 코어가 같으면(하이브리드가 아니면) 종류를 나누지 않는다.
pub fn parse_topology(buffer: &[u8]) -> HashMap<ProcessorId, CoreTopology> {
    let mut places: HashMap<ProcessorId, (u8, u32)> = HashMap::new();
    let mut core = 0;
    let mut offset = 0;
    while offset + GROUP_MASK_OFFSET <= buffer.len() {
        let relationship = read_u32(buffer, offset);
        let size = read_u32(buffer, offset + 4) as usize;
        if size < GROUP_MASK_OFFSET || size > buffer.len() - offset {
            break;
        }
        if relationship == RELATION_PROCESSOR_CORE {
            let efficiency = buffer[offset + EFFICIENCY_OFFSET];
            let group_count = read_u16(buffer, offset + GROUP_COUNT_OFFSET) as usize;
            for index in 0..group_count {
                let affinity = offset + GROUP_MASK_OFFSET + index * GROUP_AFFINITY_SIZE;
                if affinity + GROUP_AFFINITY_SIZE > offset + size {
                    break;
                }
                let mask = read_u64(buffer, affinity);
                let group = read_u16(buffer, affinity + 8);
                for bit in 0..64 {
                    if (mask >> bit) & 1 != 0 {
                        places.insert((group, bit), (efficiency, core));
                    }
                }
            }
            core += 1;
        }
        offset += size;
    }
    let Some(highest) = places.values().map(|(efficiency, _)| *efficiency).max() else { return HashMap::new() };
    let hybrid = places.values().any(|(efficiency, _)| *efficiency != highest);
    places
        .into_iter()
        .map(|(id, (efficiency, core))| {
            let kind = match (hybrid, efficiency == highest) {
                (false, _) => CoreKind::Unknown,
                (true, true) => CoreKind::Performance,
                (true, false) => CoreKind::Efficiency,
            };
            (id, CoreTopology { kind, core })
        })
        .collect()
}

pub(crate) fn read_u16(buffer: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([buffer[offset], buffer[offset + 1]])
}

pub(crate) fn read_u32(buffer: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap_or_default())
}

pub(crate) fn read_u64(buffer: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(buffer[offset..offset + 8].try_into().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(expected: f64, actual: f64) {
        assert!((expected - actual).abs() < 1e-9, "기대 {expected}, 실제 {actual}");
    }

    #[test]
    fn cpu_from_processor_utility() {
        assert_eq!(parse_instance("0,3"), Some((0, 3)));
        assert_eq!(parse_instance("_Total"), None);
        assert_eq!(parse_instance("0,_Total"), None);

        let utility: HashMap<String, f64> =
            [("_Total", 40.0), ("0,_Total", 40.0), ("0,1", 120.0), ("0,0", 10.0), ("1,0", 30.0), ("0,2", 0.0)]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect();
        let privileged: HashMap<String, f64> = [("_Total".to_owned(), 15.0)].into_iter().collect();
        let topology: HashMap<ProcessorId, CoreTopology> = [
            ((0, 0), CoreTopology { kind: CoreKind::Performance, core: 0 }),
            ((0, 1), CoreTopology { kind: CoreKind::Performance, core: 0 }),
            ((0, 2), CoreTopology { kind: CoreKind::Efficiency, core: 1 }),
        ]
        .into_iter()
        .collect();
        let cpu = reading(&utility, Some(&privileged), &topology).unwrap();
        near(0.40, cpu.total);
        near(0.15, cpu.system);
        near(0.25, cpu.user);
        // 그룹·번호 순으로 정렬하고, 100%를 넘는 값은 자른다
        assert_eq!(cpu.cores.iter().map(|c| c.usage).collect::<Vec<_>>(), [0.1, 1.0, 0.0, 0.3]);
        assert_eq!(
            cpu.cores.iter().map(|c| c.kind).collect::<Vec<_>>(),
            [CoreKind::Performance, CoreKind::Performance, CoreKind::Efficiency, CoreKind::Unknown]
        );
        assert_eq!(cpu.cores.iter().map(|c| c.index).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(cpu.cores.iter().map(|c| c.core).collect::<Vec<_>>(), [Some(0), Some(0), Some(1), None], "배치를 모르면 코어 번호 없음");

        // 합계가 없으면 코어 평균, 커널 값이 없으면 모두 사용자
        let only_cores: HashMap<String, f64> = [("0,0".to_owned(), 20.0), ("0,1".to_owned(), 60.0)].into_iter().collect();
        let fallback = reading(&only_cores, None, &HashMap::new()).unwrap();
        near(0.4, fallback.total);
        near(0.4, fallback.user);
        assert!(reading(&HashMap::new(), None, &HashMap::new()).is_none());
    }

    #[test]
    fn cpu_from_system_times_when_counters_are_missing() {
        // 4코어 × 1초(100ns 단위로 4천만) 동안: 유휴 +3천만, 커널 +3.5천만(유휴 포함), 사용자 +0.5천만
        let before = SystemTimes { idle: 100_000_000, kernel: 150_000_000, user: 80_000_000 };
        let after = SystemTimes { idle: 130_000_000, kernel: 185_000_000, user: 85_000_000 };
        let cpu = reading_from_times(before, after).unwrap();
        near(0.25, cpu.total);
        near(0.125, cpu.system);
        near(0.125, cpu.user);
        assert!(cpu.cores.is_empty(), "코어별 값은 없음");
        assert!(reading_from_times(after, after).is_none(), "시간이 흐르지 않음");
        assert!(reading_from_times(after, before).is_none(), "값이 줄어듦(되감김)");
        let odd = SystemTimes { idle: before.idle + 10, kernel: before.kernel + 5, ..before };
        assert!(reading_from_times(before, odd).is_none(), "유휴가 커널보다 큼");
    }

    #[test]
    fn gpu_uses_busiest_engine() {
        let values = [
            ("pid_100_luid_0x00000000_0x0000D1C2_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_200_luid_0x00000000_0x0000D1C2_phys_0_eng_0_engtype_3D", 25.0), // 같은 엔진은 더한다
            ("pid_100_luid_0x00000000_0x0000D1C2_phys_0_eng_3_engtype_VideoDecode", 30.0),
            ("pid_300_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D", 10.0), // 다른 GPU
            ("이상한 이름", 99.0),
        ];
        near(0.45, gpu_utilization(values).unwrap());
        assert_eq!(gpu_utilization([]), None);
        near(1.0, gpu_utilization([("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 180.0)]).unwrap());
        assert_eq!(engine_key("pid_1_LUID_0xA_0xB_phys_2_eng_13_engtype_X").as_deref(), Some("luid_0xa_0xb_phys_2_eng_13"));
        assert_eq!(engine_key("luid_0x_0x1_phys_0_eng_0"), None, "16진수 없음");
    }

    /// SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX(RelationProcessorCore) 항목 하나.
    fn core_entry(efficiency: u8, group: u16, mask: u64, relationship: u32) -> Vec<u8> {
        let mut entry = vec![0u8; 48];
        entry[..4].copy_from_slice(&relationship.to_le_bytes());
        entry[4..8].copy_from_slice(&48u32.to_le_bytes());
        entry[9] = efficiency;
        entry[30..32].copy_from_slice(&1u16.to_le_bytes());
        entry[32..40].copy_from_slice(&mask.to_le_bytes());
        entry[40..42].copy_from_slice(&group.to_le_bytes());
        entry
    }

    #[test]
    fn hybrid_cores_from_efficiency_class() {
        // 성능 코어 2개(SMT로 논리 4개) + 효율 코어 2개, 사이에 다른 종류의 항목
        let buffer = [
            core_entry(1, 0, 0b0011, 0),
            core_entry(1, 0, 0b1100, 0),
            core_entry(0, 0, 0b10000, 2),
            core_entry(0, 0, 0b10000, 0),
            core_entry(0, 0, 0b100000, 0),
        ]
        .concat();
        let topology = parse_topology(&buffer);
        assert_eq!(topology.len(), 6);
        assert_eq!(topology[&(0, 0)].kind, CoreKind::Performance);
        assert_eq!(topology[&(0, 3)].kind, CoreKind::Performance);
        assert_eq!(topology[&(0, 4)].kind, CoreKind::Efficiency);
        assert_eq!(topology[&(0, 5)].kind, CoreKind::Efficiency);
        // 물리 코어 번호는 코어 항목이 나온 차례(다른 종류의 항목은 세지 않음)
        assert_eq!((0..6).map(|bit| topology[&(0, bit)].core).collect::<Vec<_>>(), [0, 0, 1, 1, 2, 3]);

        // 모두 같은 등급이면 나누지 않는다
        let uniform = parse_topology(&[core_entry(0, 0, 0b11, 0), core_entry(0, 1, 0b1, 0)].concat());
        assert_eq!(uniform[&(1, 0)].kind, CoreKind::Unknown);
        assert_eq!(uniform[&(1, 0)].core, 1);
        assert!(parse_topology(&[0u8; 10]).is_empty(), "잘린 버퍼");
    }
}
