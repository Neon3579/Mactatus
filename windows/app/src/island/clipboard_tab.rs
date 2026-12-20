//! 클립보드 탭: 검색 칸 · 고정하지 않은 기록 지우기 · 기록(고정한 것이 위). 누르면 다시 복사한다.

use mactatus_core::island::clipboard::{ClipboardKind, filtered};

use crate::gfx::{Align, Font, Rect};
use crate::modules::clipboard::VISIBLE_ROWS;
use crate::modules::icons::Look;

use super::ui::{Target, Ui};
use super::view::{IslandData, Tab, ago, heading};

const HEADER_HEIGHT: f32 = 30.0;
const GLYPH: char = '\u{E77F}';
const GLYPH_CLEAR: char = '\u{E894}';
const GLYPH_SEARCH: char = '\u{E721}';
const GLYPH_PIN: char = '\u{E718}';
const GLYPH_DOCUMENT: char = '\u{E8A5}';
const ROW_HEIGHT: f32 = 46.0;
const SEARCH_WIDTH: f32 = 180.0;

pub fn paint(ui: &mut Ui, data: &IslandData, (search, composing, filter, preview): (&str, &str, u8, Option<&str>), x: f32, y: f32, width: f32) -> f32 {
    let module = data.modules.clipboard.as_ref();
    let shots = data.modules.screenshots.as_ref();
    let grid = data.settings.clipboard_grid;
    let palette = *ui.palette;

    // 머리: 제목 · 검색 칸 · 지우기
    let mut right = x + width;
    let toggle = Rect::new(right - 32.0, y, 32.0, HEADER_HEIGHT);
    ui.icon_button(toggle, Target::Action(Tab::Clipboard, 1), if grid { '\u{E8FD}' } else { '\u{E80A}' }, 15.0,
        if grid { "목록으로 보기" } else { "카드로 보기" });
    right -= 36.0;
    if shots.is_some() {
        ui.icon_button(Rect::new(right - 32.0, y, 32.0, HEADER_HEIGHT), Target::Action(Tab::Screenshots, 0), '\u{E8B7}', 15.0, "스크린샷 폴더");
        right -= 36.0;
    }
    if module.is_some_and(|m| m.items.iter().any(|item| !item.is_pinned)) {
        let clear = Rect::new(right - 32.0, y, 32.0, HEADER_HEIGHT);
        ui.icon_button(clear, Target::Action(Tab::Clipboard, 0), GLYPH_CLEAR, 14.0, "고정하지 않은 기록 지우기");
        right = clear.x - 4.0;
    }
    let field = Rect::new(right - SEARCH_WIDTH, y, SEARCH_WIDTH, HEADER_HEIGHT);
    let focused = ui.has_focus(Target::Search);
    let state = ui.hit(field, Target::Search, "클립보드 기록 검색", true);
    ui.fill_rounded(field, 4.0, if state.hovered || focused { palette.button_hover } else { palette.button });
    ui.stroke_rounded(field, 4.0, palette.button_stroke, 1.0);
    if focused {
        // 글자를 받는 중: 아래쪽에 강조 선(Fluent 입력 칸)
        ui.fill_rounded(Rect::new(field.x + 1.0, field.bottom() - 2.0, field.w - 2.0, 2.0), 1.0, palette.focus);
    }
    let font = Font::text(12.5);
    ui.glyph(GLYPH_SEARCH, Rect::new(field.x + 8.0, field.y, 14.0, field.h), 12.0, palette.secondary);
    let text_rect = Rect::new(field.x + 28.0, field.y, field.w - 36.0, field.h);
    let shown = format!("{search}{composing}");
    if shown.is_empty() {
        ui.text("검색", text_rect, font, palette.tertiary, Align::Start);
    } else {
        ui.text(&shown, text_rect, font, palette.text, Align::Start);
    }
    let typed = if shown.is_empty() { 0.0 } else { ui.text_width(&shown, font).min(text_rect.w) };
    if !composing.is_empty() {
        // 조합 중인 글자에는 밑줄
        let start = text_rect.x + ui.text_width(search, font).min(text_rect.w);
        ui.fill_rounded(Rect::new(start, field.bottom() - 8.0, (text_rect.x + typed - start).max(0.0), 1.0), 0.5, palette.text);
    }
    if focused {
        ui.fill_rounded(Rect::new(text_rect.x + typed, field.y + 8.0, 1.0, field.h - 16.0), 0.5, palette.text);
    }
    heading(ui, "클립보드", None, x, y, field.x - x - 8.0, HEADER_HEIGHT);
    let mut cy = y + HEADER_HEIGHT + 8.0;

    let mut fx = x;
    for (i, label) in ["전체", "이미지", "스크린샷", "텍스트", "링크", "파일", "고정"].into_iter().enumerate() {
        let selected = filter == i as u8;
        let r = Rect::new(fx, cy, ui.text_width(label, font) + 20.0, 26.0);
        ui.subtle_button(r, Target::Action(Tab::Clipboard, 10 + i as u8), label, selected);
        ui.text(label, r, font, if selected { palette.text } else { palette.secondary }, Align::Center);
        if selected {
            ui.fill_rounded(Rect::new(fx + 10.0, r.bottom() - 2.0, r.w - 20.0, 2.0), 1.0, palette.focus);
        }
        fx = r.right() + 4.0;
    }
    cy += 36.0;
    let mut entries = Vec::new();
    if let Some(m) = module {
        for item in filtered(&m.items, search) {
            let Some(index) = m.index_of(item.id) else { continue };
            let text = item.text.as_deref().unwrap_or_default().trim();
            let kind = match item.kind {
                ClipboardKind::Image => "이미지",
                ClipboardKind::Files => "파일",
                ClipboardKind::Text if text.starts_with("https://") || text.starts_with("http://") => "링크",
                ClipboardKind::Text => "텍스트",
            };
            let image = match item.kind {
                ClipboardKind::Image => item.image_name.as_deref().and_then(|name| m.thumbnail(name)),
                ClipboardKind::Files => item.paths.as_ref().and_then(|p| p.first()).and_then(|path| data.modules.icon(path, Look::Icon)),
                ClipboardKind::Text => None,
            };
            let summary = if item.kind == ClipboardKind::Text { text.chars().take(300).collect() } else { item.summary() };
            entries.push(Entry { target: Target::Item(Tab::Clipboard, index as u16), kind, image, summary, pinned: item.is_pinned, date: item.date });
        }
    }
    if let Some(s) = shots {
        for (index, file) in s.recent.iter().enumerate() {
            if !file.name.to_lowercase().contains(&search.trim().to_lowercase()) && !"스크린샷".contains(search.trim()) { continue; }
            let duplicate = s.hashes.iter().find(|(p, _)| p == &file.path).and_then(|(_, hash)| {
                let m = module?;
                entries.iter_mut().find(|entry| {
                    let Target::Item(Tab::Clipboard, i) = entry.target else { return false };
                    m.items[i as usize].image_hash.as_ref() == Some(hash) && entry.date.abs_diff(file.time) < 10_000
                })
            });
            if let Some(entry) = duplicate {
                entry.kind = "스크린샷";
                entry.summary = file.name.clone();
                continue;
            }
            entries.push(Entry {
                target: Target::Item(Tab::Screenshots, index as u16), kind: "스크린샷", date: file.time,
                summary: file.name.clone(), image: data.modules.icon(&file.path, Look::Thumbnail), pinned: false,
            });
        }
    }
    entries.retain(|e| match filter {
        1 => matches!(e.kind, "이미지" | "스크린샷"),
        2 => e.kind == "스크린샷",
        3 => e.kind == "텍스트",
        4 => e.kind == "링크",
        5 => e.kind == "파일",
        6 => e.pinned,
        _ => true,
    });
    entries.sort_by_key(|e| (!e.pinned, std::cmp::Reverse(e.date)));
    if entries.is_empty() {
        return cy - y + ui.empty_state(GLYPH, "표시할 항목이 없어요", "다른 분류를 선택하거나 검색어를 바꿔 보세요.", x, cy, width);
    }
    if let Some(key) = preview
        && let Some(entry) = entries.iter().find(|e| preview_key(data, e.target).as_deref() == Some(key))
    {
        ui.text_button(x + width, cy, Target::Action(Tab::Clipboard, 2), '\u{E711}', "닫기");
        ui.text(entry.kind, Rect::new(x, cy, width - 90.0, 28.0), font, palette.secondary, Align::Start);
        let r = Rect::new(x, cy + 34.0, width, 230.0);
        ui.row(r, entry.target, "복사");
        if let Some(image) = entry.image {
            let scale = (r.w / image.width as f32).min(r.h / image.height as f32);
            let (w, h) = (image.width as f32 * scale, image.height as f32 * scale);
            ui.image(image, Rect::new(r.center_x() - w / 2.0, r.center_y() - h / 2.0, w, h), 6.0);
        } else {
            ui.limited_text(&entry.summary, r, Font::text(15.0), palette.text);
        }
        return r.bottom() - y;
    }

    let gap = 8.0;
    let cols = if grid { 3 } else { 1 };
    let w = (width - gap * (cols - 1) as f32) / cols as f32;
    let h = if grid { 124.0 } else { ROW_HEIGHT };
    let count = entries.len().min(VISIBLE_ROWS);
    for (i, e) in entries.iter().take(count).enumerate() {
        let r = Rect::new(x + (i % cols) as f32 * (w + gap), cy + (i / cols) as f32 * (h + gap), w, h);
        let when = ago(e.date, data.now);
        let name = format!("{} {} {when}", e.kind, e.summary);
        ui.fill_rounded(r, 9.0, palette.card);
        ui.stroke_rounded(r, 9.0, palette.card_stroke, 1.0);
        ui.row(r, e.target, &name);
        let icon = if grid { Rect::new(r.x + 5.0, r.y + 5.0, w - 10.0, h - 36.0) }
            else { Rect::new(r.x + 7.0, r.y + 5.0, 50.0, 36.0) };
        if let Some(image) = e.image.filter(|_| e.kind != "파일" || !grid) {
            ui.image(image, icon, 6.0);
        } else if grid && matches!(e.kind, "텍스트" | "링크") {
            ui.limited_text(&e.summary, Rect::new(r.x + 12.0, r.y + 10.0, w - 24.0, 78.0), Font::text(13.0), palette.text);
        } else {
            let glyph = match e.kind { "스크린샷" | "이미지" => '\u{EB9F}', "링크" => '\u{E71B}', _ => GLYPH_DOCUMENT };
            let frame = if grid { Rect::new(r.center_x() - 18.0, r.y + 13.0, 36.0, 36.0) } else { icon };
            if let Some(image) = e.image { ui.image(image, frame, 3.0); }
            else { ui.glyph(glyph, frame, 22.0, palette.secondary); }
            if grid {
                ui.text(&e.summary, Rect::new(r.x + 8.0, r.y + 54.0, w - 16.0, 26.0), font, palette.text, Align::Center);
            }
        }
        let left = if grid { r.x + 10.0 } else { r.x + 67.0 };
        if !grid {
            ui.text(&e.summary, Rect::new(left, r.y + 2.0, w - 84.0, 22.0), font, palette.text, Align::Start);
        }
        let foot = Rect::new(left, r.bottom() - if grid { 28.0 } else { 23.0 }, r.right() - left - 10.0, 20.0);
        if e.pinned { ui.glyph(GLYPH_PIN, Rect { w: 14.0, ..foot }, 11.0, palette.focus); }
        ui.text(e.kind, Rect { x: left + if e.pinned { 18.0 } else { 0.0 }, w: 76.0, ..foot }, Font::semibold(11.5), palette.secondary, Align::Start);
        ui.text(&when, foot, Font::text(11.5), palette.tertiary, Align::End);
    }
    cy += count.div_ceil(cols) as f32 * (h + gap);
    cy - y
}

struct Entry<'a> {
    target: Target,
    kind: &'static str,
    image: Option<&'a crate::image::Image>,
    summary: String,
    pinned: bool,
    date: i64,
}

pub fn preview_key(data: &IslandData, target: Target) -> Option<String> {
    match target {
        Target::Item(Tab::Clipboard, i) => Some(format!("{:?}", data.modules.clipboard.as_ref()?.items.get(i as usize)?.id)),
        Target::Item(Tab::Screenshots, i) => Some(data.modules.screenshots.as_ref()?.path(i)?.to_owned()),
        _ => None,
    }
}

#[test]
fn combined_tab_keeps_both_sources_independent() {
    use super::ui::{Interaction, Palette};
    use crate::modules::Modules;
    let mut modules = Modules::sample(100_000_000);
    let gfx = crate::gfx::Gfx::new().unwrap();
    let usage = Default::default();
    let history = Default::default();
    let settings = mactatus_core::settings::Settings::default();
    let items = |modules: &Modules, filter, search: &str| {
        let data = IslandData { usage: &usage, settings: &settings, snapshot: None, history: &history, modules, now: 100_000_000 };
        assert!(!data.tabs().contains(&Tab::Screenshots));
        assert_eq!(data.tabs().contains(&Tab::Clipboard), modules.clipboard.is_some() || modules.screenshots.is_some());
        let state = Interaction::default();
        let mut ui = Ui::measuring(&gfx, &Palette::DARK, &state);
        paint(&mut ui, &data, (search, "", filter, None), 0.0, 0.0, 568.0);
        ui.hits.iter().filter(|h| matches!(h.target, Target::Item(..))).count()
    };
    assert_eq!(items(&modules, 0, ""), 10);
    assert_eq!(items(&modules, 1, ""), 7);
    assert_eq!(items(&modules, 2, ""), 6);
    assert_eq!(items(&modules, 0, "cargo"), 1);
    assert_eq!(items(&modules, 6, ""), 1);
    let shots = modules.screenshots.as_mut().unwrap();
    shots.recent[0].time = 100_000_000 - 40 * 60_000;
    shots.remember_hash(shots.recent[0].path.clone(), Some("00".into()));
    assert_eq!(items(&modules, 1, ""), 6);
    let clipboard = modules.clipboard.take();
    assert_eq!(items(&modules, 0, ""), 6);
    modules.screenshots = None;
    assert_eq!(items(&modules, 0, ""), 0);
    modules.clipboard = clipboard;
    assert_eq!(items(&modules, 0, ""), 4);
}
