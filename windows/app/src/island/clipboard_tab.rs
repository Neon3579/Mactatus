//! 클립보드 탭: 검색 칸 · 고정하지 않은 기록 지우기(한 번 묻는다) · 기록(고정한 것이 위). 누르면 다시 복사한다.

use mactatus_core::island::clipboard::ClipboardKind;
use mactatus_core::island::clipboard_list::{self, Kind, Row, Screenshot};
use mactatus_core::t;
use mactatus_core::uuid::Uuid;

use crate::gfx::{Align, Font, Rect};
use crate::modules::clipboard::VISIBLE_ROWS;
use crate::modules::icons::Look;

use super::ui::{GlassStyle, Target, Ui};
use super::view::{IslandData, Tab, ago, heading};

const HEADER_HEIGHT: f32 = 30.0;
const GLYPH: char = '\u{E77F}';
const GLYPH_CLEAR: char = '\u{E894}';
const GLYPH_SEARCH: char = '\u{E721}';
const GLYPH_PIN: char = '\u{E718}';
const GLYPH_DOCUMENT: char = '\u{E8A5}';
const ROW_HEIGHT: f32 = 46.0;
const SEARCH_WIDTH: f32 = 180.0;
/// 지울지 묻는 버튼의 가장 좁은 폭(글자가 길면 넓어진다)
const ANSWER_WIDTH: f32 = 64.0;

/// 고정하지 않은 기록 지우기: 먼저 묻고, 답을 고르면 지우거나 그만둔다.
pub const CLEAR: Target = Target::Action(Tab::Clipboard, 0);
pub const CLEAR_YES: Target = Target::Action(Tab::Clipboard, 3);
pub const CLEAR_NO: Target = Target::Action(Tab::Clipboard, 4);

#[derive(Default)]
pub struct Query<'a> {
    pub search: &'a str,
    pub composing: &'a str,
    pub filter: u8,
    pub preview: Option<&'a Preview>,
    /// 지울지 묻는 중
    pub clearing: bool,
}

pub fn paint(ui: &mut Ui, data: &IslandData, query: Query<'_>, x: f32, y: f32, width: f32) -> f32 {
    let Query { search, composing, filter, preview, clearing } = query;
    let module = data.modules.clipboard.as_ref();
    let shots = data.modules.screenshots.as_ref();
    let grid = data.settings.clipboard_grid;
    let palette = *ui.palette;

    // 머리: 제목 · 검색 칸 · 지우기(지울지 묻는 동안에는 그 자리에 질문)
    let mut right = x + width;
    let toggle = Rect::new(right - 32.0, y, 32.0, HEADER_HEIGHT);
    ui.icon_button(toggle, Target::Action(Tab::Clipboard, 1), if grid { '\u{E8FD}' } else { '\u{E80A}' }, 15.0,
        if grid { t!("목록으로 보기") } else { t!("카드로 보기") });
    right -= 36.0;
    if shots.is_some() {
        ui.icon_button(Rect::new(right - 32.0, y, 32.0, HEADER_HEIGHT), Target::Action(Tab::Screenshots, 0), '\u{E8B7}', 15.0, t!("스크린샷 폴더"));
        right -= 36.0;
    }
    let unpinned = unpinned(data);
    let clear = Rect::new(right - 32.0, y, 32.0, HEADER_HEIGHT);
    if clearing && unpinned > 0 {
        // 지우기 버튼 자리에는 취소가 온다(잇달아 눌러도 지워지지 않게)
        let (accept, cancel) = (t!("지우기"), t!("취소"));
        let answer = |label: &str| (ui.text_width(label, Font::text(14.0)).ceil() + 24.0).max(ANSWER_WIDTH);
        let (yes_width, no_width) = (answer(accept), answer(cancel));
        let no = Rect { x: clear.right() - no_width, w: no_width, ..clear };
        let yes = Rect { x: no.x - 4.0 - yes_width, w: yes_width, ..no };
        ui.standard_button(yes, CLEAR_YES, accept);
        ui.standard_button(no, CLEAR_NO, cancel);
        let question = t!("고정하지 않은 기록 {count}개를 지울까요?", count = unpinned);
        heading(ui, &question, Some(t!("되돌릴 수 없어요.")), x, y, yes.x - x - 8.0, HEADER_HEIGHT);
    } else {
        if unpinned > 0 {
            ui.icon_button(clear, CLEAR, GLYPH_CLEAR, 14.0, t!("고정하지 않은 기록 지우기"));
            right = clear.x - 4.0;
        }
        let field = Rect::new(right - SEARCH_WIDTH, y, SEARCH_WIDTH, HEADER_HEIGHT);
        search_field(ui, field, search, composing);
        heading(ui, t!("클립보드"), None, x, y, field.x - x - 8.0, HEADER_HEIGHT);
    }
    let mut cy = y + HEADER_HEIGHT + 8.0;

    let font = Font::text(12.5);
    let mut fx = x;
    for (i, label) in filters().into_iter().enumerate() {
        let selected = filter == i as u8;
        let r = Rect::new(fx, cy, ui.text_width(label, font) + 20.0, 26.0);
        ui.subtle_button(r, Target::Action(Tab::Clipboard, 10 + i as u8), label, selected);
        ui.text(label, r, font, if selected { palette.text } else { palette.secondary }, Align::Center);
        if selected && palette.glass != GlassStyle::Liquid {
            ui.fill_rounded(Rect::new(fx + 10.0, r.bottom() - 2.0, r.w - 20.0, 2.0), 1.0, palette.focus);
        }
        fx = r.right() + 4.0;
    }
    cy += 36.0;
    let items = module.map_or(&[][..], |m| m.items.as_slice());
    let screenshots = shots.into_iter().flat_map(|s| s.recent.iter().map(|file| Screenshot {
        name: &file.name,
        time: file.time,
        hash: s.hashes.iter().find(|(path, _)| path == &file.path).map(|(_, hash)| hash.as_str()),
    }));
    let entries = clipboard_list::rows(items, screenshots, search, filter);
    if entries.is_empty() {
        let (title, detail) = empty_text(filter != 0 || !search.is_empty(), module.is_some());
        return cy - y + ui.empty_state(GLYPH, title, detail, x, cy, width);
    }
    if let Some(key) = preview
        && let Some(entry) = entries.iter().find(|row| key.matches(data, row))
    {
        ui.text_button(x + width, cy, Target::Action(Tab::Clipboard, 2), '\u{E711}', t!("닫기"));
        ui.text(label(entry.kind), Rect::new(x, cy, width - 90.0, 28.0), font, palette.secondary, Align::Start);
        let r = Rect::new(x, cy + 34.0, width, 230.0);
        ui.row(r, target(entry), t!("복사"));
        if let Some(image) = row_image(data, entry) {
            let scale = (r.w / image.width as f32).min(r.h / image.height as f32);
            let (w, h) = (image.width as f32 * scale, image.height as f32 * scale);
            ui.image(image, Rect::new(r.center_x() - w / 2.0, r.center_y() - h / 2.0, w, h), 6.0);
        } else {
            ui.limited_text(&entry.summary(), r, Font::text(15.0), palette.text);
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
        let summary = e.summary();
        let image = row_image(data, e);
        let name = format!("{} {summary} {when}", label(e.kind));
        ui.fill_rounded(r, 9.0, palette.card);
        ui.stroke_rounded(r, 9.0, palette.card_stroke, 1.0);
        ui.row(r, target(e), &name);
        let icon = if grid { Rect::new(r.x + 5.0, r.y + 5.0, w - 10.0, h - 36.0) }
            else { Rect::new(r.x + 7.0, r.y + 5.0, 50.0, 36.0) };
        if let Some(image) = image.filter(|_| e.kind != Kind::Files || !grid) {
            ui.image(image, icon, 6.0);
        } else if grid && matches!(e.kind, Kind::Text | Kind::Link) {
            ui.limited_text(&summary, Rect::new(r.x + 12.0, r.y + 10.0, w - 24.0, 78.0), Font::text(13.0), palette.text);
        } else {
            let glyph = match e.kind { Kind::Screenshot | Kind::Image => '\u{EB9F}', Kind::Link => '\u{E71B}', _ => GLYPH_DOCUMENT };
            let frame = if grid { Rect::new(r.center_x() - 18.0, r.y + 13.0, 36.0, 36.0) } else { icon };
            if let Some(image) = image { ui.image(image, frame, 3.0); }
            else { ui.glyph(glyph, frame, 22.0, palette.secondary); }
            if grid {
                ui.text(&summary, Rect::new(r.x + 8.0, r.y + 54.0, w - 16.0, 26.0), font, palette.text, Align::Center);
            }
        }
        let left = if grid { r.x + 10.0 } else { r.x + 67.0 };
        if !grid {
            ui.text(&summary, Rect::new(left, r.y + 2.0, w - 84.0, 22.0), font, palette.text, Align::Start);
        }
        let foot = Rect::new(left, r.bottom() - if grid { 28.0 } else { 23.0 }, r.right() - left - 10.0, 20.0);
        if e.pinned { ui.glyph(GLYPH_PIN, Rect { w: 14.0, ..foot }, 11.0, palette.focus); }
        let time = Rect { x: foot.right() - ui.text_width(&when, Font::text(11.5)) - 1.0, ..foot };
        let kind = left + if e.pinned { 18.0 } else { 0.0 };
        ui.text(label(e.kind), Rect { x: kind, w: (time.x - 6.0 - kind).max(0.0), ..foot }, Font::semibold(11.5), palette.secondary, Align::Start);
        ui.text(&when, Rect { w: foot.right() - time.x, ..time }, Font::text(11.5), palette.tertiary, Align::End);
    }
    cy += count.div_ceil(cols) as f32 * (h + gap);
    cy - y
}

/// 보여줄 것이 없을 때의 제목과 설명. 분류나 검색으로 걸러서 없는 것과 기록이 아예 없는 것을 나눈다.
fn empty_text(filtered: bool, clipboard: bool) -> (&'static str, &'static str) {
    if filtered {
        (t!("표시할 항목이 없어요"), t!("다른 분류를 선택하거나 검색어를 바꿔 보세요."))
    } else if clipboard {
        (t!("기록이 없어요"), t!("글이나 그림, 파일을 복사하면 여기에 보여요."))
    } else {
        (t!("스크린샷이 없어요"), t!("스크린샷을 찍으면 여기에 보여요."))
    }
}

/// 고정하지 않은 기록 수(지우기 버튼이 지울 것).
pub fn unpinned(data: &IslandData) -> usize {
    data.modules.clipboard.as_ref().map_or(0, |module| module.items.iter().filter(|item| !item.is_pinned).count())
}

fn search_field(ui: &mut Ui, field: Rect, search: &str, composing: &str) {
    let palette = *ui.palette;
    let focused = ui.has_focus(Target::Search);
    let state = ui.hit(field, Target::Search, t!("클립보드 기록 검색"), true);
    let radius = match palette.glass {
        GlassStyle::Liquid => field.h / 2.0,
        GlassStyle::Frosted => 8.0,
        GlassStyle::None => 4.0,
    };
    ui.fill_rounded(field, radius, if state.hovered || focused { palette.button_hover } else { palette.button });
    if palette.glass == GlassStyle::Liquid {
        ui.glass_edge(field, radius, if focused || state.hovered { 0.95 } else { 0.65 });
    } else {
        ui.stroke_rounded(field, radius, palette.button_stroke, 1.0);
    }
    if focused && palette.glass != GlassStyle::Liquid {
        // 글자를 받는 중: 아래쪽에 강조 선(Fluent 입력 칸)
        ui.fill_rounded(Rect::new(field.x + 1.0, field.bottom() - 2.0, field.w - 2.0, 2.0), 1.0, palette.focus);
    }
    let font = Font::text(12.5);
    ui.glyph(GLYPH_SEARCH, Rect::new(field.x + 8.0, field.y, 14.0, field.h), 12.0, palette.secondary);
    let text_rect = Rect::new(field.x + 28.0, field.y, field.w - 36.0, field.h);
    let shown = format!("{search}{composing}");
    if shown.is_empty() {
        ui.text(t!("검색"), text_rect, font, palette.tertiary, Align::Start);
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
}

/// 거르기 단추(번호 순서대로).
fn filters() -> [&'static str; 7] {
    [t!("전체"), t!("이미지" @ "분류"), t!("스크린샷"), t!("텍스트"), t!("링크" @ "분류"), t!("파일" @ "분류"), t!("고정" @ "분류")]
}

fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => t!("텍스트"),
        Kind::Link => t!("링크" @ "종류"),
        Kind::Files => t!("파일" @ "종류"),
        Kind::Image => t!("이미지" @ "종류"),
        Kind::Screenshot => t!("스크린샷" @ "종류"),
    }
}

fn target(row: &Row) -> Target {
    Target::Item(if row.item.is_some() { Tab::Clipboard } else { Tab::Screenshots }, row.index as u16)
}

fn row_image<'a>(data: &'a IslandData, row: &Row) -> Option<&'a crate::image::Image> {
    let modules = data.modules;
    let Some(item) = row.item else {
        return modules.icon(modules.screenshots.as_ref()?.path(row.index as u16)?, Look::Thumbnail);
    };
    match item.kind {
        ClipboardKind::Image => modules.clipboard.as_ref()?.thumbnail(item.image_name.as_deref()?),
        ClipboardKind::Files => modules.icon(item.paths.as_ref()?.first()?, Look::Icon),
        ClipboardKind::Text => None,
    }
}

pub enum Preview {
    Clipboard(Uuid),
    Screenshot(String),
}

impl Preview {
    fn matches(&self, data: &IslandData, row: &Row) -> bool {
        match (self, row.item) {
            (Self::Clipboard(id), Some(item)) => *id == item.id,
            (Self::Screenshot(path), None) => data.modules.screenshots.as_ref()
                .and_then(|s| s.path(row.index as u16)) == Some(path.as_str()),
            _ => false,
        }
    }
}

pub fn preview_key(data: &IslandData, target: Target) -> Option<Preview> {
    match target {
        Target::Item(Tab::Clipboard, i) => Some(Preview::Clipboard(data.modules.clipboard.as_ref()?.items.get(i as usize)?.id)),
        Target::Item(Tab::Screenshots, i) => Some(Preview::Screenshot(data.modules.screenshots.as_ref()?.path(i)?.to_owned())),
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
        let data = IslandData { usage: &usage, settings: &settings, snapshot: None, history: &history, modules, hotkey_failed: false, now: 100_000_000 };
        assert!(!data.tabs().contains(&Tab::Screenshots));
        assert_eq!(data.tabs().contains(&Tab::Clipboard), modules.clipboard.is_some() || modules.screenshots.is_some());
        let state = Interaction::default();
        let mut ui = Ui::measuring(&gfx, &Palette::DARK, &state);
        paint(&mut ui, &data, Query { search, filter, ..Default::default() }, 0.0, 0.0, 568.0);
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
    let clip = modules.clipboard.as_mut().unwrap();
    clip.items = (0..200).map(|i| mactatus_core::island::clipboard::ClipboardItem::from_text(i.to_string(), i)).collect();
    assert_eq!(items(&modules, 0, ""), VISIBLE_ROWS);
    assert_eq!(items(&modules, 0, "100"), 1, "표시 개수 제한 전에 검색");
}

/// 지우기는 한 번 묻고, 버튼이 있던 자리에는 취소가 와서 잇달아 눌러도 지워지지 않는다. 아래 내용은 움직이지 않는다.
#[test]
fn clearing_asks_first_without_moving_the_page() {
    use super::ui::{Hit, Interaction, Palette};
    use crate::modules::Modules;
    let mut modules = Modules::sample(100_000_000);
    let gfx = crate::gfx::Gfx::new().unwrap();
    let settings = mactatus_core::settings::Settings::default();
    let page = |modules: &Modules, clearing| -> (Vec<Hit>, f32) {
        let data = IslandData {
            usage: &Default::default(), settings: &settings, snapshot: None, history: &Default::default(), modules, hotkey_failed: false, now: 100_000_000,
        };
        let state = Interaction::default();
        let mut ui = Ui::measuring(&gfx, &Palette::DARK, &state);
        let height = paint(&mut ui, &data, Query { clearing, ..Default::default() }, 0.0, 0.0, 568.0);
        (ui.hits, height)
    };
    let find = |hits: &[Hit], target| hits.iter().find(|hit| hit.target == target).map(|hit| hit.rect);
    for screenshots in [true, false] {
        if !screenshots {
            modules.screenshots = None;
        }
        let (before, height) = page(&modules, false);
        let (asking, asking_height) = page(&modules, true);
        let clear = find(&before, CLEAR).unwrap();
        assert!(find(&before, CLEAR_YES).is_none() && find(&before, CLEAR_NO).is_none());
        assert!(find(&asking, CLEAR).is_none() && find(&asking, Target::Search).is_none());
        let (yes, no) = (find(&asking, CLEAR_YES).unwrap(), find(&asking, CLEAR_NO).unwrap());
        assert!(yes.intersect(&clear).w == 0.0 && no.contains(clear.x, clear.y) && no.right() >= clear.right(), "{clear:?} {yes:?} {no:?}");
        assert_eq!(height, asking_height);
        let rows = |hits: &[Hit]| hits.iter().filter(|hit| matches!(hit.target, Target::Item(..))).map(|hit| hit.rect).collect::<Vec<_>>();
        assert_eq!(rows(&before), rows(&asking));
    }
    // 고정한 기록만 남으면 지울 것도 물을 것도 없다
    modules.clipboard.as_mut().unwrap().items.retain(|item| item.is_pinned);
    for clearing in [false, true] {
        let (hits, _) = page(&modules, clearing);
        assert!(find(&hits, CLEAR).is_none() && find(&hits, CLEAR_YES).is_none() && find(&hits, Target::Search).is_some());
    }
}
