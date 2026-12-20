//! Direct2D·DirectWrite로 그리기. GPU 장치를 만들지 않도록 소프트웨어 렌더 타깃만 쓴다
//! (작은 창이라 CPU로 그려도 충분히 빠르고, GPU 드라이버가 수십 MB를 차지하지 않는다).
//! 좌표는 DIP(배율 100% 기준)이고, 렌더 타깃의 DPI로 픽셀에 맞춘다.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{BOOL, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_BRUSH_PROPERTIES, D2D1_EXTEND_MODE_CLAMP, ID2D1Bitmap, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_LINE_JOIN_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget,
    ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, HBITMAP,
    HDC, HGDIOBJ, SelectObject,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::core::{HSTRING, Result};

use crate::image::Image;

/// sRGB 색(0~1). 알파는 곱하지 않은 값.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
    }

    /// 0xRRGGBB
    pub const fn hex(value: u32) -> Color {
        Color::rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    pub fn alpha(self, a: f32) -> Color {
        Color { a: self.a * a, ..self }
    }

    /// 불투명한 배경 위에 합성한 화면 색.
    pub fn over(self, base: Color) -> Color {
        let mix = |src: f32, dst: f32| src * self.a + dst * (1.0 - self.a);
        Color { r: mix(self.r, base.r), g: mix(self.g, base.g), b: mix(self.b, base.b), a: 1.0 }
    }

    pub fn contrast(self, other: Color) -> f32 {
        fn luminance(c: Color) -> f32 {
            let linear = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
            0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
        }
        let a = luminance(self);
        let b = luminance(other);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// 대비가 부족할 때만 대체색 쪽으로 조금씩 옮긴다.
    pub fn readable(self, background: Color, fallback: Color, minimum: f32) -> Color {
        if self.over(background).contrast(background) >= minimum { return self; }
        let base = self.over(background);
        for step in 1..=20 {
            let color = fallback.alpha(step as f32 / 20.0).over(base);
            if color.contrast(background) >= minimum { return color; }
        }
        fallback
    }

    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r, g: self.g, b: self.b, a: self.a }
    }
}

/// DIP 단위 사각형.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.w / 2.0
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, (self.w - dx * 2.0).max(0.0), (self.h - dy * 2.0).max(0.0))
    }

    /// 두 사각형이 겹치는 부분(안 겹치면 크기 0).
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Rect::new(x, y, (self.right().min(other.right()) - x).max(0.0), (self.bottom().min(other.bottom()) - y).max(0.0))
    }

    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

/// 글꼴 종류. 글자는 Windows 11 시스템 글꼴, 아이콘은 Segoe Fluent Icons(Windows 10은 MDL2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Text,
    Display,
    Icons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Semibold,
}

impl Weight {
    fn dwrite(self) -> DWRITE_FONT_WEIGHT {
        DWRITE_FONT_WEIGHT(match self {
            Weight::Regular => 400,
            Weight::Semibold => 600,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub family: Family,
    pub size: f32,
    pub weight: Weight,
}

impl Font {
    pub const fn text(size: f32) -> Font {
        Font { family: Family::Text, size, weight: Weight::Regular }
    }

    pub const fn semibold(size: f32) -> Font {
        Font { family: Family::Text, size, weight: Weight::Semibold }
    }

    pub const fn display(size: f32, weight: Weight) -> Font {
        Font { family: Family::Display, size, weight }
    }

    pub const fn icons(size: f32) -> Font {
        Font { family: Family::Icons, size, weight: Weight::Regular }
    }

    pub const fn weight(self, weight: Weight) -> Font {
        Font { weight, ..self }
    }

    fn key(&self) -> (Family, u32, Weight) {
        (self.family, (self.size * 100.0) as u32, self.weight)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

impl Align {
    fn dwrite(self) -> DWRITE_TEXT_ALIGNMENT {
        match self {
            Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
        }
    }
}

struct FormatEntry {
    format: IDWriteTextFormat,
    ellipsis: Option<IDWriteInlineObject>,
}

/// 그리기 도구(앱 전체에서 하나, UI 스레드 전용).
pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    families: [HSTRING; 3],
    formats: RefCell<HashMap<(Family, u32, Weight), FormatEntry>>,
    line_heights: RefCell<HashMap<(Family, u32, Weight), f32>>,
    round_cap: ID2D1StrokeStyle,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let round_cap = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let families = [
                HSTRING::from(pick_family(&dwrite, &["Segoe UI Variable Text", "Segoe UI"])),
                HSTRING::from(pick_family(&dwrite, &["Segoe UI Variable Display", "Segoe UI"])),
                HSTRING::from(pick_family(&dwrite, &["Segoe Fluent Icons", "Segoe MDL2 Assets"])),
            ];
            Ok(Gfx { d2d, dwrite, families, formats: RefCell::new(HashMap::new()), line_heights: RefCell::new(HashMap::new()), round_cap })
        }
    }

    fn format(&self, font: Font) -> Result<std::cell::Ref<'_, FormatEntry>> {
        let key = font.key();
        if !self.formats.borrow().contains_key(&key) {
            let family = &self.families[match font.family {
                Family::Text => 0,
                Family::Display => 1,
                Family::Icons => 2,
            }];
            unsafe {
                let format = self.dwrite.CreateTextFormat(
                    family,
                    None,
                    font.weight.dwrite(),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font.size,
                    &HSTRING::from("ko-KR"),
                )?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&format).ok();
                self.formats.borrow_mut().insert(key, FormatEntry { format, ellipsis });
            }
        }
        Ok(std::cell::Ref::map(self.formats.borrow(), |formats| &formats[&key]))
    }

    /// 한 줄(넘치면 말줄임) 또는 여러 줄 글자 배치.
    pub fn layout(&self, text: &str, font: Font, width: f32, height: f32, align: Align, wrap: bool) -> Result<IDWriteTextLayout> {
        let entry = self.format(font)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&wide, &entry.format, width.max(0.0), height.max(0.0))?;
            layout.SetTextAlignment(align.dwrite())?;
            if wrap {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            }
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            layout.SetTrimming(&trimming, entry.ellipsis.as_ref())?;
            Ok(layout)
        }
    }

    /// 글자 폭·높이(DIP). 한 줄 기준.
    pub fn measure(&self, text: &str, font: Font) -> (f32, f32) {
        self.layout(text, font, 10_000.0, 1_000.0, Align::Start, false)
            .and_then(|layout| metrics(&layout))
            .map(|metrics| (metrics.widthIncludingTrailingWhitespace, metrics.height))
            .unwrap_or((0.0, font.size * 1.3))
    }

    /// 한 줄 높이(한글이 들어간 줄 기준, 글꼴마다 한 번만 잰다).
    pub fn line_height(&self, font: Font) -> f32 {
        let key = font.key();
        if let Some(height) = self.line_heights.borrow().get(&key) {
            return *height;
        }
        let height = self.measure("가Ag", font).1.ceil();
        self.line_heights.borrow_mut().insert(key, height);
        height
    }

    /// 폭 안에서 줄을 바꿔 쓴 글자의 높이.
    pub fn paragraph_height(&self, text: &str, font: Font, width: f32) -> f32 {
        self.layout(text, font, width, 10_000.0, Align::Start, true)
            .and_then(|layout| metrics(&layout))
            .map(|metrics| metrics.height.ceil())
            .unwrap_or_else(|_| self.line_height(font))
    }
}

fn point(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn metrics(layout: &IDWriteTextLayout) -> Result<windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS> {
    let mut metrics = Default::default();
    unsafe { layout.GetMetrics(&mut metrics)? };
    Ok(metrics)
}

/// 설치된 글꼴 중 처음으로 있는 것(없으면 마지막 것).
fn pick_family(dwrite: &IDWriteFactory, names: &[&str]) -> String {
    unsafe {
        let mut collection = None;
        if dwrite.GetSystemFontCollection(&mut collection, false).is_ok() {
            if let Some(collection) = collection {
                for name in names {
                    let mut index = 0;
                    let mut exists = BOOL(0);
                    if collection.FindFamilyName(&HSTRING::from(*name), &mut index, &mut exists).is_ok() && exists.as_bool() {
                        return (*name).to_string();
                    }
                }
            }
        }
    }
    names.last().copied().unwrap_or("Segoe UI").to_string()
}

/// 32비트 DIB와 거기에 그리는 렌더 타깃(UpdateLayeredWindow·아이콘용). 크기는 픽셀.
pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
    target: ID2D1DCRenderTarget,
    /// 그림(앨범아트·미리보기)을 이 렌더 타깃용으로 바꿔 둔 것. 그림 번호로 찾는다
    bitmaps: RefCell<HashMap<u64, CachedBitmap>>,
}

struct CachedBitmap {
    bitmap: ID2D1Bitmap,
    used: bool,
}

impl Surface {
    pub fn new(gfx: &Gfx, width: i32, height: i32) -> Result<Surface> {
        let width = width.max(1);
        let height = height.max(1);
        crate::image::pixel_layout(width as u32, height as u32).ok_or(windows::Win32::Foundation::E_FAIL)?;
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, bitmap);
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = gfx.d2d.CreateDCRenderTarget(&properties)?;
            target.BindDC(dc, &RECT { left: 0, top: 0, right: width, bottom: height })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Surface { dc, bitmap, old, bits: bits.cast(), width, height, target, bitmaps: RefCell::new(HashMap::new()) })
        }
    }

    pub fn hdc(&self) -> HDC {
        self.dc
    }

    /// 픽셀 데이터(BGRA, 알파 곱한 값). 아이콘·PNG 저장용.
    pub fn pixels(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.width * self.height * 4) as usize) }
    }

    /// 투명하게 지우고 `scale`(DPI/96) 배율로 그린다.
    pub fn draw(&self, gfx: &Gfx, scale: f32, paint: impl FnOnce(&Canvas)) -> Result<()> {
        unsafe {
            self.target.SetDpi(96.0 * scale, 96.0 * scale);
            self.target.BeginDraw();
            self.target.Clear(Some(&Color::TRANSPARENT.d2d()));
            let target: ID2D1RenderTarget = windows::core::Interface::cast(&self.target)?;
            let brush = target.CreateSolidColorBrush(&Color::BLACK.d2d(), None)?;
            let canvas = Canvas { target: &target, gfx, brush, opacity: std::cell::Cell::new(1.0), bitmaps: &self.bitmaps };
            paint(&canvas);
            drop(canvas);
            let result = self.target.EndDraw(None, None);
            // 이전 탭의 미리보기와 앨범아트는 다음 프레임에 쓰이지 않으면 바로 놓는다.
            self.bitmaps.borrow_mut().retain(|_, entry| std::mem::take(&mut entry.used));
            // 픽셀을 바로 읽을 수 있게 GDI가 비트맵에 다 쓸 때까지 기다린다
            let _ = GdiFlush();
            result
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// 그리기 도구 모음(한 프레임 동안).
pub struct Canvas<'a> {
    target: &'a ID2D1RenderTarget,
    pub gfx: &'a Gfx,
    brush: ID2D1SolidColorBrush,
    opacity: std::cell::Cell<f32>,
    bitmaps: &'a RefCell<HashMap<u64, CachedBitmap>>,
}

impl Canvas<'_> {
    fn brush(&self, color: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color.alpha(self.opacity.get()).d2d()) };
        &self.brush
    }

    /// 이후에 그리는 것의 불투명도(내용이 나타나고 사라질 때).
    pub fn set_opacity(&self, opacity: f32) {
        self.opacity.set(opacity.clamp(0.0, 1.0));
    }

    pub fn opacity(&self) -> f32 {
        self.opacity.get()
    }

    pub fn fill_rect(&self, rect: Rect, color: Color) {
        unsafe { self.target.FillRectangle(&rect.d2d(), self.brush(color)) };
    }

    pub fn fill_rounded(&self, rect: Rect, radius: f32, color: Color) {
        let rounded = D2D1_ROUNDED_RECT { rect: rect.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&rounded, self.brush(color)) };
    }

    /// 반사광을 레이어드 창 자체의 둥근 윤곽 안에만 그린다.
    pub fn glass_rim(&self, rect: Rect, radius: f32) -> Result<()> {
        use windows::Win32::Graphics::Direct2D::{Common::D2D1_GRADIENT_STOP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES};
        let stops = [(0.0, 0.68), (0.22, 0.24), (0.57, 0.10), (0.86, 0.23), (1.0, 0.48)]
            .map(|(position, alpha)| D2D1_GRADIENT_STOP {
                position, color: Color::WHITE.alpha(alpha * self.opacity()).d2d(),
            });
        let axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: point(rect.x, rect.y), endPoint: point(rect.right(), rect.bottom()),
        };
        let r = (radius - 0.5).max(0.0);
        let rim = D2D1_ROUNDED_RECT { rect: rect.inset(0.5, 0.5).d2d(), radiusX: r, radiusY: r };
        unsafe {
            let stops = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let brush = self.target.CreateLinearGradientBrush(&axis, None, &stops)?;
            self.target.DrawRoundedRectangle(&rim, &brush, 1.0, None);
        }
        Ok(())
    }

    pub fn stroke_rounded(&self, rect: Rect, radius: f32, color: Color, width: f32) {
        let half = width / 2.0;
        let rect = Rect::new(rect.x + half, rect.y + half, rect.w - width, rect.h - width);
        let rounded = D2D1_ROUNDED_RECT { rect: rect.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&rounded, self.brush(color), width, None) };
    }

    /// 원 테두리(선의 가운데가 반지름에 온다).
    pub fn stroke_circle(&self, x: f32, y: f32, radius: f32, color: Color, width: f32) {
        let ellipse = D2D1_ELLIPSE { point: point(x, y), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawEllipse(&ellipse, self.brush(color), width, None) };
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, color: Color, width: f32) {
        unsafe {
            self.target.DrawLine(point(x0, y0), point(x1, y1), self.brush(color), width, &self.gfx.round_cap);
        }
    }

    /// 원호(12시 방향에서 시계 방향으로 `fraction`만큼). 사용량 고리용.
    pub fn arc(&self, x: f32, y: f32, radius: f32, fraction: f32, color: Color, width: f32) {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction <= 0.0 {
            return;
        }
        if fraction >= 0.999 {
            let ellipse = D2D1_ELLIPSE { point: point(x, y), radiusX: radius, radiusY: radius };
            unsafe { self.target.DrawEllipse(&ellipse, self.brush(color), width, None) };
            return;
        }
        let angle = fraction * std::f32::consts::TAU;
        let end = point(x + radius * angle.sin(), y - radius * angle.cos());
        let result: Result<()> = (|| unsafe {
            let path = self.gfx.d2d.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(x, y - radius), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: end,
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if fraction > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.target.DrawGeometry(&path, self.brush(color), width, &self.gfx.round_cap);
            Ok(())
        })();
        let _ = result;
    }

    /// 다각형을 채운다(그래프 아래 면 등).
    pub fn fill_polygon(&self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        let result: Result<()> = (|| unsafe {
            let path = self.gfx.d2d.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in &points[1..] {
                sink.AddLine(point(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.target.FillGeometry(&path, self.brush(color), None);
            Ok(())
        })();
        let _ = result;
    }

    /// 꺾은선(끝과 이음이 둥글다).
    pub fn polyline(&self, points: &[(f32, f32)], color: Color, width: f32) {
        if points.len() < 2 {
            return;
        }
        let result: Result<()> = (|| unsafe {
            let path = self.gfx.d2d.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            for &(x, y) in &points[1..] {
                sink.AddLine(point(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.target.DrawGeometry(&path, self.brush(color), width, &self.gfx.round_cap);
            Ok(())
        })();
        let _ = result;
    }

    pub fn text(&self, text: &str, rect: Rect, font: Font, color: Color, align: Align) {
        self.draw_text(text, rect, font, color, align, false, None);
    }

    pub fn paragraph(&self, text: &str, rect: Rect, font: Font, color: Color, align: Align) {
        self.draw_text(text, rect, font, color, align, true, None);
    }

    /// 그림자와 본문은 위치·색만 다르므로 DirectWrite 레이아웃을 공유한다.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(&self, text: &str, rect: Rect, font: Font, color: Color, align: Align, wrap: bool, shadow: Option<(Color, f32)>) {
        let Ok(layout) = self.gfx.layout(text, font, rect.w, rect.h, align, wrap) else { return };
        unsafe {
            let options = if wrap {
                let _ = layout.SetParagraphAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                D2D1_DRAW_TEXT_OPTIONS_CLIP
            } else {
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
            };
            if let Some((shade, dy)) = shadow {
                self.target.DrawTextLayout(point(rect.x, rect.y + dy), &layout, self.brush(shade), options);
            }
            self.target.DrawTextLayout(point(rect.x, rect.y), &layout, self.brush(color), options);
        }
    }

    /// 아이콘 글꼴의 글리프 하나를 사각형 가운데에.
    pub fn glyph(&self, glyph: char, rect: Rect, size: f32, color: Color) {
        let mut buffer = [0u8; 4];
        self.text(glyph.encode_utf8(&mut buffer), rect, Font::icons(size), color, Align::Center);
    }

    /// 그림을 사각형에 꽉 차게(넘치는 쪽은 가운데를 잘라) 그린다. `radius`만큼 모서리를 둥글게.
    pub fn image(&self, image: &Image, rect: Rect, radius: f32) {
        if image.width == 0 || image.height == 0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let Some(bitmap) = self.bitmap(image) else { return };
        let (width, height) = (image.width as f32, image.height as f32);
        let scale = (rect.w / width).max(rect.h / height);
        let transform = Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: rect.center_x() - width * scale / 2.0,
            M32: rect.center_y() - height * scale / 2.0,
        };
        unsafe {
            let properties = D2D1_BITMAP_BRUSH_PROPERTIES {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            };
            let brush_properties = D2D1_BRUSH_PROPERTIES { opacity: self.opacity.get(), transform };
            let Ok(brush) = self.target.CreateBitmapBrush(&bitmap, Some(&properties), Some(&brush_properties)) else { return };
            let rounded = D2D1_ROUNDED_RECT { rect: rect.d2d(), radiusX: radius.max(0.0), radiusY: radius.max(0.0) };
            self.target.FillRoundedRectangle(&rounded, &brush);
        }
    }

    fn bitmap(&self, image: &Image) -> Option<ID2D1Bitmap> {
        if let Some(entry) = self.bitmaps.borrow_mut().get_mut(&image.id) {
            entry.used = true;
            return Some(entry.bitmap.clone());
        }
        // 픽셀 길이가 `width * height * 4`와 맞지 않으면 raw 포인터를 넘기지 않는다.
        let (stride, needed) = crate::image::pixel_layout(image.width, image.height)?;
        if image.pixels.len() < needed {
            return None;
        }
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U { width: image.width, height: image.height };
        let bitmap = unsafe { self.target.CreateBitmap(size, Some(image.pixels.as_ptr().cast()), stride, &properties) }.ok()?;
        let mut bitmaps = self.bitmaps.borrow_mut();
        // 오래 켜 둔 그림판에 그림이 쌓이지 않게 한다
        if bitmaps.len() >= 64 {
            bitmaps.clear();
        }
        bitmaps.insert(image.id, CachedBitmap { bitmap: bitmap.clone(), used: true });
        Some(bitmap)
    }

    pub fn push_clip(&self, rect: Rect) {
        unsafe { self.target.PushAxisAlignedClip(&rect.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }

    pub fn pop_clip(&self) {
        unsafe { self.target.PopAxisAlignedClip() };
    }
}

#[test]
fn surface_drops_unused_bitmaps_after_switching_tabs() {
    let gfx = Gfx::new().unwrap();
    let surface = Surface::new(&gfx, 8, 8).unwrap();
    let image = Image::new(2, 2, vec![255; 16]).unwrap();
    for _ in 0..2 {
        surface.draw(&gfx, 1.0, |canvas| {
            assert!(canvas.bitmap(&image).is_some());
        }).unwrap();
        assert_eq!(surface.bitmaps.borrow().len(), 1);
    }
    surface.draw(&gfx, 1.0, |_| {}).unwrap();
    assert!(surface.bitmaps.borrow().is_empty());
}
