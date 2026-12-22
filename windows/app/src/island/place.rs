//! 아일랜드의 자리와 높이: 주 모니터 위쪽 가운데의 자리, 바탕화면 높이와 맨 위 사이의 이동, 전체 화면 앱이 있을 때 숨기.

use mactatus_core::island::layout::TOP_GAP;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow, WS_EX_TOPMOST, WindowFromPoint,
};

use crate::gfx::Gfx;

use super::{Command, Island, IslandData, TIMER_HOVER, TIMER_LEAVE, TIMER_SINK};

/// 아일랜드 자리(주 모니터 위쪽 가운데, 물리 픽셀).
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub(super) monitor: HMONITOR,
    pub(super) monitor_top: i32,
    pub(super) scale: f32,
    pub(super) center_x: i32,
    pub(super) top: i32,
}

impl Placement {
    pub(super) fn primary() -> Placement {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi_x, mut dpi_y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let scale = if dpi_x == 0 { 1.0 } else { dpi_x as f32 / 96.0 };
            Placement {
                monitor,
                monitor_top: info.rcMonitor.top,
                scale,
                center_x: (info.rcMonitor.left + info.rcMonitor.right) / 2,
                // 작업 영역 맨 위(작업 표시줄이 위에 있으면 그 아래)
                top: info.rcWork.top + (TOP_GAP as f32 * scale).round() as i32,
            }
        }
    }
}

impl Island {
    /// 다른 창 뒤에 가려진 요약을 위해 GPU 엔진 카운터를 계속 열어 두지 않는다.
    pub fn summary_visible(&self) -> bool {
        if self.hidden || self.idle { return false; }
        if self.wheel_preview && self.view.flash.is_none() { return true; }
        // 일시적으로 펼칠 때마다 가려져 있던 요약용 카운터를 다시 열지 않는다.
        // 시스템 탭은 별도로 상세 측정을 요청한다.
        if self.view.expanded || self.animating || self.raised { return self.summary_visible; }
        let p = &self.placement;
        let offset = (self.width.value * p.scale * 0.4) as i32;
        let y = p.top + (self.height.value * p.scale * 0.5) as i32;
        [0, -offset, offset].into_iter().any(|dx| unsafe {
            WindowFromPoint(POINT { x: p.center_x + dx, y }) == self.hwnd
        })
    }

    pub(super) fn evaluate_full_screen(&mut self, gfx: &Gfx, data: &IslandData) {
        let full = self.options.hide_in_full_screen && self.watch.as_ref().is_some_and(|watch| watch.is_full_screen(self.placement.monitor));
        if full == self.hidden {
            return;
        }
        if full {
            self.hidden = true;
            self.collapse(gfx, data, false);
            self.kill_timer(TIMER_HOVER);
            self.kill_timer(TIMER_LEAVE);
            self.surface = None;
            self.blur.reset();
            self.clear_flash();
            self.sink();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        } else {
            self.hidden = false;
            self.measure(gfx, data);
            self.painted_key = None;
            self.animate_to(gfx, data, false);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.apply_z_order();
        }
        self.sync_hook();
        self.commands.push(Command::VisibilityChanged);
        self.resume_guide(gfx, data);
    }

    /// 접지 않고 붙잡아 둠: 메뉴가 열림 · 창이 키보드를 받는 중 · 사용 안내를 보는 중.
    pub(super) fn pinned(&self) -> bool {
        self.menus > 0 || self.active || self.drop_hover || self.guiding()
    }

    /// 쓰는 중이라 내리면 안 됨: 마우스가 위에 있음 · 펼쳐짐 · 메뉴가 열림 · 키보드를 받음 · 알림을 보여주는 중.
    pub(super) fn busy(&self) -> bool {
        self.mouse_inside || self.view.expanded || self.pinned() || self.view.flash.is_some()
    }

    /// 바탕화면 높이에서 맨 위로 올린다. `for_flash`면 알림이 끝날 때 함께 내린다.
    pub(super) fn raise(&mut self, for_flash: bool) {
        if !self.options.on_desktop {
            return;
        }
        if !self.raised {
            self.raised = true;
            self.raised_for_flash = for_flash;
            self.apply_z_order();
        } else if !for_flash {
            self.raised_for_flash = false;
        }
        self.restart_sink();
    }

    /// 다시 바탕화면 높이로.
    pub(super) fn sink(&mut self) {
        self.blur.clear();
        if self.wheel_preview {
            self.stop_peek();
            self.wheel_preview = false;
            self.sync_hook();
            self.commands.push(Command::VisibilityChanged);
        }
        self.kill_timer(TIMER_SINK);
        if self.raised || (self.options.on_desktop && is_topmost(self.hwnd)) {
            self.raised = false;
            self.raised_for_flash = false;
            self.apply_z_order();
        }
    }

    /// 마지막으로 쓴 때부터 다시 센다.
    pub(super) fn restart_sink(&self) {
        if self.raised || self.wheel_preview {
            unsafe { SetTimer(self.hwnd, TIMER_SINK, self.options.raise_ms, None) };
        }
    }

    /// 지금 상태에 맞는 높이로 옮긴다: 맨 위(설정·올라옴) 또는 바탕화면 바로 위.
    pub(super) fn apply_z_order(&self) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        unsafe {
            if self.view.expanded || !self.options.on_desktop || self.raised {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
                self.blur.align(self.hwnd);
                return;
            }
            if is_topmost(self.hwnd) {
                let _ = SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            }
            let Some(desktop) = desktop::window() else {
                let _ = SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
                self.blur.align(self.hwnd);
                return;
            };
            let above = desktop::window_above(desktop, self.hwnd);
            // 바탕화면이 보통 창들 맨 위(바탕화면 보기)면 바탕화면 바로 위 = 보통 창 맨 위
            let after = match above {
                Some(window) if !is_topmost(window) => window,
                _ => HWND_TOP,
            };
            if above != Some(self.hwnd) {
                let _ = SetWindowPos(self.hwnd, after, 0, 0, 0, 0, flags);
            }
            self.blur.align(self.hwnd);
        }
    }
}

pub(super) fn is_topmost(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// 바탕화면 창 찾기.
mod desktop {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GW_HWNDPREV, GetWindow};
    use windows::core::{PCWSTR, w};

    /// 바탕화면(아이콘이 있는 Progman). 탐색기가 꺼져 있으면 없다.
    pub fn window() -> Option<HWND> {
        unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.ok().filter(|hwnd| !hwnd.is_invalid())
    }

    /// z 순서에서 `desktop` 바로 위의 창(`island` 자신이면 그대로 돌려준다). 없으면 `None`.
    pub fn window_above(desktop: HWND, island: HWND) -> Option<HWND> {
        let above = unsafe { GetWindow(desktop, GW_HWNDPREV) }.ok().filter(|hwnd| !hwnd.is_invalid())?;
        Some(if above == island { island } else { above })
    }
}
