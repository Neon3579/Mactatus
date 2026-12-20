//! 알림 영역 아이콘 그림. Windows 11 알림 영역 아이콘처럼 단색으로 그리고, 사용률에 따라 상태 색을 쓴다.
//! 그림은 Direct2D(소프트웨어)로 그린 뒤 32비트 HICON으로 바꾼다.

use std::collections::VecDeque;

use mactatus_core::fmt::round_away;
use mactatus_core::settings::{SystemIconStyle, UsageIconStyle};
use windows::Win32::Foundation::TRUE;
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

use crate::gfx::{Align, Canvas, Color, Font, Gfx, Rect, Surface, Weight};
use crate::theme::Look;

/// 아이콘 글꼴의 글리프 하나로 만든 아이콘(설정 창 제목 표시줄용). 쓴 뒤 `DestroyIcon`으로 지워야 한다.
pub fn glyph_icon(gfx: &Gfx, glyph: char, size: i32, color: Color) -> Option<HICON> {
    let surface = Surface::new(gfx, size, size).ok()?;
    surface
        .draw(gfx, 1.0, |canvas| {
            let side = size as f32;
            canvas.glyph(glyph, Rect::new(0.0, 0.0, side, side), side * 0.9, color);
        })
        .ok()?;
    to_icon(surface.pixels(), size, size)
}

/// 아이콘을 그리는 곳(크기가 같으면 그림판을 다시 쓴다).
#[derive(Default)]
pub struct IconPainter {
    surface: Option<Surface>,
}

impl IconPainter {
    /// 사용량 아이콘: 원형 게이지(가장 빠듯한 한도만큼) 또는 숫자.
    pub fn usage(&mut self, gfx: &Gfx, style: UsageIconStyle, percent: Option<f64>, look: &Look, size: i32) -> Option<HICON> {
        to_icon(self.render(gfx, size, |canvas| paint_usage(canvas, style, percent, look, size))?, size, size)
    }

    /// 시스템 아이콘: CPU 그래프·숫자 또는 칩 모양.
    pub fn system(&mut self, gfx: &Gfx, style: SystemIconStyle, cpu: Option<f64>, history: &VecDeque<f64>, look: &Look, size: i32) -> Option<HICON> {
        to_icon(self.render(gfx, size, |canvas| paint_system(canvas, style, cpu, history, look, size))?, size, size)
    }

    /// 사용량 아이콘의 픽셀(BGRA, 알파를 곱한 값). 스냅숏용.
    pub fn usage_pixels(&mut self, gfx: &Gfx, style: UsageIconStyle, percent: Option<f64>, look: &Look, size: i32) -> Option<Vec<u8>> {
        self.render(gfx, size, |canvas| paint_usage(canvas, style, percent, look, size)).map(<[u8]>::to_vec)
    }

    /// 시스템 아이콘의 픽셀(BGRA, 알파를 곱한 값). 스냅숏용.
    pub fn system_pixels(
        &mut self,
        gfx: &Gfx,
        style: SystemIconStyle,
        cpu: Option<f64>,
        history: &VecDeque<f64>,
        look: &Look,
        size: i32,
    ) -> Option<Vec<u8>> {
        self.render(gfx, size, |canvas| paint_system(canvas, style, cpu, history, look, size)).map(<[u8]>::to_vec)
    }

    fn render(&mut self, gfx: &Gfx, size: i32, paint: impl FnOnce(&Canvas)) -> Option<&[u8]> {
        if self.surface.as_ref().is_none_or(|surface| surface.width != size || surface.height != size) {
            self.surface = Some(Surface::new(gfx, size, size).ok()?);
        }
        let surface = self.surface.as_ref()?;
        // 아이콘은 픽셀 단위로 그린다(배율 1)
        surface.draw(gfx, 1.0, paint).ok()?;
        Some(surface.pixels())
    }
}

fn paint_usage(canvas: &Canvas, style: UsageIconStyle, percent: Option<f64>, look: &Look, size: i32) {
    let fraction = percent.map(|value| (value / 100.0).clamp(0.0, 1.0));
    match (style, fraction) {
        (UsageIconStyle::Number, Some(number)) => draw_number(canvas, size, round_away(number * 100.0), look.status(number)),
        _ => draw_gauge(canvas, size, fraction, look),
    }
}

fn paint_system(canvas: &Canvas, style: SystemIconStyle, cpu: Option<f64>, history: &VecDeque<f64>, look: &Look, size: i32) {
    match (style, cpu) {
        (SystemIconStyle::Number, Some(value)) => draw_number(canvas, size, round_away(value * 100.0), look.status(value)),
        (SystemIconStyle::Graph, _) => draw_graph(canvas, size, history, look),
        _ => draw_chip(canvas, size, look),
    }
}

/// 원형 게이지: 흐린 원 위에 12시 방향부터 시계 방향으로 채운다.
fn draw_gauge(canvas: &Canvas, size: i32, fraction: Option<f64>, look: &Look) {
    let size = size as f32;
    let thickness = (size / 8.0).round_ties_even().max(2.0);
    let radius = size / 2.0 - thickness / 2.0 - (size / 32.0).max(0.5);
    let center = size / 2.0;
    canvas.arc(center, center, radius, 1.0, look.track(), thickness);
    if let Some(value) = fraction.filter(|value| *value > 0.0) {
        canvas.arc(center, center, radius, value as f32, look.status(value), thickness);
    }
}

/// 테두리 안의 CPU 그래프(최근 30개).
fn draw_graph(canvas: &Canvas, size: i32, history: &VecDeque<f64>, look: &Look) {
    let size = size as f32;
    let line = (size / 16.0).max(1.0);
    // 테두리 선의 가운데가 지나는 사각형
    let frame = Rect::new(line / 2.0, size * 0.125 + line / 2.0, size - line, size * 0.75 - line);
    canvas.stroke_rounded(Rect::new(0.0, size * 0.125, size, size * 0.75), size / 8.0, look.track(), line);
    let values: Vec<f64> = history.iter().skip(history.len().saturating_sub(30)).copied().collect();
    let Some(&last) = values.last() else { return };
    if values.len() < 2 {
        return;
    }
    let inner = frame.inset(line * 1.5, line * 1.5);
    let step = inner.w / (values.len() - 1) as f32;
    let points: Vec<(f32, f32)> =
        values.iter().enumerate().map(|(index, value)| (inner.x + index as f32 * step, inner.bottom() - inner.h * value.clamp(0.0, 1.0) as f32)).collect();
    let mut area = Vec::with_capacity(points.len() + 2);
    area.push((points[0].0, inner.bottom()));
    area.extend_from_slice(&points);
    area.push((points[points.len() - 1].0, inner.bottom()));
    let color = look.status(last);
    canvas.fill_polygon(&area, color.alpha(0.4));
    canvas.polyline(&points, color, (size / 14.0).max(1.0));
}

/// 칩 모양(몸체 + 양옆 핀 3개씩).
fn draw_chip(canvas: &Canvas, size: i32, look: &Look) {
    let size = size as f32;
    let line = (size / 12.0).round_ties_even().max(1.0);
    let inset = size * 0.24;
    let body = Rect::new(inset, inset, size - inset * 2.0, size - inset * 2.0);
    // 선의 가운데가 몸체 테두리에 오게 그린다
    canvas.stroke_rounded(Rect::new(body.x - line / 2.0, body.y - line / 2.0, body.w + line, body.h + line), size / 16.0, look.glyph, line);
    canvas.fill_rect(body.inset(body.w * 0.3, body.h * 0.3), look.glyph);
    let pin = size * 0.14;
    for i in 1..=3 {
        let across = body.x + body.w * i as f32 / 4.0;
        canvas.line(across, body.y, across, body.y - pin, look.glyph, line);
        canvas.line(across, body.bottom(), across, body.bottom() + pin, look.glyph, line);
        let down = body.y + body.h * i as f32 / 4.0;
        canvas.line(body.x, down, body.x - pin, down, look.glyph, line);
        canvas.line(body.right(), down, body.right() + pin, down, look.glyph, line);
    }
}

/// 아이콘 칸에 맞춘 숫자(100은 글자를 줄여 넣는다).
fn draw_number(canvas: &Canvas, size: i32, value: i64, color: Color) {
    let text = value.to_string();
    let size = size as f32;
    let mut font_size = size * 0.78;
    let font = loop {
        let font = Font::display(font_size, Weight::Semibold);
        let (width, _) = canvas.gfx.measure(&text, font);
        font_size -= 0.5;
        if width <= size || font_size <= 4.0 {
            break font;
        }
    };
    // 말줄임이 생기지 않게 넓은 칸의 가운데에 쓴다
    canvas.text(&text, Rect::new(-size, 0.0, size * 3.0, size), font, color, Align::Center);
}

/// 미리 곱한 알파의 BGRA 픽셀 → 32비트 아이콘. 쓴 뒤 `DestroyIcon`으로 지워야 한다.
fn to_icon(pixels: &[u8], width: i32, height: i32) -> Option<HICON> {
    let stride = width as usize * 4;
    if pixels.len() < stride * height as usize {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // 아래에서 위로 쌓는 DIB
            biHeight: height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let color = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(color);
        }
        return None;
    }
    // SAFETY: CreateDIBSection이 width × height × 4바이트를 만들었다
    let target = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), stride * height as usize) };
    for row in 0..height as usize {
        let source = &pixels[row * stride..(row + 1) * stride];
        let destination = &mut target[(height as usize - 1 - row) * stride..][..stride];
        for (from, to) in source.as_chunks::<4>().0.iter().zip(destination.as_chunks_mut::<4>().0) {
            // Direct2D는 미리 곱한 알파를 쓰고, 아이콘은 곱하지 않은 알파를 쓴다
            let alpha = u32::from(from[3]);
            if alpha == 0 || alpha == 255 {
                to.copy_from_slice(from);
            } else {
                for channel in 0..3 {
                    to[channel] = (u32::from(from[channel]) * 255 / alpha).min(255) as u8;
                }
                to[3] = from[3];
            }
        }
    }
    // 마스크는 모두 0(알파 채널을 그대로 쓴다). 1비트 비트맵의 줄은 16비트 단위로 맞춘다
    let mask_bits = vec![0u8; (width as usize).div_ceil(16) * 2 * height as usize];
    let mask = unsafe { CreateBitmap(width, height, 1, 1, Some(mask_bits.as_ptr().cast())) };
    let icon = unsafe { CreateIconIndirect(&ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color }) };
    unsafe {
        let _ = DeleteObject(color);
        if !mask.is_invalid() {
            let _ = DeleteObject(mask);
        }
    }
    icon.ok()
}
