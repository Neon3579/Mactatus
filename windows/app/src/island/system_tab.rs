//! 시스템 탭: 왼쪽 CPU(그래프·코어·많이 쓰는 프로그램), 오른쪽 메모리·GPU·네트워크·디스크·배터리.
//! 이 탭이 보이는 동안만 1초마다 자세히 잰다(앱이 정한다).

use mactatus_core::fmt::fixed;
use mactatus_core::metrics::{BatteryReading, ProcessReading, format};
use mactatus_core::{t, time};

use crate::gfx::{Align, Font, Rect};

use super::ui::{Target, Ui};
use super::view::{IslandData, number_font};

const GLYPH_APP: char = '\u{ECAA}';
const GLYPH_UP: char = '\u{E74A}';
const GLYPH_DOWN: char = '\u{E74B}';

const CARD_PADDING: f32 = 12.0;
const CARD_SPACING: f32 = 8.0;
const COLUMN_GAP: f32 = 10.0;
const MAX_PROCESSES: usize = 5;

/// 그리고(또는 재고) 높이를 돌려준다.
pub fn paint(ui: &mut Ui, data: &IslandData, x: f32, y: f32, width: f32) -> f32 {
    let palette = *ui.palette;
    let Some(cpu) = data.snapshot.and_then(|snapshot| snapshot.cpu.as_ref()) else {
        let height = ui.paragraph(t!("측정하는 중…"), x, y + 8.0, width, Font::text(14.0), palette.secondary);
        return 8.0 + height + 8.0;
    };
    let snapshot = data.snapshot.expect("CPU 값이 있으면 측정값도 있다");
    let column = (width - COLUMN_GAP) / 2.0;
    let right_x = x + column + COLUMN_GAP;

    // 오른쪽 카드들(높이를 먼저 알아야 왼쪽 CPU 카드를 같은 높이로 늘린다)
    let mut right_y = y;
    if let Some(memory) = &snapshot.memory {
        right_y += card(ui, right_x, right_y, column, |ui, x, y, w| {
            let mut cy = y + header(ui, t!("메모리"), None, &format!("{} / {}", format::memory(memory.used()), format::memory(memory.total)), x, y, w);
            cy += 6.0;
            ui.fraction_bar(Rect::new(x, cy, w, 4.0), memory.used_fraction(), palette.status(memory.used_fraction()));
            cy += 4.0 + 4.0;
            let mut parts = vec![t!("사용 중 {percent}", percent = format::percent(memory.used_fraction()))];
            if memory.commit_limit > 0 {
                parts.push(t!("커밋됨 {size}", size = format::memory(memory.committed)));
            }
            if memory.cached > 0 {
                parts.push(t!("캐시됨 {size}", size = format::memory(memory.cached)));
            }
            cy + line(ui, &parts.join(" · "), x, cy, w, Font::text(11.0), palette.secondary) - y
        });
    }
    if snapshot.gpu.is_some() || snapshot.vram.is_some() || snapshot.network.is_some() {
        right_y += card(ui, right_x, right_y, column, |ui, x, y, w| {
            let mut cy = y;
            if let Some(gpu) = snapshot.gpu {
                cy += header(ui, "GPU", None, &format::percent(gpu), x, cy, w);
                cy += 4.0;
                ui.sparkline(Rect::new(x, cy, w, 18.0), &data.history.gpu, palette.status(gpu));
                cy += 18.0 + 6.0;
            }
            if let Some(bytes) = snapshot.vram {
                cy += header(ui, "VRAM", None, &format::storage(bytes), x, cy, w) + 6.0;
            }
            if let Some(network) = &snapshot.network {
                let title_font = Font::semibold(14.0);
                let height = ui.line_height(title_font);
                if ui.is_measuring() { return cy + height + 2.0 - y; }
                let title = t!("네트워크");
                let title_width = ui.text_width(title, title_font);
                ui.text(title, Rect::new(x, cy, title_width + 1.0, height), title_font, palette.text, Align::Start);
                let mut ax = x + title_width + 10.0;
                for (glyph, value) in [(GLYPH_DOWN, format::bit_rate(network.down_rate)), (GLYPH_UP, format::bit_rate(network.up_rate))] {
                    let row = Rect::new(ax, cy + 2.0, 12.0, height);
                    ui.glyph(glyph, row, 12.0, palette.secondary);
                    let value_width = ui.text_width(&value, Font::text(12.0));
                    ui.text(&value, Rect::new(ax + 18.0, cy + 2.0, value_width + 1.0, height), Font::text(12.0), palette.text, Align::Start);
                    ax += 18.0 + value_width + 10.0;
                }
                cy += height + 2.0;
            }
            cy - y
        });
    }
    if let Some(disk) = &snapshot.disk {
        right_y += card(ui, right_x, right_y, column, |ui, x, y, w| {
            let mut cy = y + header(ui, t!("디스크"), Some(&disk.volume_name), &t!("{size} 남음", size = format::storage(disk.available)), x, y, w);
            cy += 6.0;
            ui.fraction_bar(Rect::new(x, cy, w, 4.0), disk.used_fraction(), palette.status(disk.used_fraction()));
            cy += 4.0 + 4.0;
            let detail = t!("읽기 {read} · 쓰기 {write}", read = format::rate(disk.read_rate), write = format::rate(disk.write_rate));
            cy + line(ui, &detail, x, cy, w, Font::text(11.0), palette.secondary) - y
        });
    }
    if let Some(battery) = &snapshot.battery {
        right_y += card(ui, right_x, right_y, column, |ui, x, y, w| {
            let mut cy = y + header(ui, t!("배터리"), Some(&battery_state(battery)), &format!("{}%", battery.percent), x, y, w);
            cy += 6.0;
            let low = battery.percent <= 20 && !battery.on_ac;
            ui.fraction_bar(Rect::new(x, cy, w, 4.0), f64::from(battery.percent) / 100.0, if low { palette.critical } else { palette.success });
            cy + 4.0 - y
        });
    }

    // 왼쪽 CPU 카드
    let process_limit = usize::try_from(data.settings.process_count).unwrap_or(0).min(MAX_PROCESSES);
    let processes = &snapshot.processes[..process_limit.min(snapshot.processes.len())];
    let cpu_body = |ui: &mut Ui, x: f32, y: f32, w: f32| {
        let detail = t!("사용자 {user} · 시스템 {system}", user = format::percent(cpu.user), system = format::percent(cpu.system));
        let mut cy = y + header(ui, "CPU", Some(&detail), &format::percent(cpu.total), x, y, w);
        cy += 6.0;
        ui.sparkline(Rect::new(x, cy, w, 36.0), &data.history.cpu, palette.status(cpu.total));
        cy += 36.0;
        if !cpu.cores.is_empty() {
            cy += 8.0;
            cy += ui.core_bars(Rect::new(x, cy, w, 0.0), &cpu.cores);
        }
        if !processes.is_empty() {
            cy += 6.0;
            for process in processes {
                cy += process_row(ui, process, x, cy, w);
            }
        }
        cy - y
    };
    let cpu_height = cpu_body(&mut ui.measurer(), 0.0, 0.0, column - CARD_PADDING * 2.0) + CARD_PADDING * 2.0;
    let row_height = cpu_height.max(right_y - y);
    if !ui.is_measuring() {
        ui.card(Rect::new(x, y, column, row_height));
        cpu_body(ui, x + CARD_PADDING, y + CARD_PADDING, column - CARD_PADDING * 2.0);
    }

    // 작업 관리자 열기
    let label = t!("작업 관리자 열기");
    let button_height = ui.line_height(Font::text(14.0)) + 11.0;
    let button_width = (ui.text_width(label, Font::text(14.0)) + 24.0).max(72.0);
    let button_y = y + row_height + 10.0;
    ui.standard_button(Rect::new(x, button_y, button_width, button_height), Target::TaskManager, label);
    button_y + button_height - y
}

/// 카드 하나(바탕 + 안쪽 여백). 다음 카드까지 간격을 포함한 높이를 돌려준다.
fn card(ui: &mut Ui, x: f32, y: f32, width: f32, body: impl Fn(&mut Ui, f32, f32, f32) -> f32) -> f32 {
    let inner = width - CARD_PADDING * 2.0;
    let height = body(&mut ui.measurer(), 0.0, 0.0, inner) + CARD_PADDING * 2.0;
    if !ui.is_measuring() {
        ui.card(Rect::new(x, y, width, height));
        body(ui, x + CARD_PADDING, y + CARD_PADDING, inner);
    }
    height + CARD_SPACING
}

/// 카드 제목 줄: 이름 · 보조 설명 | 값(오른쪽). 아래쪽을 맞춘다. 높이를 돌려준다.
fn header(ui: &Ui, title: &str, detail: Option<&str>, value: &str, x: f32, y: f32, width: f32) -> f32 {
    let palette = ui.palette;
    let title_font = Font::semibold(14.0);
    let height = ui.line_height(title_font);
    if ui.is_measuring() { return height; }
    let value_width = ui.text_width(value, number_font(14.0));
    ui.text(value, Rect::new(x + width - value_width - 1.0, y, value_width + 1.0, height), number_font(14.0), palette.text, Align::End);
    let title_width = ui.text_width(title, title_font);
    ui.text(title, Rect::new(x, y, title_width + 1.0, height), title_font, palette.text, Align::Start);
    if let Some(detail) = detail.filter(|detail| !detail.is_empty()) {
        let small = Font::text(12.0);
        let small_height = ui.line_height(small);
        let left = x + title_width + 6.0;
        let room = (x + width - value_width - 8.0 - left).max(0.0);
        ui.text(detail, Rect::new(left, y + height - small_height - 1.0, room, small_height), small, palette.secondary, Align::Start);
    }
    height
}

/// 한 줄 글자. 높이를 돌려준다.
fn line(ui: &Ui, text: &str, x: f32, y: f32, width: f32, font: Font, color: crate::gfx::Color) -> f32 {
    let height = ui.line_height(font);
    ui.text(text, Rect::new(x, y, width, height), font, color, Align::Start);
    height
}

/// CPU를 많이 쓰는 프로그램 한 줄(아이콘 · 이름 · 사용률). 높이를 돌려준다.
fn process_row(ui: &mut Ui, process: &ProcessReading, x: f32, y: f32, width: f32) -> f32 {
    let palette = *ui.palette;
    let font = Font::text(12.0);
    let height = ui.line_height(font).max(16.0);
    if ui.is_measuring() { return height + 4.0; }
    let top = y + 2.0;
    ui.glyph(GLYPH_APP, Rect::new(x, top, 16.0, height), 14.0, palette.secondary);
    let value = format!("{}%", fixed(process.cpu_percent, 1));
    let value_width = ui.text_width(&value, font);
    ui.text(&value, Rect::new(x + width - value_width - 1.0, top, value_width + 1.0, height), font, palette.secondary, Align::End);
    let name = if process.process_count > 1 { format!("{} ({})", process.name, process.process_count) } else { process.name.clone() };
    let left = x + 16.0 + 8.0;
    ui.text(&name, Rect::new(left, top, (x + width - value_width - 8.0 - left).max(0.0), height), font, palette.text, Align::Start);
    height + 4.0
}

/// "충전 중" · "전원 연결됨" · "2시간 54분 남음" · "배터리 사용 중"(+ " · 에너지 절약").
pub fn battery_state(battery: &BatteryReading) -> String {
    let state = if battery.is_charging {
        t!("충전 중").to_owned()
    } else if battery.on_ac {
        t!("전원 연결됨").to_owned()
    } else if let Some(minutes) = battery.minutes_remaining {
        t!("{time} 남음", time = time::duration_text(i64::from(minutes)))
    } else {
        t!("배터리 사용 중").to_owned()
    };
    if battery.battery_saver { t!("{state} · 에너지 절약", state) } else { state }
}
