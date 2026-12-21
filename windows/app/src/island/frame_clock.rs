//! UI 스레드를 막지 않고 아일랜드가 있는 출력의 수직 귀선을 기다린다.
use std::sync::mpsc::{self, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const FRAME: u32 = WM_APP + 16;

fn find_output(monitor: usize) -> Option<IDXGIOutput> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0.. {
                let Ok(output) = adapter.EnumOutputs(j) else {
                    break;
                };
                if output
                    .GetDesc()
                    .is_ok_and(|d| d.Monitor.0 as usize == monitor)
                {
                    return Some(output);
                }
            }
        }
    }
    None
}

pub struct FrameClock {
    requests: Option<SyncSender<(usize, usize, usize)>>,
    output_generation: usize,
    sequence: usize,
    pending: Option<Instant>,
}

impl FrameClock {
    pub fn new(hwnd: HWND) -> Self {
        let target = hwnd.0 as usize;
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("island-vsync".into())
            .spawn(move || {
                let mut cached = None;
                while let Ok((monitor, generation, sequence)) = rx.recv() {
                    if cached
                        .as_ref()
                        .is_none_or(|(id, version, _)| (*id, *version) != (monitor, generation))
                    {
                        cached = Some((monitor, generation, find_output(monitor)));
                    }
                    let output = cached.as_ref().and_then(|(_, _, output)| output.as_ref());
                    if !output.is_some_and(|o| unsafe { o.WaitForVBlank().is_ok() }) {
                        if output.is_some() {
                            cached = None;
                        }
                        // 원격 세션 등 DXGI 출력이 없을 때는 합성기의 갱신을 기다린다.
                        let start = Instant::now();
                        if unsafe { DwmFlush() }.is_err()
                            || start.elapsed() < Duration::from_millis(1)
                        {
                            thread::sleep(Duration::from_millis(16));
                        }
                    }
                    if unsafe {
                        PostMessageW(HWND(target as *mut _), FRAME, WPARAM(sequence), LPARAM(0))
                    }
                    .is_err()
                    {
                        break;
                    }
                }
            });
        Self {
            requests: worker.ok().map(|_| tx),
            output_generation: 0,
            sequence: 0,
            pending: None,
        }
    }

    // 메시지를 놓쳐도 대기 상태에 갇히지 않는다. 드라이버가 멈춰도 요청은 하나만 큐에 남긴다.
    pub fn request(&mut self, monitor: HMONITOR) {
        if self.pending.is_some() {
            return;
        }
        let next = self.sequence.wrapping_add(1);
        if self.requests.as_ref().is_some_and(|tx| {
            tx.try_send((monitor.0 as usize, self.output_generation, next))
                .is_ok()
        }) {
            self.sequence = next;
            self.pending = Some(Instant::now());
        }
    }

    pub fn reset_output(&mut self) {
        self.output_generation = self.output_generation.wrapping_add(1);
        self.pending = None;
    }

    pub fn received(&mut self, sequence: usize) -> bool {
        sequence == self.sequence && self.pending.take().is_some()
    }

    pub fn timeout(&mut self) -> bool {
        // KillTimer 전에 이미 큐에 들어간 이전 타이머는 새 요청을 취소하지 않는다.
        if self
            .pending
            .is_some_and(|t| t.elapsed() < Duration::from_millis(16))
        {
            return false;
        }
        self.pending = None;
        true
    }
}

#[test]
fn lost_frame_retries_and_ignores_late_messages() {
    let (tx, rx) = mpsc::sync_channel(1);
    let mut clock = FrameClock {
        requests: Some(tx),
        output_generation: 0,
        sequence: 0,
        pending: None,
    };
    clock.request(HMONITOR::default());
    let (_, _, lost) = rx.recv().unwrap();
    clock.pending = Some(Instant::now() - Duration::from_millis(30));
    assert!(clock.timeout());
    clock.request(HMONITOR::default());
    let (_, _, retry) = rx.recv().unwrap();
    assert!(!clock.received(lost));
    assert!(clock.received(retry));
    assert!(!clock.received(retry));
}

#[test]
#[ignore]
fn primary_vblank() {
    let monitor = super::Placement::primary().monitor;
    let output = find_output(monitor.0 as usize).expect("primary DXGI output");
    unsafe {
        output.WaitForVBlank().unwrap();
    }
    let start = Instant::now();
    for _ in 0..60 {
        unsafe {
            output.WaitForVBlank().unwrap();
        }
    }
    println!(
        "Primary display: {:.2} ms per vblank",
        start.elapsed().as_secs_f64() * 1000.0 / 60.0
    );
}
