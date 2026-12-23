//! 파일을 다루는 탭: 다운로드(받는 중 + 최근 파일) · 파일 트레이(담은 파일 칸).
//! 항목을 누르면 열고, 끌면 파일로 꺼내고, 오른쪽 클릭하면 메뉴(모듈이 채운다).

use mactatus_core::metrics::format;
use mactatus_core::t;

use crate::gfx::{Align, Font, Rect};
use crate::modules::icons::Look;

use super::ui::{Target, Ui};
use super::view::{IslandData, Tab, ago, heading};

const HEADER_HEIGHT: f32 = 28.0;
const GLYPH_DOWNLOAD: char = '\u{E896}';
const GLYPH_FOLDER: char = '\u{E8B7}';
const GLYPH_DOCUMENT: char = '\u{E8A5}';
const GLYPH_DELETE: char = '\u{E74D}';
const GLYPH_TRAY: char = '\u{E7B8}';

const ROW_HEIGHT: f32 = 46.0;
const ICON: f32 = 28.0;

/// 다운로드 탭.
pub fn downloads(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let Some(module) = data.modules.downloads.as_ref() else { return 0.0 };
    let palette = *ui.palette;
    let right = ui.text_button(x + width, y, Target::Action(Tab::Downloads, 0), GLYPH_FOLDER, t!("폴더 열기"));
    heading(ui, t!("다운로드"), None, x, y, right - x - 8.0, HEADER_HEIGHT);
    let mut cy = y + HEADER_HEIGHT + 8.0;
    if module.active.is_empty() && module.recent.is_empty() {
        cy += ui.empty_state(GLYPH_DOWNLOAD, t!("받는 중인 파일이 없어요"), t!("브라우저에서 파일을 받으면 여기에 보여요."), x, cy, width);
        return cy - y;
    }

    let name_font = Font::text(13.0);
    let detail_font = Font::text(11.5);
    // 받는 중(누를 수 없다: 아직 파일이 아니다)
    for item in &module.active {
        let icon = Rect::new(x + 4.0, cy + (ROW_HEIGHT - ICON) / 2.0, ICON, ICON);
        ui.fill_rounded(icon, 6.0, palette.track);
        ui.glyph(GLYPH_DOWNLOAD, icon, 14.0, palette.text);
        let left = icon.right() + 10.0;
        let text_width = x + width - left - 4.0;
        ui.text(item.name.as_deref().unwrap_or(t!("이름을 정하는 중")), Rect::new(left, cy + 5.0, text_width, 18.0), name_font, palette.text, Align::Start);
        let detail = match item.bytes_per_second.filter(|rate| *rate > 0.0) {
            Some(rate) => t!("받는 중 · {size} · {rate}", size = format::storage(item.bytes), rate = format::rate(rate)),
            None => t!("받는 중 · {size}", size = format::storage(item.bytes)),
        };
        ui.text(&detail, Rect::new(left, cy + 24.0, text_width, 16.0), detail_font, palette.secondary, Align::Start);
        cy += ROW_HEIGHT + 2.0;
    }

    if !module.recent.is_empty() {
        if !module.active.is_empty() {
            cy += 6.0;
        }
        ui.text(t!("최근 파일"), Rect::new(x, cy, width, 18.0), Font::text(12.0), palette.secondary, Align::Start);
        cy += 22.0;
        for (index, file) in module.recent.iter().enumerate() {
            let index = index as u16;
            let rect = Rect::new(x - 6.0, cy, width + 12.0, ROW_HEIGHT);
            let detail = format!("{} · {}", ago(file.time, data.now), format::storage(file.size));
            let state = ui.row(rect, Target::Item(Tab::Downloads, index), &format!("{}, {detail}", file.name));
            let icon = Rect::new(x + 4.0, cy + (ROW_HEIGHT - ICON) / 2.0, ICON, ICON);
            match data.modules.icon(&file.path, Look::Icon) {
                Some(image) => ui.image(image, icon, 0.0),
                None => ui.glyph(GLYPH_DOCUMENT, icon, 18.0, palette.secondary),
            }
            let left = icon.right() + 10.0;
            let text_width = x + width - left - (if state.hovered { 36.0 } else { 4.0 });
            ui.text(&file.name, Rect::new(left, cy + 5.0, text_width, 18.0), name_font, palette.text, Align::Start);
            ui.text(&detail, Rect::new(left, cy + 24.0, text_width, 16.0), detail_font, palette.secondary, Align::Start);
            if state.hovered {
                let reveal = Rect::new(x + width - 30.0, cy + (ROW_HEIGHT - 28.0) / 2.0, 28.0, 28.0);
                ui.icon_button(reveal, Target::ItemAction(Tab::Downloads, index, 0), GLYPH_FOLDER, 13.0, t!("폴더에서 보기"));
            }
            cy += ROW_HEIGHT + 2.0;
        }
    }
    cy - y
}

/// 파일 트레이에 담은 항목.
pub fn tray(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let Some(module) = data.modules.tray.as_ref() else { return 0.0 };
    let palette = *ui.palette;
    let mut right = x + width;
    if !module.items.is_empty() {
        right = ui.text_button(right, y, Target::Action(Tab::FileTray, 0), GLYPH_DELETE, t!("모두 비우기"));
    }
    let count = (!module.items.is_empty()).then(|| t!("{count}개", count = module.items.len()));
    heading(ui, t!("파일 트레이"), count.as_deref(), x, y, right - x - 8.0, HEADER_HEIGHT);
    let mut cy = y + HEADER_HEIGHT + 8.0;
    if module.items.is_empty() {
        cy += ui.empty_state(GLYPH_TRAY, t!("파일을 여기로 끌어 놓으세요"), t!("잠깐 담아 두었다가 끌어서 다른 앱이나 폴더로 꺼낼 수 있어요."), x, cy, width);
        return cy - y;
    }
    const TILE: f32 = 88.0;
    const TILE_ICON: f32 = 48.0;
    let name_font = Font::text(11.5);
    let name_height = ui.line_height(name_font);
    let columns = (((width + 8.0) / (TILE + 8.0)).floor() as usize).max(1);
    let gap = if columns > 1 { (width - TILE * columns as f32) / (columns - 1) as f32 } else { 0.0 };
    let tile_height = 8.0 + TILE_ICON + 6.0 + name_height + 8.0;
    for (index, item) in module.items.iter().enumerate() {
        let (row, col) = (index / columns, index % columns);
        let tile = Rect::new(x + col as f32 * (TILE + gap), cy + row as f32 * (tile_height + 4.0), TILE, tile_height);
        let name = item.name();
        ui.row(tile, Target::Item(Tab::FileTray, index as u16), name);
        let icon = Rect::new(tile.center_x() - TILE_ICON / 2.0, tile.y + 8.0, TILE_ICON, TILE_ICON);
        match data.modules.icon(&item.path, Look::Icon) {
            Some(image) => ui.image(image, icon, 0.0),
            None => ui.glyph(GLYPH_DOCUMENT, icon, 28.0, palette.secondary),
        }
        ui.text(name, Rect::new(tile.x + 4.0, icon.bottom() + 6.0, tile.w - 8.0, name_height), name_font, palette.text, Align::Center);
    }
    let rows = module.items.len().div_ceil(columns);
    cy += rows as f32 * (tile_height + 4.0);
    cy - y
}
