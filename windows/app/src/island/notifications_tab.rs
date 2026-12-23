//! 알림 탭: 알림 센터에 있는 다른 앱의 Windows 알림(새것부터). 누르면 그 앱을 열고, ✕로 알림 센터에서도 지운다.

use mactatus_core::t;

use crate::gfx::{Align, Font, Rect};

use super::ui::{Target, Ui};
use super::view::{IslandData, Tab, ago, heading};

const GLYPH: char = '\u{EA8F}';
const GLYPH_CLEAR: char = '\u{E894}';
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_CLOSE: char = '\u{E711}';

const HEADER_HEIGHT: f32 = 28.0;
const ICON: f32 = 24.0;

pub fn paint(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let Some(module) = data.modules.notifications.as_ref() else { return 0.0 };
    let palette = *ui.palette;
    let mut right = x + width;
    if !module.notices.is_empty() {
        right = ui.text_button(right, y, Target::Action(Tab::Notifications, 0), GLYPH_CLEAR, t!("모두 지우기")) - 4.0;
    }
    right = ui.text_button(right, y, Target::Action(Tab::Notifications, 1), GLYPH_SETTINGS, t!("알림 설정"));
    let count = module.notices.len();
    let detail = match (count == 0, module.realtime, module.quiet_mode) {
        (true, true, _) => Some(t!("실시간 · 배너 숨김 지원").to_owned()),
        (false, true, _) => Some(t!("{count}개 · 실시간", count)),
        (true, false, true) => Some(t!("배너 숨김 모드").to_owned()),
        (false, false, true) => Some(t!("{count}개 · 배너 숨김", count)),
        (true, false, false) => None,
        (false, false, false) => Some(t!("{count}개" @ "알림 수", count)),
    };
    heading(ui, t!("알림"), detail.as_deref(), x, y, right - x - 8.0, HEADER_HEIGHT);
    let mut cy = y + HEADER_HEIGHT + 8.0;

    if module.unavailable {
        cy += ui.empty_state(GLYPH, t!("알림을 읽을 수 없어요"), t!("설정 → 개인 정보 및 보안 → 알림에서 앱의 알림 접근을 허용해 주세요."), x, cy, width);
        let label = t!("설정 열기");
        let button = (ui.text_width(label, Font::text(14.0)).ceil() + 24.0).max(120.0);
        ui.standard_button(Rect::new(x + (width - button) / 2.0, cy - 12.0, button, 32.0), Target::Action(Tab::Notifications, 2), label);
        return cy + 24.0 - y;
    }
    if module.notices.is_empty() {
        let hint = if module.realtime || module.quiet_mode {
            t!("Windows 방해 금지나 앱별 배너를 꺼도 알림이 오면 아일랜드에 보여요.")
        } else {
            t!("다른 앱의 Windows 알림이 오면 여기에도 보여요.")
        };
        cy += ui.empty_state(GLYPH, t!("알림이 없어요"), hint, x, cy, width);
        return cy - y;
    }

    let small = Font::text(11.5);
    let title_font = Font::semibold(13.0);
    let body_font = Font::text(12.0);
    for (index, notice) in module.notices.iter().enumerate() {
        let index = index as u16;
        let has_body = !notice.body.is_empty();
        let height = if has_body { 62.0 } else { 46.0 };
        let rect = Rect::new(x - 4.0, cy, width + 8.0, height);
        let name = format!("{}: {} {}", notice.app, notice.title, notice.body);
        let (state, alpha) = ui.notice_row(rect, index, notice.id, name.trim());
        let icon = Rect::new(x + 4.0, cy + 9.0, ICON, ICON);
        match &notice.logo {
            Some(logo) => ui.image(logo, icon, 4.0),
            None => ui.glyph(GLYPH, icon, 16.0, palette.secondary),
        }
        let left = x + 4.0 + ICON + 12.0;
        let text_width = x + width - left - 36.0;
        let when = ago(notice.time, data.now);
        let when_width = ui.text_width(&when, small);
        ui.text(&when, Rect::new(x + width - when_width - 8.0, cy + 6.0, when_width + 1.0, 16.0), small, palette.tertiary, Align::End);
        ui.text(&notice.app, Rect::new(left, cy + 6.0, (text_width - when_width - 8.0).max(0.0), 16.0), small, palette.secondary, Align::Start);
        let title = if notice.title.is_empty() { notice.app.as_str() } else { notice.title.as_str() };
        ui.text(title, Rect::new(left, cy + 22.0, text_width, 18.0), title_font, palette.text, Align::Start);
        if has_body {
            ui.text(&notice.body, Rect::new(left, cy + 40.0, text_width, 16.0), body_font, palette.secondary, Align::Start);
        }
        // 마우스를 올리면 오른쪽 위에 지우기
        if state.hovered || alpha > 0.0 {
            let opacity = ui.opacity();
            ui.set_opacity(opacity * alpha);
            let close = Rect::new(x + width - 30.0, cy + 18.0, 26.0, 26.0);
            if state.hovered {
                ui.icon_button(close, Target::ItemAction(Tab::Notifications, index, 0), GLYPH_CLOSE, 10.0, t!("알림 지우기"));
            } else {
                ui.glyph(GLYPH_CLOSE, close, 10.0, palette.text);
            }
            ui.set_opacity(opacity);
        }
        cy += height + 2.0;
    }
    cy - y
}
