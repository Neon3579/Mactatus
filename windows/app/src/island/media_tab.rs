//! 음악 탭: 앨범아트 · 제목 · 아티스트 — 앨범 · 앱 이름 · 재생 위치(누르면 그 자리로) · 이전/재생·일시 정지/다음.

use mactatus_core::island::media::format_time;
use mactatus_core::t;

use crate::gfx::{Align, Font, Rect};

use super::ui::{Target, Ui};
use super::view::{IslandData, Tab};

pub const GLYPH: char = '\u{E8D6}';
const GLYPH_PLAY: char = '\u{E768}';
const GLYPH_PAUSE: char = '\u{E769}';
const GLYPH_PREVIOUS: char = '\u{E892}';
const GLYPH_NEXT: char = '\u{E893}';

const ART: f32 = 104.0;
const HEIGHT: f32 = 132.0;

pub fn paint(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let Some(media) = data.modules.media.as_ref() else { return 0.0 };
    let Some(playing) = &media.playing else {
        return ui.empty_state(GLYPH, t!("재생 중인 음악이 없어요"), t!("Spotify·브라우저·미디어 플레이어 등에서 재생하면 여기에 나와요."), x, y, width);
    };
    let palette = *ui.palette;
    let art = Rect::new(x, y + 4.0, ART, ART);
    match &media.art {
        Some(image) => ui.image(image, art, 8.0),
        None => {
            ui.fill_rounded(art, 8.0, palette.track);
            ui.glyph(GLYPH, art, 36.0, palette.tertiary);
        }
    }

    let left = x + ART + 16.0;
    let column = width - ART - 16.0;
    ui.text(&playing.title, Rect::new(left, y + 4.0, column, 22.0), Font::semibold(16.0), palette.text, Align::Start);
    let subtitle = playing.subtitle();
    if !subtitle.is_empty() {
        ui.text(&subtitle, Rect::new(left, y + 28.0, column, 18.0), Font::text(13.0), palette.secondary, Align::Start);
    }
    if !media.app_name.is_empty() {
        ui.text(&media.app_name, Rect::new(left, y + 48.0, column, 16.0), Font::text(12.0), palette.tertiary, Align::Start);
    }

    // 재생 위치
    if let (Some(duration), Some(elapsed)) = (playing.duration_ms, playing.elapsed(data.now)) {
        let bar = Rect::new(left, y + 72.0, column, 4.0);
        let fraction = if duration > 0 { elapsed as f64 / duration as f64 } else { 0.0 };
        ui.fraction_bar(bar, fraction, palette.text);
        if playing.can_seek {
            ui.hit(Rect::new(left, y + 64.0, column, 20.0), Target::Timeline, t!("재생 위치"), false);
        }
        let small = Font::text(11.0);
        let elapsed_text = format_time(elapsed);
        let remaining = format!("-{}", format_time(duration - elapsed));
        ui.text(&elapsed_text, Rect::new(left, y + 80.0, column / 2.0, 14.0), small, palette.tertiary, Align::Start);
        ui.text(&remaining, Rect::new(left + column / 2.0, y + 80.0, column / 2.0, 14.0), small, palette.tertiary, Align::End);
    }

    // 이전 · 재생/일시 정지 · 다음
    let buttons = [
        (0u8, GLYPH_PREVIOUS, t!("이전 곡"), playing.can_previous, 16.0),
        (1, if playing.is_playing { GLYPH_PAUSE } else { GLYPH_PLAY }, if playing.is_playing { t!("일시 정지") } else { t!("재생") }, playing.can_play_pause, 20.0),
        (2, GLYPH_NEXT, t!("다음 곡"), playing.can_next, 16.0),
    ];
    let button_width = 48.0;
    let start = left + column / 2.0 - button_width * 1.5;
    for (index, (action, glyph, name, enabled, size)) in buttons.into_iter().enumerate() {
        let rect = Rect::new(start + index as f32 * button_width, y + 96.0, button_width, 36.0);
        if enabled {
            ui.icon_button(rect, Target::Action(Tab::Media, action), glyph, size, name);
        } else {
            ui.glyph(glyph, rect, size, palette.tertiary);
        }
    }
    HEIGHT
}
