//! 설정 창에 보일 항목: 쪽(왼쪽 목록) · 묶음 제목 · 항목(제목·설명·컨트롤·켜짐 조건).
//! 그리기와 입력은 앱이 하고, 여기서는 무엇을 보이고 고르면 무엇이 바뀌는지만 정한다.

use crate::hotkey::Hotkey;
use crate::i18n::{Lang, Text};
use crate::settings::{SUMMARY_COUNT, Settings, SystemIconStyle, UsageIconStyle, summary_label};
use crate::usage::TitlePart;
use crate::{t, text};

/// 왼쪽 목록의 쪽.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Usage,
    System,
    Island,
    Summary,
    Appearance,
    Notifications,
    Files,
    Clipboard,
}

impl Page {
    pub const ALL: [Page; 9] = [
        Page::General, Page::Usage, Page::System,
        Page::Island, Page::Summary, Page::Appearance, Page::Notifications,
        Page::Files, Page::Clipboard,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => t!("일반"),
            Page::Usage => t!("AI 사용량"),
            Page::System => t!("시스템 리소스"),
            Page::Island => t!("다이나믹 아일랜드"),
            Page::Summary => t!("요약 화면"),
            Page::Appearance => t!("테마 및 모양"),
            Page::Notifications => t!("알림"),
            Page::Files => t!("파일 및 미디어"),
            Page::Clipboard => t!("클립보드"),
        }
    }

    /// Segoe Fluent Icons 글리프(설정·진단·노트북·모니터).
    pub fn glyph(self) -> char {
        match self {
            Page::General => '\u{E713}',
            Page::Usage => '\u{E9D9}',
            Page::System => '\u{E7F8}',
            Page::Appearance => '\u{E790}',
            Page::Island => '\u{E7F4}',
            Page::Summary => '\u{ECA5}',
            Page::Notifications => '\u{EA8F}',
            Page::Files => '\u{E8B7}',
            Page::Clipboard => '\u{E77F}',
        }
    }
}

/// 항목 이름(눌렀을 때 무엇을 바꿀지).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowId {
    Language,
    Autostart,
    OpenStartupApps,
    Guide,
    Privacy,
    Version,
    Claude,
    Codex,
    Gemini,
    UsageIcon,
    RefreshMinutes,
    UsageIconStyle,
    Alerts,
    WarnPercent,
    CriticalPercent,
    ResetAlerts,
    ClaudeCli,
    SystemIcon,
    SystemIconStyle,
    ProcessCount,
    Island,
    HoverExpand,
    Theme,
    Background,
    Accent,
    Opacity,
    ResetTheme,
    ClipboardGrid,
    Hotzone,
    IslandAlerts,
    IslandChanges,
    Preview,
    SummaryPreset,
    Summary(usize),
    SummaryPeriod(usize),
    Rings,
    Colors,
    HideInFullScreen,
    OnDesktop,
    Hotkey,
    RaiseSeconds,
    Notifications,
    NotificationsQuietMode,
    OpenNotificationSettings,
    Media,
    Downloads,
    FileTray,
    TrayKeepsCopies,
    TrayClearHours,
    Screenshots,
    Clipboard,
    ClipboardLimit,
    ClearClipboard,
    Bluetooth,
    Status,
    StatusVolume,
}

/// 항목 오른쪽의 컨트롤.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// 켬·끔
    Toggle(bool),
    /// 고르기: 보이는 이름들과 지금 고른 번호
    Choice(Vec<String>, usize),
    /// 누르는 단추(글자)
    Button(&'static str),
    Color(u32),
    /// 단축키(누르면 새 단축키를 받는다)
    Hotkey(Hotkey),
    /// 바꿀 수 없는 값(버전)
    Value(String),
    /// 설명만
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: RowId,
    pub title: String,
    pub description: Option<String>,
    pub control: Control,
    /// 위쪽 설정이 꺼져 있으면 흐리게 보이고 누를 수 없다
    pub enabled: bool,
    /// 위 항목에 딸린 세부 설정(들여 쓴다)
    pub nested: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Section(&'static str),
    IslandPreview(Box<Settings>),
    Row(Row),
    /// 주의 문구(시작 프로그램에 등록 못 함 등)
    Notice(String),
    /// 묶음 아래의 설명 글
    Note(&'static str),
}

/// 설정 파일 밖에서 앱만 아는 상태.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Environment {
    /// 시작 프로그램에 등록돼 있음
    pub autostart: bool,
    /// 등록돼 있지만 사용자가 시작 프로그램 목록에서 꺼 둠
    pub autostart_blocked: bool,
    /// 다른 위치의 Mactatus(옛 빌드)가 등록돼 있음
    pub autostart_elsewhere: bool,
    /// 방금 등록·해제하지 못함
    pub autostart_failed: bool,
    /// 단축키를 등록하지 못함(다른 앱이 쓰는 중)
    pub hotkey_failed: bool,
    pub version: String,
}

const REFRESH_MINUTES: [i32; 5] = [1, 3, 5, 10, 15];
const RAISE_SECONDS: [i32; 6] = [3, 5, 10, 15, 30, 60];
const TRAY_CLEAR_HOURS: [i32; 6] = [0, 1, 6, 24, 72, 168];
const CLIPBOARD_LIMITS: [i32; 4] = [20, 50, 100, 200];
const USAGE_STYLES: [(UsageIconStyle, &Text); 2] =
    [(UsageIconStyle::Gauge, text!("원형 게이지")), (UsageIconStyle::Number, text!("퍼센트 숫자"))];
const SYSTEM_STYLES: [(SystemIconStyle, &Text); 3] = [
    (SystemIconStyle::Graph, text!("CPU 그래프")),
    (SystemIconStyle::Number, text!("CPU 퍼센트 숫자")),
    (SystemIconStyle::Icon, text!("아이콘만")),
];

/// 숫자를 고르는 항목의 선택지. 손으로 고친 파일처럼 목록에 없는 값이면 그 값도 넣어서 있는 그대로 보인다.
fn numbers(id: RowId, settings: &Settings) -> Option<(Vec<i32>, i32)> {
    let (mut values, current): (Vec<i32>, i32) = match id {
        RowId::Opacity => ((4..=20).map(|i| i * 5).collect(), settings.island_opacity),
        RowId::RefreshMinutes => (REFRESH_MINUTES.to_vec(), settings.refresh_minutes),
        RowId::WarnPercent => ((10..=19).map(|step| step * 5).collect(), settings.warn_percent),
        RowId::CriticalPercent => ((12..=20).map(|step| step * 5).collect(), settings.critical_percent),
        RowId::ProcessCount => ((0..=10).collect(), settings.process_count),
        RowId::RaiseSeconds => (RAISE_SECONDS.to_vec(), settings.island_raise_seconds),
        RowId::TrayClearHours => (TRAY_CLEAR_HOURS.to_vec(), settings.file_tray_clear_hours),
        RowId::ClipboardLimit => (CLIPBOARD_LIMITS.to_vec(), settings.clipboard_limit),
        _ => return None,
    };
    if !values.contains(&current) {
        let at = values.iter().position(|value| *value > current).unwrap_or(values.len());
        values.insert(at, current);
    }
    Some((values, current))
}

fn number_label(id: RowId, value: i32) -> String {
    match id {
        RowId::RefreshMinutes => t!("{value}분", value),
        RowId::Opacity | RowId::WarnPercent | RowId::CriticalPercent => format!("{value}%"),
        RowId::ProcessCount if value == 0 => t!("숨기기").to_owned(),
        RowId::ProcessCount => t!("{value}개" @ "프로그램 수", value),
        RowId::ClipboardLimit => t!("{value}개" @ "기록 수", value),
        RowId::RaiseSeconds => t!("{value}초", value),
        RowId::TrayClearHours => hours_label(value),
        _ => value.to_string(),
    }
}

fn hours_label(hours: i32) -> String {
    match hours {
        0 => t!("비우지 않음").to_owned(),
        _ if hours < 24 || hours % 24 != 0 => t!("{value}시간", value = hours),
        _ => t!("{value}일", value = hours / 24),
    }
}

const SUMMARY_PRESETS: [(&Text, [i32; 4]); 5] = [
    (text!("시스템"), [1, 2, 3, 0]),
    (text!("노트북"), [7, 1, 2, 3]),
    (text!("AI 사용량"), [4, 5, 6, 0]),
    (text!("CPU와 메모리"), [1, 2, 0, 0]),
    (text!("날짜와 시계"), [9, 8, 0, 0]),
];

/// 고르기 항목의 선택지와 지금 고른 번호.
pub fn choice(id: RowId, settings: &Settings) -> Option<(Vec<String>, usize)> {
    match id {
        // 언어 이름은 번역하지 않는다: 못 읽는 언어로 바뀌어 있어도 제 언어를 찾을 수 있게
        RowId::Language => Some((
            std::iter::once(t!("Windows 설정 따름")).chain(Lang::ALL.map(Lang::own_name)).map(str::to_owned).collect(),
            settings.language.and_then(|lang| Lang::ALL.iter().position(|each| *each == lang)).map_or(0, |index| index + 1),
        )),
        RowId::SummaryPreset => {
            let mut names: Vec<_> = SUMMARY_PRESETS.iter().map(|(name, _)| name.get().to_owned()).collect();
            let current = SUMMARY_PRESETS.iter().position(|(_, slots)| *slots == settings.island_slots)
                .unwrap_or_else(|| {
                    names.push(t!("사용자 지정").to_owned());
                    names.len() - 1
                });
            Some((names, current))
        }
        RowId::Theme => Some((crate::settings::THEMES.iter().map(|s| s.to_string()).collect(), settings.island_theme as usize)),
        RowId::SummaryPeriod(provider) => Some((
            vec![t!("자동 (가장 높은 사용률)").to_owned(), TitlePart::Hours(5).to_string(), TitlePart::Weekly.to_string()],
            *settings.island_periods.get(provider)? as usize,
        )),
        RowId::Summary(slot) => Some((
            (0..SUMMARY_COUNT).map(|id| summary_label(id).to_owned()).collect(),
            *settings.island_slots.get(slot)? as usize,
        )),
        RowId::UsageIconStyle => {
            let index = USAGE_STYLES.iter().position(|(style, _)| *style == settings.usage_icon_style).unwrap_or(0);
            Some((USAGE_STYLES.iter().map(|(_, name)| name.get().to_owned()).collect(), index))
        }
        RowId::SystemIconStyle => {
            let index = SYSTEM_STYLES.iter().position(|(style, _)| *style == settings.system_icon_style).unwrap_or(0);
            Some((SYSTEM_STYLES.iter().map(|(_, name)| name.get().to_owned()).collect(), index))
        }
        _ => {
            let (values, current) = numbers(id, settings)?;
            let index = values.iter().position(|value| *value == current).unwrap_or(0);
            Some((values.iter().map(|value| number_label(id, *value)).collect(), index))
        }
    }
}

/// 고르기 항목에서 `index`번을 고름. 설정을 바꿨으면 `true`.
pub fn choose(id: RowId, index: usize, settings: &mut Settings) -> bool {
    match id {
        RowId::Language if index <= Lang::ALL.len() => {
            settings.language = index.checked_sub(1).map(|index| Lang::ALL[index]);
            true
        }
        RowId::SummaryPreset => {
            let Some((_, slots)) = SUMMARY_PRESETS.get(index) else { return false };
            settings.island_slots = *slots;
            true
        }
        RowId::Theme if index < crate::settings::THEMES.len() => {
            settings.island_theme = index as i32;
            true
        }
        RowId::SummaryPeriod(provider) if provider < settings.island_periods.len() && index <= 2 => {
            settings.island_periods[provider] = index as i32;
            true
        }
        RowId::Summary(slot) => {
            if slot >= 4 || index >= SUMMARY_COUNT { return false; }
            let slots = &mut settings.island_slots;
            if index != 0 && let Some(other) = slots.iter().position(|&v| v == index as i32) {
                slots.swap(slot, other);
            } else {
                if index == 0 && slots[slot] != 0 && slots.iter().filter(|&&v| v != 0).count() == 1 { return false; }
                slots[slot] = index as i32;
            }
            true
        }
        RowId::UsageIconStyle => USAGE_STYLES.get(index).map(|(style, _)| settings.usage_icon_style = *style).is_some(),
        RowId::SystemIconStyle => SYSTEM_STYLES.get(index).map(|(style, _)| settings.system_icon_style = *style).is_some(),
        _ => {
            let Some(value) = numbers(id, settings).and_then(|(values, _)| values.get(index).copied()) else { return false };
            let Some(slot) = number_slot(id, settings) else { return false };
            *slot = value;
            true
        }
    }
}

fn number_slot(id: RowId, settings: &mut Settings) -> Option<&mut i32> {
    Some(match id {
        RowId::RefreshMinutes => &mut settings.refresh_minutes,
        RowId::WarnPercent => &mut settings.warn_percent,
        RowId::CriticalPercent => &mut settings.critical_percent,
        RowId::ProcessCount => &mut settings.process_count,
        RowId::Opacity => &mut settings.island_opacity,
        RowId::RaiseSeconds => &mut settings.island_raise_seconds,
        RowId::TrayClearHours => &mut settings.file_tray_clear_hours,
        RowId::ClipboardLimit => &mut settings.clipboard_limit,
        _ => return None,
    })
}

/// 켬·끔 항목이 바꾸는 설정 값(시작 프로그램처럼 설정 파일 밖의 것은 `None`).
fn toggle_slot(id: RowId, settings: &mut Settings) -> Option<&mut bool> {
    Some(match id {
        RowId::Claude => &mut settings.claude_enabled,
        RowId::Codex => &mut settings.codex_enabled,
        RowId::Gemini => &mut settings.gemini_enabled,
        RowId::UsageIcon => &mut settings.usage_icon_enabled,
        RowId::Alerts => &mut settings.alerts_enabled,
        RowId::ResetAlerts => &mut settings.reset_alerts_enabled,
        RowId::ClaudeCli => &mut settings.claude_cli_refresh,
        RowId::SystemIcon => &mut settings.system_icon_enabled,
        RowId::Island => &mut settings.island_enabled,
        RowId::ClipboardGrid => &mut settings.clipboard_grid,
        RowId::Hotzone => &mut settings.island_hotzone,
        RowId::IslandAlerts => &mut settings.island_alerts,
        RowId::IslandChanges => &mut settings.island_changes,
        RowId::Preview => &mut settings.island_preview,
        RowId::Rings => &mut settings.island_rings,
        RowId::Colors => &mut settings.island_colors,
        RowId::HoverExpand => &mut settings.island_hover_expand,
        RowId::HideInFullScreen => &mut settings.island_hide_in_full_screen,
        RowId::OnDesktop => &mut settings.island_on_desktop,
        RowId::Notifications => &mut settings.notifications_enabled,
        RowId::NotificationsQuietMode => &mut settings.notifications_quiet_mode,
        RowId::Media => &mut settings.media_enabled,
        RowId::Downloads => &mut settings.downloads_enabled,
        RowId::FileTray => &mut settings.file_tray_enabled,
        RowId::TrayKeepsCopies => &mut settings.file_tray_keeps_copies,
        RowId::Screenshots => &mut settings.screenshots_enabled,
        RowId::Clipboard => &mut settings.clipboard_enabled,
        RowId::Bluetooth => &mut settings.bluetooth_enabled,
        RowId::Status => &mut settings.status_enabled,
        RowId::StatusVolume => &mut settings.status_volume,
        _ => return None,
    })
}

/// 켬·끔 항목의 값(설정 파일 밖의 것은 `None`).
pub fn toggle_value(id: RowId, settings: &Settings) -> Option<bool> {
    let mut copy = settings.clone();
    toggle_slot(id, &mut copy).map(|value| *value)
}

/// 켬·끔 항목을 바꿈. 설정 파일의 값이면 `true`(시작 프로그램은 앱이 따로 한다).
pub fn set_toggle(id: RowId, value: bool, settings: &mut Settings) -> bool {
    toggle_slot(id, settings).map(|slot| *slot = value).is_some()
}

/// 이 항목을 지금 바꿀 수 있는지(위쪽 설정이 켜져 있는지).
pub fn is_enabled(id: RowId, settings: &Settings) -> bool {
    let island = settings.island_enabled;
    match id {
        RowId::UsageIconStyle => settings.usage_icon_enabled,
        RowId::WarnPercent | RowId::CriticalPercent | RowId::ResetAlerts => settings.alerts_enabled,
        RowId::SystemIconStyle => settings.system_icon_enabled,
        RowId::Opacity => matches!(settings.island_theme, 1 | 2 | 5),
        RowId::IslandAlerts => island && settings.island_hotzone,
        // 늘 맨 위에 있으면 그 자리에서 바뀌어서 앞으로 나올 일이 없다
        RowId::IslandChanges => island && settings.island_hotzone && settings.island_alerts && settings.island_on_desktop,
        RowId::Preview | RowId::NotificationsQuietMode => island && settings.island_hotzone && settings.island_alerts && settings.notifications_enabled,
        RowId::Hotzone | RowId::SummaryPreset | RowId::Summary(_) | RowId::SummaryPeriod(_) | RowId::Rings | RowId::Colors
        | RowId::Guide
        | RowId::HoverExpand
        | RowId::HideInFullScreen
        | RowId::OnDesktop
        | RowId::Notifications
        | RowId::Media
        | RowId::Downloads
        | RowId::FileTray
        | RowId::Screenshots
        | RowId::Clipboard
        | RowId::Bluetooth
        | RowId::Status
        | RowId::Hotkey => island,
        RowId::RaiseSeconds => island && settings.island_on_desktop,
        RowId::OpenNotificationSettings => island && settings.notifications_enabled,
        RowId::TrayKeepsCopies | RowId::TrayClearHours => island && settings.file_tray_enabled,
        RowId::ClipboardLimit => island && settings.clipboard_enabled,
        RowId::StatusVolume => island && settings.status_enabled,
        // 지우기는 기능을 꺼도 할 수 있어야 한다
        _ => true,
    }
}

/// 한 쪽의 항목들.
pub fn page(page: Page, settings: &Settings, environment: &Environment) -> Vec<Item> {
    let mut items = Vec::new();
    let mut builder = Builder { settings, items: &mut items };
    match page {
        Page::General => general(&mut builder, environment),
        Page::Usage => usage(&mut builder),
        Page::System => system(&mut builder),
        Page::Island => island(&mut builder, environment),
        Page::Summary => summary(&mut builder),
        Page::Notifications => notifications(&mut builder),
        Page::Files => files(&mut builder),
        Page::Clipboard => clipboard(&mut builder),
        Page::Appearance => {
            builder.section(t!("미리보기 · 예시 값"));
            builder.items.push(Item::IslandPreview(Box::new(settings.clone())));
            builder.section(t!("스타일"));
            builder.choice(RowId::Theme, t!("테마"), Some(t!("고대비 모드에서는 Windows 색을 사용해요.")), false);
            builder.choice(RowId::Opacity, t!("배경 불투명도"), Some(t!("유리 테마와 Custom에서 조절할 수 있어요.")), false);
            builder.section(t!("색상"));
            let hex = |color: i32| format!("#{color:06X}");
            let background = t!("{color} · 색을 고르면 Custom으로 바뀌어요.", color = hex(settings.island_background));
            let accent = t!("{color} · 선택 표시와 강조선에 사용해요.", color = hex(settings.island_accent));
            builder.row(RowId::Background, t!("배경색"), Some(&background), Control::Color(settings.island_background as u32), false);
            builder.row(RowId::Accent, t!("강조색"), Some(&accent), Control::Color(settings.island_accent as u32), false);
            builder.row(RowId::ResetTheme, t!("테마 기본값"), None, Control::Button(t!("초기화")), false);
        }
    }
    items
}

struct Builder<'a> {
    settings: &'a Settings,
    items: &'a mut Vec<Item>,
}

impl Builder<'_> {
    fn section(&mut self, title: &'static str) {
        self.items.push(Item::Section(title));
    }

    fn row(&mut self, id: RowId, title: &str, description: Option<&str>, control: Control, nested: bool) {
        self.items.push(Item::Row(Row {
            id,
            title: title.to_owned(),
            description: description.map(str::to_owned),
            control,
            enabled: is_enabled(id, self.settings),
            nested,
        }));
    }

    fn toggle(&mut self, id: RowId, title: &str, description: Option<&str>) {
        let value = toggle_value(id, self.settings).unwrap_or(false);
        self.row(id, title, description, Control::Toggle(value), false);
    }

    fn nested_toggle(&mut self, id: RowId, title: &str, description: Option<&str>) {
        let value = toggle_value(id, self.settings).unwrap_or(false);
        self.row(id, title, description, Control::Toggle(value), true);
    }

    fn choice(&mut self, id: RowId, title: &str, description: Option<&str>, nested: bool) {
        let (options, index) = choice(id, self.settings).unwrap_or_default();
        self.row(id, title, description, Control::Choice(options, index), nested);
    }
}

fn general(page: &mut Builder, environment: &Environment) {
    page.section(t!("언어"));
    page.choice(RowId::Language, t!("화면 언어 (Language)"), None, false);

    page.section(t!("시작"));
    page.row(
        RowId::Autostart,
        t!("Windows 로그인 시 실행"),
        Some(t!("Mactatus를 자동으로 시작해요.")),
        Control::Toggle(environment.autostart),
        false,
    );
    if environment.autostart_failed {
        page.items.push(Item::Notice(t!("시작 프로그램에 등록하지 못했어요.").to_owned()));
    } else if environment.autostart && environment.autostart_blocked {
        page.items.push(Item::Notice(t!("작업 관리자나 설정 → 앱 → 시작 프로그램에서 꺼져 있어서 Windows 로그인 시 실행되지 않아요.").to_owned()));
        page.row(RowId::OpenStartupApps, t!("시작 프로그램 설정"), None, Control::Button(t!("열기")), true);
    } else if environment.autostart && environment.autostart_elsewhere {
        page.items.push(Item::Notice(t!("다른 위치의 Mactatus가 등록돼 있어요. 껐다가 다시 켜면 이 Mactatus로 바뀌어요.").to_owned()));
    }
    page.row(RowId::Guide, t!("사용 안내"), Some(t!("다이나믹 아일랜드를 여는 방법을 다시 볼 수 있어요.")), Control::Button(t!("보기")), false);

    page.section(t!("개인정보"));
    page.row(
        RowId::Privacy,
        t!("데이터 저장 및 전송"),
        Some(
            t!("설정은 %APPDATA%\\Mactatus에 저장해요.\n사용량 조회 토큰은 메모리에만 보관하고 각 서비스의 공식 주소로만 보내요.\n알림, 클립보드 내용, 사용 기록은 외부로 보내지 않아요."),
        ),
        Control::None,
        false,
    );

    page.section(t!("정보"));
    let version = if environment.version.is_empty() { t!("개발 빌드").to_owned() } else { environment.version.clone() };
    page.row(RowId::Version, t!("버전"), None, Control::Value(version), false);
}

fn usage(page: &mut Builder) {
    page.section(t!("서비스"));
    page.toggle(RowId::Claude, "Claude Code", None);
    page.toggle(RowId::Codex, "Codex", None);
    page.toggle(RowId::Gemini, "Antigravity", Some(t!("모델별 할당량을 보여줘요. Gemini CLI에 로그인돼 있으면 그 한도를 먼저 읽어요.")));

    page.section(t!("조회"));
    page.choice(RowId::RefreshMinutes, t!("새로 고침 간격"), None, false);
    page.toggle(RowId::UsageIcon, t!("알림 영역에 사용량 아이콘 표시"), Some(t!("끄면 다이나믹 아일랜드에서만 볼 수 있어요.")));
    page.choice(RowId::UsageIconStyle, t!("아이콘 모양"), Some(t!("가장 많이 쓴 한도를 보여줘요.")), true);

    page.section(t!("알림"));
    page.toggle(
        RowId::Alerts,
        t!("한도 알림"),
        Some(t!("정한 비율을 넘으면 다이나믹 아일랜드에 잠깐 보여줘요. 아일랜드에 띄울 수 없으면 Windows 알림으로 보내요.")),
    );
    page.choice(RowId::WarnPercent, t!("주의"), None, true);
    page.choice(RowId::CriticalPercent, t!("위험"), None, true);
    page.nested_toggle(RowId::ResetAlerts, t!("한도 초기화 알림"), None);

    page.section("Claude Code");
    page.toggle(
        RowId::ClaudeCli,
        t!("토큰이 만료되면 claude로 다시 읽기"),
        Some(t!("모델 요청 없이 claude -p /usage를 실행해요. 사용량을 쓰지 않고, 30분에 한 번까지만 실행해요.")),
    );
}

fn system(page: &mut Builder) {
    page.section(t!("알림 영역"));
    page.toggle(RowId::SystemIcon, t!("시스템 리소스 아이콘 표시"), Some(t!("누르면 다이나믹 아일랜드의 시스템 탭이 열려요.")));
    page.choice(RowId::SystemIconStyle, t!("표시 방식"), None, true);

    page.section(t!("시스템 탭"));
    page.choice(RowId::ProcessCount, t!("CPU 사용이 많은 프로그램"), None, false);
    page.items.push(Item::Note(
        t!("시스템 탭이 보일 때만 1초마다 모두 측정하고, 아니면 5초(에너지 절약 중에는 10초)마다 CPU·메모리만 측정해요. 화면이 잠기거나 꺼지면 멈춰요."),
    ));
}

fn island(page: &mut Builder, environment: &Environment) {
    page.section(t!("표시"));
    page.toggle(RowId::Island, t!("다이나믹 아일랜드 보이기"), Some(t!("주 모니터 위쪽 가운데에 시스템 지표와 AI 사용량 등을 모아 보여줘요.")));
    page.toggle(RowId::HideInFullScreen, t!("전체 화면 앱에서는 숨기기"), Some(t!("게임·동영상·발표 화면을 가리지 않아요.")));
    page.toggle(RowId::OnDesktop, t!("바탕화면에 두기"), Some(t!("평소에는 다른 창 뒤에 있다가 필요할 때만 잠깐 나와요. 끄면 항상 맨 위에 표시해요.")));
    page.choice(
        RowId::RaiseSeconds,
        t!("다른 창 뒤로 돌아가기"),
        Some(t!("휠로 부른 요약은 마지막으로 사용한 뒤 이만큼 지나면 돌아가요.")),
        true,
    );

    page.section(t!("마우스와 키보드"));
    page.toggle(RowId::Hotzone, t!("상단 휠 호출"), Some(t!("화면 위쪽 중앙에서 휠을 내리면 요약이 열리고 올리면 닫혀요. 끄면 자동 알림도 꺼져요.")));
    page.toggle(RowId::HoverExpand, t!("마우스를 올리면 펼치기"), Some(t!("다른 창 앞으로 잠깐 나온 요약은 클릭해야 펼쳐져요.")));
    let hotkey = page.settings.island_hotkey;
    page.row(
        RowId::Hotkey,
        t!("단축키"),
        Some(t!("아일랜드를 펼치거나 접어요. 선택 후 새 키 조합을 입력하세요.")),
        Control::Hotkey(hotkey),
        false,
    );
    if environment.hotkey_failed && page.settings.island_enabled {
        page.items.push(Item::Notice(t!("다른 앱이 이 단축키를 쓰고 있어서 등록하지 못했어요. 다른 단축키를 골라 주세요.").to_owned()));
    }
}

fn summary(page: &mut Builder) {
    page.section(t!("미리보기 · 예시 값"));
    page.items.push(Item::IslandPreview(Box::new(page.settings.clone())));
    page.section(t!("표시 항목"));
    page.choice(RowId::SummaryPreset, t!("프리셋"), Some(t!("아래 항목을 바꾸면 조합을 직접 만들 수 있어요.")), false);
    for (slot, name) in [t!("첫 번째 항목"), t!("두 번째 항목"), t!("세 번째 항목"), t!("네 번째 항목")].into_iter().enumerate() {
        page.choice(RowId::Summary(slot), name, None, false);
        let id = page.settings.island_slots[slot];
        if (4..=6).contains(&id) {
            let provider = (id - 4) as usize;
            let title = t!("{service} 한도 기준", service = summary_label(id as usize));
            page.choice(RowId::SummaryPeriod(provider), &title, None, true);
        }
    }
    page.section(t!("표시 방식"));
    page.toggle(RowId::Colors, t!("사용률에 따라 색상 변경"), None);
    page.toggle(RowId::Rings, t!("원형 게이지 표시"), None);
}

fn notifications(page: &mut Builder) {
    page.section(t!("아일랜드 알림"));
    let hint = if page.settings.island_hotzone {
        t!("Windows 알림은 기본 5초 뒤 닫혀요. 밀어서 닫거나 클릭해 앱을 열 수 있어요.")
    } else {
        t!("다이나믹 아일랜드에서 상단 휠 호출을 켜야 사용할 수 있어요.")
    };
    page.toggle(RowId::IslandAlerts, t!("알림 자동 표시"), Some(hint));
    page.nested_toggle(
        RowId::IslandChanges,
        t!("바뀐 내용 잠깐 보여주기"),
        Some(t!("새 곡이 나오거나 다운로드를 시작하면 요약이 잠깐 앞으로 나와요.")),
    );

    page.section(t!("Windows 알림"));
    page.toggle(
        RowId::Notifications,
        t!("다른 앱의 알림 받기"),
        Some(t!("알림 탭에 모아 보여주고, 내용은 메모리에만 보관해요.")),
    );
    page.nested_toggle(RowId::Preview, t!("알림 내용 미리보기"), Some(t!("끄면 앱 이름만 표시해요.")));
    page.nested_toggle(
        RowId::NotificationsQuietMode,
        t!("Windows 배너 숨기기"),
        Some(t!("아일랜드에만 표시해요. 옵션을 끄거나 앱을 종료하면 원래 설정으로 돌아가요.")),
    );
    page.row(
        RowId::OpenNotificationSettings,
        t!("Windows 알림 설정"),
        Some(t!("앱별 알림, 소리, 알림 센터 표시 설정을 확인해요.")),
        Control::Button(t!("설정 열기")),
        true,
    );
    page.section(t!("상태 및 기기"));
    page.toggle(
        RowId::Bluetooth,
        t!("블루투스"),
        Some(t!("지원 기기의 연결 상태와 배터리 잔량을 표시해요.")),
    );
    page.toggle(RowId::Status, t!("상태 알림"), Some(t!("충전 연결·해제(노트북), 에너지 절약, Caps Lock을 잠깐 보여줘요.")));
    page.nested_toggle(RowId::StatusVolume, t!("볼륨이 바뀔 때도 보여주기"), Some(t!("Windows 볼륨 표시와 함께 나타나요.")));
}

fn files(page: &mut Builder) {
    page.section(t!("미디어 및 파일"));
    page.toggle(RowId::Media, t!("음악"), Some(t!("Windows 미디어 컨트롤을 지원하는 앱의 음악을 제어해요.")));
    page.toggle(RowId::Downloads, t!("다운로드"), Some(t!("진행 중인 다운로드와 최근 파일을 표시하고 완료되면 알려줘요.")));
    page.toggle(RowId::Screenshots, t!("스크린샷"), Some(t!("스크린샷을 찍으면 미리보기를 잠깐 보여주고 최근 스크린샷을 모아 둬요.")));
    page.section(t!("파일 트레이"));
    page.toggle(RowId::FileTray, t!("파일 트레이 사용"), Some(t!("아일랜드로 파일을 끌어다 잠시 담아 두고, 필요할 때 다른 곳으로 끌어 놓아요.")));
    page.nested_toggle(RowId::TrayKeepsCopies, t!("원본 대신 복사본 담기"), Some(t!("원본을 옮기거나 지워도 트레이의 파일은 남아요.")));
    page.choice(RowId::TrayClearHours, t!("자동으로 비우기"), Some(t!("담은 지 이 시간이 지나면 트레이에서 빼요(원본은 그대로).")), true);
}

fn clipboard(page: &mut Builder) {
    page.section(t!("기록"));
    page.toggle(
        RowId::Clipboard,
        t!("클립보드 기록"),
        Some(t!("복사한 글·그림·파일을 이 PC에만 암호화해서 저장해요. 비밀번호 관리자 등이 기록하지 말라고 표시한 항목은 저장하지 않아요.")),
    );
    page.choice(RowId::ClipboardLimit, t!("기록 개수"), Some(t!("고정한 항목은 세지 않아요.")), true);
    page.row(RowId::ClearClipboard, t!("클립보드 기록 지우기"), Some(t!("고정한 항목까지 이 PC에서 지워요.")), Control::Button(t!("모두 지우기")), true);
    page.section(t!("표시 방식"));
    page.toggle(RowId::ClipboardGrid, t!("카드로 보기"), Some(t!("끄면 목록으로 표시해요.")));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::with_lang;

    fn rows(items: &[Item]) -> Vec<&Row> {
        items.iter().filter_map(|item| if let Item::Row(row) = item { Some(row) } else { None }).collect()
    }

    fn find(items: &[Item], id: RowId) -> Row {
        rows(items).into_iter().find(|row| row.id == id).cloned().unwrap_or_else(|| panic!("{id:?} 없음"))
    }

    #[test]
    fn every_page_has_rows_and_unique_ids() {
        let settings = Settings::default();
        let environment = Environment::default();
        let mut seen = std::collections::HashSet::new();
        for page_id in Page::ALL {
            let items = page(page_id, &settings, &environment);
            assert!(matches!(items.first(), Some(Item::Section(_))), "{page_id:?}는 묶음 제목으로 시작");
            for row in rows(&items) {
                assert!(seen.insert(row.id), "{:?}가 두 번 나옴", row.id);
                assert!(!row.title.is_empty());
            }
        }
        // 시작 프로그램 열기는 꺼져 있을 때만 보인다
        assert_eq!(seen.len(), 57);
    }

    #[test]
    fn the_language_can_always_be_found() {
        for shown in Lang::ALL {
            with_lang(shown, || {
                let mut settings = Settings::default();
                let (options, index) = choice(RowId::Language, &settings).unwrap();
                assert_eq!(options[1..], ["한국어", "English", "日本語", "简体中文"]);
                assert_eq!(index, 0, "처음에는 Windows를 따름");
                for (position, lang) in Lang::ALL.into_iter().enumerate() {
                    assert!(choose(RowId::Language, position + 1, &mut settings));
                    assert_eq!(settings.language, Some(lang));
                    assert_eq!(choice(RowId::Language, &settings).unwrap().1, position + 1);
                }
                assert!(!choose(RowId::Language, 5, &mut settings), "없는 번호");
                assert!(choose(RowId::Language, 0, &mut settings));
                assert_eq!(settings.language, None);
                // 못 읽는 언어로 바뀌어 있어도 항목을 알아볼 수 있어야 한다
                let title = find(&page(Page::General, &settings, &Environment::default()), RowId::Language).title;
                assert!(title.contains("Language") || title.contains("language"), "{title}");
            });
        }
    }

    /// 설명에 나오는 다른 항목의 이름은 어느 언어에서나 화면의 이름과 같아야 한다.
    #[test]
    fn descriptions_use_the_names_on_screen() {
        for lang in Lang::ALL {
            with_lang(lang, || {
                let settings = Settings { island_hotzone: false, ..Settings::default() };
                let page = |id| page(id, &settings, &Environment::default());
                let hint = find(&page(Page::Notifications), RowId::IslandAlerts).description.unwrap();
                let wheel = find(&page(Page::Island), RowId::Hotzone).title;
                assert!(hint.contains(Page::Island.title()) && hint.contains(&wheel), "{lang:?}: {hint}");
            });
        }
    }

    #[test]
    fn toggles_change_the_settings() {
        let settings = Settings::default();
        for page_id in Page::ALL {
            for item in page(page_id, &settings, &Environment::default()) {
                let Item::Row(row) = item else { continue };
                let Control::Toggle(value) = row.control else { continue };
                let mut changed = settings.clone();
                if set_toggle(row.id, !value, &mut changed) {
                    assert_eq!(toggle_value(row.id, &changed), Some(!value), "{:?}", row.id);
                    assert_ne!(changed, settings, "{:?}가 설정을 바꿈", row.id);
                } else {
                    assert_eq!(row.id, RowId::Autostart, "설정 파일 밖의 켬·끔은 시작 프로그램뿐");
                }
            }
        }
    }

    #[test]
    fn presets_match_slots_and_leave_custom_layouts_intact() {
        let mut s = Settings::default();
        let id = RowId::SummaryPreset;
        assert_eq!(choice(id, &s).unwrap().1, 0);
        for (i, (_, slots)) in SUMMARY_PRESETS.iter().enumerate() {
            assert!(choose(id, i, &mut s));
            assert_eq!(&s.island_slots, slots);
            assert_eq!(choice(id, &s).unwrap().1, i);
        }
        assert!(choose(id, 3, &mut s));
        assert!(choose(RowId::Summary(0), 7, &mut s));
        let (names, at) = choice(id, &s).unwrap();
        assert_eq!(names[at], "사용자 지정");
        assert!(!choose(id, at, &mut s));
        assert_eq!(s.island_slots, [7, 2, 0, 0]);
    }

    #[test]
    fn summary_periods_follow_the_service_across_presets() {
        let mut s = Settings::default();
        assert!(choose(RowId::SummaryPreset, 2, &mut s));
        assert!(choose(RowId::SummaryPeriod(0), 1, &mut s));
        assert!(choose(RowId::SummaryPeriod(1), 2, &mut s));
        assert!(!choose(RowId::SummaryPeriod(1), 3, &mut s));
        assert!(choose(RowId::SummaryPreset, 1, &mut s));
        assert!(choose(RowId::Summary(0), 5, &mut s));
        let saved = Settings::from_json(s.to_json().as_bytes()).unwrap();
        assert_eq!(saved.island_periods, [1, 2, 0]);
        assert_eq!(choice(RowId::SummaryPeriod(1), &saved).unwrap().1, 2);
    }

    #[test]
    fn choices_map_to_values() {
        let mut settings = Settings::default();
        let (options, index) = choice(RowId::RefreshMinutes, &settings).unwrap();
        assert_eq!(options, ["1분", "3분", "5분", "10분", "15분"]);
        assert_eq!(index, 1, "기본 3분");
        assert!(choose(RowId::RefreshMinutes, 3, &mut settings));
        assert_eq!(settings.refresh_minutes, 10);

        let (options, _) = choice(RowId::TrayClearHours, &settings).unwrap();
        assert_eq!(options, ["비우지 않음", "1시간", "6시간", "1일", "3일", "7일"]);
        let (options, index) = choice(RowId::ProcessCount, &settings).unwrap();
        assert_eq!((options[0].as_str(), options[5].as_str(), index), ("숨기기", "5개", 5));
        let (options, _) = choice(RowId::WarnPercent, &settings).unwrap();
        assert_eq!((options.first().map(String::as_str), options.last().map(String::as_str)), (Some("50%"), Some("95%")));

        assert!(choose(RowId::SystemIconStyle, 2, &mut settings));
        assert_eq!(settings.system_icon_style, SystemIconStyle::Icon);
        assert!(choose(RowId::UsageIconStyle, 1, &mut settings));
        assert_eq!(settings.usage_icon_style, UsageIconStyle::Number);
        assert!(!choose(RowId::UsageIconStyle, 9, &mut settings), "없는 번호");
        assert!(!choose(RowId::Claude, 0, &mut settings), "고르기 항목이 아님");
    }

    #[test]
    fn values_outside_the_list_are_shown_as_they_are() {
        let settings = Settings { refresh_minutes: 7, file_tray_clear_hours: 36, ..Settings::default() };
        let (options, index) = choice(RowId::RefreshMinutes, &settings).unwrap();
        assert_eq!(options, ["1분", "3분", "5분", "7분", "10분", "15분"]);
        assert_eq!(index, 3);
        let mut changed = settings.clone();
        assert!(choose(RowId::RefreshMinutes, 4, &mut changed));
        assert_eq!(changed.refresh_minutes, 10, "넣은 값 뒤의 번호도 맞음");
        assert_eq!(choice(RowId::TrayClearHours, &settings).unwrap().0[4], "36시간");
    }

    #[test]
    fn dependent_rows_follow_their_parent() {
        let settings = Settings { island_enabled: false, alerts_enabled: false, ..Settings::default() };
        let items = page(Page::Island, &settings, &Environment::default());
        assert!(find(&items, RowId::Island).enabled, "아일랜드 켜기는 늘 바꿀 수 있음");
        assert!(!find(&page(Page::Files, &settings, &Environment::default()), RowId::Media).enabled);
        assert!(!find(&items, RowId::Hotkey).enabled);
        assert!(find(&page(Page::Clipboard, &settings, &Environment::default()), RowId::ClearClipboard).enabled, "기록 지우기는 꺼도 할 수 있음");
        let usage = page(Page::Usage, &settings, &Environment::default());
        assert!(!find(&usage, RowId::WarnPercent).enabled);
        assert!(find(&usage, RowId::WarnPercent).nested);

        let desktop_off = Settings { island_on_desktop: false, ..Settings::default() };
        let items = page(Page::Island, &desktop_off, &Environment::default());
        assert!(find(&items, RowId::Hotkey).enabled, "늘 맨 위여도 단축키로 펼침");
        assert!(!find(&items, RowId::RaiseSeconds).enabled, "늘 맨 위면 다시 내려갈 일이 없음");
        assert_eq!(find(&items, RowId::Hotkey).control, Control::Hotkey(Hotkey::DEFAULT));
    }

    #[test]
    fn notices_follow_the_environment() {
        let settings = Settings::default();
        let blocked = Environment { autostart: true, autostart_blocked: true, ..Environment::default() };
        let items = page(Page::General, &settings, &blocked);
        assert!(items.iter().any(|item| matches!(item, Item::Notice(_))), "꺼져 있다는 안내");
        assert_eq!(find(&items, RowId::OpenStartupApps).control, Control::Button("열기"));
        assert_eq!(find(&items, RowId::Autostart).control, Control::Toggle(true));

        let elsewhere = page(Page::General, &settings, &Environment { autostart: true, autostart_elsewhere: true, ..Environment::default() });
        assert!(elsewhere.iter().any(|item| matches!(item, Item::Notice(text) if text.contains("다른 위치"))));

        let quiet = page(Page::General, &settings, &Environment::default());
        assert!(!quiet.iter().any(|item| matches!(item, Item::Notice(_))));
        assert_eq!(find(&quiet, RowId::Version).control, Control::Value("개발 빌드".to_owned()));

        let hotkey = page(Page::Island, &settings, &Environment { hotkey_failed: true, ..Environment::default() });
        assert!(hotkey.iter().any(|item| matches!(item, Item::Notice(text) if text.contains("단축키"))));
    }
}

#[test]
fn summary_slots_swap_and_hotzone_gates_alerts() {
    let mut s = Settings::default();
    assert!(choose(RowId::Summary(0), 3, &mut s));
    assert_eq!(s.island_slots, [3, 2, 1, 0]);
    assert!(!choose(RowId::Summary(4), 1, &mut s));
    assert!(is_enabled(RowId::IslandChanges, &s));
    assert!(!is_enabled(RowId::IslandChanges, &Settings { island_alerts: false, ..s.clone() }));
    assert!(!is_enabled(RowId::IslandChanges, &Settings { island_on_desktop: false, ..s.clone() }), "늘 맨 위면 나올 일이 없음");
    set_toggle(RowId::Hotzone, false, &mut s);
    assert!(!is_enabled(RowId::IslandAlerts, &s));
    assert!(!is_enabled(RowId::IslandChanges, &s));
    assert!(!is_enabled(RowId::Preview, &s));
    assert!(is_enabled(RowId::Hotkey, &s));
}
