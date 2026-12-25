//! 앞으로 나오기와 돌아가기. 휠 호출·알림·바뀐 내용·펼치기가 모두 같은 규칙을 쓴다(시간과 장면 계산은 core의 front.rs).
//! - 평소에는 바탕화면 바로 위, 다른 창 뒤에 있다
//! - 볼 것이 생기면 맨 앞으로 나온다. 다른 창에 가려져 있었으면 위에서 내려오고, 바탕화면에 보이고 있었으면 그 자리에서 바뀐다
//! - 볼일이 끝나면 어떤 까닭으로 나왔든 [`go_back`](Island::go_back)으로 돌아간다. 가려질 자리면 올라가며 사라지고,
//!   바탕화면이 보이면 그 자리에 남는다. 들어가는 동안에는 클릭이 아래 창(브라우저 탭 줄 등)으로 간다
//! - 설정에서 늘 맨 위에 두면 오르내리지 않고 내용만 바뀐다

use std::time::Instant;

use mactatus_core::island::front::{self, Slide};
use mactatus_core::island::layout::COMPACT_HEIGHT;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, SetTimer, SetWindowLongPtrW, WS_EX_TRANSPARENT, WindowFromPoint,
};

use crate::gfx::Gfx;

use super::place::{is_desktop, is_topmost};
use super::{Command, Island, IslandData, IslandView, TIMER_FLASH, TIMER_HOVER, TIMER_LEAVE, TIMER_SINK, Tab};

/// 펼친 아일랜드에서 마우스가 벗어난 뒤 접기까지
const LEAVE_DELAY_MS: u32 = 400;

/// 요약을 잠깐 앞으로 부른 까닭(알림이 나와 있으면 알림이 먼저 보인다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    /// 상단 휠
    Wheel,
    /// 곡이 바뀌거나 다운로드를 시작함. `measured`면 CPU처럼 재는 값도 함께 보인다
    Change { measured: bool },
}

impl Island {
    /// 요약이 보이는지. 다른 창 뒤에 가려진 요약을 위해 GPU 엔진 카운터를 계속 열어 두지 않는다.
    pub fn summary_visible(&self) -> bool {
        if self.hidden || self.idle { return false; }
        if self.view.flash.is_none() && matches!(self.call, Some(Call::Wheel | Call::Change { measured: true })) { return true; }
        // 일시적으로 펼칠 때마다 가려져 있던 요약용 카운터를 다시 열지 않는다.
        // 시스템 탭은 별도로 상세 측정을 요청한다.
        if self.view.expanded || self.animating || self.raised { return self.summary_visible; }
        self.uncovered()
    }

    /// 요약이 놓이는 자리의 가운데와 양쪽(화면 좌표).
    fn rest_points(&self) -> [POINT; 3] {
        let p = &self.placement;
        let offset = (self.view.base_width * p.scale * 0.4) as i32;
        let y = p.top + (COMPACT_HEIGHT as f32 * p.scale * 0.5) as i32;
        [0, -offset, offset].map(|dx| POINT { x: p.center_x + dx, y })
    }

    /// 바탕화면 높이에 있는 요약이 조금이라도 보이는지.
    pub(super) fn uncovered(&self) -> bool {
        self.rest_points().into_iter().any(|point| unsafe { WindowFromPoint(point) } == self.hwnd)
    }

    /// 맨 앞에 있는 요약을 내려놓으면 다른 창에 다 가려질 자리인지. 클릭을 통과시켜 둔 동안 아일랜드 아래에 있는 창을 본다
    /// (배경 흐림 창은 STATIC이라 `WindowFromPoint`가 건너뛴다).
    fn would_be_covered(&self) -> bool {
        self.rest_points().into_iter().all(|point| !is_desktop(unsafe { WindowFromPoint(point) }))
    }

    fn set_click_through(&self, on: bool) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            let next = if on { style | bit } else { style & !bit };
            if next != style {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            }
        }
    }

    /// 돌아가는 장면이 보이는 중인지.
    pub(super) fn leaving(&self) -> bool {
        self.slide.is_some_and(Slide::is_leaving)
    }

    // 나오기

    /// 상단 휠: 요약을 앞으로 부른다. 알림이 나와 있으면 알림이 끝난 뒤에 이어서 보인다.
    pub(super) fn call_summary(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_HOVER);
        if self.call == Some(Call::Wheel) { return; }
        if self.leaving() { self.clear_flash(); }
        self.call = Some(Call::Wheel);
        self.resting = None;
        self.come_forward(gfx, data);
        self.restart_sink();
        self.sync_hook();
        self.data_changed(gfx, data);
        self.commands.push(Command::VisibilityChanged);
    }

    /// 요약에 보이는 `tab`의 내용이 새로워짐(새 곡·다운로드 시작). 다른 창에 가려져 있으면 잠깐 앞으로 나와 보여준다.
    pub fn glance(&mut self, gfx: &Gfx, data: &IslandData, tab: Tab) {
        self.evaluate_full_screen(gfx, data);
        if !self.may_appear(data) || !data.settings.island_changes || !IslandView::summary_shows(data, tab) { return; }
        let leaving = self.leaving();
        // 알림이나 휠로 부른 요약이 나와 있거나 접히는 중이면 그대로 둔다
        if self.raised && !leaving && !matches!(self.call, Some(Call::Change { .. })) { return; }
        // 이미 보이고 있으면 그 자리에서 내용만 바뀐다
        if !self.raised && (!self.options.on_desktop || self.uncovered()) { return; }
        if leaving { self.clear_flash(); }
        self.call = Some(Call::Change { measured: IslandView::shows_overview(data) });
        self.remember_pointer();
        self.come_forward(gfx, data);
        unsafe { SetTimer(self.hwnd, TIMER_SINK, front::change_ms(self.options.raise_ms), None) };
        self.sync_hook();
        self.commands.push(Command::VisibilityChanged);
    }

    /// 맨 앞으로 나온다. 보일 내용(알림·부른 까닭)을 먼저 정해 두고 부른다.
    pub(super) fn come_forward(&mut self, gfx: &Gfx, data: &IslandData) {
        self.sink_when_settled = false;
        self.turn_back();
        if self.raised || !self.options.on_desktop { return; }
        if !self.uncovered() {
            // 가려져 있는 동안 크기를 맞추고, 아직 투명한 첫 장면을 그린 뒤에 올린다(지난 내용이 번쩍이지 않는다)
            if !self.reduced_motion {
                self.slide = Some(Slide::enter(Instant::now()));
                self.request_frame();
            }
            self.measure(gfx, data);
            self.animate_to(gfx, data, false);
        }
        self.raise();
        // 유리 테마의 글자색을 지금 뒤에 있는 창에 맞춘다
        self.last_tone_check = None;
        self.refresh_backdrop_tone(gfx, data);
    }

    /// 높이만 맨 위로. 펼칠 때는 커지는 모습이 곧 나오는 장면이라 이것만 쓴다.
    pub(super) fn raise(&mut self) {
        self.turn_back();
        if self.options.on_desktop && !self.raised {
            self.raised = true;
            self.apply_z_order();
        }
    }

    /// 들어가던 길이면 지금 자리에서 되돌아 나온다.
    fn turn_back(&mut self) {
        if let Some(slide) = self.slide.filter(|slide| slide.is_leaving()) {
            self.slide = Some(slide.reverse(Instant::now()));
            self.set_click_through(false);
        }
    }

    /// 저절로 나온 자리에 마침 마우스가 놓여 있었을 뿐이면 올려 둔 것으로 치지 않으려고 지금 위치를 기억한다.
    pub(super) fn remember_pointer(&mut self) {
        if !self.mouse_inside {
            self.resting = cursor();
        }
    }

    /// 마우스가 저절로 나온 아일랜드 밑에 그대로 놓여 있는지(한 번 움직이면 그때부터 올려 둔 것이다).
    pub(super) fn pointer_resting(&mut self) -> bool {
        if self.resting.is_some() && self.resting != cursor() { self.resting = None; }
        self.resting.is_some()
    }

    // 돌아가기

    /// 볼일이 끝남: 바탕화면 높이로 돌아간다. 알림 카드는 카드인 채로 들어가고, 다 들어간 뒤에 지운다.
    pub(super) fn go_back(&mut self, gfx: &Gfx, data: &IslandData) {
        if self.leaving() { return; }
        self.sink_when_settled = false;
        let mut slides = self.raised && !self.reduced_motion && !self.hidden && !self.idle;
        if slides {
            self.set_click_through(true);
            slides = self.would_be_covered();
        }
        if !slides {
            self.settle(gfx, data, true);
            return;
        }
        for timer in [TIMER_HOVER, TIMER_FLASH, TIMER_SINK] {
            self.kill_timer(timer);
        }
        self.end_notice_press();
        self.call = None;
        self.waiting = None;
        // 이제 마우스는 아래 창 위에 있다
        self.mouse_inside = false;
        self.tracking = false;
        self.press_point = None;
        self.view.interaction.pointer = None;
        self.view.interaction.pressed = None;
        let now = Instant::now();
        self.slide = Some(self.slide.map_or_else(|| Slide::leave(now), |slide| slide.reverse(now)));
        self.sync_hook();
        self.request_frame();
        self.render(gfx, data);
    }

    /// 바탕화면 높이에 내려놓고 평소 요약으로 되돌린다. `animate`면 그 자리에서 요약 크기로 줄어든다.
    pub(super) fn settle(&mut self, gfx: &Gfx, data: &IslandData, animate: bool) {
        self.lower();
        // 유리 테마의 배경 흐림이 다음 확인(TIMER_VISIBILITY)까지 꺼졌다 켜지지 않게 바로 맞춘다
        self.summary_visible = !self.hidden && !self.idle && self.uncovered();
        self.painted_key = None;
        self.measure(gfx, data);
        self.animate_to(gfx, data, animate);
    }

    /// 나와 있던 까닭을 모두 지우고 바로 바탕화면 높이로 내린다(다시 그리는 일은 부른 쪽이 한다).
    pub(super) fn lower(&mut self) {
        self.sink_when_settled = false;
        self.kill_timer(TIMER_SINK);
        self.clear_flash();
        self.waiting = None;
        self.slide = None;
        let called = self.call.take().is_some();
        let raised = std::mem::take(&mut self.raised);
        if raised || (self.options.on_desktop && is_topmost(self.hwnd)) {
            self.apply_z_order();
        }
        self.set_click_through(false);
        self.sync_hook();
        if called || raised {
            self.commands.push(Command::VisibilityChanged);
        }
    }

    /// 앞에 나온 요약을 마지막으로 쓴 때부터 다시 센다(설정의 "다른 창 뒤로 돌아가기").
    pub(super) fn restart_sink(&self) {
        if self.raised || self.call.is_some() {
            unsafe { SetTimer(self.hwnd, TIMER_SINK, self.options.raise_ms, None) };
        }
    }

    /// 마우스가 벗어나거나 메뉴가 닫혀 붙잡을 까닭이 없어짐: 펼쳐져 있으면 잠시 뒤 접고, 앞에 나와 있으면 돌아갈 때까지 다시 센다.
    pub(super) fn linger(&mut self) {
        self.kill_timer(TIMER_HOVER);
        if self.leaving() { return; }
        if self.view.expanded {
            unsafe { SetTimer(self.hwnd, TIMER_LEAVE, LEAVE_DELAY_MS, None) };
        } else if self.view.flash.is_some() {
            let left = self.flash_until.saturating_duration_since(Instant::now());
            // Windows 알림은 읽는 동안에도 시간이 가므로 메뉴 때문에 늦어졌을 때만 다시 센다
            if !self.showing_notice() || left.is_zero() {
                unsafe { SetTimer(self.hwnd, TIMER_FLASH, front::after_hover_ms(left), None) };
            }
        } else {
            self.restart_sink();
        }
    }
}

fn cursor() -> Option<POINT> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.is_ok().then_some(point)
}
