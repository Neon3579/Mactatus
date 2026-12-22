//! 일시 알림: 띄울 수 있는지 보고, 띄우고, 밀거나 눌러 닫는다.

use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
use windows::Win32::UI::WindowsAndMessaging::SetTimer;

use crate::gfx::Gfx;

use super::{Command, Flash, FlashIcon, Island, IslandData, TIMER_FLASH, TIMER_HOVER, TIMER_SINK};

const NOTICE_SWIPE: f32 = 36.0;

impl Island {
    /// 잠깐 보여주는 알림. 바탕화면 높이면 그동안 맨 위로 올린다.
    /// 지금은 띄울 수 없으면(전체 화면·잠김·이미 펼침·자동 알림 끔) 버리고 false를 돌려준다.
    pub fn flash(&mut self, gfx: &Gfx, data: &IslandData, mut flash: Flash) -> bool {
        self.evaluate_full_screen(gfx, data);
        if !allow_flash(self.hidden, self.idle, self.view.expanded, self.options.hotzone, data.settings.island_alerts) {
            return false;
        }
        self.kill_timer(TIMER_HOVER);
        self.stop_peek();
        if !data.settings.island_preview { flash.hide_preview(); }
        self.raise(true);
        if let Some(previous) = &self.view.flash {
            flash.combine(previous);
        }
        // 교체 전 알림을 누르고 있던 손을 떼도 새 알림이 열리지 않는다.
        self.end_notice_press();
        self.press_point = None;
        let duration = flash.duration_ms.max(500);
        self.view.flash = Some(flash);
        self.painted_key = None;
        unsafe { SetTimer(self.hwnd, TIMER_FLASH, duration, None) };
        self.data_changed(gfx, data);
        true
    }

    pub(super) fn click_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        let notice = self.view.flash.as_ref().and_then(|flash| match &flash.icon {
            FlashIcon::Notice { id, app_id, .. } => {
                let app_name = flash.detail.clone().unwrap_or_default();
                (!app_id.is_empty() || !app_name.is_empty()).then(|| (*id, app_id.clone(), app_name))
            }
            _ => None,
        });
        let was_raised_for_flash = self.raised_for_flash;
        self.dismiss_flash(gfx, data);
        if let Some((id, app_id, app_name)) = notice {
            if was_raised_for_flash {
                self.sink();
            }
            self.commands.push(Command::OpenNotification { id, app_id, app_name });
        }
    }

    pub(super) fn dismiss_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        self.clear_flash();
        self.kill_timer(TIMER_HOVER);
        self.view.interaction.pointer = None;
        self.painted_key = None;
        self.data_changed(gfx, data);
        if self.raised_for_flash {
            self.sink_when_settled = false;
            unsafe { SetTimer(self.hwnd, TIMER_SINK, 1500, None) };
        }
    }

    pub(super) fn showing_notice(&self) -> bool {
        self.view.flash.as_ref().is_some_and(|f| matches!(f.icon, FlashIcon::Notice { .. }))
    }

    pub(super) fn end_notice_press(&mut self) {
        if self.showing_notice() && self.press_point.take().is_some() {
            self.view.interaction.pressed = None;
            unsafe {
                if GetCapture() == self.hwnd { let _ = ReleaseCapture(); }
            }
        }
    }

    pub(super) fn clear_flash(&mut self) {
        self.end_notice_press();
        self.kill_timer(TIMER_FLASH);
        self.view.flash = None;
    }
}

pub(super) fn notice_swiped((x, y): (f32, f32), (px, py): (f32, f32)) -> bool {
    (x - px).abs() >= NOTICE_SWIPE || py - y >= NOTICE_SWIPE
}

fn allow_flash(hidden: bool, idle: bool, expanded: bool, hotzone: bool, alerts: bool) -> bool {
    hotzone && alerts && !hidden && !idle && !expanded
}

#[test]
fn notification_swipe_threshold() {
    let start = (90.0, 45.0);
    for end in [(54.0, 45.0), (126.0, 45.0), (90.0, 9.0)] {
        assert!(notice_swiped(end, start));
    }
    assert!(!notice_swiped((92.0, 44.0), start));
    assert!(!notice_swiped((90.0, 90.0), start));
}

#[test]
fn automatic_notifications_respect_hotzone_and_focus() {
    assert!(allow_flash(false, false, false, true, true));
    assert!(!allow_flash(false, false, false, false, true));
    assert!(!allow_flash(false, false, false, true, false));
    assert!(!allow_flash(true, false, false, true, true));
    assert!(!allow_flash(false, true, false, true, true));
    assert!(!allow_flash(false, false, true, true, true));
}
