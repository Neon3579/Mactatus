//! 시스템 리소스를 주기적으로 잰다. 측정은 백그라운드 스레드에서 하고, 결과는 UI 스레드로 보낸다.
//! 언제 무엇을 잴지는 `MetricsCadence`가 정한다(펼쳐 보고 있으면 1초마다 전부,
//! 아니면 5초·에너지 절약 중 10초마다 CPU·메모리만). 화면이 잠기거나 꺼지면 멈추고, 아이콘도 펼침도 없으면 재지 않는다.

mod battery;
mod network;
mod pdh;
mod sampler;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mactatus_core::log;
use mactatus_core::metrics::cadence::{IDLE_INTERVAL, MetricsCadence};
use mactatus_core::metrics::{MetricsHistory, SystemSnapshot};

pub use battery::saver_on;
use sampler::Sampler;

struct Control {
    detailed: bool,
    paused: bool,
    icon_visible: bool,
    summary: [i32; 4],
    stopped: bool,
    process_limit: usize,
    /// 깨우는 신호(최대 하나만 쌓인다)
    woken: bool,
}

struct Shared {
    control: Mutex<Control>,
    signal: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Control) -> bool) {
        let mut control = self.lock();
        if change(&mut control) {
            control.woken = true;
            self.signal.notify_all();
        }
    }

    /// 시간이 지나거나(`None`이면 무한히) 설정이 바뀔 때까지 기다린다. 신호가 있었으면 가져간다.
    fn wait(&self, timeout: Option<Duration>) {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        let mut control = self.lock();
        while !control.woken && !control.stopped {
            match deadline {
                None => control = self.signal.wait(control).unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    control = self.signal.wait_timeout(control, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
                }
            }
        }
        control.woken = false;
    }
}

/// UI 스레드가 가진다. 측정값은 `deliver`로 받아 [`Metrics::publish`]에 넘긴다.
pub struct Metrics {
    shared: Arc<Shared>,
    pub latest: Option<SystemSnapshot>,
    pub history: MetricsHistory,
}

impl Metrics {
    /// 측정 스레드를 띄운다. `deliver(snapshot, detailed)`는 측정 스레드에서 불린다.
    pub fn start(process_limit: usize, icon_visible: bool, deliver: impl Fn(SystemSnapshot, bool) + Send + 'static) -> Metrics {
        let shared = Arc::new(Shared {
            control: Mutex::new(Control {
                detailed: false,
                paused: false,
                icon_visible,
                summary: [0; 4],
                stopped: false,
                process_limit: process_limit.min(10),
                woken: false,
            }),
            signal: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new().name("mactatus-metrics".into()).spawn(move || run(&worker, &deliver));
        if spawned.is_err() {
            log::error("metrics", "측정 스레드를 만들지 못했어요.");
        }
        Metrics { shared, latest: None, history: MetricsHistory::default() }
    }

    /// 펼쳐 보고 있음: 1초마다 전부 잰다.
    pub fn set_detailed(&self, value: bool) {
        self.shared.change(|control| std::mem::replace(&mut control.detailed, value) != value);
    }

    /// CPU를 보여주는 곳(시스템 아이콘·아일랜드 미니)이 있는지. 없고 펼침도 없으면 재지 않는다.
    pub fn set_icon_visible(&self, value: bool, summary: [i32; 4]) {
        self.shared.change(|control| {
            let changed = control.icon_visible != value || control.summary != summary;
            control.icon_visible = value;
            control.summary = summary;
            changed
        });
    }

    /// 펼침에 보일 CPU 상위 프로그램 수(설정).
    pub fn set_process_limit(&self, value: usize) {
        let value = value.min(10);
        self.shared.change(|control| std::mem::replace(&mut control.process_limit, value) != value);
    }

    /// 화면 잠김·꺼짐·절전.
    pub fn set_paused(&self, value: bool) {
        self.shared.change(|control| std::mem::replace(&mut control.paused, value) != value);
    }

    /// 측정 스레드가 보낸 값을 받는다(UI 스레드).
    pub fn publish(&mut self, snapshot: SystemSnapshot, detailed: bool) {
        self.history.append(&snapshot);
        // 펼침을 닫은 동안에는 CPU·메모리만 재므로, 다시 열었을 때 자리가 비지 않게 지난 자세한 값을 남겨 둔다
        // (열면 곧바로 새 값으로 바뀐다)
        self.latest = Some(match self.latest.take() {
            Some(previous) if !detailed => SystemSnapshot {
                disk: snapshot.disk.or(previous.disk),
                network: snapshot.network.or(previous.network),
                processes: previous.processes,
                ..snapshot
            },
            _ => snapshot,
        });
    }
}

impl Drop for Metrics {
    fn drop(&mut self) {
        // 기다리지 않는다: 측정 중이면 그 측정만 마치고 스레드가 끝난다
        self.shared.change(|control| {
            control.stopped = true;
            true
        });
    }
}

/// 스냅숏용: 기준점을 잡고 1초 간격으로 `rounds`번 자세히 잰다(비율 값은 두 번 재야 나온다).
pub fn sample_rounds(process_limit: usize, rounds: usize) -> (Option<SystemSnapshot>, MetricsHistory) {
    let mut sampler = Sampler::new();
    let mut history = MetricsHistory::default();
    let mut latest = None;
    sampler.prime(process_limit);
    for _ in 0..rounds {
        std::thread::sleep(Duration::from_secs(1));
        let snapshot = sampler.sample(true, process_limit, [0; 4]);
        history.append(&snapshot);
        latest = Some(snapshot);
    }
    (latest, history)
}

fn run(shared: &Shared, deliver: &dyn Fn(SystemSnapshot, bool)) {
    let mut worker_sampler = None;
    let mut cadence = MetricsCadence::default();
    let clock = Instant::now();
    let mut detail_open = false;
    loop {
        let (detailed, limit, summary) = {
            let control = shared.lock();
            if control.stopped {
                return;
            }
            if control.paused || (!control.detailed && !control.icon_visible) {
                drop(control);
                // 시계·날짜 등만 보이거나 화면이 잠겨 무기한 쉴 때는 CPU 쿼리도 놓는다.
                worker_sampler = None;
                detail_open = false;
                cadence = MetricsCadence::default();
                shared.wait(None);
                continue;
            }
            (control.detailed, control.process_limit, control.summary)
        };

        let result = catch_unwind(AssertUnwindSafe(|| {
            let sampler = worker_sampler.get_or_insert_with(Sampler::new);
            if detailed && cadence.needs_prime(clock.elapsed()) {
                sampler.prime(limit);
                detail_open = true;
                shared.wait(Some(Duration::from_millis(300)));
                let control = shared.lock();
                if control.stopped || control.paused || !control.detailed {
                    return None;
                }
            } else if !detailed {
                // 다시 열 때 기준점을 새로 잡는 시점부터 프로세스 표와 이름 캐시는 필요 없다.
                if cadence.needs_prime(clock.elapsed()) {
                    sampler.release_process_data();
                }
                if detail_open && !summary.contains(&3) && cadence.should_close_detail(clock.elapsed()) {
                    sampler.close_detail();
                    detail_open = false;
                }
                // 가려졌던 요약이 돌아오면 첫 GPU 값에 필요한 두 표본을 바로 모은다.
                if !detail_open && summary.contains(&3) {
                    sampler.prime_gpu();
                    detail_open = true;
                    shared.wait(Some(Duration::from_millis(300)));
                    let control = shared.lock();
                    if control.stopped || control.paused || control.detailed || control.summary != summary {
                        return None;
                    }
                }
            }
            detail_open |= detailed || summary.contains(&3);
            let snapshot = sampler.sample(detailed, limit, summary);
            cadence.sampled(detailed, clock.elapsed());
            Some(snapshot)
        }));
        let snapshot = match result {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => continue,
            Err(_) => {
                log::error("metrics", "측정 실패");
                shared.wait(Some(IDLE_INTERVAL));
                continue;
            }
        };
        let saver = snapshot.battery.as_ref().map_or_else(|| !detailed && saver_on(), |battery| battery.battery_saver);
        deliver(snapshot, detailed);
        shared.wait(Some(MetricsCadence::interval(detailed, saver)));
    }
}
