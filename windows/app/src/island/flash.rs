//! 일시 알림: 띄울 수 있는지 보고, 띄우고, 밀거나 눌러 닫는다. 앞으로 나오고 돌아가는 일은 front.rs가 한다.

use std::time::{Duration, Instant};

use mactatus_core::island::front;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
use windows::Win32::UI::WindowsAndMessaging::SetTimer;

use crate::gfx::Gfx;
use crate::theme;

use super::front::Call;
use super::{Command, Flash, FlashIcon, Island, IslandData, TIMER_FLASH, TIMER_HOVER, Tab};

const NOTICE_SWIPE: f32 = 36.0;

/// 다른 알림에 밀려 기다리는 카드와 더 보여줄 시간.
pub(super) struct Waiting {
    flash: Flash,
    left: Duration,
}

impl Island {
    /// 잠깐 보여주는 알림. 다른 창 뒤에 있으면 그동안 앞으로 나온다.
    /// 지금은 띄울 수 없으면(전체 화면·잠김·이미 펼침·자동 알림 끔) 버리고 false를 돌려준다.
    pub fn flash(&mut self, gfx: &Gfx, data: &IslandData, mut flash: Flash) -> bool {
        self.evaluate_full_screen(gfx, data);
        if !self.may_appear(data) {
            return false;
        }
        if !data.settings.island_preview { flash.hide_preview(); }
        // 교체 전 알림을 누르고 있던 손을 떼도 새 알림이 열리지 않는다.
        self.end_notice_press();
        self.press_point = None;
        // 들어가던 알림은 이미 다 보여준 것이다
        if self.leaving() { self.clear_flash(); }
        let left = self.flash_until.saturating_duration_since(Instant::now());
        let previous = self.view.flash.take().map(|flash| Waiting { flash, left });
        if let Some(previous) = &previous {
            flash.combine(&previous.flash);
        }
        self.waiting = next_waiting(self.waiting.take(), previous, &flash);
        let duration = if flash.tab.is_some() { front::card_ms(flash.duration_ms, theme::message_seconds()) } else { flash.duration_ms };
        self.show_flash(gfx, data, flash, duration.max(500));
        true
    }

    /// 사용자가 부르지 않아도 앞으로 나와도 되는지.
    pub(super) fn may_appear(&self, data: &IslandData) -> bool {
        allow_flash(self.hidden, self.idle, self.view.expanded, self.options.hotzone, data.settings.island_alerts)
    }

    fn show_flash(&mut self, gfx: &Gfx, data: &IslandData, flash: Flash, duration: u32) {
        self.kill_timer(TIMER_HOVER);
        // 바뀐 내용을 보여주던 중이었으면 알림이 끝날 때 함께 들어간다
        if matches!(self.call, Some(Call::Change { .. })) { self.call = None; }
        self.view.flash = Some(flash);
        self.painted_key = None;
        self.flash_until = Instant::now() + Duration::from_millis(u64::from(duration));
        unsafe { SetTimer(self.hwnd, TIMER_FLASH, duration, None) };
        self.remember_pointer();
        self.come_forward(gfx, data);
        self.sync_hook();
        self.data_changed(gfx, data);
    }

    /// 알림이 끝남: 밀려 있던 카드가 있으면 이어서 보여주고, 휠로 부른 요약이 있으면 그것을, 없으면 돌아간다.
    pub(super) fn end_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        if let Some(Waiting { flash, left }) = self.waiting.take() {
            self.end_notice_press();
            self.show_flash(gfx, data, flash, front::resume_ms(left));
        } else if self.call == Some(Call::Wheel) {
            self.clear_flash();
            self.painted_key = None;
            self.data_changed(gfx, data);
            self.restart_sink();
            self.commands.push(Command::VisibilityChanged);
        } else {
            self.go_back(gfx, data);
        }
    }

    pub(super) fn click_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        let notice = self.view.flash.as_ref().and_then(|flash| match &flash.icon {
            FlashIcon::Notice { id, app_id, .. } => {
                let app_name = flash.detail.clone().unwrap_or_default();
                (!app_id.is_empty() || !app_name.is_empty()).then(|| (*id, app_id.clone(), app_name))
            }
            _ => None,
        });
        self.dismiss_flash(gfx, data);
        if let Some((id, app_id, app_name)) = notice {
            self.commands.push(Command::OpenNotification { id, app_id, app_name });
        }
    }

    /// 사용자가 밀거나 눌러서 닫음.
    pub(super) fn dismiss_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_HOVER);
        self.view.interaction.pointer = None;
        self.end_flash(gfx, data);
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

/// `new`에 밀린 카드 가운데 나중에 이어 보여줄 하나. Caps Lock 같은 상태 표시와 같은 종류의 새 알림에 밀린 것은 다시 보여주지 않는다.
/// 한도 알림은 한도마다 한 번만 오므로 다른 카드보다 먼저 지킨다.
fn next_waiting(waiting: Option<Waiting>, previous: Option<Waiting>, new: &Flash) -> Option<Waiting> {
    let unseen = |card: &Waiting| card.flash.tab.is_some() && card.flash.tab != new.tab;
    match (waiting.filter(unseen), previous.filter(unseen)) {
        (Some(waiting), Some(previous)) => Some(if waiting.flash.tab == Some(Tab::Usage) { waiting } else { previous }),
        (waiting, previous) => previous.or(waiting),
    }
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

#[test]
fn an_interrupted_card_comes_back() {
    let flash = |tab| Flash { tab, ..Flash::usage(true, String::new()) };
    let card = |tab, seconds| Some(Waiting { flash: flash(Some(tab)), left: Duration::from_secs(seconds) });
    let next = |waiting, previous, new| next_waiting(waiting, previous, &flash(new)).map(|card| (card.flash.tab.unwrap(), card.left.as_secs()));
    let status = || Some(Waiting { flash: flash(None), left: Duration::from_secs(1) });

    assert_eq!(next(None, card(Tab::Usage, 4), None), Some((Tab::Usage, 4)), "Caps Lock에 밀린 한도 알림");
    assert_eq!(next(None, status(), Some(Tab::Usage)), None, "상태 표시는 다시 보여주지 않음");
    assert_eq!(next(None, card(Tab::Notifications, 3), Some(Tab::Notifications)), None, "같은 종류는 새 것이 대신함");
    assert_eq!(next(card(Tab::Downloads, 2), status(), None), Some((Tab::Downloads, 2)), "기다리던 것은 그대로");
    assert_eq!(next(card(Tab::Downloads, 2), card(Tab::Bluetooth, 3), Some(Tab::Usage)), Some((Tab::Bluetooth, 3)), "나중 것을 남김");
    assert_eq!(next(card(Tab::Usage, 5), card(Tab::Notifications, 3), Some(Tab::Bluetooth)), Some((Tab::Usage, 5)), "한도 알림이 먼저");
    assert_eq!(next(card(Tab::Usage, 5), None, Some(Tab::Usage)), None, "새 한도 알림이 대신함");
}
