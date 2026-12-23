//! 블루투스 탭: 지금 연결된 기기와 배터리.

use mactatus_core::t;

use crate::gfx::{Align, Font, Rect};
use crate::modules::bluetooth::kind_glyph;

use super::ui::{Target, Ui};
use super::view::{IslandData, Tab, heading, number_font};

const HEADER_HEIGHT: f32 = 28.0;
const GLYPH: char = '\u{E702}';
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_BATTERY: char = '\u{E83F}';
const GLYPH_BATTERY_LOW: char = '\u{E855}';
const ROW_HEIGHT: f32 = 40.0;

pub fn paint(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let Some(module) = data.modules.bluetooth.as_ref() else { return 0.0 };
    let palette = *ui.palette;
    let right = ui.text_button(x + width, y, Target::Action(Tab::Bluetooth, 0), GLYPH_SETTINGS, t!("블루투스 설정"));
    heading(ui, t!("블루투스"), None, x, y, right - x - 8.0, HEADER_HEIGHT);
    let mut cy = y + HEADER_HEIGHT + 8.0;
    if module.devices.is_empty() {
        cy += ui.empty_state(GLYPH, t!("연결된 블루투스 기기가 없어요"), t!("이어폰·스피커·키보드 같은 기기를 연결하면 여기에 보여요."), x, cy, width);
        return cy - y;
    }
    let name_font = Font::text(13.0);
    let status_font = Font::text(12.0);
    for device in &module.devices {
        ui.glyph(kind_glyph(device.kind), Rect::new(x + 2.0, cy, 28.0, ROW_HEIGHT), 18.0, palette.text);
        let mut trailing = x + width - 4.0;
        match device.battery {
            Some(battery) => {
                let text = format!("{battery}%");
                let text_width = ui.text_width(&text, number_font(12.0));
                ui.text(&text, Rect::new(trailing - text_width, cy, text_width + 1.0, ROW_HEIGHT), number_font(12.0), palette.secondary, Align::End);
                trailing -= text_width + 6.0;
                let low = battery <= 20;
                let (glyph, color) = if low { (GLYPH_BATTERY_LOW, palette.critical) } else { (GLYPH_BATTERY, palette.secondary) };
                ui.glyph(glyph, Rect::new(trailing - 14.0, cy, 14.0, ROW_HEIGHT), 14.0, color);
                trailing -= 14.0 + 10.0;
            }
            None => {
                let connected = t!("연결됨");
                let text_width = ui.text_width(connected, status_font);
                ui.text(connected, Rect::new(trailing - text_width, cy, text_width + 1.0, ROW_HEIGHT), status_font, palette.success, Align::End);
                trailing -= text_width + 10.0;
            }
        }
        let left = x + 2.0 + 28.0 + 10.0;
        ui.text(&device.name, Rect::new(left, cy, (trailing - left).max(0.0), ROW_HEIGHT), name_font, palette.text, Align::Start);
        cy += ROW_HEIGHT + 2.0;
    }
    cy - y
}
