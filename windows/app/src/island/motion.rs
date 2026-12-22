//! 아일랜드의 움직임: 펼치기·접기의 용수철, 내용이 나타나고 사라짐, 상단 휠로 부른 요약이 내려오는 장면.

use std::time::Instant;

use windows::Win32::UI::WindowsAndMessaging::SetTimer;

use crate::gfx::Gfx;
use crate::spring::Spring;

use super::{Command, Island, IslandData, TIMER_FRAME_BACKUP, TIMER_HOVER};

/// 내용이 나타나거나 사라지는 시간
const REVEAL_SECONDS: f32 = 0.28;

pub(super) fn peek_progress(seconds: f32) -> f32 {
    1.0 - (1.0 - seconds / 0.18).clamp(0.0, 1.0).powi(3)
}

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
    pub(super) fn begin_peek(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_HOVER);
        if self.wheel_preview { return; }
        let slide = self.options.on_desktop && !self.raised && !self.reduced_motion
            && !self.animating && self.view.flash.is_none() && !self.summary_visible();
        self.wheel_preview = true;
        self.sink_when_settled = false;
        if slide {
            self.measure(gfx, data);
            self.width.snap(self.view.compact_width);
            self.height.snap(self.view.compact_height);
            self.peek = Some(Instant::now());
            self.request_frame();
            self.render(gfx, data);
        }
        self.raise(false);
        if !self.raised { self.restart_sink(); }
        self.sync_hook();
        if !slide { self.render_if_settled(gfx, data); }
        self.commands.push(Command::VisibilityChanged);
    }

    pub(super) fn stop_peek(&mut self) {
        if self.peek.take().is_some() {
            self.painted_key = None;
        }
    }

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
            self.stop_animation();
            self.render(gfx, data);
            return;
        }
        if self.width.is_settled() && self.height.is_settled() && self.reveal.value == self.reveal.target {
            if !self.animating && !self.view.expanded {
                self.finish_collapse();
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

    fn stop_animation(&mut self) {
        self.animating = false;
        if !self.view.expanded {
            // 닫히는 장면까지는 탭을 남기고, 이후에는 숨겨진 본문 측정도 멈춘다.
            self.view.selected = None;
            self.surface = None;
            self.finish_collapse();
        }
    }

    /// 접기가 끝남: 맨 위에 두었던 아일랜드를 바탕화면 높이로 내린다(접는 사이에 알림이 왔으면 알림이 끝날 때).
    fn finish_collapse(&mut self) {
        if !std::mem::take(&mut self.sink_when_settled) {
            return;
        }
        if self.view.flash.is_some() {
            self.raised_for_flash = self.raised;
        } else {
            self.sink();
        }
    }

    pub(super) fn request_frame(&mut self) {
        // 디스플레이 전환 중 신호가 끊기거나 스레드를 시작하지 못해도 멈추지 않는다.
        self.frames.request(self.placement.monitor);
        unsafe { SetTimer(self.hwnd, TIMER_FRAME_BACKUP, 16, None); }
    }

    pub(super) fn needs_frame(&self) -> bool {
        self.animating || self.peek.is_some() || self.view.interaction.notice_hover.is_active()
    }

    pub(super) fn frame(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_FRAME_BACKUP);
        if !self.needs_frame() { return; }

        if self.peek.is_some_and(|start| start.elapsed().as_secs_f32() >= 0.18) {
            self.stop_peek();
            self.evaluate_full_screen(gfx, data);
        }
        self.view.interaction.notice_hover.tick(Instant::now());
        if self.animating { self.step_animation(); }
        // 그리는 동안 다음 수직 귀선을 기다리고, 동시 효과는 한 번에 그린다.
        if self.needs_frame() { self.request_frame(); }
        self.render(gfx, data);
    }

    fn step_animation(&mut self) {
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
            self.stop_animation();
        } else if !self.view.expanded && !fading
            && (self.width.value - self.width.target).abs() < 1.0
            && (self.height.value - self.height.target).abs() < 1.0
        {
            // 줄어드는 모습은 끝남: 1 DIP 안쪽의 남은 출렁임 때문에 탭 줄을 더 가리지 않게 먼저 내린다
            self.finish_collapse();
        }
    }
}

#[test]
fn peek_eases_out_at_summary() {
    assert_eq!(peek_progress(0.0), 0.0);
    assert!(peek_progress(0.09) > 0.8);
    assert_eq!(peek_progress(0.22), 1.0);
}
