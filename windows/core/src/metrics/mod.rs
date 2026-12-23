//! 시스템 리소스: 측정값 모델과 계산. 실제 측정(PDH 카운터, GetSystemTimes 등)은 앱이 한다.

pub mod cadence;
pub mod cpu;
pub mod format;
pub mod process;

use std::collections::VecDeque;

use crate::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoreKind {
    Performance,
    Efficiency,
    Unknown,
}

/// 논리 프로세서 하나. `usage`는 0~1. `core`는 속한 물리 코어 번호(코어 배치를 못 읽었으면 `None`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoreReading {
    pub index: usize,
    pub kind: CoreKind,
    pub usage: f64,
    pub core: Option<u32>,
}

/// 코어 막대 한 묶음(하이브리드 CPU면 효율 코어 · 성능 코어, 아니면 하나).
#[derive(Clone, Debug, PartialEq)]
pub struct CoreGroup {
    pub kind: CoreKind,
    pub cores: Vec<CoreReading>,
}

impl CoreGroup {
    /// 효율 코어 → 성능 코어 → 나누지 않은 코어 순서.
    pub fn from(cores: &[CoreReading]) -> Vec<CoreGroup> {
        [CoreKind::Efficiency, CoreKind::Performance, CoreKind::Unknown]
            .into_iter()
            .map(|kind| CoreGroup { kind, cores: cores.iter().filter(|core| core.kind == kind).copied().collect() })
            .filter(|group| !group.cores.is_empty())
            .collect()
    }

    /// 물리 코어 수. 코어 배치를 모르면 `None`.
    pub fn physical_cores(&self) -> Option<usize> {
        let mut cores: Vec<u32> = self.cores.iter().map(|core| core.core).collect::<Option<_>>()?;
        cores.sort_unstable();
        cores.dedup();
        Some(cores.len())
    }

    /// 막대 아래 이름표. 막대는 논리 프로세서마다 하나라 작업 관리자처럼 "코어 8개 · 논리 프로세서 16개"로 쓴다.
    /// `compact`면(자리가 좁음) 논리 프로세서 수를 뺀다.
    pub fn label(&self, compact: bool) -> String {
        let logical = t!("논리 프로세서 {count}개", count = self.cores.len());
        let Some(count) = self.physical_cores() else { return logical };
        let physical = match self.kind {
            CoreKind::Efficiency => t!("효율 코어 {count}개", count),
            CoreKind::Performance => t!("성능 코어 {count}개", count),
            CoreKind::Unknown => t!("코어 {count}개", count),
        };
        if compact || count == self.cores.len() { physical } else { format!("{physical} · {logical}") }
    }
}

/// CPU 전체. `total`·`user`·`system`은 0~1(작업 관리자처럼 100%를 넘지 않게 자른다).
#[derive(Clone, Debug, PartialEq)]
pub struct CpuReading {
    pub total: f64,
    pub user: f64,
    pub system: f64,
    pub cores: Vec<CoreReading>,
}

/// CPU를 많이 쓰는 프로그램(같은 실행 파일의 프로세스는 합친다). `cpu_percent`는 전체 CPU 기준 %(작업 관리자와 같음).
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessReading {
    pub key: String,
    pub name: String,
    pub cpu_percent: f64,
    pub process_count: usize,
    pub executable_path: Option<String>,
}

/// 메모리(바이트). 사용 중 = 전체 − 사용 가능(작업 관리자의 "사용 중").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemoryReading {
    pub total: u64,
    pub available: u64,
    pub committed: u64,
    pub commit_limit: u64,
    pub cached: u64,
}

impl MemoryReading {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    pub fn used_fraction(&self) -> f64 {
        if self.total > 0 { self.used() as f64 / self.total as f64 } else { 0.0 }
    }
}

/// 시스템 드라이브. 속도는 초당 바이트.
#[derive(Clone, Debug, PartialEq)]
pub struct DiskReading {
    pub volume_name: String,
    pub total: u64,
    pub available: u64,
    pub read_rate: f64,
    pub write_rate: f64,
}

impl DiskReading {
    pub fn used_fraction(&self) -> f64 {
        if self.total > 0 { 1.0 - self.available as f64 / self.total as f64 } else { 0.0 }
    }
}

/// 네트워크. 속도는 초당 바이트(보여줄 때 비트로 바꾼다).
#[derive(Clone, Debug, PartialEq)]
pub struct NetworkReading {
    pub down_rate: f64,
    pub up_rate: f64,
    pub interface_name: Option<String>,
    pub address: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatteryReading {
    pub percent: u32,
    pub is_charging: bool,
    pub on_ac: bool,
    pub minutes_remaining: Option<u32>,
    pub cycle_count: Option<u32>,
    /// 설계 용량 대비 지금 완충 용량(0~1)
    pub health: Option<f64>,
    pub watts: Option<f64>,
    pub battery_saver: bool,
}

/// 한 번 측정한 결과. 자세히 보기(펼침)가 아니면 CPU·메모리만 채운다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemSnapshot {
    pub date: i64,
    pub cpu: Option<CpuReading>,
    pub memory: Option<MemoryReading>,
    /// GPU 사용률 0~1(모든 엔진 가운데 가장 바쁜 것, 작업 관리자와 같은 방식)
    pub gpu: Option<f64>,
    /// 어댑터별 전용 GPU 메모리 사용량 합계(바이트).
    pub vram: Option<u64>,
    pub disk: Option<DiskReading>,
    pub network: Option<NetworkReading>,
    pub battery: Option<BatteryReading>,
    pub processes: Vec<ProcessReading>,
}

/// 최근 값들(그래프용, 최대 60개).
#[derive(Clone, Debug, Default)]
pub struct MetricsHistory {
    pub cpu: VecDeque<f64>,
    pub memory: VecDeque<f64>,
    pub gpu: VecDeque<f64>,
    pub network_down: VecDeque<f64>,
    pub network_up: VecDeque<f64>,
}

impl MetricsHistory {
    pub const CAPACITY: usize = 60;

    pub fn append(&mut self, snapshot: &SystemSnapshot) {
        push(&mut self.cpu, snapshot.cpu.as_ref().map(|cpu| cpu.total));
        push(&mut self.memory, snapshot.memory.as_ref().map(MemoryReading::used_fraction));
        push(&mut self.gpu, snapshot.gpu);
        push(&mut self.network_down, snapshot.network.as_ref().map(|network| network.down_rate));
        push(&mut self.network_up, snapshot.network.as_ref().map(|network| network.up_rate));
    }
}

fn push(values: &mut VecDeque<f64>, value: Option<f64>) {
    let Some(value) = value else { return };
    values.push_back(value);
    while values.len() > MetricsHistory::CAPACITY {
        values.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(index: usize, kind: CoreKind, physical: Option<u32>) -> CoreReading {
        CoreReading { index, kind, usage: 0.0, core: physical }
    }

    #[test]
    fn core_group_labels_count_physical_cores() {
        // 8코어 16스레드(SMT, 하이브리드 아님): 작업 관리자처럼 코어와 논리 프로세서를 따로 센다
        let smt: Vec<CoreReading> = (0..16).map(|i| core(i, CoreKind::Unknown, Some(i as u32 / 2))).collect();
        let groups = CoreGroup::from(&smt);
        assert_eq!(groups.len(), 1, "묶음 하나");
        assert_eq!(groups[0].physical_cores(), Some(8));
        assert_eq!(groups[0].label(false), "코어 8개 · 논리 프로세서 16개");
        assert_eq!(groups[0].label(true), "코어 8개");

        // 하이브리드: 효율 코어 → 성능 코어 순서. 효율 코어는 SMT가 없어 수가 같다
        let hybrid: Vec<CoreReading> = (0..4)
            .map(|i| core(i, CoreKind::Performance, Some(i as u32 / 2)))
            .chain((4..8).map(|i| core(i, CoreKind::Efficiency, Some(i as u32 - 2))))
            .collect();
        let groups = CoreGroup::from(&hybrid);
        assert_eq!(groups.iter().map(|g| g.kind).collect::<Vec<_>>(), [CoreKind::Efficiency, CoreKind::Performance]);
        assert_eq!(groups[0].label(false), "효율 코어 4개");
        assert_eq!(groups[1].label(false), "성능 코어 2개 · 논리 프로세서 4개");
        assert_eq!(groups[1].label(true), "성능 코어 2개");

        // 코어 배치를 못 읽었으면 논리 프로세서로만 센다("코어 16개"라고 하지 않는다)
        let unknown: Vec<CoreReading> = (0..16).map(|i| core(i, CoreKind::Unknown, None)).collect();
        assert_eq!(CoreGroup::from(&unknown)[0].label(false), "논리 프로세서 16개");
        assert!(CoreGroup::from(&[]).is_empty());
    }

    #[test]
    fn history_keeps_last_sixty() {
        let mut history = MetricsHistory::default();
        for i in 0..70 {
            let cpu = CpuReading { total: f64::from(i) / 100.0, user: 0.0, system: 0.0, cores: vec![] };
            history.append(&SystemSnapshot { cpu: Some(cpu), gpu: (i % 2 == 0).then_some(0.5), ..SystemSnapshot::default() });
        }
        assert_eq!(history.cpu.len(), MetricsHistory::CAPACITY);
        assert!((history.cpu[0] - 0.10).abs() < 1e-9);
        assert!((history.cpu[history.cpu.len() - 1] - 0.69).abs() < 1e-9);
        assert_eq!(history.gpu.len(), 35, "값이 없으면 넣지 않음");
        assert!(history.memory.is_empty());
    }

    #[test]
    fn memory_and_disk_fractions() {
        let memory = MemoryReading { total: 16 << 30, available: 4 << 30, committed: 20 << 30, commit_limit: 32 << 30, cached: 3 << 30 };
        assert_eq!(memory.used(), 12 << 30);
        assert!((memory.used_fraction() - 0.75).abs() < 1e-9);
        assert_eq!(MemoryReading { available: 20 << 30, ..memory }.used(), 0, "사용 가능이 전체보다 크게 읽혀도 음수가 되지 않음");
        let disk = DiskReading { volume_name: "C:".into(), total: 1000, available: 750, read_rate: 0.0, write_rate: 0.0 };
        assert!((disk.used_fraction() - 0.25).abs() < 1e-9);
    }
}
