//! AI 사용량 탭: 서비스별 카드를 가로로 놓는다.

use mactatus_core::fmt::round_away;
use mactatus_core::usage::alerts::service_name;
use mactatus_core::usage::{IssueKind, ProviderId, ProviderState, TitlePart, UsageWindow, format};
use mactatus_core::{t, time};

use crate::gfx::{Align, Font, Rect};

use super::ui::{Target, Ui};
use super::view::{IslandData, heading, number_font};

const GLYPH_REFRESH: char = '\u{E72C}';
const GLYPH_WARNING: char = '\u{E7BA}';
const GLYPH_INFO: char = '\u{E946}';

const HEADER_HEIGHT: f32 = 28.0;
const CARD_PADDING: f32 = 10.0;
const CARD_GAP: f32 = 8.0;

/// 그리고(또는 재고) 높이를 돌려준다.
pub fn paint(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let palette = *ui.palette;
    // 제목 줄: AI 사용량 · 업데이트 시각 | 새로 고침
    let refresh = Rect::new(x + width - 32.0, y, 32.0, HEADER_HEIGHT);
    heading(ui, t!("AI 사용량"), updated_text(data).as_deref(), x, y, refresh.x - x - 8.0, HEADER_HEIGHT);
    ui.icon_button(refresh, Target::Refresh, GLYPH_REFRESH, 14.0, t!("지금 새로 고침"));
    let mut bottom = y + HEADER_HEIGHT + 8.0;

    let providers = data.usage.visible_providers(|id| data.settings.is_enabled(id));
    if providers.is_empty() {
        let text = t!("표시할 서비스가 없어요. 설정에서 서비스를 켜거나 각 CLI에 로그인해 주세요.");
        let height = ui.paragraph(text, x, bottom + 8.0, width, Font::text(14.0), palette.secondary);
        return bottom + 8.0 + height + 8.0 - y;
    }

    // 카드: 칸 폭은 같게, 높이는 가장 큰 카드에 맞춘다
    let count = providers.len() as f32;
    let card_width = ((width + CARD_GAP) / count - CARD_GAP).max(0.0);
    let height = providers.iter().map(|id| card(&mut ui.measurer(), data, *id, 0.0, 0.0, card_width)).fold(0.0, f32::max);
    for (index, id) in providers.iter().enumerate() {
        let left = x + index as f32 * (card_width + CARD_GAP);
        let state = data.usage.state(*id);
        // 실패했지만 지난 값이 있으면 흐리게
        let dim = state.issue.is_some() && state.snapshot.is_some();
        let opacity = ui.opacity();
        if dim {
            ui.set_opacity(opacity * 0.75);
        }
        ui.card(Rect::new(left, bottom, card_width, height));
        card(ui, data, *id, left, bottom, card_width);
        ui.set_opacity(opacity);
    }
    bottom += height;
    bottom - y
}

/// "방금 업데이트" · "3분 전 업데이트" · "새로 고치는 중…"(켠 서비스가 없어 물은 적도 없으면 없음)
fn updated_text(data: &IslandData) -> Option<String> {
    if data.usage.is_refreshing() {
        return Some(t!("새로 고치는 중…").into());
    }
    match data.usage.last_refresh() {
        Some(last) => {
            let minutes = (data.now - last) / time::MINUTE;
            Some(if minutes < 1 { t!("방금 업데이트").into() } else { t!("{minutes}분 전 업데이트", minutes) })
        }
        None => ProviderId::ALL.into_iter().any(|id| data.settings.is_enabled(id)).then(|| t!("불러오는 중…").into()),
    }
}

/// 서비스 이름(Gemini 할당량은 읽은 곳: "Antigravity" 또는 "Gemini CLI").
fn card_title(state: &ProviderState, id: ProviderId) -> String {
    match &state.snapshot {
        Some(snapshot) => service_name(snapshot).to_owned(),
        None => id.display_name().to_owned(),
    }
}

/// 카드 하나(바탕 제외). 높이(여백 포함)를 돌려준다.
fn card(ui: &mut Ui, data: &IslandData, id: ProviderId, x: f32, y: f32, width: f32) -> f32 {
    let palette = *ui.palette;
    let state = data.usage.state(id);
    let inner = width - CARD_PADDING * 2.0;
    let left = x + CARD_PADDING;
    let mut cy = y + CARD_PADDING;

    // 제목 줄: 서비스 이름 | 요금제
    let title_font = Font::semibold(14.0);
    let title_height = ui.line_height(title_font);
    let mut title_room = inner;
    if let Some(plan) = state.snapshot.as_ref().and_then(|snapshot| snapshot.plan.as_deref()).filter(|plan| !plan.is_empty()) {
        let chip_font = Font::semibold(11.0);
        let chip_width = ui.text_width(plan, chip_font) + 12.0;
        let chip_height = ui.line_height(chip_font) + 1.0;
        let chip = Rect::new(left + inner - chip_width, cy + (title_height - chip_height) / 2.0, chip_width, chip_height);
        ui.fill_rounded(chip, 8.0, palette.track);
        ui.text(plan, Rect::new(chip.x, chip.y, chip.w, chip.h - 1.0), chip_font, palette.secondary, Align::Center);
        title_room -= chip_width + 6.0;
    }
    ui.text(&card_title(state, id), Rect::new(left, cy, title_room.max(0.0), title_height), title_font, palette.text, Align::Start);
    cy += title_height + 4.0;

    if let Some(snapshot) = &state.snapshot {
        for window in card_windows(id, &snapshot.windows) {
            cy += window_row(ui, window, data.now, left, cy, inner);
        }
        for note in &snapshot.notes {
            cy += 4.0;
            cy += ui.paragraph(&note.to_string(), left, cy, inner, Font::text(11.0), palette.secondary);
        }
    }
    if let Some(issue) = &state.issue {
        cy += 6.0;
        let minor = matches!(issue.kind, IssueKind::NotConfigured | IssueKind::Unsupported);
        let (glyph, color) = if minor { (GLYPH_INFO, palette.secondary) } else { (GLYPH_WARNING, palette.caution) };
        ui.glyph(glyph, Rect::new(left, cy + 2.0, 12.0, 14.0), 12.0, color);
        cy += ui.paragraph(&issue.message.to_string(), left + 18.0, cy, inner - 18.0, Font::text(11.0), palette.secondary);
    } else if state.snapshot.is_none() {
        let text = if state.is_loading { t!("새로 고치는 중…") } else { t!("불러오는 중…") };
        let height = ui.line_height(Font::text(12.0));
        ui.text(text, Rect::new(left, cy, inner, height), Font::text(12.0), palette.secondary, Align::Start);
        cy += height;
    }
    cy + CARD_PADDING - y
}

// 펼친 카드에서만 Gemini의 두 행을 정렬한다. 다른 모델과 요약의 우선순위는 그대로 둔다.
fn card_windows(id: ProviderId, windows: &[UsageWindow]) -> impl Iterator<Item = &UsageWindow> {
    let swap = if id == ProviderId::Gemini {
        let find = |length| windows.iter().position(|w| matches!(w.title.parts(), [TitlePart::Name(name), part] if name == "Gemini" && *part == length));
        find(TitlePart::Weekly).zip(find(TitlePart::Hours(5))).filter(|(week, hours)| week < hours)
    } else {
        None
    };
    windows.iter().enumerate().map(move |(index, window)| match swap {
        Some((week, hours)) if index == week => &windows[hours],
        Some((week, hours)) if index == hours => &windows[week],
        _ => window,
    })
}

#[test]
fn gemini_session_precedes_weekly_in_expanded_card() {
    let mut rows = [("Gemini", TitlePart::Weekly), ("Claude·GPT", TitlePart::Weekly), ("Gemini", TitlePart::Hours(5)), ("Argon", TitlePart::Weekly)]
        .map(|(model, length)| UsageWindow::new(model, [TitlePart::Name(model.into()), length], 20.0, None));
    let ordered = |rows: &[UsageWindow]| card_windows(ProviderId::Gemini, rows)
        .map(|w| w.title.to_string()).collect::<Vec<_>>();
    let expected = ["Gemini · 5시간", "Claude·GPT · 주간", "Gemini · 주간", "Argon · 주간"];
    assert_eq!(ordered(&rows), expected);
    assert_eq!(ordered(&rows[..2]), ["Gemini · 주간", "Claude·GPT · 주간"]);
    rows.swap(0, 2);
    assert_eq!(ordered(&rows), expected);
}

/// 한도 한 줄: 이름 | 퍼센트, 막대, 리셋까지 남은 시간. 높이를 돌려준다.
fn window_row(ui: &mut Ui, window: &UsageWindow, now: i64, x: f32, y: f32, width: f32) -> f32 {
    let palette = *ui.palette;
    let mut cy = y + 4.0;
    let row_height = ui.line_height(Font::text(13.0));
    let percent = format!("{}%", round_away(window.used_percent));
    let percent_width = ui.text_width(&percent, number_font(13.0));
    ui.text(&percent, Rect::new(x + width - percent_width - 1.0, cy, percent_width + 1.0, row_height), number_font(13.0), palette.text, Align::End);
    ui.text(&window.title.to_string(), Rect::new(x, cy, (width - percent_width - 6.0).max(0.0), row_height), Font::text(13.0), palette.text, Align::Start);
    cy += row_height + 3.0;
    let fraction = window.used_percent / 100.0;
    ui.fraction_bar(Rect::new(x, cy, width, 4.0), fraction, palette.status(fraction));
    cy += 4.0 + 2.0;
    if let Some(reset) = format::reset_text(window.resets_at, now) {
        let height = ui.line_height(Font::text(11.0));
        ui.text(&reset, Rect::new(x, cy, width, height), Font::text(11.0), palette.tertiary, Align::Start);
        cy += height;
    }
    cy + 2.0 - y
}
