//! 아일랜드의 마우스: 올리기·벗어나기·누르기·끌기와 파일 끌어 놓기, 글자 없는 버튼에 올려 두면 뜨는 이름 풍선.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetTimer, WindowFromPoint};

use crate::gfx::Gfx;

use super::flash::notice_swiped;
use super::{Command, Island, IslandData, TIMER_FLASH, TIMER_HOVER, TIMER_LEAVE, TIMER_TIP, Tab, Target, blur, drop};

const HOVER_DELAY_MS: u32 = 200;
const LEAVE_DELAY_MS: u32 = 400;
/// 이름 풍선이 뜨기까지. 바로 전까지 다른 이름을 보던 중이면 짧게
const TIP_DELAY_MS: u32 = 500;
const TIP_NEXT_MS: u32 = 80;
const TIP_NEXT_WITHIN: Duration = Duration::from_millis(400);
/// 이만큼 움직이면 끌기로 본다(DIP)
const DRAG_DISTANCE: f32 = 6.0;

impl Island {
    /// lParam의 창 안 좌표(픽셀) → DIP.
    pub(super) fn client_point(&self, lparam: LPARAM) -> (f32, f32) {
        let x = f32::from(lparam.0 as u16 as i16);
        let y = f32::from((lparam.0 >> 16) as u16 as i16);
        (x / self.placement.scale, y / self.placement.scale)
    }

    pub(super) fn target_at(&self, (x, y): (f32, f32)) -> Option<Target> {
        self.view.hits.iter().rev().find(|hit| hit.contains(x, y)).map(|hit| hit.target)
    }

    pub(super) fn mouse_move(&mut self, gfx: &Gfx, data: &IslandData, point: (f32, f32)) {
        if !self.tracking {
            self.tracking = true;
            self.mouse_inside = true;
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            self.kill_timer(TIMER_LEAVE);
            self.remember_foreground();
            if !self.view.expanded && self.view.flash.is_none() && self.options.hover_expand && !self.wheel_preview && !self.hidden {
                unsafe { SetTimer(self.hwnd, TIMER_HOVER, HOVER_DELAY_MS, None) };
            }
        }
        if self.showing_notice() && self.press_point.is_some_and(|start| notice_swiped(point, start)) {
            self.dismiss_flash(gfx, data);
            return;
        }
        // 파일 항목을 누른 채 움직이면 끌기(파일로 꺼내기)
        if let (Some(pressed), Some((px, py))) = (self.view.interaction.pressed, self.press_point)
            && pressed.draggable()
            && ((point.0 - px).powi(2) + (point.1 - py).powi(2)).sqrt() > DRAG_DISTANCE
        {
            self.view.interaction.pressed = None;
            self.press_point = None;
            self.commands.push(Command::Drag(pressed));
        }
        let before = self.view.interaction.pointer.and_then(|point| self.target_at(point));
        let prev_point = self.view.interaction.pointer;
        self.view.interaction.pointer = Some(point);
        // 버튼 모양(마우스를 올림) 또는 Liquid Glass 동적 반사광 갱신
        let after = self.target_at(point);
        let hover_changed = self.view.expanded && after != before;
        if hover_changed {
            self.fade_notice(data, before, after);
        }
        if self.view.expanded {
            self.follow_tip(after);
        }
        let glass_glint = Self::glass_mode(data.settings) == Some(blur::GlassMode::Liquid)
            && !self.palette.high_contrast
            && !self.animating
            && self.last_specular.elapsed().as_millis() >= 22
            && prev_point.is_none_or(|(ox, oy)| (point.0 - ox).hypot(point.1 - oy) >= 2.5);
        if hover_changed || glass_glint {
            if glass_glint {
                self.last_specular = Instant::now();
            }
            self.render_if_settled(gfx, data);
        }
    }

    pub(super) fn mouse_left(&mut self, gfx: &Gfx, data: &IslandData) {
        let before = self.view.interaction.pointer.and_then(|point| self.target_at(point));
        self.fade_notice(data, before, None);
        self.follow_tip(None);
        self.tracking = false;
        self.mouse_inside = false;
        if self.view.flash.is_some() && !self.showing_notice() { unsafe { SetTimer(self.hwnd, TIMER_FLASH, 1500, None) }; }
        self.view.interaction.pointer = None;
        self.view.interaction.pressed = None;
        self.kill_timer(TIMER_HOVER);
        self.schedule_leave();
        if !self.raised_for_flash { self.restart_sink(); }
        if self.view.expanded || Self::glass_mode(data.settings) == Some(blur::GlassMode::Liquid) {
            self.render_if_settled(gfx, data);
        }
    }

    pub(super) fn left_down(&mut self, gfx: &Gfx, data: &IslandData, point: (f32, f32)) {
        self.press_point = Some(point);
        if self.showing_notice() {
            unsafe { SetCapture(self.hwnd); }
            return;
        }
        self.view.interaction.pressed = self.target_at(point);
        if self.view.expanded {
            self.hide_tip();
            self.render_if_settled(gfx, data);
        }
    }

    pub(super) fn left_up(&mut self, gfx: &Gfx, data: &IslandData, point: (f32, f32)) {
        if self.showing_notice() {
            if let Some(start) = self.press_point {
                self.end_notice_press();
                if notice_swiped(point, start) {
                    self.dismiss_flash(gfx, data);
                } else if (point.0 - start.0).hypot(point.1 - start.1) <= DRAG_DISTANCE {
                    self.click_flash(gfx, data);
                }
            }
            return;
        }
        if self.press_point.take().is_none() && !self.view.expanded {
            return;
        }
        let pressed = self.view.interaction.pressed.take();
        let target = self.target_at(point);
        if self.view.expanded {
            match target {
                Some(target) if pressed == Some(target) => self.activate(gfx, data, target),
                _ => self.render_if_settled(gfx, data),
            }
        } else if self.view.flash.is_some() {
            self.click_flash(gfx, data);
        } else {
            match target {
                Some(target) => self.activate(gfx, data, target),
                None => self.expand(gfx, data, None),
            }
        }
    }

    /// 마우스가 `target`으로 옮겨 감: 보이던 이름을 지우고, 글자 없는 버튼이면 잠시 뒤 이름을 띄운다. 다시 그리는 것은 부른 쪽이 한다.
    pub(super) fn follow_tip(&mut self, target: Option<Target>) {
        if target == self.tip_target {
            return;
        }
        self.hide_tip();
        self.tip_target = target;
        if target.is_some_and(|target| self.view.has_tip(target)) {
            let reading = self.tip_closed.is_some_and(|closed| closed.elapsed() < TIP_NEXT_WITHIN);
            unsafe { SetTimer(self.hwnd, TIMER_TIP, if reading { TIP_NEXT_MS } else { TIP_DELAY_MS }, None) };
        }
    }

    /// 이름을 지우고, 그 버튼을 벗어날 때까지 다시 띄우지 않는다. 보이던 것을 지웠으면 true.
    pub(super) fn hide_tip(&mut self) -> bool {
        self.kill_timer(TIMER_TIP);
        let shown = self.view.interaction.tip.take().is_some();
        if shown {
            self.tip_closed = Some(Instant::now());
        }
        shown
    }

    /// 마우스가 아직 그 버튼 위에 있으면 이름을 띄운다.
    pub(super) fn show_tip(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_TIP);
        let under = self.view.interaction.pointer.and_then(|point| self.target_at(point));
        if self.view.expanded
            && self.menus == 0
            && self.view.interaction.pressed.is_none()
            && under == self.tip_target
            && under.is_some_and(|target| self.view.has_tip(target))
        {
            self.view.interaction.tip = under;
            self.render_if_settled(gfx, data);
        }
    }

    /// 펼쳐져 있으면 잠시 뒤 접는다(그사이 다시 들어오면 취소).
    pub(super) fn schedule_leave(&mut self) {
        self.kill_timer(TIMER_HOVER);
        if self.view.expanded {
            unsafe { SetTimer(self.hwnd, TIMER_LEAVE, LEAVE_DELAY_MS, None) };
        }
    }

    pub(super) fn stop_notice_fade(&mut self) {
        self.view.interaction.notice_hover = Default::default();
    }

    fn fade_notice(&mut self, data: &IslandData, before: Option<Target>, after: Option<Target>) {
        if self.visible_tab != Some(Tab::Notifications) || self.reduced_motion || self.palette.high_contrast {
            return;
        }
        let notice_id = |target| match target {
            Some(Target::Item(Tab::Notifications, i) | Target::ItemAction(Tab::Notifications, i, _)) =>
                data.modules.notifications.as_ref()?.notices.get(usize::from(i)).map(|notice| notice.id),
            _ => None,
        };
        let (old, new) = (notice_id(before), notice_id(after));
        if old == new { return; }
        self.view.interaction.notice_hover.transition(old, new, Instant::now());
        self.request_frame();
    }

    /// 파일을 끌어 옴: 파일 트레이를 펼치고, 놓으면 앱에 넘긴다.
    pub(super) fn drop_message(&mut self, gfx: &Gfx, data: &IslandData, what: usize) {
        match what {
            drop::DROP_ENTER => {
                if self.hidden || !data.modules.has(Tab::FileTray) {
                    return;
                }
                self.drop_hover = true;
                self.kill_timer(TIMER_LEAVE);
                self.expand(gfx, data, Some(Tab::FileTray));
            }
            drop::DROP_LEAVE => {
                self.drop_hover = false;
                self.track_if_inside();
            }
            _ => {
                self.drop_hover = false;
                if data.modules.has(Tab::FileTray) {
                    self.expand(gfx, data, Some(Tab::FileTray));
                }
                self.commands.push(Command::DropFiles);
                self.track_if_inside();
            }
        }
    }

    /// 끌기가 끝난 뒤: 마우스가 아직 위에 있으면 나갈 때를 지켜보고, 아니면 잠시 뒤 접는다
    /// (끄는 동안에는 마우스 움직임 메시지가 오지 않는다).
    fn track_if_inside(&mut self) {
        let mut point = POINT::default();
        let inside = unsafe { GetCursorPos(&mut point).is_ok() && WindowFromPoint(point) == self.hwnd };
        if inside {
            self.mouse_inside = true;
            if !self.tracking {
                self.tracking = true;
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                }
            }
        } else {
            self.schedule_leave();
            self.restart_sink();
        }
    }
}
