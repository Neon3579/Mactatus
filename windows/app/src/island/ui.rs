//! 아일랜드 안의 그리기 도우미. 같은 그리기 함수로 크기만 재거나(그림판 없음) 실제로 그린다.
//! 누를 수 있는 곳(탭·버튼)은 그리면서 목록에 남겨 두고, 마우스·키보드가 그 목록에서 찾는다.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use mactatus_core::metrics::{CoreGroup, CoreReading, MetricsHistory};
use windows::Win32::Graphics::Gdi::{COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT};

use crate::gfx::{Align, Canvas, Color, Font, Gfx, Rect};
use crate::image::Image;
use crate::theme;

use super::view::Tab;

/// 유리 표면 종류(고대비·기본 테마는 `None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassStyle {
    None,
    Liquid,
    Frosted,
}

/// 아일랜드의 색. 바탕은 맥 노치처럼 순수 검정(디자인 규칙의 예외)이고, 그 위의 색은 Windows 11 Fluent 다크 테마 값이다.
/// 고대비에서는 시스템 색을 쓴다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub fill: Color,
    /// 모양 테두리(어두운 바탕화면에서도 모양이 보이게)
    pub stroke: Color,
    pub text: Color,
    pub secondary: Color,
    pub tertiary: Color,
    pub card: Color,
    pub card_stroke: Color,
    /// 막대·고리의 빈 부분
    pub track: Color,
    /// 바탕 없는 버튼에 마우스를 올림·누름·선택됨
    pub hover: Color,
    pub pressed: Color,
    /// 보통 버튼(작업 관리자 열기)
    pub button: Color,
    pub button_hover: Color,
    pub button_pressed: Color,
    pub button_stroke: Color,
    pub focus: Color,
    pub success: Color,
    pub caution: Color,
    pub warning: Color,
    pub critical: Color,
    pub high_contrast: bool,
    pub glass: GlassStyle,
    /// 유리 배경이 밝은 쪽인지(밝은 배경 → 어두운 글자, 어두운 배경 → 흰 글자).
    pub light_glass: bool,
    /// 투명 유리 위에서 글자가 배경 색에 묻히지 않게 까는 은은한 광학 그림자/후광.
    pub text_shadow: Option<Color>,
}

impl Palette {
    /// Fluent 다크 테마(TextFillColorPrimary·Secondary·Tertiary, CardBackgroundFillColorDefault,
    /// ControlAltFillColorQuarternary, SubtleFillColorSecondary·Tertiary, ControlFillColorDefault·Secondary·Tertiary,
    /// ControlStrokeColorDefault, DividerStrokeColorDefault, SystemFillColorSuccess·Caution·Critical).
    pub const DARK: Palette = Palette {
        fill: Color::BLACK,
        stroke: white(0x15),
        text: Color::WHITE,
        secondary: white(0xC5),
        tertiary: white(0x87),
        card: white(0x0D),
        card_stroke: Color::TRANSPARENT,
        track: white(0x12),
        hover: white(0x0F),
        pressed: white(0x0A),
        button: white(0x0F),
        button_hover: white(0x15),
        button_pressed: white(0x08),
        button_stroke: white(0x12),
        focus: Color::WHITE,
        success: Color::hex(0x6CCB5F),
        caution: Color::hex(0xFCE100),
        warning: Color::hex(0xFFAA59),
        critical: Color::hex(0xFF99A4),
        high_contrast: false,
        glass: GlassStyle::None,
        light_glass: false,
        text_shadow: None,
    };

    /// 지금 설정에 맞는 색.
    pub fn current() -> Palette {
        if theme::high_contrast() { Palette::high_contrast() } else { Palette::DARK }
    }

    #[cfg(test)]
    pub fn styled(self, settings: &mactatus_core::settings::Settings) -> Self {
        self.styled_for(settings, false)
    }

    pub fn styled_for(mut self, settings: &mactatus_core::settings::Settings, backdrop_light: bool) -> Self {
        if self.high_contrast { return self; }
        let opacity = settings.island_opacity as f32 / 100.0;
        let accent = Color::hex(settings.island_accent as u32);
        self.focus = accent;
        let custom_glass = settings.island_theme == 5 && settings.island_opacity < 100;
        self.glass = match settings.island_theme {
            1 => GlassStyle::Liquid,
            2 => GlassStyle::Frosted,
            5 if custom_glass => GlassStyle::Liquid,
            _ => GlassStyle::None,
        };
        if matches!(settings.island_theme, 1 | 2) || custom_glass {
            // 유리 테마(및 불투명도 100% 미만 Custom)는 진짜 투명 유리로 뒤 블러 배경을 선명하게 통과시킨다.
            // Custom은 사용자가 고른 색을 틴트 리퀴드 글래스 색감으로 그대로 살린다.
            let t = ((settings.island_opacity - 20) as f32 / 80.0).clamp(0.0, 1.0);
            let desktop = if backdrop_light { Color::WHITE } else { Color::BLACK };
            let (fill, light_ink) = if custom_glass {
                let tint = Color::hex(settings.island_background as u32).alpha(0.16 + 0.36 * t);
                let shown = tint.over(desktop);
                (tint, shown.contrast(Color::BLACK) >= shown.contrast(Color::WHITE))
            } else if settings.island_theme == 1 {
                let fill = if backdrop_light {
                    Color::hex(0xF6FAFF).alpha(0.14 + 0.24 * t)
                } else {
                    Color::hex(0x162030).alpha(0.16 + 0.18 * t)
                };
                (fill, backdrop_light)
            } else {
                let fill = if backdrop_light {
                    Color::hex(0xF2F5FA).alpha(0.28 + 0.30 * t)
                } else {
                    Color::hex(0x202734).alpha(0.26 + 0.28 * t)
                };
                (fill, backdrop_light)
            };
            self.fill = fill;
            self.light_glass = light_ink;
            if self.glass == GlassStyle::Liquid {
                if light_ink {
                    let ink = Color::hex(0x0A101C);
                    self.stroke = Color::WHITE.alpha(0.45);
                    self.text = ink;
                    self.secondary = Color::hex(0x1B263B).alpha(0.86);
                    self.tertiary = Color::hex(0x2E3D56).alpha(0.74);
                    self.card = Color::WHITE.alpha(0.30);
                    self.card_stroke = Color::WHITE.alpha(0.40);
                    self.track = ink.alpha(0.15);
                    self.hover = Color::WHITE.alpha(0.36);
                    self.pressed = Color::WHITE.alpha(0.22);
                    self.button = Color::WHITE.alpha(0.30);
                    self.button_hover = Color::WHITE.alpha(0.44);
                    self.button_pressed = Color::WHITE.alpha(0.22);
                    self.button_stroke = Color::WHITE.alpha(0.40);
                    self.success = Color::hex(0x0E7A40);
                    self.caution = Color::hex(0x9E5700);
                    self.warning = Color::hex(0xB54200);
                    self.critical = Color::hex(0xC21D37);
                    self.text_shadow = Some(Color::WHITE.alpha(0.55));
                } else {
                    self.stroke = Color::WHITE.alpha(0.38);
                    self.text = Color::WHITE;
                    self.secondary = Color::WHITE.alpha(0.88);
                    self.tertiary = Color::WHITE.alpha(0.70);
                    self.card = Color::WHITE.alpha(0.12);
                    self.card_stroke = Color::WHITE.alpha(0.22);
                    self.track = Color::WHITE.alpha(0.22);
                    self.hover = Color::WHITE.alpha(0.18);
                    self.pressed = Color::WHITE.alpha(0.10);
                    self.button = Color::WHITE.alpha(0.14);
                    self.button_hover = Color::WHITE.alpha(0.24);
                    self.button_pressed = Color::WHITE.alpha(0.10);
                    self.button_stroke = Color::WHITE.alpha(0.24);
                    self.text_shadow = Some(Color::BLACK.alpha(0.58));
                }
            } else if light_ink {
                let ink = Color::hex(0x0D1420);
                self.stroke = Color::WHITE.alpha(0.36);
                self.text = ink;
                self.secondary = ink.alpha(0.80);
                self.tertiary = ink.alpha(0.66);
                self.card = Color::WHITE.alpha(0.42);
                self.card_stroke = Color::WHITE.alpha(0.36);
                self.track = ink.alpha(0.14);
                self.hover = Color::WHITE.alpha(0.42);
                self.pressed = Color::WHITE.alpha(0.28);
                self.button = Color::WHITE.alpha(0.36);
                self.button_hover = Color::WHITE.alpha(0.50);
                self.button_pressed = Color::WHITE.alpha(0.26);
                self.button_stroke = Color::WHITE.alpha(0.36);
                self.success = Color::hex(0x107640);
                self.caution = Color::hex(0x985400);
                self.warning = Color::hex(0xAA4200);
                self.critical = Color::hex(0xBC1F37);
                self.text_shadow = Some(Color::WHITE.alpha(0.45));
            } else {
                self.stroke = Color::WHITE.alpha(0.26);
                self.text = Color::WHITE;
                self.secondary = Color::WHITE.alpha(0.86);
                self.tertiary = Color::WHITE.alpha(0.68);
                self.card = Color::WHITE.alpha(0.14);
                self.card_stroke = Color::WHITE.alpha(0.18);
                self.track = Color::WHITE.alpha(0.20);
                self.hover = Color::WHITE.alpha(0.16);
                self.pressed = Color::WHITE.alpha(0.10);
                self.button = Color::WHITE.alpha(0.14);
                self.button_hover = Color::WHITE.alpha(0.22);
                self.button_pressed = Color::WHITE.alpha(0.10);
                self.button_stroke = Color::WHITE.alpha(0.20);
                self.text_shadow = Some(Color::BLACK.alpha(0.48));
            }
            let bg = self.fill.over(desktop);
            let ink = if light_ink { Color::BLACK } else { Color::WHITE };
            let card_bg = self.card.over(bg);
            let worst = if card_bg.contrast(ink) < bg.contrast(ink) { card_bg } else { bg };
            self.text = self.text.readable(worst, ink, 4.5);
            self.secondary = self.secondary.readable(worst, ink, 4.5);
            self.tertiary = self.tertiary.readable(worst, ink, 4.5);
            self.focus = accent.readable(worst, ink, 4.5);
            self.success = self.success.readable(worst, ink, 4.5);
            self.warning = self.warning.readable(worst, ink, 4.5);
            self.caution = self.caution.readable(worst, ink, 4.5);
            self.critical = self.critical.readable(worst, ink, 4.5);
            return self;
        }
        self.fill = match settings.island_theme {
            3 => { self.stroke = Color::TRANSPARENT; Color::BLACK }
            4 => Color::hex(0xF6F8FC),
            5 => Color::hex(settings.island_background as u32).alpha(opacity),
            _ => Color::BLACK,
        };
        // 화면을 캡처하지 않고 검정·흰색 바탕 모두에서 본문 대비를 확보한다.
        // 설정값은 보존하고 그릴 때만 필요한 최소 불투명도를 적용한다.
        let light = loop {
            let dark_ink = self.fill.over(Color::BLACK).contrast(Color::BLACK);
            let white_ink = self.fill.over(Color::WHITE).contrast(Color::WHITE);
            if dark_ink.max(white_ink) >= 4.5 || self.fill.a >= 1.0 { break dark_ink >= white_ink; }
            self.fill.a = (self.fill.a + 0.01).min(1.0);
        };
        if light {
            let ink = Color::hex(0x111827);
            self.text = ink;
            self.secondary = ink.alpha(0.78);
            self.tertiary = ink.alpha(0.62);
            self.stroke = ink.alpha(0.16);
            self.card = Color::WHITE.alpha(0.78);
            self.card_stroke = ink.alpha(0.08);
            self.track = ink.alpha(0.12);
            self.hover = ink.alpha(0.08);
            self.pressed = ink.alpha(0.16);
            self.button = ink.alpha(0.06);
            self.button_hover = ink.alpha(0.12);
            self.button_pressed = ink.alpha(0.16);
            self.button_stroke = ink.alpha(0.13);
            self.success = Color::hex(0x137441);
            self.caution = Color::hex(0x985400);
            self.warning = Color::hex(0xA44200);
            self.critical = Color::hex(0xB42338);
        }
        let worst = self.fill.over(if light { Color::BLACK } else { Color::WHITE });
        let ink = if light { Color::BLACK } else { Color::WHITE };
        self.text = self.text.readable(worst, ink, 4.5);
        let card = self.card.over(worst);
        let base = if card.contrast(ink) < worst.contrast(ink) { card } else { worst };
        if base.contrast(ink) < 4.5 {
            self.card = if light { Color::WHITE } else { Color::BLACK }.alpha(0.15);
        }
        let base = self.card.over(worst);
        let base = if base.contrast(ink) < worst.contrast(ink) { base } else { worst };
        self.text = self.text.readable(base, ink, 4.5);
        self.secondary = self.secondary.readable(base, ink, 4.5);
        self.tertiary = self.tertiary.readable(base, ink, 4.5);
        self.focus = accent.readable(base, ink, 3.0);
        self.success = self.success.readable(base, ink, 4.5);
        self.warning = self.warning.readable(base, ink, 4.5);
        self.caution = self.caution.readable(base, ink, 4.5);
        self.critical = self.critical.readable(base, ink, 4.5);
        self
    }

    /// 고대비: 창 바탕·글자·강조 색만 쓰고, 면은 테두리로 구분한다.
    fn high_contrast() -> Palette {
        let window = theme::system_color(COLOR_WINDOW);
        let text = theme::system_color(COLOR_WINDOWTEXT);
        let gray = theme::system_color(COLOR_GRAYTEXT);
        let highlight = theme::system_color(COLOR_HIGHLIGHT);
        Palette {
            fill: window,
            stroke: text,
            text,
            secondary: text,
            tertiary: gray,
            card: Color::TRANSPARENT,
            card_stroke: text,
            track: gray,
            hover: highlight.alpha(0.35),
            pressed: highlight.alpha(0.55),
            button: Color::TRANSPARENT,
            button_hover: highlight.alpha(0.35),
            button_pressed: highlight.alpha(0.55),
            button_stroke: text,
            focus: highlight,
            success: highlight,
            caution: highlight,
            warning: highlight,
            critical: highlight,
            high_contrast: true,
            glass: GlassStyle::None,
            light_glass: false,
            text_shadow: None,
        }
    }

    /// 사용률에 맞는 상태 색(정상 초록 / 70% 이상 노랑 / 90% 이상 빨강).
    pub fn status(&self, fraction: f64) -> Color {
        if fraction >= 0.9 {
            self.critical
        } else if fraction >= 0.7 {
            self.caution
        } else {
            self.success
        }
    }
}

#[test]
fn theme_contrast_survives_both_desktop_extremes() {
    use mactatus_core::settings::Settings;
    for island_theme in [0, 3, 4, 5] {
        for island_background in [0xffffff, 0, 0x777777, 0xff0000, 0x182639] {
            let opacities: &[i32] = if island_theme == 5 { &[100] } else { &[20, 55, 85, 100] };
            for &island_opacity in opacities {
                let s = Settings { island_theme, island_background, island_opacity, ..Settings::default() };
                let p = Palette::DARK.styled(&s);
                for desktop in [Color::BLACK, Color::WHITE] {
                    let fill = p.fill.over(desktop);
                    for bg in [fill, p.card.over(fill)] {
                        for fg in [p.text, p.secondary, p.tertiary, p.caution, p.warning, p.critical, p.success] {
                            assert!(fg.over(bg).contrast(bg) >= 4.499, "{island_theme} {island_background:x} {island_opacity} {fg:?} {bg:?}");
                        }
                        assert!(p.focus.over(bg).contrast(bg) >= 2.999);
                    }
                }
            }
        }
    }
    // 유리 테마와 반투명 Custom(틴트 리퀴드 글래스)은 투명도를 유지하고 배경 밝기에 맞춰 대비를 확보한다.
    for (island_theme, bg_color) in [(1, 0x182639), (2, 0x182639), (5, 0xa3dcaf), (5, 0x182639), (5, 0xffffff), (5, 0x000000)] {
        for backdrop_light in [false, true] {
            let opacities: &[i32] = if island_theme == 5 { &[20, 55, 70] } else { &[20, 55, 70, 100] };
            for &island_opacity in opacities {
                let s = Settings { island_theme, island_background: bg_color, island_opacity, ..Settings::default() };
                let p = Palette::DARK.styled_for(&s, backdrop_light);
                assert!(p.text_shadow.is_some());
                if island_theme == 5 {
                    assert_eq!(p.glass, GlassStyle::Liquid);
                }
                if island_theme == 1 && island_opacity <= 70 {
                    assert!(p.fill.a <= 0.35, "Liquid Glass must remain truly translucent: {}", p.fill.a);
                }
                let desktop = if backdrop_light { Color::WHITE } else { Color::BLACK };
                let fill = p.fill.over(desktop);
                for bg in [fill, p.card.over(fill)] {
                    for fg in [p.text, p.secondary, p.tertiary, p.caution, p.warning, p.critical, p.success, p.focus] {
                        assert!(fg.over(bg).contrast(bg) >= 4.499, "glass {island_theme} #{bg_color:06x} light={backdrop_light} {island_opacity} {fg:?} {bg:?}");
                    }
                }
            }
        }
    }
    let high = Palette { high_contrast: true, ..Palette::DARK };
    assert_eq!(high.styled(&Settings::default()), high);
}

/// 이름 풍선의 자리: 버튼 아래 가운데. 모양 밖으로 나가면 옆으로 밀고, 아래에 자리가 없으면 버튼 위로 올린다.
fn tip_rect(button: Rect, bounds: Rect, text_width: f32, line_height: f32) -> Rect {
    const GAP: f32 = 6.0;
    /// 둥근 모서리에 걸리지 않을 만큼
    const INSET: f32 = 10.0;
    let (width, height) = (text_width + 18.0, line_height + 12.0);
    let left = bounds.x + INSET;
    let x = (button.center_x() - width / 2.0).min(bounds.right() - INSET - width).max(left);
    let below = button.bottom() + GAP;
    let y = if below + height <= bounds.bottom() - INSET { below } else { button.y - GAP - height };
    Rect::new(x, y, width, height)
}

/// 이름 풍선의 바탕·테두리·글자(Fluent 도구 설명 값). 고대비에서는 시스템 색을 쓴다.
fn tip_colors(palette: &Palette) -> (Color, Color, Color) {
    if palette.high_contrast {
        (palette.fill, palette.text, palette.text)
    } else if palette.text.contrast(Color::BLACK) >= palette.text.contrast(Color::WHITE) {
        // 밝은 글자를 쓰는 어두운 아일랜드
        (Color::hex(0x2C2C2C), Color::WHITE.alpha(0.12), Color::WHITE)
    } else {
        (Color::hex(0xF9F9F9), Color::BLACK.alpha(0.12), Color::hex(0x1B1B1B))
    }
}

#[test]
fn name_tips_stay_inside_the_island() {
    let island = Rect::new(0.0, 0.0, 600.0, 300.0);
    // 왼쪽 끝 탭, 오른쪽 끝 설정, 아래쪽 줄의 작은 버튼
    let tab = tip_rect(Rect::new(12.0, 8.0, 40.0, 32.0), island, 60.0, 16.0);
    let settings = tip_rect(Rect::new(548.0, 8.0, 40.0, 32.0), island, 120.0, 16.0);
    let row = tip_rect(Rect::new(554.0, 256.0, 26.0, 26.0), island, 60.0, 16.0);
    for tip in [tab, settings, row] {
        assert!(tip.x >= 10.0 && tip.right() <= 590.0 && tip.y >= 0.0 && tip.bottom() <= 290.0, "{tip:?}");
    }
    assert!(tab.y > 40.0 && settings.y > 40.0, "버튼 아래");
    assert!(row.bottom() < 256.0, "아래에 자리가 없으면 위");
    let middle = tip_rect(Rect::new(280.0, 8.0, 40.0, 32.0), island, 60.0, 16.0);
    assert_eq!(middle.center_x(), 300.0, "자리가 있으면 버튼 가운데");
}

#[test]
fn name_tips_are_readable_in_every_theme() {
    use mactatus_core::settings::Settings;
    for island_theme in 0..=5 {
        for (backdrop_light, island_opacity) in [(false, 55), (true, 55), (false, 100), (true, 100)] {
            let settings = Settings { island_theme, island_opacity, ..Settings::default() };
            let (fill, _, text) = tip_colors(&Palette::DARK.styled_for(&settings, backdrop_light));
            assert!(fill.a >= 1.0 && text.contrast(fill) >= 4.5, "{island_theme} {backdrop_light}");
        }
    }
}

const fn white(alpha: u8) -> Color {
    Color { r: 1.0, g: 1.0, b: 1.0, a: alpha as f32 / 255.0 }
}

/// 누를 수 있는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Tab(Tab),
    /// 탭 줄 오른쪽 끝의 설정
    Settings,
    Refresh,
    TaskManager,
    /// 미니(누르면 그 탭으로 펼친다): AI 사용량·CPU 부분, 일시 알림, 다운로드·음악
    Compact(Tab),
    /// 탭 머리의 버튼(번호의 뜻은 탭마다 다르다)
    Action(Tab, u8),
    /// 목록의 한 줄·칸(누르면 열기·복사, 끌면 꺼내기)
    Item(Tab, u16),
    /// 줄 안의 작은 버튼
    ItemAction(Tab, u16, u8),
    /// 음악 재생 위치 막대
    Timeline,
    /// 클립보드 검색 칸
    Search,
}

impl Target {
    /// 끌어서 파일로 꺼낼 수 있는 것.
    pub fn draggable(self) -> bool {
        matches!(self, Target::Item(Tab::Downloads | Tab::Screenshots | Tab::FileTray, _))
    }
}

/// 그린 자리(창 안 DIP 좌표). `clip`은 스크롤 영역처럼 잘려 보이는 범위.
#[derive(Clone, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub clip: Option<Rect>,
    pub target: Target,
    /// Tab 키로 옮겨 갈 수 있는지
    pub focusable: bool,
    /// 이름 풍선에 쓰는 이름(화면 읽기 프로그램에도 쓸 것, R6)
    pub name: String,
    /// 글자가 없는 버튼이라 이름 풍선을 띄운다
    pub tip: bool,
}

impl Hit {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.rect.contains(x, y) && self.clip.is_none_or(|clip| clip.contains(x, y))
    }

    /// 스크롤 영역에 잘리지 않고 보이는 부분.
    fn visible(&self) -> Rect {
        self.clip.map_or(self.rect, |clip| self.rect.intersect(&clip))
    }
}

/// 빠르게 행을 오갈 때도 직전 프레임의 밝기에서 이어 간다.
#[derive(Clone, Debug)]
struct NoticeFade {
    id: u32,
    start: Instant,
    from: f32,
    to: f32,
}

impl NoticeFade {
    const DURATION: Duration = Duration::from_millis(145);

    fn value(&self, now: Instant) -> f32 {
        let t = (now.duration_since(self.start).as_secs_f32() / Self::DURATION.as_secs_f32()).min(1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        self.from + (self.to - self.from) * ease
    }
}

#[derive(Clone, Debug, Default)]
pub struct NoticeHover(Vec<NoticeFade>);

impl NoticeHover {
    pub fn transition(&mut self, old: Option<u32>, new: Option<u32>, now: Instant) {
        if old == new { return; }
        for (id, to) in [(old, 0.0), (new, 1.0)] {
            let Some(id) = id else { continue };
            let from = self.opacity(id, to == 0.0, now);
            self.0.retain(|fade| fade.id != id);
            self.0.push(NoticeFade { id, start: now, from, to });
        }
    }

    fn opacity(&self, id: u32, hovered: bool, now: Instant) -> f32 {
        self.0.iter().find(|fade| fade.id == id && (fade.to > 0.0) == hovered)
            .map_or(if hovered { 1.0 } else { 0.0 }, |fade| fade.value(now))
    }

    pub fn is_active(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn tick(&mut self, now: Instant) {
        self.0.retain(|fade| now.duration_since(fade.start) < NoticeFade::DURATION);
    }
}

/// 마우스·키보드 상태(그릴 때 버튼 모양에 반영한다).
#[derive(Clone, Debug, Default)]
pub struct Interaction {
    pub notice_hover: NoticeHover,
    /// 창 안 DIP 좌표
    pub pointer: Option<(f32, f32)>,
    pub pressed: Option<Target>,
    pub focus: Option<Target>,
    /// 키보드로 움직였을 때만 초점 테두리를 그린다
    pub show_focus: bool,
    /// 마우스를 올려 두어 이름을 띄운 버튼
    pub tip: Option<Target>,
}

/// 버튼을 그린 결과.
#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonState {
    pub hovered: bool,
    pub pressed: bool,
}

pub struct Ui<'a> {
    pub gfx: &'a Gfx,
    canvas: Option<&'a Canvas<'a>>,
    pub palette: &'a Palette,
    state: &'a Interaction,
    pub hits: Vec<Hit>,
    clips: Vec<Rect>,
}

impl<'a> Ui<'a> {
    /// 크기만 잰다(아무것도 그리지 않는다).
    pub fn measuring(gfx: &'a Gfx, palette: &'a Palette, state: &'a Interaction) -> Ui<'a> {
        Ui { gfx, canvas: None, palette, state, hits: Vec::new(), clips: Vec::new() }
    }

    pub fn drawing(canvas: &'a Canvas<'a>, palette: &'a Palette, state: &'a Interaction) -> Ui<'a> {
        Ui { gfx: canvas.gfx, canvas: Some(canvas), palette, state, hits: Vec::new(), clips: Vec::new() }
    }

    /// 같은 도구로 크기만 재는 것(그리는 중에 미리 높이를 알아야 할 때).
    pub fn measurer(&self) -> Ui<'a> {
        Ui::measuring(self.gfx, self.palette, self.state)
    }

    // 글자

    pub fn line_height(&self, font: Font) -> f32 {
        self.gfx.line_height(font)
    }

    pub fn text_width(&self, text: &str, font: Font) -> f32 {
        self.gfx.measure(text, font).0.ceil()
    }

    pub fn paragraph_height(&self, text: &str, font: Font, width: f32) -> f32 {
        self.gfx.paragraph_height(text, font, width)
    }

    pub fn is_measuring(&self) -> bool {
        self.canvas.is_none()
    }

    fn shadow(&self) -> Option<(Color, f32)> {
        self.palette.text_shadow.map(|color| (color, if self.palette.light_glass { 0.75 } else { 1.0 }))
    }

    pub fn text(&self, text: &str, rect: Rect, font: Font, color: Color, align: Align) {
        if let Some(canvas) = self.canvas {
            canvas.draw_text(text, rect, font, color, align, false, self.shadow());
        }
    }

    pub fn limited_text(&self, text: &str, rect: Rect, font: Font, color: Color) {
        if let Some(canvas) = self.canvas {
            canvas.draw_text(text, rect, font, color, Align::Start, true, self.shadow());
        }
    }

    /// 폭 안에서 줄을 바꿔 쓴 글자. 높이를 돌려준다.
    pub fn paragraph(&self, text: &str, x: f32, y: f32, width: f32, font: Font, color: Color) -> f32 {
        self.paragraph_aligned(text, x, y, width, font, color, Align::Start)
    }

    /// 줄을 바꿔 쓴 글자(가운데·오른쪽 맞춤).
    #[allow(clippy::too_many_arguments)]
    pub fn paragraph_aligned(&self, text: &str, x: f32, y: f32, width: f32, font: Font, color: Color, align: Align) -> f32 {
        let height = self.paragraph_height(text, font, width);
        if let Some(canvas) = self.canvas {
            canvas.draw_text(text, Rect::new(x, y, width, height + 2.0), font, color, align, true, self.shadow());
        }
        height
    }

    pub fn glyph(&self, glyph: char, rect: Rect, size: f32, color: Color) {
        if self.canvas.is_some() {
            self.text(glyph.encode_utf8(&mut [0; 4]), rect, Font::icons(size), color, Align::Center);
        }
    }

    // 도형

    pub fn fill_rounded(&self, rect: Rect, radius: f32, color: Color) {
        if let Some(canvas) = self.canvas {
            canvas.fill_rounded(rect, radius, color);
        }
    }

    pub fn liquid_glass_surface(&self, rect: Rect, radius: f32, fill: Color, accent: Color) {
        if let Some(canvas) = self.canvas
            && canvas
                .liquid_glass_surface(rect, radius, fill, accent, self.palette.light_glass, self.state.pointer)
                .is_err()
        {
            canvas.fill_rounded(rect, radius, fill);
            canvas.stroke_rounded(rect, (radius - 0.5).max(0.0), self.palette.stroke, 1.0);
        }
    }

    pub fn frosted_glass_surface(&self, rect: Rect, radius: f32, fill: Color) {
        if let Some(canvas) = self.canvas
            && canvas.frosted_glass_surface(rect, radius, fill, self.palette.light_glass).is_err()
        {
            canvas.fill_rounded(rect, radius, fill);
            canvas.stroke_rounded(rect, (radius - 0.5).max(0.0), self.palette.stroke, 1.0);
        }
    }

    pub fn glass_edge(&self, rect: Rect, radius: f32, strength: f32) {
        if let Some(canvas) = self.canvas
            && canvas.glass_edge(rect, radius, strength, self.palette.light_glass).is_err()
        {
            canvas.stroke_rounded(rect, radius, self.palette.stroke, 1.0);
        }
    }

    pub fn stroke_rounded(&self, rect: Rect, radius: f32, color: Color, width: f32) {
        if let Some(canvas) = self.canvas {
            canvas.stroke_rounded(rect, radius, color, width);
        }
    }

    pub fn set_opacity(&self, opacity: f32) {
        if let Some(canvas) = self.canvas {
            canvas.set_opacity(opacity);
        }
    }

    pub fn opacity(&self) -> f32 {
        self.canvas.map_or(1.0, Canvas::opacity)
    }

    pub fn push_clip(&mut self, rect: Rect) {
        let rect = self.clips.last().map_or(rect, |outer| outer.intersect(&rect));
        self.clips.push(rect);
        if let Some(canvas) = self.canvas {
            canvas.push_clip(rect);
        }
    }

    pub fn pop_clip(&mut self) {
        if self.clips.pop().is_some()
            && let Some(canvas) = self.canvas
        {
            canvas.pop_clip();
        }
    }

    // 누를 수 있는 것

    /// 누를 수 있는 자리를 남긴다(모양은 그리지 않는다).
    pub fn hit(&mut self, rect: Rect, target: Target, name: &str, focusable: bool) -> ButtonState {
        let clip = self.clips.last().copied();
        let hit = Hit { rect, clip, target, focusable, name: name.to_owned(), tip: false };
        let hovered = self.state.pointer.is_some_and(|(x, y)| hit.contains(x, y));
        let pressed = hovered && self.state.pressed == Some(target);
        self.hits.push(hit);
        ButtonState { hovered, pressed }
    }

    fn focused(&self, target: Target) -> bool {
        self.state.show_focus && self.state.focus == Some(target)
    }

    /// 키보드 초점이 이것에 있는지(테두리를 그리는지와 상관없이: 검색 칸의 글자 커서).
    pub fn has_focus(&self, target: Target) -> bool {
        self.state.focus == Some(target)
    }

    /// 바탕 없는 버튼(마우스를 올리면 옅게 칠한다). 고대비에서는 테두리를 그린다.
    pub fn subtle_button(&mut self, rect: Rect, target: Target, name: &str, selected: bool) -> ButtonState {
        let state = self.hit(rect, target, name, true);
        let palette = *self.palette;
        let radius = match palette.glass {
            GlassStyle::Liquid => 10.0,
            GlassStyle::Frosted => 8.0,
            GlassStyle::None => 6.0,
        };
        let fill = if state.pressed {
            Some(palette.pressed)
        } else if state.hovered || selected {
            Some(palette.hover)
        } else {
            None
        };
        if let Some(fill) = fill {
            self.fill_rounded(rect, radius, fill);
            if palette.glass == GlassStyle::Liquid && (selected || state.hovered) {
                self.glass_edge(rect, radius, if selected { 0.85 } else { 0.5 });
            }
        }
        if palette.high_contrast && selected {
            self.stroke_rounded(rect, radius, palette.text, 1.0);
        }
        if self.focused(target) {
            self.focus_ring(rect, radius);
        }
        state
    }

    /// 글자가 보이지 않는 버튼의 바탕(그림은 부른 쪽이 그린다). 마우스를 올려 두면 이름 풍선이 뜬다.
    pub fn unlabeled_button(&mut self, rect: Rect, target: Target, name: &str, selected: bool) -> ButtonState {
        let state = self.subtle_button(rect, target, name, selected);
        if let Some(hit) = self.hits.last_mut() {
            hit.tip = true;
        }
        state
    }

    /// 보통 버튼(Fluent 기본 버튼: 옅은 면 + 가는 테두리, Liquid Glass는 캡슐형 유리 버튼).
    pub fn standard_button(&mut self, rect: Rect, target: Target, label: &str) {
        let state = self.hit(rect, target, label, true);
        let palette = *self.palette;
        let radius = match palette.glass {
            GlassStyle::Liquid => (rect.h / 2.0).min(12.0),
            GlassStyle::Frosted => 6.0,
            GlassStyle::None => 4.0,
        };
        let fill = if state.pressed {
            palette.button_pressed
        } else if state.hovered {
            palette.button_hover
        } else {
            palette.button
        };
        self.fill_rounded(rect, radius, fill);
        if palette.glass == GlassStyle::Liquid {
            self.glass_edge(rect, radius, if state.hovered { 1.0 } else { 0.72 });
        } else {
            self.stroke_rounded(rect, radius, palette.button_stroke, 1.0);
        }
        let color = if state.pressed { palette.secondary } else { palette.text };
        self.text(label, rect, Font::text(14.0), color, Align::Center);
        if self.focused(target) {
            self.focus_ring(rect, radius);
        }
    }

    /// 키보드 초점 테두리(Fluent: 바깥 2px 흰 선).
    fn focus_ring(&self, rect: Rect, radius: f32) {
        let ring = Rect::new(rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0);
        self.stroke_rounded(ring, radius + 2.0, self.palette.focus, 2.0);
    }

    // 작은 부품

    /// 설정 앱처럼 반투명 카드(유리 테마는 동심 반지름과 은은한 유리 반사 테두리).
    pub fn card(&self, rect: Rect) {
        match self.palette.glass {
            GlassStyle::Liquid => {
                if let Some(canvas) = self.canvas
                    && canvas
                        .glass_card(rect, 12.0, self.palette.card, 1.0, self.palette.light_glass, self.state.pointer)
                        .is_ok()
                {
                    return;
                }
                self.fill_rounded(rect, 12.0, self.palette.card);
                self.stroke_rounded(rect, 12.0, self.palette.card_stroke, 1.0);
            }
            GlassStyle::Frosted => {
                if let Some(canvas) = self.canvas
                    && canvas
                        .glass_card(rect, 10.0, self.palette.card, 0.65, self.palette.light_glass, None)
                        .is_ok()
                {
                    return;
                }
                self.fill_rounded(rect, 10.0, self.palette.card);
                self.stroke_rounded(rect, 10.0, self.palette.card_stroke, 1.0);
            }
            GlassStyle::None => {
                self.fill_rounded(rect, 6.0, self.palette.card);
                if self.palette.card_stroke.a > 0.0 {
                    self.stroke_rounded(rect, 6.0, self.palette.card_stroke, 1.0);
                }
            }
        }
    }

    /// 상태 색 막대(아주 작은 값도 점으로는 보이게 한다).
    pub fn fraction_bar(&self, rect: Rect, fraction: f64, color: Color) {
        let radius = rect.h / 2.0;
        self.fill_rounded(rect, radius, self.palette.track);
        let fraction = if fraction.is_nan() { 0.0 } else { fraction.clamp(0.0, 1.0) } as f32;
        if fraction > 0.0 {
            let filled = (rect.w * fraction).max(rect.h).min(rect.w);
            self.fill_rounded(Rect::new(rect.x, rect.y, filled, rect.h), radius, color);
        }
    }

    /// 작은 원형 게이지(12시 방향부터 시계 방향).
    pub fn ring(&self, center_x: f32, center_y: f32, size: f32, fraction: f64, color: Color) {
        let Some(canvas) = self.canvas else { return };
        const THICKNESS: f32 = 2.5;
        let radius = (size - THICKNESS) / 2.0;
        canvas.stroke_circle(center_x, center_y, radius, self.palette.track, THICKNESS);
        let fraction = if fraction.is_nan() { 0.0 } else { fraction.clamp(0.0, 1.0) } as f32;
        if fraction > 0.0 {
            canvas.arc(center_x, center_y, radius, fraction, color, THICKNESS);
        }
    }

    /// 최근 값 그래프(선 + 옅은 면, 오른쪽 끝이 가장 최근). 칸은 60개 기준으로 나눠 처음에는 오른쪽부터 채운다.
    pub fn sparkline(&self, rect: Rect, values: &VecDeque<f64>, color: Color) {
        let Some(canvas) = self.canvas else { return };
        canvas.line(rect.x, rect.bottom() - 0.5, rect.right(), rect.bottom() - 0.5, self.palette.stroke, 1.0);
        if values.len() < 2 {
            return;
        }
        let slots = values.len().max(MetricsHistory::CAPACITY) - 1;
        let step = rect.w / slots as f32;
        let start = rect.right() - step * (values.len() - 1) as f32;
        let points: Vec<(f32, f32)> = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let value = if value.is_nan() { 0.0 } else { value.clamp(0.0, 1.0) } as f32;
                (start + step * index as f32, rect.y + (rect.h - 1.5) * (1.0 - value) + 0.75)
            })
            .collect();
        let mut area = Vec::with_capacity(points.len() + 2);
        area.push((points[0].0, rect.bottom()));
        area.extend_from_slice(&points);
        area.push((points[points.len() - 1].0, rect.bottom()));
        canvas.fill_polygon(&area, color.alpha(0.2));
        canvas.polyline(&points, color, 1.5);
    }

    /// 그림(꽉 차게, 모서리 둥글게).
    pub fn image(&self, image: &Image, rect: Rect, radius: f32) {
        if let Some(canvas) = self.canvas {
            canvas.image(image, rect, radius);
        }
    }

    /// 목록 한 줄의 바탕(마우스를 올리면 옅게 칠한다).
    pub fn row(&mut self, rect: Rect, target: Target, name: &str) -> ButtonState {
        let state = self.hit(rect, target, name, true);
        self.row_background(rect, target, state.pressed, if state.hovered { 1.0 } else { 0.0 });
        state
    }

    pub fn notice_row(&mut self, rect: Rect, index: u16, id: u32, name: &str) -> (ButtonState, f32) {
        let target = Target::Item(Tab::Notifications, index);
        let state = self.hit(rect, target, name, true);
        let alpha = self.state.notice_hover.opacity(id, state.hovered, Instant::now());
        // 원래 행의 위치는 스크롤·키보드 탐색에 유지하고 보이는 부분만 둥글게 그린다.
        let visible = self.clips.last().map_or(rect, |clip| rect.intersect(clip));
        if visible.h > 1.0 && visible.w > 1.0 {
            self.row_background(visible, target, state.pressed, alpha);
        }
        (state, alpha)
    }

    fn row_background(&self, rect: Rect, target: Target, pressed: bool, alpha: f32) {
        let palette = *self.palette;
        let radius = match palette.glass {
            GlassStyle::Liquid => 10.0_f32,
            GlassStyle::Frosted => 8.0,
            GlassStyle::None => 6.0,
        }.min(rect.h * 0.5);
        if pressed {
            self.fill_rounded(rect, radius, palette.pressed);
        } else if alpha > 0.0 {
            self.fill_rounded(rect, radius, palette.hover.alpha(alpha));
            if palette.glass == GlassStyle::Liquid {
                self.glass_edge(rect, radius, 0.45 * alpha);
            }
        }
        if self.focused(target) {
            self.focus_ring(rect, radius);
        }
    }

    /// 글리프 하나짜리 바탕 없는 버튼.
    pub fn icon_button(&mut self, rect: Rect, target: Target, glyph: char, size: f32, name: &str) -> ButtonState {
        let state = self.unlabeled_button(rect, target, name, false);
        let color = if state.pressed { self.palette.secondary } else { self.palette.text };
        self.glyph(glyph, rect, size, color);
        state
    }

    /// 글리프 + 글자 버튼(탭 머리 오른쪽). 오른쪽 끝 `right`에 붙여 그리고 왼쪽 끝을 돌려준다.
    pub fn text_button(&mut self, right: f32, y: f32, target: Target, glyph: char, label: &str) -> f32 {
        let font = Font::text(12.0);
        let width = 10.0 + 14.0 + 6.0 + self.text_width(label, font) + 10.0;
        let rect = Rect::new(right - width, y, width, 28.0);
        let state = self.subtle_button(rect, target, label, false);
        let color = if state.pressed { self.palette.secondary } else { self.palette.text };
        self.glyph(glyph, Rect::new(rect.x + 10.0, y, 14.0, 28.0), 14.0, color);
        self.text(label, Rect::new(rect.x + 30.0, y, width - 38.0, 28.0), font, color, Align::Start);
        rect.x
    }

    /// 이름 풍선(Windows 도구 설명과 같은 모양). 그 버튼이 지금 보일 때만 그린다. `bounds`(아일랜드 모양) 밖으로 나가지 않는다.
    pub fn name_tip(&self, target: Target, bounds: Rect) {
        let Some(canvas) = self.canvas else { return };
        let Some(hit) = self.hits.iter().find(|hit| hit.tip && hit.target == target) else { return };
        let button = hit.visible();
        if button.w < 1.0 || button.h < 1.0 {
            return;
        }
        let font = Font::text(12.0);
        let rect = tip_rect(button, bounds, self.text_width(&hit.name, font), self.line_height(font));
        let (fill, stroke, text) = tip_colors(self.palette);
        canvas.fill_rounded(rect, 4.0, fill);
        canvas.stroke_rounded(rect, 4.0, stroke, 1.0);
        // 풍선 바탕은 불투명해서 유리 테마의 글자 그림자가 필요 없다
        canvas.draw_text(&hit.name, rect, font, text, Align::Center, false, None);
    }

    /// 빈 화면 안내(가운데 글리프·제목·설명). 쓴 높이를 돌려준다.
    pub fn empty_state(&self, glyph: char, title: &str, detail: &str, x: f32, y: f32, width: f32) -> f32 {
        let palette = self.palette;
        let mut top = y + 24.0;
        self.glyph(glyph, Rect::new(x, top, width, 32.0), 28.0, palette.tertiary);
        top += 32.0 + 10.0;
        let title_font = Font::semibold(14.0);
        let title_height = self.line_height(title_font);
        self.text(title, Rect::new(x, top, width, title_height), title_font, palette.text, Align::Center);
        top += title_height + 4.0;
        // 설명은 길면 줄을 바꾼다
        let detail_font = Font::text(12.0);
        let margin = 24.0_f32.min(width / 4.0);
        let height = self.paragraph_aligned(detail, x + margin, top, width - margin * 2.0, detail_font, palette.secondary, Align::Center);
        top + height + 24.0 - y
    }

    /// 논리 프로세서별 세로 막대(하이브리드 CPU면 효율 코어 · 성능 코어로 나눈다). 쓴 높이를 돌려준다.
    pub fn core_bars(&self, rect: Rect, cores: &[CoreReading]) -> f32 {
        const BAR_HEIGHT: f32 = 22.0;
        const LABEL_GAP: f32 = 3.0;
        const GROUP_GAP: f32 = 12.0;
        let label_font = Font::text(11.0);
        let height = BAR_HEIGHT + LABEL_GAP + self.line_height(label_font);
        if self.is_measuring() { return height; }
        let groups = CoreGroup::from(cores);
        if groups.is_empty() {
            return height;
        }
        let total: usize = groups.iter().map(|group| group.cores.len()).sum();
        let available = rect.w - GROUP_GAP * (groups.len() - 1) as f32;
        let mut gap = 3.0;
        let bars = (total - groups.len()) as f32;
        let mut bar_width = (available - gap * bars) / total as f32;
        if bar_width < 4.0 {
            gap = 1.0;
            bar_width = (available - gap * bars) / total as f32;
        }
        let bar_width = bar_width.clamp(1.0, 10.0);
        let palette = self.palette;
        let mut x = rect.x;
        for group in &groups {
            let group_start = x;
            for core in &group.cores {
                self.fill_rounded(Rect::new(x, rect.y, bar_width, BAR_HEIGHT), 2.0, palette.track);
                let usage = core.usage.clamp(0.0, 1.0);
                if usage > 0.01 {
                    let filled = (BAR_HEIGHT * usage as f32).max(2.0);
                    self.fill_rounded(Rect::new(x, rect.y + BAR_HEIGHT - filled, bar_width, filled), 2.0, palette.status(usage));
                }
                x += bar_width + gap;
            }
            x -= gap;
            // 묶음이 하나면 줄 전체를 쓰고, 여럿이면 자기 막대 폭 안에 들어가는 이름표만 쓴다(긴 것 → 짧은 것)
            let room = if groups.len() == 1 { rect.w } else { (x - group_start).max(0.0) + GROUP_GAP };
            let label = [group.label(false), group.label(true)].into_iter().find(|text| self.text_width(text, label_font) <= room);
            if let Some(label) = label {
                let label_rect = Rect::new(group_start, rect.y + BAR_HEIGHT + LABEL_GAP, room, self.line_height(label_font));
                self.text(&label, label_rect, label_font, palette.secondary, Align::Start);
            }
            x += GROUP_GAP;
        }
        height
    }
}

#[test]
fn notice_fade_reverses_without_jumping_and_stops() {
    let mut hover = NoticeHover::default();
    let start = Instant::now();
    hover.transition(None, Some(10), start);
    assert_eq!(hover.opacity(10, true, start), 0.0);
    let mid = start + NoticeFade::DURATION / 2;
    let half = hover.opacity(10, true, mid);
    assert!((half - 0.5).abs() < 0.001);
    hover.transition(Some(10), Some(11), mid);
    assert_eq!(hover.opacity(10, false, mid), half);
    assert_eq!(hover.opacity(11, true, mid), 0.0);
    let back = mid + Duration::from_millis(32);
    let dimmed = hover.opacity(10, false, back);
    assert!(dimmed > 0.0 && dimmed < half);
    hover.transition(Some(11), Some(10), back);
    assert_eq!(hover.opacity(10, true, back), dimmed);
    hover.tick(back);
    assert!(hover.is_active());
    let end = back + NoticeFade::DURATION;
    hover.tick(end);
    assert!(!hover.is_active());
    assert_eq!(hover.opacity(10, true, end), 1.0);
    assert_eq!(hover.opacity(11, false, end), 0.0);
}
