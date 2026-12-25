//! 아일랜드 그리기: 크기 재기, 레이어드 창에 올리기, 유리 테마의 배경 흐림과 밝기 맞추기, 스냅숏용 그림.

use std::time::Instant;

use mactatus_core::island::front::SLIDE_DISTANCE;
use mactatus_core::island::layout::EXPANDED_WIDTH;
use mactatus_core::log;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::gfx::{Gfx, Rect, Surface};

use super::ui::{Interaction, Ui};
use super::{Flash, Island, IslandData, IslandView, Palette, Tab, Target, blur};

impl Island {
    pub(super) fn target_size(&self) -> (f32, f32) {
        if self.view.expanded { (EXPANDED_WIDTH as f32, self.view.expanded_height) } else { (self.view.compact_width, self.view.compact_height) }
    }

    pub(super) fn measure(&mut self, gfx: &Gfx, data: &IslandData) {
        let interaction = Interaction::default();
        let mut ui = Ui::measuring(gfx, &self.palette, &interaction);
        self.view.measure(&mut ui, data);
    }

    pub(super) fn render_if_settled(&mut self, gfx: &Gfx, data: &IslandData) {
        // 움직이는 중이면 다음 장면에 반영된다
        if !self.animating {
            self.render(gfx, data);
        }
    }

    pub(super) fn render(&mut self, gfx: &Gfx, data: &IslandData) {
        if self.hidden {
            return;
        }
        let scale = self.placement.scale;
        let shape_width = self.width.value.max(1.0);
        let shape_height = self.height.value.max(1.0);
        let pixel_width = (shape_width * scale).ceil() as i32;
        let pixel_height = (shape_height * scale).ceil() as i32;
        if self.surface.as_ref().is_none_or(|surface| surface.width < pixel_width || surface.height < pixel_height) {
            // 감쇠비 0.82의 첫 반동(약 1.1%)에 맞춰 여유를 둔다. 더 커지면 실제 크기로 다시 만든다.
            let (width, height) = if self.animating {
                ((self.width.target * 1.02 * scale).ceil() as i32, (self.height.target * 1.02 * scale).ceil() as i32)
            } else {
                (pixel_width, pixel_height)
            };
            self.surface = Surface::new(gfx, width.max(pixel_width), height.max(pixel_height)).ok();
        }
        let Some(surface) = self.surface.as_ref() else {
            log::error("island", "그림판을 만들지 못했어요.");
            return;
        };
        let shape = Rect::new(0.0, 0.0, shape_width, shape_height);
        let (palette, view, reveal) = (&self.palette, &self.view, self.reveal.value);
        let mut hits = Vec::new();
        let drawn = surface.draw(gfx, scale, |canvas| {
            let mut ui = Ui::drawing(canvas, palette, &view.interaction);
            view.paint(&mut ui, data, shape, reveal);
            hits = ui.hits;
        });
        if drawn.is_err() {
            log::error("island", "아일랜드를 그리지 못했어요.");
            return;
        }
        // 앞으로 나오거나 돌아가는 중: 위로 올라간 만큼 투명하다
        let progress = self.slide.map_or(1.0, |slide| slide.progress(Instant::now()));
        let offset = ((1.0 - progress) * SLIDE_DISTANCE * scale).round() as i32;
        let destination = POINT { x: self.placement.center_x - pixel_width / 2, y: self.placement.top - offset };
        let size = SIZE { cx: pixel_width, cy: pixel_height };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (255.0 * progress) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        if self.slide.is_some() { self.blur.clear(); }
        let updated = unsafe {
            UpdateLayeredWindow(self.hwnd, HDC::default(), Some(&destination), Some(&size), surface.hdc(), Some(&source), COLORREF(0), Some(&blend), ULW_ALPHA)
        };
        if updated.is_err() {
            log::error("island", "아일랜드 창을 바꾸지 못했어요.");
            self.blur.clear();
        } else {
            self.sync_blur(data);
        }

        self.view.hits = hits;
        self.painted_key = (!self.view.expanded && !self.animating).then(|| self.view.compact_key(data));
    }

    pub(super) fn glass_mode(settings: &mactatus_core::settings::Settings) -> Option<blur::GlassMode> {
        match settings.island_theme {
            1 => Some(blur::GlassMode::Liquid),
            2 => Some(blur::GlassMode::Frosted),
            5 if settings.island_opacity < 100 => Some(blur::GlassMode::Liquid),
            _ => None,
        }
    }

    pub(super) fn sync_blur(&mut self, data: &IslandData) {
        let mode = Self::glass_mode(data.settings);
        if let Some(mode) = mode
            && !self.palette.high_contrast
            && self.palette.fill.a < 1.0
            && !self.hidden
            && !self.idle
            && self.slide.is_none()
            && (self.raised || !self.options.on_desktop || self.summary_visible)
            && !crate::metrics::saver_on()
        {
            let diameter = self.height.value.min(2.0 * mactatus_core::island::layout::EXPANDED_RADIUS as f32);
            // 스프링이 목표의 2 DIP 안쪽으로 들어오면(약 220ms) 그림자까지 즉시 켠다.
            let near_settled = !self.animating
                || ((self.width.value - self.width.target).abs() < 2.0
                    && (self.height.value - self.height.target).abs() < 2.0);
            let envelope = self.animating.then(|| {
                let scale = self.placement.scale;
                let max_w = (self.width.value.max(self.width.target) * 1.08 * scale).ceil() as i32;
                let max_h = (self.height.value.max(self.height.target) * 1.08 * scale).ceil() as i32;
                let left = self.placement.center_x - max_w / 2;
                windows::Win32::Foundation::RECT {
                    left,
                    top: self.placement.top,
                    right: left + max_w,
                    bottom: self.placement.top + max_h,
                }
            });
            self.blur.apply(
                self.hwnd,
                (diameter * self.placement.scale).round() as i32,
                mode,
                self.palette.light_glass,
                self.placement.scale,
                true,
                !near_settled,
                envelope,
            );
        } else {
            self.blur.clear();
        }
    }

    /// 아일랜드 바깥 배경 밝기를 읽어 유리 테마의 글자·표면 톤을 자동 전환한다(히스테리시스·주기 제한).
    pub(super) fn refresh_backdrop_tone(&mut self, gfx: &Gfx, data: &IslandData) {
        if Self::glass_mode(data.settings).is_none()
            || self.palette.high_contrast
            || self.hidden
            || self.idle
            || self.animating
        {
            return;
        }
        if !self.raised && self.options.on_desktop && !self.summary_visible {
            return;
        }
        let now = Instant::now();
        if self.last_tone_check.is_some_and(|last| now.duration_since(last).as_secs_f32() < 2.5) {
            return;
        }
        self.last_tone_check = Some(now);
        let Some(lum) = blur::sample_backdrop_luminance(self.hwnd, self.placement.scale) else {
            return;
        };
        let next = if self.backdrop_light { lum >= 0.44 } else { lum > 0.56 };
        if next != self.backdrop_light {
            self.backdrop_light = next;
            self.palette = Palette::current().styled_for(data.settings, self.backdrop_light);
            self.painted_key = None;
            self.render_if_settled(gfx, data);
        }
    }
}

/// 스냅숏에서 그릴 상태.
#[derive(Clone)]
pub enum Still {
    Compact,
    Flash(Flash),
    Expanded(Tab),
    /// 글자 없는 버튼에 마우스를 올려 두어 이름이 뜬 모습
    Tip(Tab, Target),
    /// 고정하지 않은 클립보드 기록을 지울지 묻는 모습
    Clearing,
}

/// 스냅숏용: 배경 밝기(`backdrop_light`)를 지정해 한 상태를 그린다.
pub fn render_still_for(gfx: &Gfx, data: &IslandData, still: Still, scale: f32, backdrop_light: bool) -> Option<(i32, i32, Vec<u8>)> {
    let palette = Palette::DARK.styled_for(data.settings, backdrop_light);
    let mut view = IslandView::new();
    let reveal = match &still {
        Still::Compact => 0.0,
        Still::Flash(flash) => {
            view.flash = Some(flash.clone());
            0.0
        }
        Still::Expanded(tab) | Still::Tip(tab, _) => {
            view.expanded = true;
            view.selected = Some(*tab);
            1.0
        }
        Still::Clearing => {
            view.expanded = true;
            view.selected = Some(Tab::Clipboard);
            view.clip_clearing = true;
            1.0
        }
    };
    let interaction = Interaction::default();
    view.measure(&mut Ui::measuring(gfx, &palette, &interaction), data);
    let (width, height) = if view.expanded { (EXPANDED_WIDTH as f32, view.expanded_height) } else { (view.compact_width, view.compact_height) };
    let shape = Rect::new(0.0, 0.0, width, height);
    if let Still::Tip(_, target) = still {
        // 버튼 자리는 한 번 그려 봐야 안다
        let mut ui = Ui::measuring(gfx, &palette, &interaction);
        view.paint(&mut ui, data, shape, reveal);
        let button = ui.hits.iter().find(|hit| hit.target == target)?.rect;
        view.interaction.pointer = Some((button.center_x(), button.center_y()));
        view.interaction.tip = Some(target);
    }
    let pixel_width = (width * scale).ceil() as i32;
    let pixel_height = (height * scale).ceil() as i32;
    let surface = Surface::new(gfx, pixel_width, pixel_height).ok()?;
    surface
        .draw(gfx, scale, |canvas| {
            let mut ui = Ui::drawing(canvas, &palette, &view.interaction);
            view.paint(&mut ui, data, shape, reveal);
        })
        .ok()?;
    Some((pixel_width, pixel_height, surface.pixels().to_vec()))
}
