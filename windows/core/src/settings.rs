//! 앱 설정. 바꾸면 바로 `%APPDATA%\Mactatus\settings.json`에 저장한다.
//! 파일 모양은 C#판(System.Text.Json, camelCase, 모양 이름은 camelCase 문자열)과 같아서 그 파일을 그대로 읽는다.

use std::path::{Path, PathBuf};

use crate::hotkey::Hotkey;
use crate::i18n::Lang;
use crate::json::Json;
use crate::t;
use crate::usage::{LimitPeriod, ProviderId};
use crate::usage::alerts::AlertSettings;

/// 사용량 알림 영역 아이콘 모양.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageIconStyle {
    /// 원형 게이지(가장 빠듯한 한도만큼 채움)
    Gauge,
    /// 퍼센트 숫자
    Number,
}

/// 시스템 리소스 알림 영역 아이콘 모양.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemIconStyle {
    /// CPU 그래프
    Graph,
    /// CPU 퍼센트 숫자
    Number,
    /// 칩 모양 아이콘만
    Icon,
}

const USAGE_ICON_STYLES: [(UsageIconStyle, &str); 2] = [(UsageIconStyle::Gauge, "gauge"), (UsageIconStyle::Number, "number")];
const SYSTEM_ICON_STYLES: [(SystemIconStyle, &str); 3] =
    [(SystemIconStyle::Graph, "graph"), (SystemIconStyle::Number, "number"), (SystemIconStyle::Icon, "icon")];

/// 저장되는 값(macOS 버전과 같은 기본값).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 화면 언어. `None`이면 Windows 표시 언어를 따른다
    pub language: Option<Lang>,
    /// 사용량 조회 주기(분)
    pub refresh_minutes: i32,
    pub alerts_enabled: bool,
    pub warn_percent: i32,
    pub critical_percent: i32,
    pub reset_alerts_enabled: bool,
    pub claude_enabled: bool,
    pub codex_enabled: bool,
    pub gemini_enabled: bool,
    /// Claude 토큰이 만료됐을 때 `claude -p /usage`로 다시 읽어도 되는지
    pub claude_cli_refresh: bool,
    pub usage_icon_style: UsageIconStyle,
    /// 시스템 리소스 아이콘을 알림 영역에 보일지
    pub system_icon_enabled: bool,
    pub system_icon_style: SystemIconStyle,
    /// 펼침에 보여줄 CPU 상위 프로그램 수(0이면 숨김)
    pub process_count: i32,
    /// AI 사용량 아이콘을 알림 영역에 보일지(아일랜드에 띄울 수 없는 한도 알림도 이 아이콘으로 보낸다)
    pub usage_icon_enabled: bool,
    /// 화면 위쪽 가운데의 다이나믹 아일랜드를 띄울지
    pub island_enabled: bool,
    /// 마우스를 올리면 펼칠지(끄면 눌러야 펼친다)
    pub island_hover_expand: bool,
    pub island_hotzone: bool,
    pub island_preview: bool,
    /// 알림이 오면 저절로 앞으로 나올지
    pub island_alerts: bool,
    /// 요약의 내용이 바뀌면(새 곡·다운로드 시작) 잠깐 앞으로 나올지
    pub island_changes: bool,
    pub island_slots: [i32; 4],
    /// 서비스별 요약 기준(자동, 5시간, 주간). 요약 순서와 독립적으로 보존한다.
    pub island_periods: [i32; 3],
    pub island_theme: i32,
    pub island_background: i32,
    pub island_accent: i32,
    pub island_opacity: i32,
    pub clipboard_grid: bool,
    pub island_rings: bool,
    pub island_colors: bool,
    /// 전체 화면 앱(게임·동영상·발표)이 앞에 있으면 숨길지
    pub island_hide_in_full_screen: bool,
    /// 바탕화면 높이에 둘지(다른 창에 가려진다). 끄면 늘 맨 위
    pub island_on_desktop: bool,
    /// 바탕화면 높이의 아일랜드를 잠깐 맨 위로 올리는 단축키
    pub island_hotkey: Hotkey,
    /// 휠로 부른 요약이 마지막으로 쓴 때부터 이만큼 지나면 다른 창 뒤로 돌아간다(초)
    pub island_raise_seconds: i32,
    /// 다른 앱의 Windows 알림도 아일랜드에 보일지
    pub notifications_enabled: bool,
    /// Windows 방해 금지·배너 끄기 상태에서도 아일랜드에 알림을 띄울지(패키지 신원이 없으면 2초 폴백)
    pub notifications_quiet_mode: bool,
    pub media_enabled: bool,
    pub downloads_enabled: bool,
    pub file_tray_enabled: bool,
    /// 파일 트레이에 원본 대신 복사본을 담을지
    pub file_tray_keeps_copies: bool,
    /// 담은 지 이 시간이 지나면 트레이에서 뺀다(0이면 안 뺌)
    pub file_tray_clear_hours: i32,
    pub screenshots_enabled: bool,
    pub clipboard_enabled: bool,
    /// 고정하지 않은 클립보드 기록을 몇 개까지 남길지
    pub clipboard_limit: i32,
    pub bluetooth_enabled: bool,
    /// 상태 팝업: 충전·에너지 절약·Caps Lock
    pub status_enabled: bool,
    /// 상태 팝업에 볼륨 바뀜도 보일지(Windows 기본 볼륨 창도 함께 뜨므로 기본은 끔)
    pub status_volume: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            language: None,
            refresh_minutes: 3,
            alerts_enabled: true,
            warn_percent: 80,
            critical_percent: 95,
            reset_alerts_enabled: false,
            claude_enabled: true,
            codex_enabled: true,
            gemini_enabled: true,
            claude_cli_refresh: true,
            usage_icon_style: UsageIconStyle::Gauge,
            system_icon_enabled: true,
            system_icon_style: SystemIconStyle::Graph,
            process_count: 5,
            usage_icon_enabled: true,
            island_enabled: true,
            island_hover_expand: true,
            island_hotzone: true,
            island_preview: true,
            island_alerts: true,
            island_changes: true,
            island_slots: [1, 2, 3, 0],
            island_periods: [0; 3],
            island_theme: 0,
            island_background: 0x182639,
            island_accent: 0x78CEFF,
            island_opacity: 85,
            clipboard_grid: true,
            island_rings: false,
            island_colors: true,
            island_hide_in_full_screen: true,
            island_on_desktop: true,
            island_hotkey: Hotkey::DEFAULT,
            island_raise_seconds: 5,
            notifications_enabled: true,
            notifications_quiet_mode: false,
            media_enabled: true,
            downloads_enabled: true,
            file_tray_enabled: true,
            file_tray_keeps_copies: false,
            file_tray_clear_hours: 24,
            screenshots_enabled: true,
            clipboard_enabled: true,
            clipboard_limit: 50,
            bluetooth_enabled: true,
            status_enabled: true,
            status_volume: false,
        }
    }
}

/// 설정 값 하나를 JSON과 오가는 방법. 파일에 쓰는 이름과 순서를 한 곳에 둔다.
enum Field {
    Language,
    Int(fn(&mut Settings) -> &mut i32),
    Bool(fn(&mut Settings) -> &mut bool),
    UsageStyle,
    SystemStyle,
    Hotkey(fn(&mut Settings) -> &mut Hotkey),
}

const FIELDS: [(&str, Field); 52] = [
    ("language", Field::Language),
    ("refreshMinutes", Field::Int(|s| &mut s.refresh_minutes)),
    ("alertsEnabled", Field::Bool(|s| &mut s.alerts_enabled)),
    ("warnPercent", Field::Int(|s| &mut s.warn_percent)),
    ("criticalPercent", Field::Int(|s| &mut s.critical_percent)),
    ("resetAlertsEnabled", Field::Bool(|s| &mut s.reset_alerts_enabled)),
    ("claudeEnabled", Field::Bool(|s| &mut s.claude_enabled)),
    ("codexEnabled", Field::Bool(|s| &mut s.codex_enabled)),
    ("geminiEnabled", Field::Bool(|s| &mut s.gemini_enabled)),
    ("claudeCliRefresh", Field::Bool(|s| &mut s.claude_cli_refresh)),
    ("usageIconStyle", Field::UsageStyle),
    ("systemIconEnabled", Field::Bool(|s| &mut s.system_icon_enabled)),
    ("systemIconStyle", Field::SystemStyle),
    ("processCount", Field::Int(|s| &mut s.process_count)),
    ("usageIconEnabled", Field::Bool(|s| &mut s.usage_icon_enabled)),
    ("islandEnabled", Field::Bool(|s| &mut s.island_enabled)),
    ("islandHotzone", Field::Bool(|s| &mut s.island_hotzone)),
    ("islandPreview", Field::Bool(|s| &mut s.island_preview)),
    ("islandAlerts", Field::Bool(|s| &mut s.island_alerts)),
    ("islandChanges", Field::Bool(|s| &mut s.island_changes)),
    ("islandTheme", Field::Int(|s| &mut s.island_theme)),
    ("islandBackground", Field::Int(|s| &mut s.island_background)),
    ("islandAccent", Field::Int(|s| &mut s.island_accent)),
    ("islandOpacity", Field::Int(|s| &mut s.island_opacity)),
    ("clipboardGrid", Field::Bool(|s| &mut s.clipboard_grid)),
    ("islandRings", Field::Bool(|s| &mut s.island_rings)),
    ("islandColors", Field::Bool(|s| &mut s.island_colors)),
    ("islandClaudePeriod", Field::Int(|s| &mut s.island_periods[0])),
    ("islandCodexPeriod", Field::Int(|s| &mut s.island_periods[1])),
    ("islandAntigravityPeriod", Field::Int(|s| &mut s.island_periods[2])),
    ("islandSlot1", Field::Int(|s| &mut s.island_slots[0])),
    ("islandSlot2", Field::Int(|s| &mut s.island_slots[1])),
    ("islandSlot3", Field::Int(|s| &mut s.island_slots[2])),
    ("islandSlot4", Field::Int(|s| &mut s.island_slots[3])),
    ("islandHoverExpand", Field::Bool(|s| &mut s.island_hover_expand)),
    ("islandHideInFullScreen", Field::Bool(|s| &mut s.island_hide_in_full_screen)),
    ("islandOnDesktop", Field::Bool(|s| &mut s.island_on_desktop)),
    ("islandHotkey", Field::Hotkey(|s| &mut s.island_hotkey)),
    ("islandRaiseSeconds", Field::Int(|s| &mut s.island_raise_seconds)),
    ("notificationsEnabled", Field::Bool(|s| &mut s.notifications_enabled)),
    ("notificationsQuietMode", Field::Bool(|s| &mut s.notifications_quiet_mode)),
    ("mediaEnabled", Field::Bool(|s| &mut s.media_enabled)),
    ("downloadsEnabled", Field::Bool(|s| &mut s.downloads_enabled)),
    ("fileTrayEnabled", Field::Bool(|s| &mut s.file_tray_enabled)),
    ("fileTrayKeepsCopies", Field::Bool(|s| &mut s.file_tray_keeps_copies)),
    ("fileTrayClearHours", Field::Int(|s| &mut s.file_tray_clear_hours)),
    ("screenshotsEnabled", Field::Bool(|s| &mut s.screenshots_enabled)),
    ("clipboardEnabled", Field::Bool(|s| &mut s.clipboard_enabled)),
    ("clipboardLimit", Field::Int(|s| &mut s.clipboard_limit)),
    ("bluetoothEnabled", Field::Bool(|s| &mut s.bluetooth_enabled)),
    ("statusEnabled", Field::Bool(|s| &mut s.status_enabled)),
    ("statusVolume", Field::Bool(|s| &mut s.status_volume)),
];

/// 화면 언어를 정하지 않고 Windows 표시 언어를 따른다는 값.
const SYSTEM_LANGUAGE: &str = "system";

/// 모양 값: 이름(대소문자 무시) 또는 번호. 번호가 범위를 벗어나면 `Some(None)`(기본값으로 바로잡는다).
fn style_index(value: &Json, names: &[&str]) -> Option<Option<usize>> {
    match value {
        Json::String(text) => names.iter().position(|name| name.eq_ignore_ascii_case(text)).map(Some),
        Json::Int(number) => Some(usize::try_from(*number).ok().filter(|index| *index < names.len())),
        _ => None,
    }
}

impl Settings {
    pub fn summary_period(&self, provider: ProviderId) -> Option<LimitPeriod> {
        match self.island_periods[provider.index()] {
            1 => Some(LimitPeriod::FiveHours),
            2 => Some(LimitPeriod::Weekly),
            _ => None,
        }
    }

    /// 범위를 벗어난 값(손으로 고친 파일 등)을 바로잡는다.
    pub fn normalized(mut self) -> Settings {
        self.refresh_minutes = self.refresh_minutes.clamp(1, 60);
        self.warn_percent = self.warn_percent.clamp(50, 95);
        self.critical_percent = self.critical_percent.clamp(60, 100);
        // 경고 기준이 심각 기준보다 높으면(또는 같으면) 경고가 먼저 오지 않는다.
        if self.warn_percent >= self.critical_percent {
            self.warn_percent = self.critical_percent - 1;
        }
        self.process_count = self.process_count.clamp(0, 10);
        self.file_tray_clear_hours = self.file_tray_clear_hours.clamp(0, 24 * 7);
        self.clipboard_limit = self.clipboard_limit.clamp(10, 200);
        if !(0..THEMES.len() as i32).contains(&self.island_theme) { self.island_theme = 0; }
        self.island_background &= 0xffffff;
        self.island_accent &= 0xffffff;
        self.island_opacity = self.island_opacity.clamp(20, 100);
        for period in &mut self.island_periods {
            if !(0..=2).contains(period) { *period = 0; }
        }
        for i in 0..4 {
            let id = self.island_slots[i];
            if !(1..SUMMARY_COUNT as i32).contains(&id) || self.island_slots[..i].contains(&id) {
                self.island_slots[i] = 0;
            }
        }
        if self.island_slots == [0; 4] {
            self.island_slots[0] = 1;
        }
        self.island_raise_seconds = self.island_raise_seconds.clamp(2, 60);
        if !self.island_hotkey.is_valid() {
            self.island_hotkey = Hotkey::DEFAULT;
        }
        self
    }

    pub fn is_enabled(&self, id: ProviderId) -> bool {
        match id {
            ProviderId::Claude => self.claude_enabled,
            ProviderId::Codex => self.codex_enabled,
            ProviderId::Gemini => self.gemini_enabled,
        }
    }

    pub fn alerts(&self) -> AlertSettings {
        AlertSettings {
            enabled: self.alerts_enabled,
            warn_percent: self.warn_percent,
            critical_percent: self.critical_percent,
            reset_alerts: self.reset_alerts_enabled,
        }
    }

    /// 설정 파일. 빠진 값은 기본값, 모르는 키는 무시한다. 깨졌거나 값의 형식이 틀리면 `None`(파일 전체를 기본값으로).
    pub fn from_json(data: &[u8]) -> Option<Settings> {
        let root = Json::parse(data)?;
        if root.is_null() {
            return Some(Settings::default());
        }
        if !root.is_object() {
            return None;
        }
        let mut settings = Settings::default();
        for (name, field) in &FIELDS {
            let Some(value) = root.get(name) else { continue };
            match field {
                // 모르는 언어는 Windows를 따른다(파일 전체를 버리지 않는다)
                Field::Language => settings.language = value.str().and_then(Lang::from_key),
                Field::Int(slot) => *slot(&mut settings) = value.i64().filter(|_| matches!(value, Json::Int(_))).and_then(|n| i32::try_from(n).ok())?,
                Field::Bool(slot) => *slot(&mut settings) = value.bool()?,
                Field::UsageStyle => {
                    settings.usage_icon_style = style_index(value, &USAGE_ICON_STYLES.map(|(_, name)| name))?
                        .map_or(UsageIconStyle::Gauge, |index| USAGE_ICON_STYLES[index].0);
                }
                Field::SystemStyle => {
                    settings.system_icon_style = style_index(value, &SYSTEM_ICON_STYLES.map(|(_, name)| name))?
                        .map_or(SystemIconStyle::Graph, |index| SYSTEM_ICON_STYLES[index].0);
                }
                // 못 읽는 단축키는 기본값(파일 전체를 버리지 않는다)
                Field::Hotkey(slot) => *slot(&mut settings) = value.str().and_then(Hotkey::parse).unwrap_or(Hotkey::DEFAULT),
            }
        }
        Some(settings.normalized())
    }

    /// 두 칸 들여쓴 JSON(C#판과 같은 이름·순서).
    pub fn to_json(&self) -> String {
        let mut copy = self.clone();
        let members = FIELDS.iter().map(|(name, field)| {
            let value = match field {
                Field::Language => Json::from(self.language.map_or(SYSTEM_LANGUAGE, Lang::key)),
                Field::Int(slot) => Json::from(*slot(&mut copy)),
                Field::Bool(slot) => Json::from(*slot(&mut copy)),
                Field::UsageStyle => Json::from(USAGE_ICON_STYLES.iter().find(|(style, _)| *style == self.usage_icon_style).map_or("gauge", |(_, name)| *name)),
                Field::SystemStyle => Json::from(SYSTEM_ICON_STYLES.iter().find(|(style, _)| *style == self.system_icon_style).map_or("graph", |(_, name)| *name)),
                Field::Hotkey(slot) => Json::from(slot(&mut copy).to_string().as_str()),
            };
            (*name, value)
        });
        Json::object(members.collect::<Vec<_>>()).to_pretty()
    }
}

/// 설정과 그 파일. UI 스레드에서만 읽고 쓴다.
pub struct SettingsFile {
    path: Option<PathBuf>,
    data: Settings,
    /// 설정 파일이 아직 없음
    first_run: bool,
}

impl SettingsFile {
    /// 기본 위치(`%APPDATA%\Mactatus\settings.json`).
    pub fn load_default() -> SettingsFile {
        SettingsFile::load(&crate::paths::mactatus_data().join("settings.json"))
    }

    /// 파일이 없거나 깨졌으면 기본값으로 시작한다(바꾸면 그 파일에 새로 쓴다).
    pub fn load(path: &Path) -> SettingsFile {
        let data = match crate::paths::read_file(path) {
            Some(bytes) => Settings::from_json(&bytes).unwrap_or_else(|| {
                crate::log::error("settings", "설정 파일을 읽지 못해 기본값을 써요.");
                Settings::default()
            }),
            None => Settings::default(),
        };
        SettingsFile { path: Some(path.to_owned()), data, first_run: !path.exists() }
    }

    /// 저장하지 않는 설정(스냅숏 모드용).
    pub fn in_memory() -> SettingsFile {
        SettingsFile { path: None, data: Settings::default(), first_run: false }
    }

    pub fn get(&self) -> &Settings {
        &self.data
    }

    /// 처음 켰는지(설정 파일이 아직 없음). 파일이 있는데 깨졌거나 못 읽은 것은 처음이 아니다.
    pub fn is_first_run(&self) -> bool {
        self.first_run
    }

    /// 사용 안내를 닫음: 다음부터 처음 켠 것으로 보지 않게 지금 설정을 저장한다.
    pub fn finish_first_run(&mut self) {
        if self.first_run {
            self.save();
        }
    }

    /// 바꾸고(범위 안으로 바로잡은 뒤) 저장한다. 값이 바뀌었으면 이전 설정을 돌려준다.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> Option<Settings> {
        let mut next = self.data.clone();
        change(&mut next);
        let next = next.normalized();
        if next == self.data {
            return None;
        }
        let previous = std::mem::replace(&mut self.data, next);
        self.save();
        Some(previous)
    }

    fn save(&mut self) {
        self.first_run = false;
        let Some(path) = &self.path else { return };
        if let Err(error) = crate::paths::write_atomic(path, self.data.to_json().as_bytes()) {
            crate::log::error("settings", &format!("설정을 저장하지 못했어요: {:?}", error.kind()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_folder(test: impl FnOnce(PathBuf)) {
        let folder = crate::testing::temp_dir("settings");
        test(folder.join("settings.json"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn defaults_without_file() {
        with_folder(|path| {
            let file = SettingsFile::load(&path);
            let settings = file.get();
            assert_eq!(settings.refresh_minutes, 3);
            assert!(settings.alerts_enabled, "한도 알림");
            assert_eq!(settings.warn_percent, 80);
            assert_eq!(settings.critical_percent, 95);
            assert!(!settings.reset_alerts_enabled, "리셋 알림은 꺼짐");
            assert!(settings.claude_enabled && settings.codex_enabled && settings.gemini_enabled, "서비스");
            assert!(settings.claude_cli_refresh, "claude 다시 읽기");
            assert_eq!(settings.usage_icon_style, UsageIconStyle::Gauge);
            assert!(settings.system_icon_enabled, "시스템 아이콘");
            assert_eq!(settings.system_icon_style, SystemIconStyle::Graph);
            assert_eq!(settings.process_count, 5);
            assert!(settings.island_on_desktop, "아일랜드는 바탕화면 높이");
            assert_eq!(settings.island_hotkey.to_string(), "Ctrl+Alt+I");
            assert_eq!(settings.island_raise_seconds, 5);
            assert!(settings.notifications_enabled, "Windows 알림 보이기");
            assert!(!path.exists(), "바꾸기 전에는 파일을 만들지 않음");
        });
    }

    #[test]
    fn first_run_ends_when_the_file_is_written() {
        with_folder(|path| {
            // 안내를 닫지 않고 끝내면 다음에도 처음으로 본다
            assert!(SettingsFile::load(&path).is_first_run());
            let mut file = SettingsFile::load(&path);
            assert!(file.is_first_run());
            file.finish_first_run();
            assert!(!file.is_first_run());
            let reloaded = SettingsFile::load(&path);
            assert!(!reloaded.is_first_run());
            assert_eq!(reloaded.get(), &Settings::default(), "기본값 그대로 저장");
        });
        with_folder(|path| {
            let mut file = SettingsFile::load(&path);
            assert!(file.update(|s| s.refresh_minutes = 10).is_some());
            assert!(!file.is_first_run(), "설정을 바꿔도 처음이 끝남");
        });
        with_folder(|path| {
            std::fs::write(&path, "{ 깨진 파일").unwrap();
            let mut file = SettingsFile::load(&path);
            assert!(!file.is_first_run(), "깨진 파일은 처음이 아님");
            file.finish_first_run();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ 깨진 파일", "안내 때문에 덮어쓰지 않음");
        });
    }

    #[test]
    fn changes_are_saved_and_reloaded() {
        with_folder(|path| {
            let mut file = SettingsFile::load(&path);
            assert!(file.update(|s| s.refresh_minutes = 10).is_some());
            assert!(file.update(|s| s.codex_enabled = false).is_some());
            assert!(file.update(|s| s.usage_icon_style = UsageIconStyle::Number).is_some());
            assert!(file.update(|s| s.system_icon_style = SystemIconStyle::Icon).is_some());
            assert!(file.update(|s| s.process_count = 0).is_some());
            assert!(file.update(|s| s.process_count = 0).is_none(), "같은 값은 다시 알리지 않음");
            assert!(file.update(|s| s.island_hotkey = Hotkey::parse("Win+Shift+F9").unwrap()).is_some());
            assert!(path.exists(), "저장됨");
            assert!(!path.with_extension("json.tmp").exists(), "임시 파일은 남지 않음");
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains("\"usageIconStyle\": \"number\""), "읽기 쉬운 이름으로 저장: {text}");

            let reloaded = SettingsFile::load(&path);
            let settings = reloaded.get();
            assert_eq!(settings.refresh_minutes, 10);
            assert!(!settings.codex_enabled && !settings.is_enabled(ProviderId::Codex), "Codex 꺼짐");
            assert!(settings.is_enabled(ProviderId::Claude), "Claude 켜짐");
            assert_eq!(settings.usage_icon_style, UsageIconStyle::Number);
            assert_eq!(settings.system_icon_style, SystemIconStyle::Icon);
            assert_eq!(settings.process_count, 0);
            assert_eq!(settings.island_hotkey.to_string(), "Shift+Win+F9", "단축키");
            assert_eq!(settings.alerts(), AlertSettings { enabled: true, warn_percent: 80, critical_percent: 95, reset_alerts: false });
        });
    }

    #[test]
    fn the_language_follows_windows_until_it_is_chosen() {
        with_folder(|path| {
            let mut file = SettingsFile::load(&path);
            assert_eq!(file.get().language, None);
            for lang in Lang::ALL {
                assert!(file.update(|s| s.language = Some(lang)).is_some());
                assert_eq!(SettingsFile::load(&path).get().language, Some(lang));
            }
            assert!(std::fs::read_to_string(&path).unwrap().contains("\"language\": \"zh-Hans\""));
            file.update(|s| s.language = None);
            assert!(std::fs::read_to_string(&path).unwrap().contains("\"language\": \"system\""));
            assert_eq!(SettingsFile::load(&path).get().language, None);
            // 나중 버전이 쓴 언어처럼 모르는 값이어도 다른 설정은 살린다
            std::fs::write(&path, r#"{"language": "fr", "refreshMinutes": 15}"#).unwrap();
            assert_eq!((SettingsFile::load(&path).get().language, SettingsFile::load(&path).get().refresh_minutes), (None, 15));
        });
    }

    #[test]
    fn out_of_range_values_are_fixed() {
        with_folder(|path| {
            std::fs::write(
                &path,
                r#"{"refreshMinutes": 0, "warnPercent": 200, "criticalPercent": 10, "processCount": -3,
                 "usageIconStyle": 7, "systemIconStyle": "number", "unknownSetting": true,
                 "islandHotkey": "Ctrl+Sparkle", "islandRaiseSeconds": 0}"#,
            )
            .unwrap();
            let mut file = SettingsFile::load(&path);
            let settings = file.get();
            assert_eq!(settings.refresh_minutes, 1);
            assert_eq!(settings.warn_percent, 59, "경고 기준(95)이 심각 기준(60)보다 높으면 낮춘다");
            assert_eq!(settings.critical_percent, 60);
            assert_eq!(settings.process_count, 0);
            assert_eq!(settings.usage_icon_style, UsageIconStyle::Gauge, "없는 모양 번호는 기본값");
            assert_eq!(settings.system_icon_style, SystemIconStyle::Number);
            assert!(settings.claude_enabled, "빠진 값은 기본값");
            assert_eq!(settings.island_hotkey, Hotkey::DEFAULT, "못 읽는 단축키는 기본값");
            assert_eq!(settings.island_raise_seconds, 2);

            file.update(|s| s.warn_percent = 5);
            assert_eq!(file.get().warn_percent, 50, "설정 화면 밖의 값도 범위 안으로");
        });
    }

    #[test]
    fn broken_file_falls_back_to_defaults() {
        with_folder(|path| {
            std::fs::write(&path, "{ not json").unwrap();
            assert_eq!(SettingsFile::load(&path).get().refresh_minutes, 3);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json", "바꾸기 전에는 그대로 둠");

            std::fs::write(&path, r#"{"usageIconStyle": "sparkle", "refreshMinutes": 15}"#).unwrap();
            assert_eq!(SettingsFile::load(&path).get().refresh_minutes, 3, "모르는 모양 이름이 있으면 파일 전체를 기본값으로");
            std::fs::write(&path, r#"{"refreshMinutes": "15"}"#).unwrap();
            assert_eq!(SettingsFile::load(&path).get().refresh_minutes, 3, "형식이 틀린 값");
        });
    }

    #[test]
    fn reads_the_csharp_file() {
        // C#판(System.Text.Json, WriteIndented, camelCase)이 쓴 모양
        let csharp = "{\n  \"refreshMinutes\": 5,\n  \"alertsEnabled\": true,\n  \"usageIconStyle\": \"Number\",\n  \"systemIconStyle\": \"icon\",\n  \"islandHoverExpand\": false,\n  \"clipboardLimit\": 120\n}";
        let settings = Settings::from_json(csharp.as_bytes()).unwrap();
        assert_eq!(settings.refresh_minutes, 5);
        assert_eq!(settings.usage_icon_style, UsageIconStyle::Number, "대소문자 무시");
        assert_eq!(settings.system_icon_style, SystemIconStyle::Icon);
        assert!(!settings.island_hover_expand);
        assert_eq!(settings.clipboard_limit, 120);
        assert_eq!(Settings::from_json(settings.to_json().as_bytes()), Some(settings), "쓴 것을 다시 읽음");
    }
}

/// 요약에 넣을 수 있는 항목 수(0번은 없음).
pub const SUMMARY_COUNT: usize = 14;

/// 요약 항목의 이름. 번호는 설정 파일에 저장하는 번호다.
pub fn summary_label(id: usize) -> &'static str {
    match id {
        1 => "CPU",
        2 => "RAM",
        3 => "GPU",
        4 => "Claude",
        5 => "Codex",
        6 => "Antigravity",
        7 => t!("배터리"),
        8 => t!("시계"),
        9 => t!("날짜"),
        10 => "VRAM",
        11 => t!("디스크"),
        12 => t!("네트워크"),
        13 => t!("음악"),
        _ => t!("없음"),
    }
}

pub fn summary_needs_metrics(slots: [i32; 4]) -> bool {
    slots.iter().any(|id| matches!(id, 1..=3 | 7 | 10..=12))
}

#[test]
fn calendar_slots_roundtrip_without_sampling() {
    let s = Settings { island_slots: [9, 8, 0, 0], ..Settings::default() };
    assert_eq!(Settings::from_json(s.to_json().as_bytes()).unwrap().island_slots, s.island_slots);
    assert!(!summary_needs_metrics(s.island_slots));
    assert!(!summary_needs_metrics([4, 5, 6, 8]));
    for id in [1, 2, 3, 7] {
        assert!(summary_needs_metrics([8, id, 9, 0]));
    }
}

#[test]
fn extended_summary_slots_round_trip() {
    let s = Settings { island_slots: [10, 11, 12, 13], ..Settings::default() };
    assert_eq!(Settings::from_json(s.to_json().as_bytes()).unwrap().island_slots, s.island_slots);
    for id in 10..=13 { assert_eq!(summary_needs_metrics([id, 0, 0, 0]), id != 13); }
}

#[test]
fn summary_settings_migrate_and_round_trip() {
    let mut settings = Settings::from_json(b"{}").unwrap();
    assert_eq!(settings.island_slots, [1, 2, 3, 0]);
    assert!(settings.island_changes, "예전 설정 파일에는 없는 값");
    settings.island_slots = [4, 3, 3, -9];
    settings.island_hotzone = false;
    settings.island_changes = false;
    let saved = Settings::from_json(settings.to_json().as_bytes()).unwrap();
    assert_eq!(saved.island_slots, [4, 3, 0, 0]);
    assert!(!saved.island_hotzone && !saved.island_changes);
}

pub const THEMES: [&str; 6] = ["Classic Black", "Liquid Glass", "Frosted Glass", "AMOLED", "Light", "Custom"];

#[test]
fn appearance_roundtrip() {
    let s = Settings { island_theme: 5, island_background: 0xabcdef, island_accent: 0x113355, island_opacity: 3, clipboard_grid: false, notifications_quiet_mode: true, ..Settings::default() };
    let decoded = Settings::from_json(s.to_json().as_bytes()).unwrap();
    assert_eq!(decoded, s.normalized());
    assert_eq!(decoded.island_opacity, 20);
    assert!(decoded.notifications_quiet_mode);
}
