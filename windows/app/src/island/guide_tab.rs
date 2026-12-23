//! 사용 안내: 처음 켰을 때 한 번 뜨고, 설정 → 일반에서 다시 볼 수 있다. 적을 말은 core의 guide.rs가 설정에 맞춰 정한다.

use mactatus_core::island::guide;
use mactatus_core::t;

use crate::gfx::{Align, Font, Rect};

use super::ui::{Target, Ui};
use super::view::{IslandData, Tab};

/// 안내를 닫는다.
pub const START: Target = Target::Action(Tab::Guide, 0);
pub const SETTINGS: Target = Target::Action(Tab::Guide, 1);

const PADDING: f32 = 10.0;
const ICON_WIDTH: f32 = 40.0;
/// 버튼의 가장 좁은 폭(글자가 길면 넓어진다)
const BUTTON_WIDTH: f32 = 96.0;
const BUTTON_HEIGHT: f32 = 32.0;

pub fn paint(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let palette = *ui.palette;
    let small = Font::text(12.0);
    let title_font = Font::semibold(18.0);
    let title_height = ui.line_height(title_font);
    ui.text(t!("Mactatus에 오신 걸 환영해요"), Rect::new(x, y, width, title_height), title_font, palette.text, Align::Start);
    let mut cy = y + title_height + 2.0;
    let intro = t!("지금 보이는 창이 다이나믹 아일랜드예요. 평소에는 작게 접혀 있고, 이렇게 열 수 있어요.");
    cy += ui.paragraph(intro, x, cy, width, small, palette.secondary) + 10.0;

    // 여는 방법(한 카드에 모아서)
    let steps = guide::steps(data.settings, data.hotkey_failed);
    let step_font = Font::semibold(13.0);
    let step_height = ui.line_height(step_font);
    let left = x + ICON_WIDTH;
    let text_width = width - ICON_WIDTH - PADDING;
    let rows: Vec<f32> = steps.iter().map(|step| step_height + 1.0 + ui.paragraph_height(&step.detail, small, text_width) + PADDING).collect();
    let card = Rect::new(x, cy, width, rows.iter().sum::<f32>() + PADDING);
    ui.card(card);
    let mut top = card.y + PADDING;
    for (step, height) in steps.iter().zip(&rows) {
        ui.glyph(step.glyph, Rect::new(x, top, ICON_WIDTH, height - PADDING), 16.0, palette.focus);
        ui.text(&step.title, Rect::new(left, top, text_width, step_height), step_font, palette.text, Align::Start);
        ui.paragraph(&step.detail, left, top + step_height + 1.0, text_width, small, palette.secondary);
        top += height;
    }
    cy = card.bottom() + 12.0;

    let (start_label, settings_label) = (t!("시작하기"), t!("설정 열기"));
    let button_width = |label: &str| (ui.text_width(label, Font::text(14.0)).ceil() + 24.0).max(BUTTON_WIDTH);
    let (start_width, settings_width) = (button_width(start_label), button_width(settings_label));
    let settings = Rect::new(x + width - settings_width, cy, settings_width, BUTTON_HEIGHT);
    let start = Rect { x: settings.x - 8.0 - start_width, w: start_width, ..settings };
    ui.standard_button(start, START, start_label);
    ui.standard_button(settings, SETTINGS, settings_label);
    let hint = Rect::new(x, cy, start.x - x - 12.0, BUTTON_HEIGHT);
    ui.text(t!("설정 → 일반에서 이 안내를 다시 볼 수 있어요."), hint, small, palette.secondary, Align::Start);
    cy + BUTTON_HEIGHT - y
}
