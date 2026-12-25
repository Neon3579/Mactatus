//! 아일랜드에 보이는 것(창과 떨어진 부분이라 스냅숏도 이것으로 그린다).
//! 미니: 일시 알림 > 다운로드 중 > 음악 재생 중 > 사용자가 고른 요약 지표.
//! 펼침: 위쪽 탭 줄(켜 둔 기능만) + 설정 + 탭 내용(넘치면 휠로 스크롤).
//! 내용은 목표 크기로 배치하고 모양이 자라며 드러나게 한다(맥 노치와 같은 방식).

use mactatus_core::usage::ProviderId;
use mactatus_core::island::layout::{self, COMPACT_HEIGHT, EXPANDED_WIDTH};
use mactatus_core::metrics::{MetricsHistory, SystemSnapshot, format};
use mactatus_core::settings::{SUMMARY_COUNT, Settings, summary_label};
use mactatus_core::t;
use mactatus_core::usage::store::UsageStore;

use crate::gfx::{Align, Color, Font, Rect, Weight};
use crate::image::Image;
use crate::modules::Modules;

use super::ui::{GlassStyle, Hit, Interaction, Palette, Target, Ui};
use super::{bluetooth_tab, clipboard_tab, files_tab, guide_tab, media_tab, notifications_tab, system_tab, usage_tab};

/// 펼친 화면의 탭.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Usage,
    System,
    Notifications,
    Media,
    Downloads,
    FileTray,
    Screenshots,
    Clipboard,
    Bluetooth,
    /// 사용 안내(탭 줄에는 없다)
    Guide,
}

impl Tab {
    /// 탭 줄에 놓는 것(순서대로)
    pub const ALL: [Tab; 8] =
        [Tab::Usage, Tab::System, Tab::Notifications, Tab::Media, Tab::Downloads, Tab::FileTray, Tab::Clipboard, Tab::Bluetooth];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Usage => t!("AI 사용량"),
            Tab::System => t!("시스템"),
            Tab::Notifications => t!("알림"),
            Tab::Media => t!("음악"),
            Tab::Downloads => t!("다운로드"),
            Tab::FileTray => t!("파일 트레이"),
            Tab::Screenshots => t!("스크린샷"),
            Tab::Clipboard => t!("클립보드"),
            Tab::Bluetooth => t!("블루투스"),
            Tab::Guide => t!("사용 안내"),
        }
    }

    /// Segoe Fluent Icons 글리프
    pub fn glyph(self) -> char {
        match self {
            Tab::Usage => '\u{E9D9}',
            Tab::System => '\u{E950}',
            Tab::Notifications => '\u{EA8F}',
            Tab::Media => '\u{E8D6}',
            Tab::Downloads => '\u{E896}',
            Tab::FileTray => '\u{E7B8}',
            Tab::Screenshots => '\u{E9A6}',
            Tab::Clipboard => '\u{E77F}',
            Tab::Bluetooth => '\u{E702}',
            Tab::Guide => '\u{E897}',
        }
    }
}

/// 그릴 때 읽는 앱 상태.
pub struct IslandData<'a> {
    pub usage: &'a UsageStore,
    pub settings: &'a Settings,
    pub snapshot: Option<&'a SystemSnapshot>,
    pub history: &'a MetricsHistory,
    pub modules: &'a Modules,
    /// 단축키를 다른 앱이 쓰고 있어서 등록하지 못했는지
    pub hotkey_failed: bool,
    /// UTC 밀리초
    pub now: i64,
}

impl IslandData<'_> {
    /// 펼친 화면에 보일 탭(켜 둔 기능만).
    pub fn tabs(&self) -> Vec<Tab> {
        Tab::ALL.into_iter().filter(|tab| self.modules.has(*tab)).collect()
    }
}

/// 일시 알림 글리프·글자의 색.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Primary,
    Secondary,
    Caution,
    Success,
}

impl Tint {
    pub fn color(self, palette: &Palette) -> Color {
        match self {
            Tint::Primary => palette.text,
            Tint::Secondary => palette.secondary,
            Tint::Caution => palette.caution,
            Tint::Success => palette.success,
        }
    }
}

/// 일시 알림 앞의 그림.
#[derive(Clone, Debug, PartialEq)]
pub enum FlashIcon {
    Glyph(char, Tint),
    /// 보통 글꼴의 글자(⇪)
    Text(String, Tint),
    /// 앱 로고·미리보기
    Image(Image),
    Notice { id: u32, app_id: String, logo: Option<Image>, body: String, time: i64, count: usize },
}

/// 미니에 잠깐 보여주는 알림(한도 알림·Windows 알림·상태 알림 등).
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub icon: FlashIcon,
    /// 굵은 글자(없으면 빈 글자)
    pub title: String,
    /// 옆의 옅은 글자
    pub detail: Option<String>,
    /// 막대(볼륨 0~1)
    pub level: Option<f64>,
    /// 누르면 펼칠 탭
    pub tab: Option<Tab>,
    pub duration_ms: u32,
}

const CARD_TEXT_LEFT: f32 = 66.0;
const CARD_TEXT_INSETS: f32 = CARD_TEXT_LEFT + 20.0;
const CARD_TIME_SPACE: f32 = 74.0;
const CARD_BODY_TOP: f32 = 60.0;

impl Flash {
    pub const GLYPH_WARNING: char = '\u{E7BA}';
    pub const GLYPH_INFO: char = '\u{E946}';

    /// 한도 알림(경고면 노란 경고, 리셋이면 정보).
    pub fn usage(warning: bool, title: String) -> Flash {
        let icon = if warning { FlashIcon::Glyph(Flash::GLYPH_WARNING, Tint::Caution) } else { FlashIcon::Glyph(Flash::GLYPH_INFO, Tint::Secondary) };
        Flash { icon, title, detail: None, level: None, tab: Some(Tab::Usage), duration_ms: 6_000 }
    }

    pub fn combine(&mut self, previous: &Flash) {
        if let FlashIcon::Notice { count, .. } = &mut self.icon
            && let FlashIcon::Notice { count: prior, .. } = &previous.icon
            && self.detail == previous.detail
        {
            *count = count.saturating_add(*prior);
        }
    }

    pub fn hide_preview(&mut self) {
        if let FlashIcon::Notice { body, .. } = &mut self.icon {
            body.clear();
            self.title.clear();
        }
    }

    fn card_labels(&self, tab: Tab) -> (&str, &str) {
        let source = self.detail.as_deref().filter(|s| !s.is_empty()).unwrap_or(tab.title());
        if self.title.is_empty() { (tab.title(), source) } else { (source, self.title.as_str()) }
    }

    fn card_size(&self, ui: &Ui, base_width: f32) -> Option<(f32, f32)> {
        let tab = self.tab?;
        let FlashIcon::Notice { body, .. } = &self.icon else { return Some((380.0, 76.0)) };
        let (label, title) = self.card_labels(tab);
        let body = body.trim();
        let font = Font::text(13.0);
        let mut text_width = (ui.text_width(label, detail_font()) + CARD_TIME_SPACE)
            .max(ui.text_width(title, Font::semibold(15.0)));
        let max_width = if body.is_empty() { 380.0 } else {
            text_width = text_width.max(ui.text_width(body, font));
            412.0
        };
        let width = (text_width + CARD_TEXT_INSETS + 2.0).max(base_width).clamp(240.0, max_width);
        let height = if body.is_empty() {
            76.0
        } else {
            let wrapped = ui.paragraph_height(body, font, width - CARD_TEXT_INSETS);
            (CARD_BODY_TOP + wrapped + 14.0).clamp(76.0, 128.0)
        };
        Some((width, height))
    }

    /// 그림 자리 폭(미리보기 그림은 가로로 길다).
    fn icon_width(&self) -> f32 {
        match &self.icon {
            FlashIcon::Image(image) if image.width > image.height + image.height / 4 => 36.0,
            FlashIcon::Image(_) => 20.0,
            _ => 16.0,
        }
    }
}

// 크기(DIP)
const COMPACT_PADDING: f32 = 14.0;
const RING_SIZE: f32 = 16.0;
const RING_GAP: f32 = 6.0;
const PART_GAP: f32 = 14.0;
const VALUE_MIN_WIDTH: f32 = 36.0;
const FLASH_TITLE_MAX: f32 = 220.0;
const FLASH_DETAIL_MAX: f32 = 140.0;
const LEVEL_WIDTH: f32 = 72.0;
const COMPACT_NAME_MAX: f32 = 200.0;
const ART_SIZE: f32 = 22.0;
const WAVEFORM_WIDTH: f32 = 16.0;
const TAB_WIDTH: f32 = 40.0;
const TAB_HEIGHT: f32 = 32.0;
/// 탭 줄(위 8 + 탭 32 + 아래 4)
const HEADER_HEIGHT: f32 = 44.0;
/// 탭 내용 여백(왼쪽·위·오른쪽·아래)
const BODY_PADDING: (f32, f32, f32, f32) = (16.0, 4.0, 16.0, 16.0);
const RADIUS_EXPANDED: f32 = layout::EXPANDED_RADIUS as f32;
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_DOWNLOAD: char = '\u{E896}';

/// 미니에 보일 것(우선순위: 일시 알림 > 다운로드 중 > 음악 재생 중 > 기본 상태).
enum Compact<'a> {
    Flash(&'a Flash),
    Download { name: String, rate: String },
    Media { art: Option<&'a Image>, title: &'a str },
    Overview(Overview),
}

impl<'a> Compact<'a> {
    fn of(flash: Option<&'a Flash>, data: &'a IslandData) -> Compact<'a> {
        if let Some(flash) = flash {
            return Compact::Flash(flash);
        }
        if let Some((name, rate)) = data.modules.download_summary() {
            return Compact::Download { name, rate };
        }
        if !data.settings.island_slots.contains(&13)
            && let Some(media) = data.modules.media.as_ref().filter(|media| media.is_playing())
            && let Some(playing) = &media.playing
        {
            return Compact::Media { art: media.art.as_ref(), title: &playing.title };
        }
        Compact::Overview(Overview::from(data))
    }

    fn tab(&self) -> Tab {
        match self {
            Compact::Flash(flash) => flash.tab.unwrap_or(Tab::System),
            Compact::Download { .. } => Tab::Downloads,
            Compact::Media { .. } => Tab::Media,
            Compact::Overview(overview) => overview.parts.first().map_or(Tab::System, |part| part.2),
        }
    }

    fn key(&self) -> String {
        match self {
            Compact::Flash(_) => "flash".to_owned(),
            Compact::Download { name, rate } => format!("download|{name}|{rate}"),
            Compact::Media { art, title } => format!("media|{title}|{:?}", art.map(|art| art.id)),
            Compact::Overview(overview) => format!("overview|{overview:?}"),
        }
    }

    fn content_width(&self, ui: &Ui) -> f32 {
        match self {
            Compact::Flash(flash) if flash.tab.is_some() => 0.0,
            Compact::Flash(flash) => {
                let mut width = flash.icon_width();
                if !flash.title.is_empty() {
                    width += 8.0 + ui.text_width(&flash.title, value_font()).min(FLASH_TITLE_MAX);
                }
                if flash.level.is_some() {
                    width += 10.0 + LEVEL_WIDTH;
                }
                if let Some(detail) = &flash.detail {
                    width += 8.0 + ui.text_width(detail, detail_font()).min(FLASH_DETAIL_MAX);
                }
                width
            }
            Compact::Download { name, rate } => {
                16.0 + 8.0 + ui.text_width(name, value_font()).min(COMPACT_NAME_MAX) + 10.0 + ui.text_width(rate, detail_font())
            }
            Compact::Media { title, .. } => ART_SIZE + 8.0 + ui.text_width(title, value_font()).min(COMPACT_NAME_MAX) + 10.0 + WAVEFORM_WIDTH,
            Compact::Overview(overview) => overview.layout(ui).width,
        }
    }
}

#[derive(Debug)]
enum SummaryValue {
    Ratio(Option<f64>),
    Text(String),
}

impl SummaryValue {
    fn calendar(id: i32, local: &mactatus_core::time::Civil) -> Self {
        Self::Text(if id == 8 {
            format!("{:02}:{:02}", local.hour, local.minute)
        } else {
            format!("{:02}/{:02}", local.month, local.day)
        })
    }

    fn width(&self, ui: &Ui) -> f32 {
        match self {
            Self::Ratio(_) => VALUE_MIN_WIDTH,
            Self::Text(text) => ui.text_width(text, value_font()).clamp(VALUE_MIN_WIDTH, 74.0) + 2.0,
        }
    }
}

/// 요약 항목 가운데 배터리(적게 남을수록 경고 색이 된다)
const BATTERY: i32 = 7;

/// 요약 항목의 이름. 네트워크는 좁은 자리에 맞게 화살표로 적는다.
fn part_label(slot: i32) -> &'static str {
    if slot == 12 { "↓↑" } else { summary_label(slot as usize) }
}

#[derive(Debug)]
struct Overview {
    /// 요약 항목 번호 · 값 · 누르면 펼칠 탭
    parts: Vec<(i32, SummaryValue, Tab)>,
    rings: bool,
    colors: bool,
}

struct OverviewLayout {
    width: f32,
    cells: [f32; 4],
    gap: f32,
    ring_gap: f32,
    rings: bool,
    values: [f32; 4],
}

impl Overview {
    fn from(data: &IslandData) -> Overview {
        let mut parts = Vec::new();
        let mut local = None;
        for slot in data.settings.island_slots {
            if (4..=6).contains(&slot) {
                let provider = ProviderId::ALL[(slot - 4) as usize];
                let period = data.settings.summary_period(provider);
                let window = data.usage.state(provider).snapshot.as_ref()
                    .filter(|_| data.settings.is_enabled(provider))
                    .and_then(|snapshot| snapshot.most_constrained_in(period));
                let value = window.map(|w| w.used_percent.round() / 100.0);
                parts.push((slot, SummaryValue::Ratio(value), Tab::Usage));
                continue;
            }
            if matches!(slot, 8 | 9) {
                let civil = local.get_or_insert_with(|| {
                    use mactatus_core::time::{Civil, to_local};
                    Civil::from_ms(to_local(&crate::zones::LocalZone::current(), data.now))
                });
                parts.push((slot, SummaryValue::calendar(slot, civil), Tab::System));
                continue;
            }
            if matches!(slot, 10 | 12 | 13) {
                let (value, tab) = match slot {
                    10 => (data.snapshot.and_then(|s| s.vram).map(format::storage), Tab::System),
                    12 => (data.snapshot.and_then(|s| s.network.as_ref())
                        .map(|n| format::bit_rate(n.down_rate + n.up_rate)), Tab::System),
                    _ => (data.modules.media.as_ref().and_then(|m| m.playing.as_ref())
                        .map(|track| track.title.chars().take(64).collect::<String>()).filter(|s| !s.is_empty()), Tab::Media),
                };
                parts.push((slot, SummaryValue::Text(value.unwrap_or_else(|| "—".to_owned())), tab));
                continue;
            }
            let (value, tab) = match slot {
                1 => (data.snapshot.and_then(|s| s.cpu.as_ref()).map(|c| c.total), Tab::System),
                2 => (data.snapshot.and_then(|s| s.memory.as_ref()).map(|m| m.used_fraction()), Tab::System),
                3 => (data.snapshot.and_then(|s| s.gpu), Tab::System),
                11 => (data.snapshot.and_then(|s| s.disk.as_ref()).map(|d| d.used_fraction()), Tab::System),
                BATTERY => (data.snapshot.and_then(|s| s.battery.as_ref()).map(|b| f64::from(b.percent) / 100.0), Tab::System),
                _ => continue,
            };
            parts.push((slot, SummaryValue::Ratio(value.filter(|v| v.is_finite()).map(|v| (v * 100.0).round() / 100.0)), tab));
        }
        Overview { parts, rings: data.settings.island_rings, colors: data.settings.island_colors }
    }

    fn layout(&self, ui: &Ui) -> OverviewLayout {
        let max = layout::COMPACT_MAX_WIDTH as f32 - COMPACT_PADDING * 2.0;
        let gaps = self.parts.len().saturating_sub(1) as f32;
        let mut cells = [0.0; 4];
        let mut values = [0.0; 4];
        for (i, (slot, value, _)) in self.parts.iter().enumerate() {
            cells[i] = ui.text_width(part_label(*slot), label_font()) + 5.0;
            values[i] = value.width(ui);
        }
        // 한 줄을 유지한다. 간격을 좁힌 뒤에도 부족할 때만 게이지와 긴 텍스트 폭을 줄인다.
        for (gap, ring_gap, rings) in [(PART_GAP, RING_GAP, self.rings), (8.0, 3.0, self.rings), (8.0, 0.0, false)] {
            let mut widths = cells;
            for (i, (_, value, _)) in self.parts.iter().enumerate() {
                widths[i] += values[i];
                if rings && matches!(value, SummaryValue::Ratio(_)) {
                    widths[i] += RING_SIZE + ring_gap;
                }
            }
            let mut width = widths.iter().sum::<f32>() + gap * gaps;
            if width > max && (rings || gap == PART_GAP) { continue; }
            if width > max {
                let excess = width - max;
                let flexible = values.iter().map(|v| (v - VALUE_MIN_WIDTH).max(0.0)).sum::<f32>();
                for i in 0..self.parts.len() {
                    let cut = (values[i] - VALUE_MIN_WIDTH).max(0.0) * (excess / flexible.max(1.0)).min(1.0);
                    values[i] -= cut;
                    widths[i] -= cut;
                    width -= cut;
                }
            }
            return OverviewLayout { width, cells: widths, gap, ring_gap, rings, values };
        }
        unreachable!()
    }
}

fn value_font() -> Font {
    Font::semibold(13.0)
}

fn label_font() -> Font {
    Font::semibold(12.0)
}

fn detail_font() -> Font {
    Font::text(12.0)
}

#[derive(Default)]
pub struct IslandView {
    pub expanded: bool,
    /// 보이는(또는 마지막으로 보인) 탭. 접히는 동안에도 사라질 때까지 그린다
    pub selected: Option<Tab>,
    pub interaction: Interaction,
    pub flash: Option<Flash>,
    /// 클립보드 검색어
    pub search: String,
    /// 입력기(한글 등)로 조합 중인 글자(검색 칸에 보이기만 하고 찾기에는 쓰지 않는다)
    pub composing: String,
    pub clip_filter: u8,
    pub clip_preview: Option<clipboard_tab::Preview>,
    /// 고정하지 않은 클립보드 기록을 지울지 묻는 중
    pub clip_clearing: bool,
    /// 탭 내용 스크롤(DIP)
    pub scroll: f32,
    /// 미니 모양 폭(목표)
    pub compact_width: f32,
    pub compact_height: f32,
    /// 평소 요약의 폭. 연속 알림에서도 직전 카드 폭이 아닌 이 폭을 기준으로 한다.
    pub base_width: f32,
    /// 펼친 모양 높이(목표)
    pub expanded_height: f32,
    /// 탭 내용 전체 높이(여백 포함)
    content_height: f32,
    /// 마지막으로 그린 누를 수 있는 곳
    pub hits: Vec<Hit>,
}

impl IslandView {
    pub fn new() -> IslandView {
        IslandView { compact_width: layout::COMPACT_MIN_WIDTH as f32, expanded_height: layout::EXPANDED_MIN_HEIGHT as f32, ..Default::default() }
    }

    fn clipboard_query(&self) -> clipboard_tab::Query<'_> {
        clipboard_tab::Query {
            search: &self.search,
            composing: &self.composing,
            filter: self.clip_filter,
            preview: self.clip_preview.as_ref(),
            clearing: self.clip_clearing,
        }
    }

    /// 글자가 없어서 이름 풍선을 띄울 버튼인지.
    pub fn has_tip(&self, target: Target) -> bool {
        self.hits.iter().any(|hit| hit.tip && hit.target == target)
    }

    /// 이름을 보여줄 버튼: 마우스를 올려 둔 것, 없으면 키보드 초점이 있는 것(고른 탭은 내용의 제목이 곧 이름이다).
    fn tip(&self) -> Option<Target> {
        let Interaction { tip, focus, show_focus, .. } = self.interaction;
        tip.or_else(|| focus.filter(|focus| show_focus && self.selected.map(Target::Tab) != Some(*focus)))
    }

    /// 미니 폭과 펼친 높이를 다시 잰다(값·탭이 바뀔 때).
    pub fn measure(&mut self, ui: &mut Ui, data: &IslandData) {
        (self.compact_width, self.compact_height) = self.flash.as_ref().and_then(|flash| flash.card_size(ui, self.base_width)).unwrap_or_else(|| {
            let content = Compact::of(self.flash.as_ref(), data).content_width(ui);
            (layout::compact_width(f64::from(content + COMPACT_PADDING * 2.0)) as f32, COMPACT_HEIGHT as f32)
        });
        if self.flash.is_none() { self.base_width = self.compact_width; }
        if let Some(tab) = self.selected {
            let width = EXPANDED_WIDTH as f32 - BODY_PADDING.0 - BODY_PADDING.2;
            let height = self.paint_tab(ui, data, tab, 0.0, 0.0, width);
            self.content_height = BODY_PADDING.1 + height + BODY_PADDING.3;
            self.expanded_height = layout::expanded_height(f64::from(HEADER_HEIGHT + self.content_height)) as f32;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height - (self.expanded_height - HEADER_HEIGHT)).max(0.0)
    }

    /// 휠로 스크롤한다. 움직였으면 true.
    pub fn scroll_by(&mut self, delta: f32) -> bool {
        let next = (self.scroll + delta).clamp(0.0, self.max_scroll());
        let moved = (next - self.scroll).abs() > 0.1;
        self.scroll = next;
        moved
    }

    pub fn preview_tab(&self, data: &IslandData) -> Tab {
        Compact::of(self.flash.as_ref(), data).tab()
    }

    /// 요약에 지금 `tab`의 내용이 보이는지(알림은 빼고).
    pub fn summary_shows(data: &IslandData, tab: Tab) -> bool {
        match Compact::of(None, data) {
            Compact::Overview(overview) => overview.parts.iter().any(|part| part.2 == tab),
            compact => compact.tab() == tab,
        }
    }

    /// 요약에 사용자가 고른 항목이 보이는지(다운로드나 곡이 차지하지 않음).
    pub fn shows_overview(data: &IslandData) -> bool {
        matches!(Compact::of(None, data), Compact::Overview(_))
    }

    /// 미니 내용이 바뀌었는지 볼 때 쓰는 글자(같으면 다시 그리지 않는다).
    pub fn compact_key(&self, data: &IslandData) -> String {
        Compact::of(self.flash.as_ref(), data).key()
    }

    fn paint_surface(ui: &Ui, settings: &Settings, shape: Rect) {
        let palette = *ui.palette;
        let radius = layout::radius(f64::from(shape.h)) as f32;
        match palette.glass {
            GlassStyle::Liquid => {
                ui.liquid_glass_surface(shape, radius, palette.fill, Color::hex(settings.island_accent as u32));
            }
            GlassStyle::Frosted => {
                ui.frosted_glass_surface(shape, radius, palette.fill);
            }
            GlassStyle::None => {
                ui.fill_rounded(shape, radius, palette.fill);
                ui.stroke_rounded(shape, radius, palette.stroke, 1.0);
            }
        }
    }

    /// 설정 창에서 실제 요약과 같은 측정·그리기 경로로 예시 값을 표시한다.
    pub fn preview(canvas: &crate::gfx::Canvas, settings: &Settings, bounds: Rect, backdrop_light: bool) {
        let palette = Palette::current().styled_for(settings, backdrop_light);
        let interaction = Interaction::default();
        let mut ui = Ui::drawing(canvas, &palette, &interaction);
        let values = [0.28, 0.74, 0.39, 0.91];
        let parts = settings.island_slots.into_iter().filter(|&id| (1..SUMMARY_COUNT as i32).contains(&id))
            .zip(values).map(|(id, value)| {
                let value = match id {
                    10 => SummaryValue::Text("3.2 GB".into()),
                    12 => SummaryValue::Text("12 Mbps".into()),
                    13 => SummaryValue::Text("Midnight".into()),
                    8 => SummaryValue::Text("14:35".into()),
                    9 => SummaryValue::Text("12/20".into()),
                    _ => SummaryValue::Ratio(Some(value)),
                };
                (id, value, Tab::System)
            }).collect();
        let compact = Compact::Overview(Overview { parts, rings: settings.island_rings, colors: settings.island_colors });
        let width = layout::compact_width(f64::from(compact.content_width(&ui) + COMPACT_PADDING * 2.0)) as f32;
        let height = COMPACT_HEIGHT as f32;
        let rect = Rect::new(bounds.center_x() - width / 2.0, bounds.center_y() - height / 2.0, width, height);
        ui.push_clip(bounds);
        canvas.fit_width(rect, bounds.w - 12.0, || {
            if palette.glass != GlassStyle::None {
                canvas.soft_pill_shadow(rect, (height / 2.0).min(RADIUS_EXPANDED), backdrop_light);
            }
            Self::paint_surface(&ui, settings, rect);
            Self::paint_compact(&mut ui, compact, 0, rect, false);
        });
        ui.pop_clip();
    }

    /// 모양과 내용을 그린다. reveal은 0(미니)~1(펼침).
    pub fn paint(&self, ui: &mut Ui, data: &IslandData, shape: Rect, reveal: f32) {
        Self::paint_surface(ui, data.settings, shape);
        ui.push_clip(shape);

        // 미니(펼치기 시작하면 빨리 사라지고, 접힐 때는 거의 다 접힌 뒤 나타난다)
        let compact_alpha = (1.0 - reveal * 3.0).clamp(0.0, 1.0);
        if compact_alpha > 0.0 {
            let mut alpha = compact_alpha;
            if matches!(self.flash.as_ref().map(|f| &f.icon), Some(FlashIcon::Notice { .. })) {
                let start = COMPACT_HEIGHT as f32;
                alpha *= ((shape.h - start) / (self.compact_height - start)).clamp(0.0, 1.0);
            }
            ui.set_opacity(alpha);
            let rect = Rect::new(shape.center_x() - self.compact_width / 2.0, shape.y, self.compact_width, self.compact_height);
            Self::paint_compact(ui, Compact::of(self.flash.as_ref(), data), data.now, rect, !self.expanded);
        }

        // 펼친 내용
        let t = ((reveal - 0.4) / 0.6).clamp(0.0, 1.0);
        let expanded_alpha = t * t * (3.0 - 2.0 * t);
        if expanded_alpha > 0.0
            && let Some(tab) = self.selected
        {
            ui.set_opacity(expanded_alpha);
            let slide = 8.0 * (1.0 - t).powi(3);
            let origin = Rect::new(shape.center_x() - EXPANDED_WIDTH as f32 / 2.0, shape.y - slide, EXPANDED_WIDTH as f32, self.expanded_height);
            self.paint_expanded(ui, data, tab, origin, shape);
            if self.expanded
                && t >= 1.0
                && let Some(target) = self.tip()
            {
                ui.name_tip(target, shape);
            }
        }
        ui.set_opacity(1.0);
        ui.pop_clip();
    }

    fn paint_compact(ui: &mut Ui, compact: Compact, now: i64, rect: Rect, interactive: bool) {
        let palette = *ui.palette;
        let content = if matches!(compact, Compact::Overview(_)) { 0.0 } else { compact.content_width(ui) };
        let mut x = rect.center_x() - content / 2.0;
        let center_y = rect.center_y();
        let line = Rect::new(0.0, rect.y, 0.0, rect.h);

        match &compact {
            Compact::Flash(flash) => {
                if let Some(tab) = flash.tab {
                    let icon = Rect::new(rect.x + 18.0, rect.y + 20.0, 36.0, 36.0);
                    let mut when = t!("방금").to_owned();
                    let mut body = "";
                    match &flash.icon {
                        FlashIcon::Glyph(glyph, tint) => ui.glyph(*glyph, icon, 23.0, tint.color(&palette)),
                        FlashIcon::Text(text, tint) => ui.text(text, icon, Font::semibold(16.0), tint.color(&palette), Align::Center),
                        FlashIcon::Image(image) => ui.image(image, icon, 7.0),
                        FlashIcon::Notice { logo, body: text, time, count, .. } => {
                            when = if *count > 1 { t!("{count}개" @ "새 알림 수", count) } else { ago(*time, now) };
                            body = text.trim();
                            if let Some(image) = logo {
                                ui.image(image, icon, 7.0);
                            } else {
                                ui.glyph(tab.glyph(), icon, 21.0, palette.secondary);
                            }
                        }
                    }
                    let left = rect.x + CARD_TEXT_LEFT;
                    let width = rect.w - CARD_TEXT_INSETS;
                    let (label, title) = flash.card_labels(tab);
                    ui.text(label, Rect::new(left, rect.y + 13.0, width - CARD_TIME_SPACE, 19.0), detail_font(), palette.secondary, Align::Start);
                    ui.text(&when, Rect::new(left + width - 72.0, rect.y + 13.0, 72.0, 19.0), detail_font(), palette.tertiary, Align::End);
                    ui.text(title, Rect::new(left, rect.y + 34.0, width, 23.0), Font::semibold(15.0), palette.text, Align::Start);
                    if !body.is_empty() {
                        let font = Font::text(13.0);
                        let h = (ui.line_height(font) * 3.0 + 1.0).min(rect.h - CARD_BODY_TOP - 9.0);
                        ui.limited_text(body, Rect::new(left, rect.y + CARD_BODY_TOP, width, h), font, palette.secondary);
                    }
                    if interactive { ui.hit(rect, Target::Compact(tab), t!("알림 열기"), false); }
                    return;
                }
                let icon_width = flash.icon_width();
                let icon_rect = Rect::new(x, rect.y, icon_width, rect.h);
                match &flash.icon {
                    FlashIcon::Notice { .. } => return,
                    FlashIcon::Glyph(glyph, tint) => ui.glyph(*glyph, icon_rect, 16.0, tint.color(&palette)),
                    FlashIcon::Text(text, tint) => ui.text(text, icon_rect, Font::semibold(15.0), tint.color(&palette), Align::Center),
                    FlashIcon::Image(image) => {
                        let height = if icon_width > 20.0 { 22.0 } else { 20.0 };
                        ui.image(image, Rect::new(x, center_y - height / 2.0, icon_width, height), if icon_width > 20.0 { 3.0 } else { 4.0 });
                    }
                }
                x += icon_width;
                if !flash.title.is_empty() {
                    x += 8.0;
                    let width = ui.text_width(&flash.title, value_font()).min(FLASH_TITLE_MAX);
                    ui.text(&flash.title, Rect { x, w: width + 1.0, ..line }, value_font(), palette.text, Align::Start);
                    x += width;
                }
                if let Some(level) = flash.level {
                    x += 10.0;
                    ui.fraction_bar(Rect::new(x, center_y - 2.0, LEVEL_WIDTH, 4.0), level, palette.text);
                    x += LEVEL_WIDTH;
                }
                if let Some(detail) = &flash.detail {
                    x += 8.0;
                    let width = ui.text_width(detail, detail_font()).min(FLASH_DETAIL_MAX);
                    ui.text(detail, Rect { x, w: width + 1.0, ..line }, detail_font(), palette.secondary, Align::Start);
                }
                if interactive {
                    let name = [flash.title.as_str(), flash.detail.as_deref().unwrap_or("")].join(" ");
                    ui.hit(rect, Target::Compact(compact.tab()), name.trim(), false);
                }
            }
            Compact::Download { name, rate } => {
                ui.glyph(GLYPH_DOWNLOAD, Rect::new(x, rect.y, 16.0, rect.h), 14.0, palette.text);
                x += 16.0 + 8.0;
                let width = ui.text_width(name, value_font()).min(COMPACT_NAME_MAX);
                ui.text(name, Rect { x, w: width + 1.0, ..line }, value_font(), palette.text, Align::Start);
                x += width + 10.0;
                ui.text(rate, Rect { x, w: ui.text_width(rate, detail_font()) + 1.0, ..line }, detail_font(), palette.secondary, Align::Start);
                if interactive {
                    ui.hit(rect, Target::Compact(Tab::Downloads), &t!("다운로드 중: {name}, {rate}", name, rate), false);
                }
            }
            Compact::Media { art, title } => {
                let art_rect = Rect::new(x, center_y - ART_SIZE / 2.0, ART_SIZE, ART_SIZE);
                match art {
                    Some(art) => ui.image(art, art_rect, 4.0),
                    None => {
                        ui.fill_rounded(art_rect, 4.0, palette.track);
                        ui.glyph(Tab::Media.glyph(), art_rect, 12.0, palette.secondary);
                    }
                }
                x += ART_SIZE + 8.0;
                let width = ui.text_width(title, value_font()).min(COMPACT_NAME_MAX);
                ui.text(title, Rect { x, w: width + 1.0, ..line }, value_font(), palette.text, Align::Start);
                x += width + 10.0;
                let wave_color = if palette.high_contrast { palette.text } else { palette.text.alpha(0.88) };
                audio_waveform(ui, x, center_y, wave_color);
                if interactive {
                    ui.hit(rect, Target::Compact(Tab::Media), &t!("재생 중: {title}", title), false);
                }
            }
            Compact::Overview(overview) => {
                let count = overview.parts.len();
                let layout = overview.layout(ui);
                x = rect.center_x() - layout.width / 2.0;
                for (index, &(slot, ref part, tab)) in overview.parts.iter().enumerate() {
                    let name = part_label(slot);
                    let left = if index == 0 { rect.x } else { x - layout.gap / 2.0 };
                    let (value, text) = match part {
                        SummaryValue::Ratio(v) => (*v, v.map_or_else(|| "—".into(), format::percent)),
                        SummaryValue::Text(text) => (None, text.clone()),
                    };
                    let fraction = value.unwrap_or_default();
                    let severity = if slot == BATTERY { 1.0 - fraction } else { fraction };
                    let color = if !overview.colors || value.is_none() || severity < 0.7 {
                        palette.text
                    } else if severity >= 0.95 { palette.critical }
                    else if severity >= 0.85 && !palette.high_contrast {
                        palette.warning
                    } else { palette.caution };
                    let cell = layout.cells[index];
                    let ring = layout.rings && matches!(part, SummaryValue::Ratio(_));
                    let width = layout.values[index];
                    let offset = if ring { RING_SIZE + layout.ring_gap } else { 0.0 };
                    if ring {
                        ui.ring(x + RING_SIZE / 2.0, center_y, RING_SIZE, fraction, color);
                    }
                    ui.text(name, Rect { x: x + offset, w: cell - offset - width - 4.0, ..line }, label_font(), palette.secondary, Align::Start);
                    ui.text(&text, Rect { x: x + cell - width, w: width, ..line }, value_font(), color, Align::End);
                    x += cell + layout.gap;
                    if interactive {
                        let right = if index + 1 == count { rect.right() } else { x - layout.gap / 2.0 };
                        ui.hit(Rect::new(left, rect.y, right - left, rect.h), Target::Compact(tab), &format!("{name} {text}"), false);
                    }
                }
            }
        }
    }

    fn paint_expanded(&self, ui: &mut Ui, data: &IslandData, tab: Tab, area: Rect, shape: Rect) {
        let palette = *ui.palette;
        let interactive = self.expanded;
        // 탭 줄(켜 둔 기능만) + 오른쪽 끝 설정
        for (index, each) in data.tabs().into_iter().enumerate() {
            let rect = Rect::new(area.x + 12.0 + index as f32 * TAB_WIDTH, area.y + 8.0, TAB_WIDTH, TAB_HEIGHT);
            if interactive {
                ui.unlabeled_button(rect, Target::Tab(each), each.title(), each == tab);
            } else if each == tab {
                let r = match palette.glass {
                    GlassStyle::Liquid => 10.0,
                    GlassStyle::Frosted => 8.0,
                    GlassStyle::None => 6.0,
                };
                ui.fill_rounded(rect, r, palette.hover);
                if palette.glass == GlassStyle::Liquid {
                    ui.glass_edge(rect, r, 0.85);
                }
            }
            if each == tab {
                if palette.glass == GlassStyle::Liquid {
                    ui.fill_rounded(Rect::new(rect.x + 16.0, rect.bottom() - 5.0, 8.0, 2.0), 1.0, palette.focus);
                } else {
                    ui.fill_rounded(Rect::new(rect.x + 12.0, rect.bottom() - 2.0, 16.0, 2.0), 1.0, palette.focus);
                }
            }
            let color = if each == tab { palette.text } else { palette.secondary };
            ui.glyph(each.glyph(), rect, 16.0, color);
        }
        let settings = Rect::new(area.right() - 12.0 - TAB_WIDTH, area.y + 8.0, TAB_WIDTH, TAB_HEIGHT);
        if interactive {
            ui.unlabeled_button(settings, Target::Settings, t!("설정"), false);
        }
        ui.glyph(GLYPH_SETTINGS, settings, 16.0, palette.secondary);

        // 탭 내용(넘치면 스크롤)
        let viewport = Rect::new(area.x, area.y + HEADER_HEIGHT, area.w, (area.h - HEADER_HEIGHT).max(0.0));
        // 알림 행은 아래쪽에서 잘려 보일 수 있다. 움직이는 실제 창의 둥근 모서리 안으로
        // 그리기와 클릭 범위를 함께 제한한다. 마지막 행 아래에는 이미 16 DIP 여백이 있다.
        let clip = if tab == Tab::Notifications {
            let inset = (RADIUS_EXPANDED * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil() + 1.0;
            viewport.intersect(&shape.inset(inset, inset))
        } else {
            viewport
        };
        ui.push_clip(clip);
        let x = area.x + BODY_PADDING.0;
        let y = viewport.y + BODY_PADDING.1 - self.scroll;
        let width = area.w - BODY_PADDING.0 - BODY_PADDING.2;
        let kept = ui.hits.len();
        self.paint_tab(ui, data, tab, x, y, width);
        if !interactive {
            // 접히는 중에는 누를 수 없게 자리를 남기지 않는다
            ui.hits.truncate(kept);
        }
        ui.pop_clip();

        // 스크롤 막대(넘칠 때만)
        let max = self.max_scroll();
        if max > 0.0 && viewport.h > 0.0 {
            let total = viewport.h + max;
            let track = (viewport.h - BODY_PADDING.3).max(0.0);
            let thumb = (track * viewport.h / total).max(24.0).min(track);
            let top = viewport.y + (track - thumb) * (self.scroll / max);
            if thumb > 4.0 && shape.w >= area.w && shape.h >= area.h {
                ui.fill_rounded(Rect::new(area.right() - 6.0, top + 2.0, 3.0, thumb - 4.0), 1.5, palette.tertiary);
            }
        }
    }

    /// 탭 내용을 그리고(또는 재고) 높이를 돌려준다.
    fn paint_tab(&self, ui: &mut Ui, data: &IslandData, tab: Tab, x: f32, y: f32, width: f32) -> f32 {
        match tab {
            Tab::Usage => usage_tab::paint(ui, data, x, y, width),
            Tab::System => system_tab::paint(ui, data, x, y, width),
            Tab::Notifications => notifications_tab::paint(ui, data, x, y, width),
            Tab::Media => media_tab::paint(ui, data, x, y, width),
            Tab::Downloads => files_tab::downloads(ui, data, x, y, width),
            Tab::FileTray => files_tab::tray(ui, data, x, y, width),
            Tab::Screenshots | Tab::Clipboard => clipboard_tab::paint(ui, data, self.clipboard_query(), x, y, width),
            Tab::Bluetooth => bluetooth_tab::paint(ui, data, x, y, width),
            Tab::Guide => guide_tab::paint(ui, data, x, y, width),
        }
    }
}

/// 오디오 파형(lllll) 표시(가운데 정렬된 막대 5개, 대기 중 CPU를 쓰지 않게 정적으로 그린다).
fn audio_waveform(ui: &Ui, x: f32, center_y: f32, color: Color) {
    for (index, height) in [5.5_f32, 12.0, 8.0, 14.0, 5.5].into_iter().enumerate() {
        ui.fill_rounded(
            Rect::new(x + index as f32 * 3.5, center_y - height / 2.0, 2.0, height),
            1.0,
            color,
        );
    }
}

/// 탭 맨 위 줄: 제목(· 보조 글).
pub fn heading(ui: &Ui, title: &str, detail: Option<&str>, x: f32, y: f32, width: f32, height: f32) {
    let palette = ui.palette;
    let title_font = Font::semibold(14.0);
    let title_width = ui.text_width(title, title_font);
    ui.text(title, Rect::new(x, y, title_width + 1.0, height), title_font, palette.text, Align::Start);
    if let Some(detail) = detail {
        let left = x + title_width + 8.0;
        ui.text(detail, Rect::new(left, y + 1.0, (x + width - left).max(0.0), height), Font::text(12.0), palette.secondary, Align::Start);
    }
}

/// 숫자 글꼴(값).
pub fn number_font(size: f32) -> Font {
    Font::text(size).weight(Weight::Semibold)
}

/// "방금" · "5분 전" · "3시간 전" · "2일 전".
pub fn ago(time: i64, now: i64) -> String {
    let minutes = (now - time).max(0) / 60_000;
    match minutes {
        0 => t!("방금").into(),
        1..60 => t!("{minutes}분 전", minutes),
        60..1440 => t!("{hours}시간 전", hours = minutes / 60),
        _ => t!("{days}일 전", days = minutes / 1440),
    }
}

#[test]
fn calendar_formats_midnight_and_new_year() {
    use mactatus_core::time::Civil;
    for (millis, time, date) in [(-1, "23:59", "12/31"), (0, "00:00", "01/01")] {
        let local = Civil::from_ms(millis);
        assert!(matches!(SummaryValue::calendar(8, &local), SummaryValue::Text(t) if t == time));
        assert!(matches!(SummaryValue::calendar(9, &local), SummaryValue::Text(d) if d == date));
    }
}

#[test]
fn expansion_follows_the_current_preview() {
    let mut flash = Flash::usage(true, String::new());
    for tab in [Tab::Usage, Tab::Notifications, Tab::Clipboard, Tab::FileTray, Tab::Bluetooth] {
        flash.tab = Some(tab);
        assert_eq!(Compact::Flash(&flash).tab(), tab);
    }
    flash.tab = None;
    assert_eq!(Compact::Flash(&flash).tab(), Tab::System);
    assert_eq!(Compact::Media { art: None, title: "song" }.tab(), Tab::Media);
    assert_eq!(Compact::Download { name: String::new(), rate: String::new() }.tab(), Tab::Downloads);
    for first in [Tab::System, Tab::Usage] {
        let overview = Overview { parts: vec![(1, SummaryValue::Ratio(None), first), (2, SummaryValue::Ratio(None), Tab::System)], rings: false, colors: false };
        assert_eq!(Compact::Overview(overview).tab(), first);
    }
}

#[test]
fn summary_periods_show_only_matching_windows() {
    use mactatus_core::usage::{ProviderId, TitlePart, UsageSnapshot, UsageWindow};
    use windows::Win32::Foundation::HWND;

    let modules = Modules::new(HWND::default(), std::sync::Arc::new(|_| {}));
    let mut usage = UsageStore::default();
    usage.finish(ProviderId::Codex, Ok(UsageSnapshot {
        provider: ProviderId::Codex, source: String::new(), plan: None, notes: vec![], fetched_at: 1,
        windows: vec![
            UsageWindow::new("primary", TitlePart::Weekly, 81.0, None),
            UsageWindow::new("secondary", [TitlePart::Name("GPT".into()), TitlePart::Hours(5)], 23.0, None),
            UsageWindow::new("extra", [TitlePart::Weekly, TitlePart::Model], 86.0, None),
        ],
    }), 1);
    for (period, expected) in [(0, 0.86), (1, 0.23), (2, 0.86)] {
        let settings = Settings { island_slots: [5, 4, 0, 0], island_periods: [1, period, 0], ..Default::default() };
        let data = IslandData { modules: &modules, usage: &usage, snapshot: None, history: &Default::default(), settings: &settings, hotkey_failed: false, now: 1 };
        let overview = Overview::from(&data);
        assert!(matches!(overview.parts[0], (5, SummaryValue::Ratio(Some(v)), Tab::Usage) if v == expected));
        assert!(matches!(overview.parts[1], (4, SummaryValue::Ratio(None), Tab::Usage)));
    }
}

#[test]
fn summary_layout_preserves_labels_and_percentages() {
    use crate::gfx::Gfx;
    use mactatus_core::i18n::{Lang, with_lang};
    let gfx = Gfx::new().unwrap();
    let state = Interaction::default();
    let ui = Ui::measuring(&gfx, &Palette::DARK, &state);
    assert!(ui.text_width("100%", value_font()) <= VALUE_MIN_WIDTH);
    for (lang, slots) in Lang::ALL.into_iter().flat_map(|lang| [[7, 1, 2, 3], [4, 5, 6, 0], [4, 5, 6, 7]].map(|slots| (lang, slots))) {
        with_lang(lang, || {
            let parts = slots.into_iter().filter(|&slot| slot > 0)
                .map(|slot| (slot, SummaryValue::Ratio(Some(1.0)), Tab::System)).collect();
            let summary = Overview { parts, rings: true, colors: true };
            let layout = summary.layout(&ui);
            assert!(layout.width + COMPACT_PADDING * 2.0 <= layout::COMPACT_MAX_WIDTH as f32);
            for ((slot, _, _), width) in summary.parts.iter().zip(layout.cells) {
                let ring = if layout.rings { RING_SIZE + layout.ring_gap } else { 0.0 };
                assert!(width >= ui.text_width(part_label(*slot), label_font()) + VALUE_MIN_WIDTH + ring + 5.0, "{lang:?} {slot}");
            }
        });
    }
}

#[test]
fn notification_size_follows_visible_content_and_redaction() {
    let mut flash = Flash {
        icon: FlashIcon::Notice { id: 1, app_id: "Example.App".into(), logo: None, body: "본문".into(), time: 0, count: 1 },
        title: "제목".into(), detail: Some("보낸 앱".into()), tab: Some(Tab::Notifications),
        level: None, duration_ms: 5000,
    };
    let gfx = crate::gfx::Gfx::new().unwrap();
    let state = Interaction::default();
    let ui = Ui::measuring(&gfx, &Palette::DARK, &state);
    let short = flash.card_size(&ui, 300.0).unwrap();
    assert_eq!(short.0, 300.0);
    assert!((77.0..110.0).contains(&short.1));
    let mut longer = flash.clone();
    if let FlashIcon::Notice { body, .. } = &mut longer.icon { *body = "가".repeat(36); }
    let medium = longer.card_size(&ui, 300.0).unwrap();
    assert_eq!(medium.0, 412.0);
    assert!(medium.1 > short.1 && medium.1 < 128.0);
    if let FlashIcon::Notice { body, .. } = &mut longer.icon { *body = "긴 알림 🎉 ".repeat(80); }
    assert_eq!(longer.card_size(&ui, 300.0), Some((412.0, 128.0)));
    flash.combine(&flash.clone());
    assert!(matches!(flash.icon, FlashIcon::Notice { count: 2, .. }));
    flash.hide_preview();
    assert!(flash.title.is_empty());
    assert!(matches!(flash.icon, FlashIcon::Notice { ref body, .. } if body.is_empty()));
    assert_eq!(flash.detail.as_deref(), Some("보낸 앱"));
    assert_eq!(flash.card_size(&ui, 300.0), Some((300.0, 76.0)));
    assert_eq!(flash.card_size(&ui, 420.0), Some((380.0, 76.0)));
}

#[test]
fn notification_hover_stays_inside_rounded_edge() {
    use crate::gfx::{Gfx, Surface};
    use crate::modules::notifications::Notifications;
    use windows::Win32::Foundation::HWND;

    let gfx = Gfx::new().unwrap();
    let mut modules = Modules::new(HWND::default(), std::sync::Arc::new(|_| {}));
    modules.notifications = Some(Notifications::sample(12));
    let data = IslandData {
        modules: &modules, usage: &Default::default(), snapshot: None, history: &Default::default(),
        settings: &Settings::default(), hotkey_failed: false, now: 1000,
    };
    let mut view = IslandView::new();
    view.selected = Some(Tab::Notifications);
    view.expanded = true;
    let palette = Palette::DARK;
    view.measure(&mut Ui::measuring(&gfx, &palette, &Interaction::default()), &data);
    assert!(view.scroll_by(20.0));
    for (width, height, scale) in [(600, 480, 1), (600, 480, 2), (480, 320, 2)] {
        let shape = Rect::new(0.0, 0.0, width as f32, height as f32);
        let surface = Surface::new(&gfx, width * scale, height * scale).unwrap();
        let draw = |pointer| {
            let state = Interaction { pointer, ..Default::default() };
            surface.draw(&gfx, scale as f32, |canvas| {
                let mut ui = Ui::drawing(canvas, &palette, &state);
                view.paint(&mut ui, &data, shape, 1.0);
                if let Some((x, y)) = pointer {
                    let row = ui.hits.iter().find(|hit| matches!(hit.target, Target::Item(Tab::Notifications, _)) && hit.contains(x, y)).unwrap();
                    assert!(!row.contains(x, shape.bottom() - 1.0));
                    assert!(ui.hits.iter().any(|hit| matches!(hit.target, Target::ItemAction(Tab::Notifications, _, 0))));
                }
            }).unwrap();
            surface.pixels().to_vec()
        };
        let before = draw(None);
        let after = draw(Some((shape.center_x(), shape.bottom() - 14.0)));
        assert!(before != after);
        let start = ((height - 8) * width * scale * scale * 4) as usize;
        assert!(before[start..] == after[start..]);
    }
}

/// 그림만 있는 버튼은 모두 이름이 뜨고, 글자가 보이는 버튼은 뜨지 않는다.
#[test]
fn buttons_without_text_show_their_name() {
    let gfx = crate::gfx::Gfx::new().unwrap();
    let modules = Modules::sample(100_000_000);
    let settings = Settings::default();
    let data = IslandData {
        usage: &Default::default(), settings: &settings, snapshot: None, history: &Default::default(), modules: &modules, hotkey_failed: false, now: 100_000_000,
    };
    let shape = Rect::new(0.0, 0.0, EXPANDED_WIDTH as f32, layout::EXPANDED_MAX_HEIGHT as f32);
    let page = |tab, pointer| {
        let mut view = IslandView { expanded: true, selected: Some(tab), ..IslandView::new() };
        view.interaction.pointer = pointer;
        let palette = Palette::DARK;
        view.measure(&mut Ui::measuring(&gfx, &palette, &Interaction::default()), &data);
        let mut ui = Ui::measuring(&gfx, &palette, &view.interaction);
        view.paint(&mut ui, &data, shape, 1.0);
        ui.hits
    };
    let names = |hits: &[Hit], tip: bool| hits.iter().filter(|hit| hit.tip == tip).map(|hit| hit.name.clone()).collect::<Vec<_>>();

    let mut tabs: Vec<String> = data.tabs().into_iter().map(|tab| tab.title().to_owned()).collect();
    tabs.push("설정".to_owned());
    let expect = |more: &[&str]| tabs.iter().cloned().chain(more.iter().map(|name| (*name).to_owned())).collect::<Vec<_>>();
    assert_eq!(names(&page(Tab::Usage, None), true), expect(&["지금 새로 고침"]));
    assert_eq!(names(&page(Tab::Clipboard, None), true), expect(&["목록으로 보기", "스크린샷 폴더", "고정하지 않은 기록 지우기"]));
    let words = names(&page(Tab::Clipboard, None), false);
    assert!(words.iter().any(|name| name == "이미지"), "글자가 보이는 분류 버튼: {words:?}");

    // 줄 위에 마우스를 올려야 나오는 버튼
    let row = page(Tab::Downloads, None).into_iter().find(|hit| matches!(hit.target, Target::Item(..))).unwrap().rect;
    assert_eq!(names(&page(Tab::Downloads, Some((row.x + 20.0, row.center_y()))), true), expect(&["폴더에서 보기"]));
}

/// 안내는 스크롤하지 않아도 닫는 버튼까지 보여야 한다.
#[test]
fn the_guide_fits_without_scrolling() {
    let gfx = crate::gfx::Gfx::new().unwrap();
    let modules = Modules::sample(0);
    for island_on_desktop in [true, false] {
        let settings = Settings { island_on_desktop, ..Settings::default() };
        for hotkey_failed in [false, true] {
            let data = IslandData {
                usage: &Default::default(), settings: &settings, snapshot: None, history: &Default::default(), modules: &modules, hotkey_failed, now: 0,
            };
            assert!(modules.has(Tab::Guide) && !data.tabs().contains(&Tab::Guide), "열 수는 있지만 탭 줄에는 없음");
            let mut view = IslandView { expanded: true, selected: Some(Tab::Guide), ..IslandView::new() };
            let palette = Palette::DARK;
            view.measure(&mut Ui::measuring(&gfx, &palette, &Interaction::default()), &data);
            assert_eq!(view.max_scroll(), 0.0);
            let shape = Rect::new(0.0, 0.0, EXPANDED_WIDTH as f32, view.expanded_height);
            let mut ui = Ui::measuring(&gfx, &palette, &view.interaction);
            view.paint(&mut ui, &data, shape, 1.0);
            for target in [guide_tab::START, guide_tab::SETTINGS] {
                let button = ui.hits.iter().find(|hit| hit.target == target).unwrap();
                assert!(button.focusable && button.rect.bottom() <= shape.bottom() - 8.0);
            }
        }
    }
}
