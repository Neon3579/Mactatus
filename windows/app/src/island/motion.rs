//! 아일랜드의 움직임: 펼치기·접기의 용수철, 내용이 나타나고 사라짐, 장면마다 다시 그리기.

use std::time::Instant;

use windows::Win32::UI::WindowsAndMessaging::SetTimer;

use crate::gfx::Gfx;
use crate::spring::Spring;

use super::{Island, IslandData, TIMER_FRAME_BACKUP};

/// 내용이 나타나거나 사라지는 시간
const REVEAL_SECONDS: f32 = 0.28;

/// 0~1 사이를 일정한 속도로 움직이는 값(내용이 나타나고 사라짐).
pub(super) struct Fade {
    pub(super) value: f32,
    pub(super) target: f32,
}

impl Fade {
    /// 아직 움직이는 중이면 true.
    fn step(&mut self, seconds: f32) -> bool {
        let delta = seconds.clamp(0.0, 0.1) / REVEAL_SECONDS;
        self.value = if self.value < self.target { (self.value + delta).min(self.target) } else { (self.value - delta).max(self.target) };
        self.value != self.target
    }

    pub(super) fn snap(&mut self) {
        self.value = self.target;
    }
}

impl Island {
    /// 지금 상태의 모양 크기로 움직인다(동작 줄이기·숨김이면 바로).
    pub(super) fn animate_to(&mut self, gfx: &Gfx, data: &IslandData, animate: bool) {
        let (width, height) = self.target_size();
        self.width.target = width;
        self.height.target = height;
        self.reveal.target = if self.view.expanded { 1.0 } else { 0.0 };
        if !animate || self.reduced_motion || self.hidden {
            self.width.snap(width);
            self.height.snap(height);
            self.reveal.snap();
            self.stop_animation(gfx, data);
            self.render(gfx, data);
            return;
        }
        if self.width.is_settled() && self.height.is_settled() && self.reveal.value == self.reveal.target {
            if !self.animating && !self.view.expanded {
                self.finish_collapse(gfx, data);
            }
            self.render_if_settled(gfx, data);
            return;
        }
        if !self.animating {
            self.animating = true;
            self.last_step = Instant::now();
            self.request_frame();
            self.render(gfx, data);
        }
    }

    fn stop_animation(&mut self, gfx: &Gfx, data: &IslandData) {
        self.animating = false;
        if !self.view.expanded {
            // 닫히는 장면까지는 탭을 남기고, 이후에는 숨겨진 본문 측정도 멈춘다.
            self.view.selected = None;
            self.surface = None;
            self.finish_collapse(gfx, data);
        }
    }

    /// 접기가 끝남: 맨 위에 두었던 아일랜드가 돌아간다(접는 사이에 알림이 왔으면 알림이 끝날 때).
    fn finish_collapse(&mut self, gfx: &Gfx, data: &IslandData) {
        if std::mem::take(&mut self.sink_when_settled) {
            self.go_back(gfx, data);
        }
    }

    pub(super) fn request_frame(&mut self) {
        // 디스플레이 전환 중 신호가 끊기거나 스레드를 시작하지 못해도 멈추지 않는다.
        self.frames.request(self.placement.monitor);
        unsafe { SetTimer(self.hwnd, TIMER_FRAME_BACKUP, 16, None); }
    }

    pub(super) fn needs_frame(&self) -> bool {
        self.animating || self.slide.is_some() || self.view.interaction.notice_hover.is_active()
    }

    pub(super) fn frame(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_FRAME_BACKUP);
        if !self.needs_frame() { return; }

        let now = Instant::now();
        if let Some(slide) = self.slide.filter(|slide| slide.is_over(now)) {
            if slide.is_leaving() {
                // 다 사라진 뒤에 바탕화면 높이로 내려놓고 평소 요약으로 되돌린다
                self.settle(gfx, data, false);
                return;
            }
            self.slide = None;
            self.evaluate_full_screen(gfx, data);
        }
        self.view.interaction.notice_hover.tick(now);
        if self.animating { self.step_animation(gfx, data); }
        // 그리는 동안 다음 수직 귀선을 기다리고, 동시 효과는 한 번에 그린다.
        if self.needs_frame() { self.request_frame(); }
        self.render(gfx, data);
    }

    fn step_animation(&mut self, gfx: &Gfx, data: &IslandData) {
        let now = Instant::now();
        let seconds = (now - self.last_step).as_secs_f32();
        self.last_step = now;
        let moving_width = self.width.step(seconds);
        let moving_height = self.height.step(seconds);
        let fading = self.reveal.step(seconds);
        // 위치와 다음 1/60초 동안의 이동량이 모두 1/4 픽셀 이내면
        // 같은 크기의 창을 수십 번 더 그리지 않고 최종 레이아웃을 한 번만 그린다.
        let settled = |spring: &Spring| {
            let tolerance = 0.25 / self.placement.scale;
            (spring.value - spring.target).abs() < tolerance && spring.velocity.abs() < tolerance * 60.0
        };
        if !fading && ((!moving_width && !moving_height) || (settled(&self.width) && settled(&self.height))) {
            self.width.snap(self.width.target);
            self.height.snap(self.height.target);
            self.stop_animation(gfx, data);
        } else if !self.view.expanded && !fading
            && (self.width.value - self.width.target).abs() < 1.0
            && (self.height.value - self.height.target).abs() < 1.0
        {
            // 줄어드는 모습은 끝남: 1 DIP 안쪽의 남은 출렁임 때문에 탭 줄을 더 가리지 않게 먼저 돌아간다
            self.finish_collapse(gfx, data);
        }
    }
}
