//! `mactatus.exe --snapshot 폴더 [--lang ko|en|ja|zh-Hans]`: 한 번 조회·측정한 뒤 결과 요약(summary.txt),
//! 알림 영역 아이콘 모음(tray-light.png · tray-dark.png), 다이나믹 아일랜드(island-*-light.png · island-*-dark.png:
//! 미니 · 일시 알림 · 탭마다 · 사용 안내 · 버튼 이름 풍선 · 지우기 확인)를 200% 배율로 저장하고 끝낸다.
//! 알림 영역·아일랜드를 열지 않고 확인할 때 쓴다. 요약 형식을 유지해서 전에 만든 스냅숏과 나란히 비교할 수 있게 한다.
//! 아일랜드는 늘 검정이라 라이트·다크는 뒤에 깔린 바탕색만 다르다.
//! 요약에는 토큰·이메일·IP 주소를 넣지 않는다. 요약은 늘 한국어로 적고, 앱에서 가져온 글자만 고른 언어로 나온다.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;

use mactatus_core::fmt::{fixed, round_away};
use mactatus_core::i18n::Lang;
use mactatus_core::metrics::{CoreGroup, MetricsHistory, SystemSnapshot, format};
use mactatus_core::settings::{Settings, SettingsFile, SystemIconStyle, UsageIconStyle};
use mactatus_core::t;
use mactatus_core::time::{self, Civil};
use mactatus_core::usage::claude::ZoneLookup;
use mactatus_core::usage::store::UsageStore;
use mactatus_core::usage::{ProviderId, TitlePart, format as usage_format};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};

use crate::gfx::Gfx;
use crate::island::{self, Flash, IslandData, Still, Tab, Target};
use crate::modules::Modules;
use crate::theme::Look;
use crate::tray_icons::IconPainter;
use crate::usage::Fetchers;
use crate::win::{registry_dword, registry_string};
use crate::zones::Zones;

/// 성공하면 true. `lang`이 없으면 설정에서 고른 언어로 그린다.
pub fn run(folder: &Path, lang: Option<Lang>) -> bool {
    if std::fs::create_dir_all(folder).is_err() {
        mactatus_core::log::error("snapshot", "폴더를 만들지 못했어요.");
        return false;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
    }
    let mut settings = SettingsFile::load_default().get().clone();
    settings.language = lang.or(settings.language);
    crate::language::apply(&settings);

    // 사용량 조회(직접 새로 고침처럼 기다리는 간격을 무시한다)는 작업 스레드에서, 그동안 여기서 측정한다
    let mut usage = UsageStore::default();
    let interval = i64::from(settings.refresh_minutes.max(1)) * time::MINUTE;
    let targets = usage.begin_refresh(time::now_ms(), interval, true, |id| settings.is_enabled(id));
    let fetchers = Fetchers::new();
    let (sender, results) = mpsc::channel();
    for id in targets {
        let sender = sender.clone();
        fetchers.start(id, settings.claude_cli_refresh, move |id, result| {
            let _ = sender.send((id, result));
        });
    }
    drop(sender);

    let process_limit = settings.process_count.clamp(0, 10) as usize;
    let (latest, history) = crate::metrics::sample_rounds(process_limit, 4);
    // 조회가 모두 끝날 때까지(조회마다 시간 제한이 있다)
    for (id, result) in results {
        usage.finish(id, result, time::now_ms());
    }

    let mut ok = true;
    let summary = summary(&usage, &settings, latest.as_ref(), &history);
    // 메모장 등에서 한글이 깨지지 않게 BOM을 붙인다
    if std::fs::write(folder.join("summary.txt"), [b"\xEF\xBB\xBF".as_slice(), summary.as_bytes()].concat()).is_err() {
        mactatus_core::log::error("snapshot", "summary.txt를 쓰지 못했어요.");
        ok = false;
    }
    match Gfx::new() {
        Ok(gfx) => {
            for (name, look, light) in [("light", Look::LIGHT, true), ("dark", Look::DARK, false)] {
                if !save_tray_icons(&gfx, &folder.join(format!("tray-{name}.png")), &look, light) {
                    mactatus_core::log::error("snapshot", "알림 영역 아이콘을 저장하지 못했어요.");
                    ok = false;
                }
            }
            if !save_island(&gfx, folder, &usage, &settings, latest.as_ref(), &history) {
                mactatus_core::log::error("snapshot", "아일랜드 화면을 저장하지 못했어요.");
                ok = false;
            }
            if !save_settings(&gfx, folder, &settings) {
                mactatus_core::log::error("snapshot", "설정 창을 저장하지 못했어요.");
                ok = false;
            }
        }
        Err(_) => {
            mactatus_core::log::error("snapshot", "그리기 도구(Direct2D)를 만들지 못했어요.");
            ok = false;
        }
    }
    ok
}

/// 알림 영역 아이콘 모음(32픽셀 = 200% 배율): 사용량 게이지 4단계 · 숫자, 시스템 그래프 · 숫자 · 아이콘.
fn save_tray_icons(gfx: &Gfx, path: &Path, look: &Look, light: bool) -> bool {
    const SIZE: i32 = 32;
    const GAP: i32 = 16;
    let wave: VecDeque<f64> = (0..30).map(|index| 0.45 + 0.35 * (f64::from(index) / 3.0).sin()).collect();
    let last = wave.back().copied();
    let mut painter = IconPainter::default();
    let mut icons = Vec::new();
    for (style, percent) in [
        (UsageIconStyle::Gauge, None),
        (UsageIconStyle::Gauge, Some(30.0)),
        (UsageIconStyle::Gauge, Some(75.0)),
        (UsageIconStyle::Gauge, Some(95.0)),
        (UsageIconStyle::Number, Some(42.0)),
        (UsageIconStyle::Number, Some(100.0)),
    ] {
        icons.push(painter.usage_pixels(gfx, style, percent, look, SIZE));
    }
    for (style, cpu) in [(SystemIconStyle::Graph, last), (SystemIconStyle::Number, Some(0.07)), (SystemIconStyle::Icon, None)] {
        icons.push(painter.system_pixels(gfx, style, cpu, &wave, look, SIZE));
    }
    let Some(icons) = icons.into_iter().collect::<Option<Vec<_>>>() else { return false };

    // 작업 표시줄 바탕색(Windows 11 기본값) 위에 놓는다
    let width = GAP + icons.len() as i32 * (SIZE + GAP);
    let height = SIZE + GAP * 2;
    let background: [u8; 4] = if light { [0xEE, 0xEE, 0xEE, 0xFF] } else { [0x1C, 0x1C, 0x1C, 0xFF] };
    let mut image = filled(background, width, height);
    for (index, icon) in icons.iter().enumerate() {
        blend(&mut image, width, icon, SIZE, SIZE, GAP + index as i32 * (SIZE + GAP), GAP);
    }
    crate::image::save_png(path, width as u32, height as u32, &image).is_ok()
}

/// 다이나믹 아일랜드 상태마다 라이트·다크 바탕 위에 그려 저장한다.
fn save_island(
    gfx: &Gfx,
    folder: &Path,
    usage: &UsageStore,
    settings: &Settings,
    snapshot: Option<&SystemSnapshot>,
    history: &MetricsHistory,
) -> bool {
    const SCALE: f32 = 2.0;
    let now = time::now_ms();
    let modules = Modules::new(HWND::default(), Arc::new(|_| {}));
    let data = IslandData { usage, settings, snapshot, history, modules: &modules, hotkey_failed: false, now };
    // 파일 탭은 예시 내용으로(실제 다운로드·클립보드는 읽지 않는다)
    let samples = Modules::sample(now);
    let files = IslandData { usage, settings, snapshot, history, modules: &samples, hotkey_failed: false, now };
    // 빈 상태: 서비스를 모두 끄고 결과도 없음
    let empty_usage = UsageStore::default();
    let empty_settings = Settings { claude_enabled: false, codex_enabled: false, gemini_enabled: false, ..settings.clone() };
    let empty = IslandData { usage: &empty_usage, settings: &empty_settings, snapshot, history, modules: &modules, hotkey_failed: false, now };
    let limit = format!("{} {}", ProviderId::Claude.display_name(), TitlePart::Hours(5));
    let flash = Flash::usage(true, t!("{name} 한도 {percent}%", name = limit, percent = 82));

    let list_settings = Settings { clipboard_grid: false, ..settings.clone() };
    let list_data = IslandData { usage, settings: &list_settings, snapshot, history, modules: &samples, hotkey_failed: false, now };
    let stills = [
        ("compact", &data, Still::Compact),
        ("flash", &data, Still::Flash(flash)),
        ("notification", &data, Still::Flash(Flash {
            icon: island::FlashIcon::Notice {
                id: 0, app_id: String::new(), logo: None, time: now, count: 1,
                body: t!("요약 화면과 알림 미리보기를 확인해 주세요. 화면 상단 중앙에서 휠을 내린 뒤 요약을 클릭하면 상세 화면이 열립니다.").into(),
            },
            title: t!("새 빌드를 확인할 수 있어요").into(), detail: Some("Mactatus".into()),
            level: None, tab: Some(Tab::Notifications), duration_ms: 5_000,
        })),
        ("usage", &data, Still::Expanded(Tab::Usage)),
        ("usage-empty", &empty, Still::Expanded(Tab::Usage)),
        ("system", &data, Still::Expanded(Tab::System)),
        ("downloads", &files, Still::Expanded(Tab::Downloads)),
        ("clipboard-list", &list_data, Still::Expanded(Tab::Clipboard)),
        ("tray", &files, Still::Expanded(Tab::FileTray)),
        ("clipboard", &files, Still::Expanded(Tab::Clipboard)),
        ("bluetooth", &files, Still::Expanded(Tab::Bluetooth)),
        ("compact-download", &files, Still::Compact),
        ("guide", &files, Still::Expanded(Tab::Guide)),
        ("tip", &files, Still::Tip(Tab::Clipboard, Target::Tab(Tab::Downloads))),
        ("clipboard-clear", &files, Still::Clearing),
    ];
    let mut ok = true;
    for (name, data, still) in stills {
        for (look, light, background) in [
            ("light", true, [0xF3, 0xF3, 0xF3, 0xFF]),
            ("dark", false, [0x20, 0x20, 0x20, 0xFF]),
        ] {
            let Some((width, height, pixels)) = island::render_still_for(gfx, data, still.clone(), SCALE, light) else {
                ok = false;
                continue;
            };
            let path = folder.join(format!("island-{name}-{look}.png"));
            ok &= save_over(&path, &pixels, width, height, background, (16.0 * SCALE) as i32);
        }
    }
    ok
}

/// 설정 창의 모든 쪽(라이트·다크, 쪽 전체).
fn save_settings(gfx: &Gfx, folder: &Path, settings: &Settings) -> bool {
    use mactatus_core::settings_ui::{self, Environment, Page};
    let environment = Environment { version: env!("CARGO_PKG_VERSION").to_owned(), ..Environment::default() };
    let mut ok = true;
    for page in Page::ALL {
        let name = match page {
            Page::General => "general",
            Page::Usage => "usage",
            Page::System => "system",
            Page::Island => "island",
            Page::Appearance => "appearance",
            Page::Notifications => "notifications",
            Page::Summary => "summary",
            Page::Files => "files",
            Page::Clipboard => "clipboard",
        };
        for (theme, dark) in [("light", false), ("dark", true)] {
            let items = settings_ui::page(page, settings, &environment);
            let saved = crate::settings_window::still(gfx, items, page, dark, 1.0)
                .is_some_and(|(pixels, width, height)| crate::image::save_png(&folder.join(format!("settings-{name}-{theme}.png")), width as u32, height as u32, &pixels).is_ok());
            ok &= saved;
        }
    }
    ok
}

/// 알파를 곱한 BGRA 그림을 바탕색 위에 여백을 두고 겹쳐 PNG로 저장한다.
fn save_over(path: &Path, pixels: &[u8], width: i32, height: i32, background: [u8; 4], margin: i32) -> bool {
    let full_width = width + margin * 2;
    let full_height = height + margin * 2;
    let mut image = filled(background, full_width, full_height);
    blend(&mut image, full_width, pixels, width, height, margin, margin);
    crate::image::save_png(path, full_width as u32, full_height as u32, &image).is_ok()
}

/// 한 색으로 채운 BGRA 그림.
fn filled(color: [u8; 4], width: i32, height: i32) -> Vec<u8> {
    color.iter().copied().cycle().take((width * height * 4) as usize).collect()
}

/// 알파를 곱한 BGRA 그림(`pixels`)을 불투명한 그림(`image`)의 (left, top)에 겹친다.
fn blend(image: &mut [u8], image_width: i32, pixels: &[u8], width: i32, height: i32, left: i32, top: i32) {
    for row in 0..height {
        for column in 0..width {
            let source = ((row * width + column) * 4) as usize;
            let target = (((top + row) * image_width + left + column) * 4) as usize;
            let alpha = u32::from(pixels[source + 3]);
            for channel in 0..3 {
                let below = u32::from(image[target + channel]);
                image[target + channel] = (u32::from(pixels[source + channel]) + below * (255 - alpha) / 255).min(255) as u8;
            }
        }
    }
}

/// 조회·측정 결과 요약(summary.txt). 토큰·이메일·IP 주소는 넣지 않는다.
fn summary(usage: &UsageStore, settings: &Settings, snapshot: Option<&SystemSnapshot>, history: &MetricsHistory) -> String {
    let now = time::now_ms();
    let zones = Zones::new();
    let local = Civil::from_ms(time::to_local(zones.local(), now));
    let mut text = String::new();
    let _ = writeln!(
        text,
        "Mactatus Windows 스냅숏 {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        local.year, local.month, local.day, local.hour, local.minute, local.second
    );
    let processors = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    let _ = writeln!(text, "Windows {}, Rust판, 논리 프로세서 {processors}개", windows_version());
    text.push('\n');

    text.push_str("[AI 사용량]\n");
    for id in ProviderId::ALL {
        if !settings.is_enabled(id) {
            let _ = writeln!(text, "{}: 꺼져 있음", id.display_name());
            continue;
        }
        let state = usage.state(id);
        if let Some(result) = &state.snapshot {
            let windows: Vec<String> = result
                .windows
                .iter()
                .map(|window| {
                    let reset = usage_format::reset_text(window.resets_at, now).map(|reset| format!("({reset})")).unwrap_or_default();
                    format!("{} {}%{reset}", window.title, one_decimal(window.used_percent))
                })
                .collect();
            let plan = result.plan.as_ref().map(|plan| format!(" · {plan}")).unwrap_or_default();
            let _ = writeln!(text, "{}: {}{plan} · {}", id.display_name(), result.source, windows.join(" · "));
            for note in &result.notes {
                let _ = writeln!(text, "  참고: {note}");
            }
        }
        if let Some(issue) = &state.issue {
            let _ = writeln!(text, "{}: {:?} · {}", id.display_name(), issue.kind, issue.message);
        }
    }
    text.push('\n');

    text.push_str("[시스템]\n");
    let Some(snapshot) = snapshot else {
        text.push_str("측정값 없음\n");
        return text;
    };
    match &snapshot.cpu {
        Some(cpu) => {
            // 코어별 값이 없으면 성능 카운터 대신 GetSystemTimes로 잰 것
            let cores = if cpu.cores.is_empty() {
                "성능 카운터 없음 · GetSystemTimes로 대신 잼".to_owned()
            } else {
                CoreGroup::from(&cpu.cores).iter().map(|group| group.label(false)).collect::<Vec<_>>().join(" / ")
            };
            let _ = writeln!(
                text,
                "CPU {} (사용자 {} · 시스템 {}) · {cores}",
                format::percent(cpu.total),
                format::percent(cpu.user),
                format::percent(cpu.system)
            );
        }
        None => text.push_str("CPU: 성능 카운터를 읽지 못함\n"),
    }
    if let Some(memory) = &snapshot.memory {
        let _ = writeln!(
            text,
            "메모리 {} / {} · 커밋됨 {} / {} · 캐시됨 {}",
            format::memory(memory.used()),
            format::memory(memory.total),
            format::memory(memory.committed),
            format::memory(memory.commit_limit),
            format::memory(memory.cached)
        );
    }
    match snapshot.gpu {
        Some(gpu) => {
            let _ = writeln!(text, "GPU {}", format::percent(gpu));
        }
        None => text.push_str("GPU: 성능 카운터 없음\n"),
    }
    if let Some(disk) = &snapshot.disk {
        let _ = writeln!(
            text,
            "디스크 {} {} 남음 / {} · 읽기 {} · 쓰기 {}",
            disk.volume_name,
            format::storage(disk.available),
            format::storage(disk.total),
            format::rate(disk.read_rate),
            format::rate(disk.write_rate)
        );
    }
    match &snapshot.network {
        Some(network) => {
            let name = network.interface_name.as_deref().unwrap_or_default();
            let _ = writeln!(text, "네트워크 {name} · 받기 {} · 보내기 {}", format::bit_rate(network.down_rate), format::bit_rate(network.up_rate));
        }
        None => text.push_str("네트워크: 연결된 인터페이스 없음\n"),
    }
    match &snapshot.battery {
        Some(battery) => {
            let optional = |value: Option<u32>| value.map_or_else(|| "-".to_owned(), |value| value.to_string());
            let _ = writeln!(
                text,
                "배터리 {}% · 충전 {} · 전원 {} · 남은 시간 {}분 · 충전 횟수 {} · 최대 용량 {} · 전력 {}W · 절약 {}",
                battery.percent,
                bool_text(battery.is_charging),
                bool_text(battery.on_ac),
                optional(battery.minutes_remaining),
                optional(battery.cycle_count),
                battery.health.map_or_else(|| "-".to_owned(), format::percent),
                battery.watts.map_or_else(|| "-".to_owned(), |watts| fixed(watts, 1)),
                bool_text(battery.battery_saver)
            );
        }
        None => text.push_str("배터리 없음\n"),
    }
    for process in &snapshot.processes {
        let _ = writeln!(text, "  {} ({}, {}개) {}%", process.name, process.key, process.process_count, fixed(process.cpu_percent, 1));
    }

    // 알림 영역 아이콘이 보여줄 값과 도구 설명
    text.push('\n');
    text.push_str("[알림 영역]\n");
    let headline = usage.headline(|id| settings.is_enabled(id)).map(|(_, window)| format!("{}%", round_away(window.used_percent)));
    let _ = writeln!(text, "사용량 아이콘: {}", headline.as_deref().unwrap_or("값 없음"));
    let _ = writeln!(text, "{}", crate::app::usage_tooltip(usage, settings));
    let cpu = snapshot.cpu.as_ref().map_or_else(|| "-".to_owned(), |cpu| format!("{}%", round_away(cpu.total * 100.0)));
    let _ = writeln!(text, "시스템 아이콘: {cpu} · 그래프 값 {}개", history.cpu.len());
    let _ = writeln!(text, "{}", crate::app::system_tooltip(Some(snapshot)));
    text
}

/// `0.#` 서식(소수 한 자리, 0이면 뺀다).
fn one_decimal(value: f64) -> String {
    let text = fixed(value, 1);
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}

/// 요약 파일에 쓰는 글자(True·False).
fn bool_text(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// "10.0.26300.7462" 같은 Windows 버전(레지스트리, 호환 모드에 속지 않는다).
fn windows_version() -> String {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let major = registry_dword(HKEY_LOCAL_MACHINE, KEY, "CurrentMajorVersionNumber").unwrap_or(10);
    let minor = registry_dword(HKEY_LOCAL_MACHINE, KEY, "CurrentMinorVersionNumber").unwrap_or(0);
    let build = registry_string(HKEY_LOCAL_MACHINE, KEY, "CurrentBuildNumber").unwrap_or_else(|| "?".to_owned());
    let revision = registry_dword(HKEY_LOCAL_MACHINE, KEY, "UBR").unwrap_or(0);
    format!("{major}.{minor}.{build}.{revision}")
}

#[test]
fn glass_corners_stay_transparent_at_desktop_scales() {
    use mactatus_core::metrics::{CpuReading, MemoryReading, DiskReading, NetworkReading};
    let gfx = Gfx::new().unwrap();
    let settings = Settings { island_theme: 1, island_opacity: 70, ..Settings::default() };
    let modules = Modules::new(HWND::default(), Arc::new(|_| {}));
    let snapshot = SystemSnapshot {
        cpu: Some(CpuReading { total: 0.03, user: 0.01, system: 0.02, cores: vec![] }),
        memory: Some(MemoryReading { total: 62 << 30, available: 42 << 30, committed: 21 << 30, commit_limit: 72 << 30, cached: 13 << 30 }),
        gpu: Some(0.02), vram: Some(2 << 30),
        disk: Some(DiskReading { volume_name: "C:".into(), total: 512 << 30, available: 355 << 30, read_rate: 174000.0, write_rate: 51700.0 }),
        network: Some(NetworkReading { down_rate: 250.0, up_rate: 125.0, interface_name: None, address: None }),
        ..Default::default()
    };
    let data = IslandData { settings: &settings, modules: &modules, usage: &Default::default(),
        snapshot: Some(&snapshot), history: &Default::default(), hotkey_failed: false, now: 0 };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for still in [Still::Compact, Still::Flash(Flash::usage(true, "테스트".into())), Still::Expanded(Tab::System)] {
            let expanded = matches!(still, Still::Expanded(_));
            let (w, h, pixels) = island::render_still_for(&gfx, &data, still, scale, false).unwrap();
            let alpha = |x, y| pixels[((y * w + x) * 4 + 3) as usize];
            for x in 0..(4.0 * scale) as i32 {
                for y in 0..(4.0 * scale) as i32 {
                    for (i, j) in [(x, y), (w-1-x, y), (x, h-1-y), (w-1-x, h-1-y)] {
                        assert_eq!(alpha(i, j), 0, "{scale}x ({i}, {j})");
                    }
                }
            }
            // Liquid Glass는 중심이 실제로 투명해야 뒤의 블러 배경이 비친다(불투명도 70%에서 ~20~35%).
            let center_alpha = alpha(w / 2, (h / 2).max((6.0 * scale) as i32));
            assert!((40..=110).contains(&center_alpha), "{scale}x center_alpha={center_alpha}");
            if expanded && scale == 2.0 && let Some(path) = std::env::var_os("MACTATUS_GLASS_PREVIEW") {
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
                let saved = save_over(Path::new(&path), &pixels, w, h, [36, 20, 6, 255], 24);
                unsafe { windows::Win32::System::Com::CoUninitialize(); }
                assert!(saved);
            }
        }
    }
}
