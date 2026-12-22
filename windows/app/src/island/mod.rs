//! 다이나믹 아일랜드 창: 주 모니터 위쪽 가운데의 검은 모양(맥 노치·C#판 IslandController·IslandWindow와 같은 규칙).
//! - 미니: 일시 알림이 있으면 그것, 없으면 설정한 요약 칸(기본 CPU·RAM·GPU, 최대 4칸)
//! - 화면 맨 위 가운데(핫존)에서 휠을 내리면 요약만 올리고, 누르면 펼치고 휠을 올리면 접는다(hotzone.rs). 클릭·끌기는 그대로 아래 창에 간다
//! - 마우스를 0.2초 올려 두거나 누르면 해당 미리보기 탭을 펼치고, 벗어나면 0.4초 뒤 접는다.
//! - 알림 영역 아이콘·메뉴·두 번째 실행으로 열면 창이 키보드를 받는다(Tab·화살표·Enter·스페이스·Esc).
//!   접으면 원래 앱에 키보드를 돌려준다
//! - 전체 화면 앱이 아일랜드가 있는 모니터를 덮으면 숨는다
//! - 펼친 동안에는 항상 맨 위에 두고, 접히는 장면이 끝나면 바로 바탕화면 높이로 복귀한다. 설정에서 끄면 늘 맨 위
//!
//! 창은 지금 모양 크기 그대로인 레이어드 창이다(Direct2D 소프트웨어로 그려 UpdateLayeredWindow로 올림).
//! 모서리 밖 투명한 곳은 클릭이 아래 창으로 가고, 눌러도 다른 창의 포커스를 빼앗지 않으며(WS_EX_NOACTIVATE),
//! 작업 표시줄·Alt+Tab에 나오지 않는다.

mod bluetooth_tab;
mod blur;
pub use blur::shutdown as shutdown_blur;
#[cfg(test)]
mod blur_test;
mod clipboard_tab;
mod drop;
mod files_tab;
mod frame_clock;
mod fullscreen;
mod hotzone;
pub use hotzone::OUTSIDE_CLICK;
mod media_tab;
mod notifications_tab;
mod system_tab;
mod ui;
mod usage_tab;
mod view;

use std::time::Instant;

use mactatus_core::island::layout::{COMPACT_HEIGHT, EXPANDED_WIDTH, TOP_GAP};
use mactatus_core::log;
use windows::Win32::Foundation::{COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, ClientToScreen, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::Ime::{GCS_COMPSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_DOWN, VK_UP, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP,
    HWND_TOPMOST, IDC_ARROW, IsWindow, KillTimer, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SetCoalescableTimer, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CHAR,
    WM_CAPTURECHANGED, WM_DPICHANGED, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WindowFromPoint,
};
use windows::core::{PCWSTR, w};

use crate::gfx::{Gfx, Rect, Surface};
use crate::spring::Spring;
use crate::theme;
use fullscreen::FullScreenWatch;
use ui::{Interaction, Ui};
pub(crate) use view::IslandView;

pub use ui::{Palette, Target};
pub use view::{Flash, FlashIcon, IslandData, Tab, Tint};

/// 창이 활성·비활성이 됨(WM_ACTIVATE를 앱 상태를 빌리지 않은 때 처리하려고 다시 보낸다).
pub const WM_ISLAND_ACTIVATE: u32 = WM_APP + 10;
const WM_ISLAND_APPBAR: u32 = WM_APP + 11;
const WM_ISLAND_FOREGROUND: u32 = WM_APP + 12;
/// 파일을 끌어 오는 중(wParam: [`drop::DROP_ENTER`] 등)
const WM_ISLAND_DROP: u32 = WM_APP + 13;
/// 검색어 최대 길이(글자)
const SEARCH_MAX: usize = 200;
/// windows 크레이트에서는 Controls 기능에 들어 있다.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// 셸 앱바 알림: 전체 화면 앱이 열리거나 닫힘
const ABN_FULLSCREENAPP: usize = 2;

const CLASS_NAME: PCWSTR = w!("Mactatus.Island");

const TIMER_FRAME_BACKUP: usize = 1;
const TIMER_HOVER: usize = 2;
const TIMER_LEAVE: usize = 3;
const TIMER_FLASH: usize = 4;
const TIMER_CLOCK: usize = 5;
/// 맨 위로 올린 아일랜드를 바탕화면 높이로 내릴 때가 됐는지 본다
const TIMER_SINK: usize = 6;
const TIMER_VISIBILITY: usize = 7;


fn peek_progress(seconds: f32) -> f32 {
    1.0 - (1.0 - seconds / 0.18).clamp(0.0, 1.0).powi(3)
}

#[test]
fn peek_eases_out_at_summary() {
    assert_eq!(peek_progress(0.0), 0.0);
    assert!(peek_progress(0.09) > 0.8);
    assert_eq!(peek_progress(0.22), 1.0);
}

const HOVER_DELAY_MS: u32 = 200;
const LEAVE_DELAY_MS: u32 = 400;
/// AI 사용량 탭의 "n분 전 업데이트"·리셋까지 남은 시간, 목록의 "n분 전"
const CLOCK_MS: u32 = 30_000;
/// 음악 재생 위치
const MEDIA_CLOCK_MS: u32 = 1_000;
/// 이만큼 움직이면 끌기로 본다(DIP)
const DRAG_DISTANCE: f32 = 6.0;
const NOTICE_SWIPE: f32 = 36.0;

fn notice_swiped((x, y): (f32, f32), (px, py): (f32, f32)) -> bool {
    (x - px).abs() >= NOTICE_SWIPE || py - y >= NOTICE_SWIPE
}
/// 내용이 나타나거나 사라지는 시간
const REVEAL_SECONDS: f32 = 0.28;
/// 휠 한 칸
const WHEEL_STEP: f32 = 48.0;

/// 설정에서 오는 동작 방식.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub hover_expand: bool,
    pub hotzone: bool,
    pub hide_in_full_screen: bool,
    /// 바탕화면 높이에 둔다(끄면 늘 맨 위)
    pub on_desktop: bool,
    /// 맨 위로 올린 뒤 내리기까지(밀리초)
    pub raise_ms: u32,
}

/// 아일랜드가 앱에 부탁하는 일(아일랜드를 부른 쪽이 처리한다).
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    RefreshUsage,
    OpenTaskManager,
    OpenSettings(Option<Tab>),
    /// 알림 카드를 눌러 닫으면서 해당 앱을 연다
    OpenNotification { id: u32, app_id: String, app_name: String },
    /// 오른쪽 클릭 메뉴(화면 좌표, 누른 목록 항목)
    Menu(i32, i32, Option<Target>),
    /// 모듈의 버튼·목록 항목을 누름
    Activate(Target),
    /// 음악 재생 위치를 누름(0~1)
    Seek(f64),
    /// 목록 항목을 끌기 시작함(파일로 꺼낸다)
    Drag(Target),
    /// 파일을 아일랜드에 놓음([`Island::take_dropped`]로 가져간다)
    DropFiles,
    /// 보이는 탭이 바뀜(`None`이면 접힘)
    TabChanged(Option<Tab>),
    /// 전체 화면 앱 때문에 숨거나 다시 보임
    VisibilityChanged,
}

/// 아일랜드 자리(주 모니터 위쪽 가운데, 물리 픽셀).
#[derive(Clone, Copy)]
struct Placement {
    monitor: HMONITOR,
    monitor_top: i32,
    scale: f32,
    center_x: i32,
    top: i32,
}

impl Placement {
    fn primary() -> Placement {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi_x, mut dpi_y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let scale = if dpi_x == 0 { 1.0 } else { dpi_x as f32 / 96.0 };
            Placement {
                monitor,
                monitor_top: info.rcMonitor.top,
                scale,
                center_x: (info.rcMonitor.left + info.rcMonitor.right) / 2,
                // 작업 영역 맨 위(작업 표시줄이 위에 있으면 그 아래)
                top: info.rcWork.top + (TOP_GAP as f32 * scale).round() as i32,
            }
        }
    }
}

/// 0~1 사이를 일정한 속도로 움직이는 값(내용이 나타나고 사라짐).
struct Fade {
    value: f32,
    target: f32,
}

impl Fade {
    /// 아직 움직이는 중이면 true.
    fn step(&mut self, seconds: f32) -> bool {
        let delta = seconds.clamp(0.0, 0.1) / REVEAL_SECONDS;
        self.value = if self.value < self.target { (self.value + delta).min(self.target) } else { (self.value - delta).max(self.target) };
        self.value != self.target
    }

    fn snap(&mut self) {
        self.value = self.target;
    }
}

pub struct Island {
    hwnd: HWND,
    view: IslandView,
    palette: Palette,
    backdrop_light: bool,
    last_tone_check: Option<Instant>,
    last_specular: Instant,
    surface: Option<Surface>,
    blur: blur::Blur,
    width: Spring,
    height: Spring,
    reveal: Fade,
    // 올라오는 동작이 끝나도 클릭 전까지 호버 펼치기를 막는다.
    wheel_preview: bool,
    peek: Option<Instant>,
    animating: bool,
    last_step: Instant,
    placement: Placement,
    frames: frame_clock::FrameClock,
    /// TrackMouseEvent를 걸어 둠
    tracking: bool,
    mouse_inside: bool,
    options: Options,
    /// 전체 화면 앱 때문에 숨음
    hidden: bool,
    idle: bool,
    hook: Option<hotzone::MouseHook>,
    /// 바탕화면 높이에서 잠깐 맨 위로 올라와 있음
    raised: bool,
    /// 알림 때문에만 올라왔음(알림이 끝나면 바로 내린다)
    raised_for_flash: bool,
    /// 접는 중: 줄어드는 장면이 다른 창에 가리지 않게 맨 위에 두었다가, 다 접히면 바탕화면 높이로 내린다
    sink_when_settled: bool,
    /// 창이 키보드를 받는 중(접지 않고 붙잡아 둔다)
    active: bool,
    /// 열려 있는 오른쪽 클릭 메뉴·끌기 수(그동안 접지 않는다)
    menus: u32,
    /// 파일을 끌어 오는 중(그동안 접지 않는다)
    drop_hover: bool,
    drop_target: Option<drop::DropTarget>,
    /// 왼쪽 버튼을 누른 자리(끌기를 알아보려고)
    press_point: Option<(f32, f32)>,
    previous_foreground: HWND,
    watch: Option<FullScreenWatch>,
    summary_visible: bool,
    shown_minute: Option<i64>,
    reduced_motion: bool,
    visible_tab: Option<Tab>,
    /// 마지막으로 그린 미니 내용(같으면 다시 그리지 않는다)
    painted_key: Option<String>,
    commands: Vec<Command>,
}

impl Island {
    /// 창을 만든다(아직 보이지 않음, [`start`](Self::start)로 띄운다). 메시지는 `wndproc`이 받아 [`handle`](Self::handle)에 넘긴다.
    pub fn create(wndproc: WNDPROC, options: Options) -> Option<Island> {
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: wndproc,
                hInstance: instance.into(),
                lpszClassName: CLASS_NAME,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            // 설정에서 껐다 켜면 두 번째 등록이다
            if RegisterClassExW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS_NAME,
                w!("Mactatus 다이나믹 아일랜드"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                HWND::default(),
                None,
                instance,
                None,
            )
            .ok()?
        };
        let watch = FullScreenWatch::start(hwnd, WM_ISLAND_APPBAR, WM_ISLAND_FOREGROUND);
        let drop_target = drop::DropTarget::register(hwnd, WM_ISLAND_DROP);
        if drop_target.is_none() {
            log::error("island", "파일 끌어 놓기를 받지 못해요.");
        }
        let view = IslandView::new();
        Some(Island {
            hwnd,
            width: Spring::new(view.compact_width, 0.36, 0.82),
            height: Spring::new(COMPACT_HEIGHT as f32, 0.36, 0.82),
            view,
            palette: Palette::current(),
            backdrop_light: false,
            last_tone_check: None,
            last_specular: Instant::now(),
            surface: None,
            blur: blur::Blur::default(),
            reveal: Fade { value: 0.0, target: 0.0 },
            wheel_preview: false,
            peek: None,
            animating: false,
            last_step: Instant::now(),
            placement: Placement::primary(),
            frames: frame_clock::FrameClock::new(hwnd),
            tracking: false,
            mouse_inside: false,
            options,
            hidden: false,
            idle: false,
            hook: None,
            raised: false,
            raised_for_flash: false,
            sink_when_settled: false,
            active: false,
            menus: 0,
            drop_hover: false,
            drop_target,
            press_point: None,
            previous_foreground: HWND::default(),
            watch: Some(watch),
            summary_visible: false,
            shown_minute: None,
            reduced_motion: theme::reduced_motion(),
            visible_tab: None,
            painted_key: None,
            commands: Vec::new(),
        })
    }

    /// 처음 띄운다(전체 화면 앱이 앞에 있으면 그게 끝날 때까지 숨어 있다).
    pub fn start(&mut self, gfx: &Gfx, data: &IslandData) {
        self.palette = Palette::current().styled_for(data.settings, self.backdrop_light);
        self.measure(gfx, data);
        // 같은 창에서 F11로 바꾸면 포커스와 앱바 알림이 모두 그대로일 수 있다.
        // 늘 도는 타이머라 다른 타이머와 묶어 깨어나도록 여유를 준다.
        unsafe { SetCoalescableTimer(self.hwnd, TIMER_VISIBILITY, 750, None, 250) };
        self.width.snap(self.view.compact_width);
        self.height.snap(COMPACT_HEIGHT as f32);
        self.hidden = self.options.hide_in_full_screen && self.watch.as_ref().is_some_and(|watch| watch.is_full_screen(self.placement.monitor));
        self.sync_hook();
        if !self.hidden {
            self.render(gfx, data);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.apply_z_order();
            self.refresh_backdrop_tone(gfx, data);
        }
    }

    /// 설정이 바뀜.
    pub fn set_options(&mut self, gfx: &Gfx, data: &IslandData, options: Options) {
        self.palette = Palette::current().styled_for(data.settings, self.backdrop_light);
        self.painted_key = None;
        self.blur.reset();
        let previous = std::mem::replace(&mut self.options, options);
        if self.wheel_preview && (!options.hotzone || previous.on_desktop != options.on_desktop) {
            self.stop_peek();
            self.sink();
        }
        if previous.on_desktop != options.on_desktop {
            self.raised = false;
            self.raised_for_flash = false;
            self.kill_timer(TIMER_SINK);
            self.apply_z_order();
        }
        if previous.hide_in_full_screen != options.hide_in_full_screen {
            self.evaluate_full_screen(gfx, data);
        }
        self.sync_hook();
        if !options.hotzone || !data.settings.island_alerts || (!data.settings.island_preview && self.view.flash.as_ref().is_some_and(|f| f.tab == Some(Tab::Notifications))) {
            self.clear_flash();
            if self.raised_for_flash { self.sink(); }
        }
        self.data_changed(gfx, data);
    }

    fn sync_hook(&mut self) {
        if (!self.options.hotzone && !self.view.expanded) || self.hidden || self.idle {
            self.stop_peek();
            self.hook = None;
            return;
        }
        if self.hook.is_none() { self.hook = hotzone::MouseHook::install(); }
        if let Some(hook) = &self.hook {
            let p = &self.placement;
            let zone = mactatus_core::island::layout::wheel_zone(p.center_x, p.monitor_top, p.scale);
            hook.update(self.hwnd, self.options.hotzone.then_some(zone), self.view.expanded, self.wheel_preview);
        }
    }

    fn stop_peek(&mut self) {
        if self.peek.take().is_some() {
            self.painted_key = None;
        }
    }

    fn begin_peek(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_HOVER);
        if self.wheel_preview { return; }
        let slide = self.options.on_desktop && !self.raised && !self.reduced_motion
            && !self.animating && self.view.flash.is_none() && !self.summary_visible();
        self.wheel_preview = true;
        self.sink_when_settled = false;
        if slide {
            self.measure(gfx, data);
            self.width.snap(self.view.compact_width);
            self.height.snap(self.view.compact_height);
            self.peek = Some(Instant::now());
            self.request_frame();
            self.render(gfx, data);
        }
        self.raise(false);
        if !self.raised { self.restart_sink(); }
        self.sync_hook();
        if !slide { self.render_if_settled(gfx, data); }
        self.commands.push(Command::VisibilityChanged);
    }

    fn click_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        let notice = self.view.flash.as_ref().and_then(|flash| match &flash.icon {
            FlashIcon::Notice { id, app_id, .. } => {
                let app_name = flash.detail.clone().unwrap_or_default();
                (!app_id.is_empty() || !app_name.is_empty()).then(|| (*id, app_id.clone(), app_name))
            }
            _ => None,
        });
        let was_raised_for_flash = self.raised_for_flash;
        self.dismiss_flash(gfx, data);
        if let Some((id, app_id, app_name)) = notice {
            if was_raised_for_flash {
                self.sink();
            }
            self.commands.push(Command::OpenNotification { id, app_id, app_name });
        }
    }

    fn dismiss_flash(&mut self, gfx: &Gfx, data: &IslandData) {
        self.clear_flash();
        self.kill_timer(TIMER_HOVER);
        self.view.interaction.pointer = None;
        self.painted_key = None;
        self.data_changed(gfx, data);
        if self.raised_for_flash {
            self.sink_when_settled = false;
            unsafe { SetTimer(self.hwnd, TIMER_SINK, 1500, None) };
        }
    }

    fn showing_notice(&self) -> bool {
        self.view.flash.as_ref().is_some_and(|f| matches!(f.icon, FlashIcon::Notice { .. }))
    }

    fn end_notice_press(&mut self) {
        if self.showing_notice() && self.press_point.take().is_some() {
            self.view.interaction.pressed = None;
            unsafe {
                if GetCapture() == self.hwnd { let _ = ReleaseCapture(); }
            }
        }
    }

    fn clear_flash(&mut self) {
        self.end_notice_press();
        self.kill_timer(TIMER_FLASH);
        self.view.flash = None;
    }

    /// 펼쳐서 보고 있는 탭(접혀 있으면 `None`).
    pub fn shown_tab(&self) -> Option<Tab> {
        self.visible_tab
    }

    /// 다른 창 뒤에 가려진 요약을 위해 GPU 엔진 카운터를 계속 열어 두지 않는다.
    pub fn summary_visible(&self) -> bool {
        if self.hidden || self.idle { return false; }
        if self.wheel_preview && self.view.flash.is_none() { return true; }
        // 일시적으로 펼칠 때마다 가려져 있던 요약용 카운터를 다시 열지 않는다.
        // 시스템 탭은 별도로 상세 측정을 요청한다.
        if self.view.expanded || self.animating || self.raised { return self.summary_visible; }
        let p = &self.placement;
        let offset = (self.width.value * p.scale * 0.4) as i32;
        let y = p.top + (self.height.value * p.scale * 0.5) as i32;
        [0, -offset, offset].into_iter().any(|dx| unsafe {
            WindowFromPoint(POINT { x: p.center_x + dx, y }) == self.hwnd
        })
    }

    /// 쌓인 부탁을 가져간다.
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// 파일 트레이가 켜져 있을 때만 파일을 받는다.
    pub fn set_drop_enabled(&self, enabled: bool) {
        if let Some(target) = &self.drop_target {
            target.set_enabled(enabled);
        }
    }

    /// 아일랜드에서 파일을 끌어 내는 중(자기 것을 다시 받지 않는다).
    pub fn set_dragging_out(&self, dragging: bool) {
        if let Some(target) = &self.drop_target {
            target.set_dragging_out(dragging);
        }
    }

    /// 놓은 파일([`Command::DropFiles`] 다음에).
    pub fn take_dropped(&self) -> Vec<String> {
        self.drop_target.as_ref().map(drop::DropTarget::take_dropped).unwrap_or_default()
    }

    // 앱이 부르는 것

    /// 사용량·측정값이 바뀜: 크기를 다시 재고, 보이는 내용이 바뀌었으면 다시 그린다.
    pub fn data_changed(&mut self, gfx: &Gfx, data: &IslandData) {
        // 다시 나타날 때 최신 데이터로 크기를 재고 한 번에 그린다.
        if self.hidden { return; }
        // 설정에서 보고 있던 기능을 끔: 첫 탭으로
        if let Some(tab) = self.view.selected
            && !data.modules.has(tab)
        {
            if self.view.expanded {
                self.select(gfx, data, Tab::Usage);
                return;
            }
            self.view.selected = Some(Tab::Usage);
        }
        self.measure(gfx, data);
        let (width, height) = self.target_size();
        if (width - self.width.target).abs() > 0.5 || (height - self.height.target).abs() > 0.5 {
            self.animate_to(gfx, data, true);
        } else if !self.animating && (self.view.expanded || self.painted_key.as_deref() != Some(self.view.compact_key(data).as_str())) {
            self.render(gfx, data);
        }
    }

    /// 펼친다(`tab`이 `None`이면 미리보기에 맞는 탭). 이미 펼쳐져 있으면 탭만 바꾼다.
    pub fn expand(&mut self, gfx: &Gfx, data: &IslandData, tab: Option<Tab>) {
        if self.hidden {
            return;
        }
        self.kill_timer(TIMER_HOVER);
        self.stop_peek();
        self.wheel_preview = false;
        self.sink_when_settled = false;
        self.raise(false);
        // 알림을 지우기 전에 실제 미리보기를 기준으로 목적지를 정한다.
        let tab = tab.unwrap_or_else(|| self.view.preview_tab(data));
        let tab = if data.modules.has(tab) { tab } else { Tab::System };
        if self.view.expanded {
            self.select(gfx, data, tab);
            return;
        }
        self.clear_flash();
        self.last_tone_check = None;
        self.refresh_backdrop_tone(gfx, data);
        self.view.expanded = true;
        self.sync_hook();
        self.view.selected = Some(tab);
        self.view.scroll = 0.0;
        self.set_visible_tab(Some(tab));
        self.measure(gfx, data);
        self.animate_to(gfx, data, true);
    }

    pub fn collapse(&mut self, gfx: &Gfx, data: &IslandData, animate: bool) {
        self.kill_timer(TIMER_HOVER);
        self.kill_timer(TIMER_LEAVE);
        if !self.view.expanded {
            return;
        }
        self.view.expanded = false;
        self.sync_hook();
        self.return_foreground();
        self.set_visible_tab(None);
        self.clear_search();
        self.view.interaction.focus = None;
        self.view.interaction.pressed = None;
        self.view.interaction.show_focus = false;
        // 줄어드는 장면은 맨 위에서 보여주고, 다 접히면(stop_animation) 바로 바탕화면 높이로 내린다.
        // 애니메이션이 없으면(동작 줄이기·숨김) animate_to가 바로 끝내므로 곧바로 내려간다.
        self.sink_when_settled = true;
        self.animate_to(gfx, data, animate);
    }

    /// 키보드로 연다(알림 영역 아이콘·메뉴·두 번째 실행): 맨 위로 올려 펼치고 창을 활성화해서 Tab 키로 움직일 수 있게 한다.
    pub fn open_with_keyboard(&mut self, gfx: &Gfx, data: &IslandData, tab: Option<Tab>) {
        self.evaluate_full_screen(gfx, data);
        if self.hidden || self.idle {
            return;
        }
        self.remember_foreground();
        self.expand(gfx, data, tab);
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            self.active = GetForegroundWindow() == self.hwnd;
        }
        self.view.interaction.focus = self.view.selected.map(Target::Tab);
        self.render_if_settled(gfx, data);
    }

    /// 알림 영역 아이콘을 누름: 그 탭이 열려 있으면 접고, 아니면 키보드로 연다.
    pub fn toggle(&mut self, gfx: &Gfx, data: &IslandData, tab: Tab) {
        if self.view.expanded && self.view.selected == Some(tab) {
            self.collapse(gfx, data, true);
        } else {
            self.open_with_keyboard(gfx, data, Some(tab));
        }
    }

    /// 잠깐 보여주는 알림. 바탕화면 높이면 그동안 맨 위로 올린다.
    /// 지금은 띄울 수 없으면(전체 화면·잠김·이미 펼침·자동 알림 끔) 버리고 false를 돌려준다.
    pub fn flash(&mut self, gfx: &Gfx, data: &IslandData, mut flash: Flash) -> bool {
        self.evaluate_full_screen(gfx, data);
        if !allow_flash(self.hidden, self.idle, self.view.expanded, self.options.hotzone, data.settings.island_alerts) {
            return false;
        }
        self.kill_timer(TIMER_HOVER);
        self.stop_peek();
        if !data.settings.island_preview { flash.hide_preview(); }
        self.raise(true);
        if let Some(previous) = &self.view.flash {
            flash.combine(previous);
        }
        // 교체 전 알림을 누르고 있던 손을 떼도 새 알림이 열리지 않는다.
        self.end_notice_press();
        self.press_point = None;
        let duration = flash.duration_ms.max(500);
        self.view.flash = Some(flash);
        self.painted_key = None;
        unsafe { SetTimer(self.hwnd, TIMER_FLASH, duration, None) };
        self.data_changed(gfx, data);
        true
    }

    /// 오른쪽 클릭 메뉴가 열리거나 파일을 끌기 시작함(그동안은 접지 않는다).
    pub fn menu_opening(&mut self) {
        self.menus += 1;
        self.remember_foreground();
        self.kill_timer(TIMER_LEAVE);
    }

    /// 메뉴가 닫히거나 끌기가 끝남. 메뉴를 띄우느라 `owner`(앱의 메시지 창)가 키보드를 가져갔으면 원래 앱에 돌려준다.
    pub fn menu_closed(&mut self, owner: HWND) {
        self.menus = self.menus.saturating_sub(1);
        unsafe {
            let foreground = GetForegroundWindow();
            if (foreground == owner || foreground == self.hwnd) && self.previous_foreground_alive() {
                let _ = SetForegroundWindow(self.previous_foreground);
            }
        }
        self.schedule_leave();
    }

    /// 화면이 잠기거나 꺼지면 접는다.
    pub fn set_idle(&mut self, gfx: &Gfx, data: &IslandData, idle: bool) {
        self.idle = idle;
        if idle { self.blur.clear(); }
        self.sync_hook();
        if idle {
            self.clear_flash();
            self.collapse(gfx, data, false);
            self.sink();
            self.data_changed(gfx, data);
        }
    }

    pub fn hotkey(&mut self, gfx: &Gfx, data: &IslandData) {
        self.evaluate_full_screen(gfx, data);
        if self.hidden || self.idle { return; }
        if self.view.expanded {
            self.collapse(gfx, data, true);
        } else {
            self.open_with_keyboard(gfx, data, None);
        }
    }

    /// 해상도·배율·작업 표시줄 위치·고대비·애니메이션 설정이 바뀌었을 수 있다.
    pub fn reposition(&mut self, gfx: &Gfx, data: &IslandData) {
        self.blur.reset();
        let placement = Placement::primary();
        if (placement.scale - self.placement.scale).abs() > 0.001 {
            self.surface = None;
        }
        self.frames.reset_output();
        self.placement = placement;
        self.sync_hook();
        self.palette = Palette::current().styled_for(data.settings, self.backdrop_light);
        self.reduced_motion = theme::reduced_motion();
        self.stop_notice_fade();
        self.painted_key = None;
        self.measure(gfx, data);
        let (width, height) = self.target_size();
        self.width.snap(width);
        self.height.snap(height);
        self.reveal.snap();
        self.render(gfx, data);
        self.apply_z_order();
        self.evaluate_full_screen(gfx, data);
    }

    /// 창 메시지. 처리했으면 결과를 돌려준다.
    pub fn handle(&mut self, gfx: &Gfx, data: &IslandData, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match message {
            WM_MOUSEMOVE => self.mouse_move(gfx, data, self.client_point(lparam)),
            WM_MOUSELEAVE => self.mouse_left(gfx, data),
            WM_CAPTURECHANGED => {
                if self.showing_notice() {
                    self.press_point = None;
                    self.view.interaction.pressed = None;
                }
            }
            WM_LBUTTONDOWN => {
                let point = self.client_point(lparam);
                self.press_point = Some(point);
                if self.showing_notice() {
                    unsafe { SetCapture(self.hwnd); }
                    return Some(LRESULT(0));
                }
                self.view.interaction.pressed = self.target_at(point);
                if self.view.expanded {
                    self.render_if_settled(gfx, data);
                }
            }
            WM_LBUTTONUP => {
                let point = self.client_point(lparam);
                if self.showing_notice() {
                    if let Some(start) = self.press_point {
                        self.end_notice_press();
                        if notice_swiped(point, start) {
                            self.dismiss_flash(gfx, data);
                        } else if (point.0 - start.0).hypot(point.1 - start.1) <= DRAG_DISTANCE {
                            self.click_flash(gfx, data);
                        }
                    }
                    return Some(LRESULT(0));
                }
                if self.press_point.take().is_none() && !self.view.expanded {
                    return Some(LRESULT(0));
                }
                let pressed = self.view.interaction.pressed.take();
                let target = self.target_at(point);
                if self.view.expanded {
                    match target {
                        Some(target) if pressed == Some(target) => self.activate(gfx, data, target),
                        _ => self.render_if_settled(gfx, data),
                    }
                } else if self.view.flash.is_some() {
                    self.click_flash(gfx, data);
                } else {
                    match target {
                        Some(target) => self.activate(gfx, data, target),
                        None => self.expand(gfx, data, None),
                    }
                }
            }
            WM_RBUTTONUP => {
                let target = self.view.expanded.then(|| self.target_at(self.client_point(lparam))).flatten();
                let item = target.filter(|target| matches!(target, Target::Item(..)));
                let mut point = POINT { x: i32::from(lparam.0 as u16 as i16), y: i32::from((lparam.0 >> 16) as u16 as i16) };
                unsafe {
                    let _ = ClientToScreen(self.hwnd, &mut point);
                }
                self.commands.push(Command::Menu(point.x, point.y, item));
            }
            WM_MOUSEWHEEL => {
                let delta = f32::from((wparam.0 >> 16) as u16 as i16) / 120.0;
                if self.view.expanded && self.view.scroll_by(-delta * WHEEL_STEP) {
                    if self.visible_tab == Some(Tab::Notifications) { self.stop_notice_fade(); }
                    self.render_if_settled(gfx, data);
                }
            }
            WM_KEYDOWN => {
                if !self.key_down(gfx, data, wparam.0 as u16) {
                    return None;
                }
            }
            WM_CHAR => {
                if !self.typing() {
                    return None;
                }
                self.typed(gfx, data, wparam.0 as u32);
            }
            WM_IME_COMPOSITION => {
                // 조합 중인 글자만 보여주고, 다 된 글자는 DefWindowProc이 WM_CHAR로 보낸다
                if self.typing() && lparam.0 as u32 & GCS_COMPSTR.0 != 0 {
                    self.view.composing = composition(self.hwnd);
                    self.render_if_settled(gfx, data);
                }
                return None;
            }
            WM_IME_ENDCOMPOSITION => {
                if !self.view.composing.is_empty() {
                    self.view.composing.clear();
                    self.render_if_settled(gfx, data);
                }
                return None;
            }
            OUTSIDE_CLICK => {
                if self.view.expanded && self.menus == 0 && !self.drop_hover {
                    // 바깥 클릭이 선택한 창에 포커스를 맡긴다.
                    self.previous_foreground = HWND::default();
                    self.press_point = None;
                    self.collapse(gfx, data, true);
                }
            }
            hotzone::MESSAGE => {
                self.evaluate_full_screen(gfx, data);
                if self.options.hotzone && !self.idle && !self.hidden {
                    if wparam.0 == 1 && !self.view.expanded {
                        self.remember_foreground();
                        self.begin_peek(gfx, data);
                    } else if wparam.0 == 0 && self.wheel_preview {
                        self.clear_flash();
                        self.sink();
                        self.measure(gfx, data);
                        self.animate_to(gfx, data, false);
                    } else if wparam.0 == 0 && self.view.expanded {
                        self.collapse(gfx, data, true);
                    }
                }
            }
            WM_ISLAND_DROP => self.drop_message(gfx, data, wparam.0),
            frame_clock::FRAME => {
                if self.frames.received(wparam.0) { self.frame(gfx, data); }
            }
            WM_TIMER => self.timer(gfx, data, wparam.0),
            WM_ISLAND_ACTIVATE => {
                self.active = unsafe { GetForegroundWindow() } == self.hwnd;
                if !self.active {
                    self.view.interaction.show_focus = false;
                    self.schedule_leave();
                }
            }
            WM_ISLAND_APPBAR if wparam.0 == ABN_FULLSCREENAPP => self.evaluate_full_screen(gfx, data),
            WM_ISLAND_APPBAR => {}
            WM_ISLAND_FOREGROUND => {
                self.evaluate_full_screen(gfx, data);
                // 메뉴나 확인 창이 떠 있을 때 순서를 다시 맞추면 아일랜드가 그 창을 덮는다
                if self.menus == 0 { self.apply_z_order(); }
            }
            WM_DPICHANGED => self.reposition(gfx, data),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // 펼치기·접기

    fn select(&mut self, gfx: &Gfx, data: &IslandData, tab: Tab) {
        if self.view.selected != Some(tab) {
            self.view.selected = Some(tab);
            self.view.scroll = 0.0;
            self.set_visible_tab(Some(tab));
            self.measure(gfx, data);
        }
        if self.view.interaction.focus.is_some_and(|focus| matches!(focus, Target::Tab(_))) {
            self.view.interaction.focus = Some(Target::Tab(tab));
        }
        self.animate_to(gfx, data, true);
    }

    fn activate(&mut self, gfx: &Gfx, data: &IslandData, target: Target) {
        match target {
            Target::Tab(tab) => self.select(gfx, data, tab),
            Target::Refresh => self.commands.push(Command::RefreshUsage),
            Target::TaskManager => {
                self.collapse(gfx, data, true);
                self.commands.push(Command::OpenTaskManager);
            }
            Target::Settings => {
                let tab = self.shown_tab();
                self.collapse(gfx, data, true);
                self.commands.push(Command::OpenSettings(tab));
            }
            Target::Compact(tab) => {
                self.expand(gfx, data, Some(tab));
            }
            Target::Timeline => {
                let rect = self.view.hits.iter().find(|hit| hit.target == Target::Timeline).map(|hit| hit.rect);
                if let (Some(rect), Some((x, _))) = (rect, self.view.interaction.pointer)
                    && rect.w > 0.0
                {
                    self.commands.push(Command::Seek(f64::from(((x - rect.x) / rect.w).clamp(0.0, 1.0))));
                }
            }
            Target::Action(Tab::Clipboard, id @ 10..=16) => {
                self.view.clip_filter = id - 10;
                self.view.clip_preview = None;
                self.search_changed(gfx, data);
            }
            Target::Action(Tab::Clipboard, 2) => {
                self.view.clip_preview = None;
                self.search_changed(gfx, data);
            }
            Target::Action(Tab::Clipboard, 1) => {
                self.view.scroll = 0.0;
                self.commands.push(Command::Activate(target));
            }
            Target::Search => {
                self.view.clip_preview = None;
                self.focus_search(gfx, data);
                self.search_changed(gfx, data);
            }
            Target::Action(..) | Target::Item(..) | Target::ItemAction(..) => self.commands.push(Command::Activate(target)),
        }
    }

    /// 검색 칸에 글자를 치는 중.
    fn typing(&self) -> bool {
        self.view.expanded && self.view.selected == Some(Tab::Clipboard) && self.view.interaction.focus == Some(Target::Search)
    }

    /// WM_CHAR: 검색어를 고친다(Backspace 지우기 · Ctrl+V 붙여넣기 · Ctrl+Backspace 모두 지우기).
    fn typed(&mut self, gfx: &Gfx, data: &IslandData, code: u32) {
        let search = &mut self.view.search;
        match code {
            0x08 => {
                search.pop();
            }
            // Ctrl+Backspace
            0x7F => search.clear(),
            // Ctrl+V: 클립보드 글자의 첫 줄
            0x16 => {
                let text = crate::clip::Opened::open(HWND::default(), 3).and_then(|clipboard| clipboard.text()).unwrap_or_default();
                let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
                search.extend(line.chars().filter(|ch| !ch.is_control()));
            }
            // UTF-16 대리 쌍(이모지 등)은 받지 않는다
            0xD800..=0xDFFF => return,
            _ => match char::from_u32(code) {
                Some(ch) if !ch.is_control() => search.push(ch),
                _ => return,
            },
        }
        if search.chars().count() > SEARCH_MAX {
            *search = search.chars().take(SEARCH_MAX).collect();
        }
        self.search_changed(gfx, data);
    }

    fn search_changed(&mut self, gfx: &Gfx, data: &IslandData) {
        self.view.scroll = 0.0;
        self.measure(gfx, data);
        self.animate_to(gfx, data, true);
    }

    fn clear_search(&mut self) {
        self.view.clip_preview = None;
        self.view.search.clear();
        self.view.composing.clear();
    }

    /// 파일을 끌어 옴: 파일 트레이를 펼치고, 놓으면 앱에 넘긴다.
    fn drop_message(&mut self, gfx: &Gfx, data: &IslandData, what: usize) {
        match what {
            drop::DROP_ENTER => {
                if self.hidden || !data.modules.has(Tab::FileTray) {
                    return;
                }
                self.drop_hover = true;
                self.kill_timer(TIMER_LEAVE);
                self.expand(gfx, data, Some(Tab::FileTray));
            }
            drop::DROP_LEAVE => {
                self.drop_hover = false;
                self.track_if_inside();
            }
            _ => {
                self.drop_hover = false;
                if data.modules.has(Tab::FileTray) {
                    self.expand(gfx, data, Some(Tab::FileTray));
                }
                self.commands.push(Command::DropFiles);
                self.track_if_inside();
            }
        }
    }

    /// 끌기가 끝난 뒤: 마우스가 아직 위에 있으면 나갈 때를 지켜보고, 아니면 잠시 뒤 접는다
    /// (끄는 동안에는 마우스 움직임 메시지가 오지 않는다).
    fn track_if_inside(&mut self) {
        let mut point = POINT::default();
        let inside = unsafe { GetCursorPos(&mut point).is_ok() && WindowFromPoint(point) == self.hwnd };
        if inside {
            self.mouse_inside = true;
            if !self.tracking {
                self.tracking = true;
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                }
            }
        } else {
            self.schedule_leave();
            self.restart_sink();
        }
    }

    /// 클립보드 검색 칸: 글자를 받으려면 창이 키보드를 가져야 한다.
    fn focus_search(&mut self, gfx: &Gfx, data: &IslandData) {
        if !self.active {
            self.remember_foreground();
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
                self.active = GetForegroundWindow() == self.hwnd;
            }
        }
        self.view.interaction.focus = Some(Target::Search);
        self.render_if_settled(gfx, data);
    }

    fn set_visible_tab(&mut self, tab: Option<Tab>) {
        if self.visible_tab == tab {
            return;
        }
        self.stop_notice_fade();
        self.visible_tab = tab;
        if tab != Some(Tab::Clipboard) {
            self.clear_search();
            if self.view.interaction.focus == Some(Target::Search) {
                self.view.interaction.focus = None;
            }
        }
        // 시간이 들어간 글(“n분 전”·남은 시간·재생 위치)이 있는 탭은 가끔 다시 그린다
        match tab {
            Some(Tab::Media) => unsafe { SetTimer(self.hwnd, TIMER_CLOCK, MEDIA_CLOCK_MS, None) },
            Some(Tab::System) | None => {
                self.kill_timer(TIMER_CLOCK);
                0
            }
            Some(_) => unsafe { SetTimer(self.hwnd, TIMER_CLOCK, CLOCK_MS, None) },
        };
        self.commands.push(Command::TabChanged(tab));
    }

    fn target_size(&self) -> (f32, f32) {
        if self.view.expanded { (EXPANDED_WIDTH as f32, self.view.expanded_height) } else { (self.view.compact_width, self.view.compact_height) }
    }

    fn measure(&mut self, gfx: &Gfx, data: &IslandData) {
        let interaction = Interaction::default();
        let mut ui = Ui::measuring(gfx, &self.palette, &interaction);
        self.view.measure(&mut ui, data);
    }

    /// 지금 상태의 모양 크기로 움직인다(동작 줄이기·숨김이면 바로).
    fn animate_to(&mut self, gfx: &Gfx, data: &IslandData, animate: bool) {
        let (width, height) = self.target_size();
        self.width.target = width;
        self.height.target = height;
        self.reveal.target = if self.view.expanded { 1.0 } else { 0.0 };
        if !animate || self.reduced_motion || self.hidden {
            self.width.snap(width);
            self.height.snap(height);
            self.reveal.snap();
            self.stop_animation();
            self.render(gfx, data);
            return;
        }
        if self.width.is_settled() && self.height.is_settled() && self.reveal.value == self.reveal.target {
            if !self.animating && !self.view.expanded {
                self.finish_collapse();
            }
            self.render_if_settled(gfx, data);
            return;
        }
        if !self.animating {
            self.animating = true;
            self.last_step = Instant::now();
            self.request_frame();
            self.render(gfx, data);
        }
    }

    fn stop_animation(&mut self) {
        self.animating = false;
        if !self.view.expanded {
            // 닫히는 장면까지는 탭을 남기고, 이후에는 숨겨진 본문 측정도 멈춘다.
            self.view.selected = None;
            self.surface = None;
            self.finish_collapse();
        }
    }

    /// 접기가 끝남: 맨 위에 두었던 아일랜드를 바탕화면 높이로 내린다(접는 사이에 알림이 왔으면 알림이 끝날 때).
    fn finish_collapse(&mut self) {
        if !std::mem::take(&mut self.sink_when_settled) {
            return;
        }
        if self.view.flash.is_some() {
            self.raised_for_flash = self.raised;
        } else {
            self.sink();
        }
    }

    fn request_frame(&mut self) {
        // 디스플레이 전환 중 신호가 끊기거나 스레드를 시작하지 못해도 멈추지 않는다.
        self.frames.request(self.placement.monitor);
        unsafe { SetTimer(self.hwnd, TIMER_FRAME_BACKUP, 16, None); }
    }

    fn needs_frame(&self) -> bool {
        self.animating || self.peek.is_some() || self.view.interaction.notice_hover.is_active()
    }

    fn frame(&mut self, gfx: &Gfx, data: &IslandData) {
        self.kill_timer(TIMER_FRAME_BACKUP);
        if !self.needs_frame() { return; }

        if self.peek.is_some_and(|start| start.elapsed().as_secs_f32() >= 0.18) {
            self.stop_peek();
            self.evaluate_full_screen(gfx, data);
        }
        self.view.interaction.notice_hover.tick(Instant::now());
        if self.animating { self.step_animation(); }
        // 그리는 동안 다음 수직 귀선을 기다리고, 동시 효과는 한 번에 그린다.
        if self.needs_frame() { self.request_frame(); }
        self.render(gfx, data);
    }

    fn step_animation(&mut self) {
        let now = Instant::now();
        let seconds = (now - self.last_step).as_secs_f32();
        self.last_step = now;
        let moving_width = self.width.step(seconds);
        let moving_height = self.height.step(seconds);
        let fading = self.reveal.step(seconds);
        // 위치와 다음 1/60초 동안의 이동량이 모두 1/4 픽셀 이내면
        // 같은 크기의 창을 수십 번 더 그리지 않고 최종 레이아웃을 한 번만 그린다.
        let settled = |spring: &Spring| {
            let tolerance = 0.25 / self.placement.scale;
            (spring.value - spring.target).abs() < tolerance && spring.velocity.abs() < tolerance * 60.0
        };
        if !fading && ((!moving_width && !moving_height) || (settled(&self.width) && settled(&self.height))) {
            self.width.snap(self.width.target);
            self.height.snap(self.height.target);
            self.stop_animation();
        } else if !self.view.expanded && !fading
            && (self.width.value - self.width.target).abs() < 1.0
            && (self.height.value - self.height.target).abs() < 1.0
        {
            // 줄어드는 모습은 끝남: 1 DIP 안쪽의 남은 출렁임 때문에 탭 줄을 더 가리지 않게 먼저 내린다
            self.finish_collapse();
        }
    }

    // 그리기

    fn render_if_settled(&mut self, gfx: &Gfx, data: &IslandData) {
        // 움직이는 중이면 다음 장면에 반영된다
        if !self.animating {
            self.render(gfx, data);
        }
    }

    fn render(&mut self, gfx: &Gfx, data: &IslandData) {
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
        let progress = self.peek.map_or(1.0, |start| peek_progress(start.elapsed().as_secs_f32()));
        let offset = ((1.0 - progress) * pixel_height as f32).round() as i32;
        let destination = POINT { x: self.placement.center_x - pixel_width / 2, y: self.placement.top - offset };
        let size = SIZE { cx: pixel_width, cy: pixel_height };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (255.0 * progress) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        if self.peek.is_some() { self.blur.clear(); }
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

    fn glass_mode(settings: &mactatus_core::settings::Settings) -> Option<blur::GlassMode> {
        match settings.island_theme {
            1 => Some(blur::GlassMode::Liquid),
            2 => Some(blur::GlassMode::Frosted),
            5 if settings.island_opacity < 100 => Some(blur::GlassMode::Liquid),
            _ => None,
        }
    }

    fn sync_blur(&mut self, data: &IslandData) {
        let mode = Self::glass_mode(data.settings);
        if let Some(mode) = mode
            && !self.palette.high_contrast
            && self.palette.fill.a < 1.0
            && !self.hidden
            && !self.idle
            && self.peek.is_none()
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
    fn refresh_backdrop_tone(&mut self, gfx: &Gfx, data: &IslandData) {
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

    // 마우스

    /// lParam의 창 안 좌표(픽셀) → DIP.
    fn client_point(&self, lparam: LPARAM) -> (f32, f32) {
        let x = f32::from(lparam.0 as u16 as i16);
        let y = f32::from((lparam.0 >> 16) as u16 as i16);
        (x / self.placement.scale, y / self.placement.scale)
    }

    fn target_at(&self, (x, y): (f32, f32)) -> Option<Target> {
        self.view.hits.iter().rev().find(|hit| hit.contains(x, y)).map(|hit| hit.target)
    }

    fn stop_notice_fade(&mut self) {
        self.view.interaction.notice_hover = Default::default();
    }

    fn fade_notice(&mut self, data: &IslandData, before: Option<Target>, after: Option<Target>) {
        if self.visible_tab != Some(Tab::Notifications) || self.reduced_motion || self.palette.high_contrast {
            return;
        }
        let notice_id = |target| match target {
            Some(Target::Item(Tab::Notifications, i) | Target::ItemAction(Tab::Notifications, i, _)) =>
                data.modules.notifications.as_ref()?.notices.get(usize::from(i)).map(|notice| notice.id),
            _ => None,
        };
        let (old, new) = (notice_id(before), notice_id(after));
        if old == new { return; }
        self.view.interaction.notice_hover.transition(old, new, Instant::now());
        self.request_frame();
    }

    fn mouse_move(&mut self, gfx: &Gfx, data: &IslandData, point: (f32, f32)) {
        if !self.tracking {
            self.tracking = true;
            self.mouse_inside = true;
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            self.kill_timer(TIMER_LEAVE);
            self.remember_foreground();
            if !self.view.expanded && self.view.flash.is_none() && self.options.hover_expand && !self.wheel_preview && !self.hidden {
                unsafe { SetTimer(self.hwnd, TIMER_HOVER, HOVER_DELAY_MS, None) };
            }
        }
        if self.showing_notice() && self.press_point.is_some_and(|start| notice_swiped(point, start)) {
            self.dismiss_flash(gfx, data);
            return;
        }
        // 파일 항목을 누른 채 움직이면 끌기(파일로 꺼내기)
        if let (Some(pressed), Some((px, py))) = (self.view.interaction.pressed, self.press_point)
            && pressed.draggable()
            && ((point.0 - px).powi(2) + (point.1 - py).powi(2)).sqrt() > DRAG_DISTANCE
        {
            self.view.interaction.pressed = None;
            self.press_point = None;
            self.commands.push(Command::Drag(pressed));
        }
        let before = self.view.interaction.pointer.and_then(|point| self.target_at(point));
        let prev_point = self.view.interaction.pointer;
        self.view.interaction.pointer = Some(point);
        // 버튼 모양(마우스를 올림) 또는 Liquid Glass 동적 반사광 갱신
        let after = self.target_at(point);
        let hover_changed = self.view.expanded && after != before;
        if hover_changed {
            self.fade_notice(data, before, after);
        }
        let glass_glint = Self::glass_mode(data.settings) == Some(blur::GlassMode::Liquid)
            && !self.palette.high_contrast
            && !self.animating
            && self.last_specular.elapsed().as_millis() >= 22
            && prev_point.is_none_or(|(ox, oy)| (point.0 - ox).hypot(point.1 - oy) >= 2.5);
        if hover_changed || glass_glint {
            if glass_glint {
                self.last_specular = Instant::now();
            }
            self.render_if_settled(gfx, data);
        }
    }

    fn mouse_left(&mut self, gfx: &Gfx, data: &IslandData) {
        let before = self.view.interaction.pointer.and_then(|point| self.target_at(point));
        self.fade_notice(data, before, None);
        self.tracking = false;
        self.mouse_inside = false;
        if self.view.flash.is_some() && !self.showing_notice() { unsafe { SetTimer(self.hwnd, TIMER_FLASH, 1500, None) }; }
        self.view.interaction.pointer = None;
        self.view.interaction.pressed = None;
        self.kill_timer(TIMER_HOVER);
        self.schedule_leave();
        if !self.raised_for_flash { self.restart_sink(); }
        if self.view.expanded || Self::glass_mode(data.settings) == Some(blur::GlassMode::Liquid) {
            self.render_if_settled(gfx, data);
        }
    }

    /// 펼쳐져 있으면 잠시 뒤 접는다(그사이 다시 들어오면 취소).
    fn schedule_leave(&mut self) {
        self.kill_timer(TIMER_HOVER);
        if self.view.expanded {
            unsafe { SetTimer(self.hwnd, TIMER_LEAVE, LEAVE_DELAY_MS, None) };
        }
    }

    /// 접지 않고 붙잡아 둠: 메뉴가 열림 · 창이 키보드를 받는 중.
    fn pinned(&self) -> bool {
        self.menus > 0 || self.active || self.drop_hover
    }

    fn timer(&mut self, gfx: &Gfx, data: &IslandData, id: usize) {
        match id {
            TIMER_VISIBILITY => {
                if !self.idle {
                    self.evaluate_full_screen(gfx, data);
                    let visible = self.summary_visible();
                    let was_visible = self.summary_visible;
                    if visible != self.summary_visible {
                        self.summary_visible = visible;
                        self.commands.push(Command::VisibilityChanged);
                    }
                    if Self::glass_mode(data.settings).is_some() {
                        self.refresh_backdrop_tone(gfx, data);
                        self.sync_blur(data);
                    }
                    if visible && !self.view.expanded && !self.animating && self.view.flash.is_none()
                        && data.settings.island_slots.iter().any(|id| matches!(id, 8 | 9))
                    {
                        let minute = data.now.div_euclid(mactatus_core::time::MINUTE);
                        if !was_visible || self.shown_minute != Some(minute) {
                            self.shown_minute = Some(minute);
                            self.data_changed(gfx, data);
                        }
                    }
                }
            }
            TIMER_FRAME_BACKUP if self.frames.timeout() => self.frame(gfx, data),
            TIMER_HOVER => {
                self.kill_timer(TIMER_HOVER);
                if self.mouse_inside && !self.wheel_preview && self.options.hover_expand && !self.hidden && !self.view.expanded && self.view.flash.is_none() && !self.idle {
                    let tab = self.view.interaction.pointer.and_then(|point| match self.target_at(point) {
                        Some(Target::Compact(tab)) => Some(tab),
                        _ => None,
                    });
                    self.expand(gfx, data, tab);
                }
            }
            TIMER_LEAVE => {
                self.kill_timer(TIMER_LEAVE);
                if !self.pinned() && !self.mouse_inside {
                    self.collapse(gfx, data, true);
                }
            }
            TIMER_FLASH => {
                if self.view.flash.is_none() { self.kill_timer(TIMER_FLASH); return; }
                // Windows 알림은 마우스를 올려 두어도 최초 5초 타이머로 닫는다.
                if self.mouse_inside && !self.showing_notice() { return; }
                self.clear_flash();
                self.data_changed(gfx, data);
                // 알림 때문에만 올라왔으면 바로 내린다
                if self.raised_for_flash && !self.busy() {
                    self.sink();
                }
            }
            TIMER_SINK => {
                if self.peek.is_none() && !self.busy() {
                    self.sink();
                }
            }
            TIMER_CLOCK => {
                // 음악은 재생 중일 때만 위치가 움직인다
                let moving = self.visible_tab != Some(Tab::Media) || data.modules.media.as_ref().is_some_and(|media| media.is_playing());
                if self.visible_tab.is_some() && moving {
                    self.render_if_settled(gfx, data);
                }
            }
            _ => {}
        }
    }

    fn kill_timer(&self, id: usize) {
        unsafe {
            let _ = KillTimer(self.hwnd, id);
        }
    }

    // 키보드

    /// 처리했으면 true.
    fn key_down(&mut self, gfx: &Gfx, data: &IslandData, key: u16) -> bool {
        let pressed = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
        match key {
            _ if key == VK_ESCAPE.0 && self.view.clip_preview.is_some() => {
                self.view.clip_preview = None;
                self.search_changed(gfx, data);
            }
            _ if self.view.selected == Some(Tab::Clipboard) && self.view.clip_preview.is_none()
                && (key == VK_DOWN.0 || key == VK_UP.0 || (!self.typing() &&
                    !matches!(self.view.interaction.focus, Some(Target::Tab(_))) && (key == VK_LEFT.0 || key == VK_RIGHT.0))) => {
                let columns = if data.settings.clipboard_grid { 3 } else { 1 };
                let step = if key == VK_DOWN.0 { columns } else if key == VK_UP.0 { -columns }
                    else if key == VK_RIGHT.0 { 1 } else { -1 };
                let cards: Vec<_> = self.view.hits.iter().filter(|h| matches!(h.target, Target::Item(Tab::Clipboard | Tab::Screenshots, _))).collect();
                if cards.is_empty() { return false; }
                let at = cards.iter().position(|h| Some(h.target) == self.view.interaction.focus)
                    .map_or(0, |i| (i as isize + step).clamp(0, cards.len() as isize - 1) as usize);
                self.view.interaction.focus = Some(cards[at].target);
                self.view.interaction.show_focus = true;
                self.scroll_to_focus();
                self.render_if_settled(gfx, data);
            }
            _ if self.view.selected == Some(Tab::Clipboard) && key == 0x46 && pressed(VK_CONTROL.0) => {
                self.view.clip_preview = None;
                self.view.scroll = 0.0;
                self.focus_search(gfx, data);
                self.search_changed(gfx, data);
            }
            _ if self.view.selected == Some(Tab::Clipboard) && !self.typing() && key == VK_SPACE.0
                && matches!(self.view.interaction.focus, Some(Target::Item(..))) => {
                self.view.clip_preview = if self.view.clip_preview.is_some() { None }
                    else { self.view.interaction.focus.and_then(|t| clipboard_tab::preview_key(data, t)) };
                self.search_changed(gfx, data);
            }
            // 검색어가 있으면 먼저 검색어를 지운다
            _ if key == VK_ESCAPE.0 && self.typing() && !self.view.search.is_empty() => {
                self.clear_search();
                self.search_changed(gfx, data);
            }
            _ if key == VK_ESCAPE.0 => self.collapse(gfx, data, true),
            _ if key == VK_TAB.0 && pressed(VK_CONTROL.0) => {
                let step = if pressed(VK_SHIFT.0) { -1 } else { 1 };
                self.view.interaction.show_focus = true;
                self.select_neighbor(gfx, data, step);
            }
            _ if key == VK_TAB.0 => {
                self.view.interaction.show_focus = true;
                self.move_focus(if pressed(VK_SHIFT.0) { -1 } else { 1 });
                self.render_if_settled(gfx, data);
            }
            _ if key == VK_LEFT.0 || key == VK_RIGHT.0 => {
                if !matches!(self.view.interaction.focus, Some(Target::Tab(_))) {
                    return false;
                }
                self.view.interaction.show_focus = true;
                self.select_neighbor(gfx, data, if key == VK_LEFT.0 { -1 } else { 1 });
            }
            // 검색 칸에서는 스페이스가 글자다
            _ if key == VK_SPACE.0 && self.typing() => return false,
            _ if key == VK_RETURN.0 || key == VK_SPACE.0 => {
                let Some(target) = self.view.interaction.focus else { return false };
                self.view.interaction.show_focus = true;
                self.activate(gfx, data, target);
            }
            _ => return false,
        }
        true
    }

    /// Tab 키: 누를 수 있는 것 사이를 돈다(탭 → 버튼 → 처음으로).
    fn move_focus(&mut self, step: isize) {
        let focusable: Vec<Target> = self.view.hits.iter().filter(|hit| hit.focusable).map(|hit| hit.target).collect();
        if focusable.is_empty() {
            return;
        }
        let count = focusable.len() as isize;
        let next = match self.view.interaction.focus.and_then(|focus| focusable.iter().position(|target| *target == focus)) {
            Some(index) => (index as isize + step).rem_euclid(count),
            None if step > 0 => 0,
            None => count - 1,
        };
        self.view.interaction.focus = Some(focusable[next as usize]);
        self.scroll_to_focus();
    }

    fn scroll_to_focus(&mut self) {
        let Some(hit) = self.view.hits.iter().find(|hit| Some(hit.target) == self.view.interaction.focus) else { return };
        if let Some(clip) = hit.clip {
            let shift = if hit.rect.y < clip.y { hit.rect.y - clip.y }
                else { (hit.rect.bottom() - clip.bottom()).max(0.0) };
            self.view.scroll_by(shift);
        }
    }

    /// 옆 탭으로(끝에서는 반대쪽 끝으로).
    fn select_neighbor(&mut self, gfx: &Gfx, data: &IslandData, step: isize) {
        let Some(current) = self.view.selected else { return };
        let tabs = data.tabs();
        let index = tabs.iter().position(|tab| *tab == current).unwrap_or(0) as isize;
        let next = tabs[(index + step).rem_euclid(tabs.len() as isize) as usize];
        self.view.interaction.focus = Some(Target::Tab(next));
        self.select(gfx, data, next);
    }

    /// 지금 키보드를 가진 앱(아일랜드는 평소 키보드를 빼앗지 않는다).
    fn remember_foreground(&mut self) {
        let foreground = unsafe { GetForegroundWindow() };
        if !foreground.is_invalid() && foreground != self.hwnd {
            self.previous_foreground = foreground;
        }
    }

    fn previous_foreground_alive(&self) -> bool {
        !self.previous_foreground.is_invalid() && unsafe { IsWindow(self.previous_foreground) }.as_bool()
    }

    /// 아일랜드가 키보드를 받았다면 원래 앱에 돌려준다(바로 이어서 쓸 수 있게).
    fn return_foreground(&mut self) {
        unsafe {
            if GetForegroundWindow() == self.hwnd && self.previous_foreground_alive() {
                let _ = SetForegroundWindow(self.previous_foreground);
            }
        }
        self.active = false;
    }

    // 전체 화면

    fn evaluate_full_screen(&mut self, gfx: &Gfx, data: &IslandData) {
        let full = self.options.hide_in_full_screen && self.watch.as_ref().is_some_and(|watch| watch.is_full_screen(self.placement.monitor));
        if full == self.hidden {
            return;
        }
        if full {
            self.hidden = true;
            self.collapse(gfx, data, false);
            self.kill_timer(TIMER_HOVER);
            self.kill_timer(TIMER_LEAVE);
            self.surface = None;
            self.blur.reset();
            self.clear_flash();
            self.sink();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        } else {
            self.hidden = false;
            self.measure(gfx, data);
            self.painted_key = None;
            self.animate_to(gfx, data, false);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.apply_z_order();
        }
        self.sync_hook();
        self.commands.push(Command::VisibilityChanged);
    }

    // 높이(z 순서)

    /// 쓰는 중이라 내리면 안 됨: 마우스가 위에 있음 · 펼쳐짐 · 메뉴가 열림 · 키보드를 받음 · 알림을 보여주는 중.
    fn busy(&self) -> bool {
        self.mouse_inside || self.view.expanded || self.pinned() || self.view.flash.is_some()
    }

    /// 바탕화면 높이에서 맨 위로 올린다. `for_flash`면 알림이 끝날 때 함께 내린다.
    fn raise(&mut self, for_flash: bool) {
        if !self.options.on_desktop {
            return;
        }
        if !self.raised {
            self.raised = true;
            self.raised_for_flash = for_flash;
            self.apply_z_order();
        } else if !for_flash {
            self.raised_for_flash = false;
        }
        self.restart_sink();
    }

    /// 다시 바탕화면 높이로.
    fn sink(&mut self) {
        self.blur.clear();
        if self.wheel_preview {
            self.stop_peek();
            self.wheel_preview = false;
            self.sync_hook();
            self.commands.push(Command::VisibilityChanged);
        }
        self.kill_timer(TIMER_SINK);
        if self.raised || (self.options.on_desktop && is_topmost(self.hwnd)) {
            self.raised = false;
            self.raised_for_flash = false;
            self.apply_z_order();
        }
    }

    /// 마지막으로 쓴 때부터 다시 센다.
    fn restart_sink(&self) {
        if self.raised || self.wheel_preview {
            unsafe { SetTimer(self.hwnd, TIMER_SINK, self.options.raise_ms, None) };
        }
    }

    /// 지금 상태에 맞는 높이로 옮긴다: 맨 위(설정·올라옴) 또는 바탕화면 바로 위.
    fn apply_z_order(&self) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        unsafe {
            if self.view.expanded || !self.options.on_desktop || self.raised {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
                self.blur.align(self.hwnd);
                return;
            }
            if is_topmost(self.hwnd) {
                let _ = SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            }
            let Some(desktop) = desktop::window() else {
                let _ = SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
                self.blur.align(self.hwnd);
                return;
            };
            let above = desktop::window_above(desktop, self.hwnd);
            // 바탕화면이 보통 창들 맨 위(바탕화면 보기)면 바탕화면 바로 위 = 보통 창 맨 위
            let after = match above {
                Some(window) if !is_topmost(window) => window,
                _ => HWND_TOP,
            };
            if above != Some(self.hwnd) {
                let _ = SetWindowPos(self.hwnd, after, 0, 0, 0, 0, flags);
            }
            self.blur.align(self.hwnd);
        }
    }
}

/// 입력기로 조합 중인 글자.
fn composition(hwnd: HWND) -> String {
    unsafe {
        let context = ImmGetContext(hwnd);
        if context.is_invalid() {
            return String::new();
        }
        let bytes = ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0);
        let mut text = String::new();
        if bytes > 0 {
            let mut buffer = vec![0u16; bytes as usize / 2];
            let copied = ImmGetCompositionStringW(context, GCS_COMPSTR, Some(buffer.as_mut_ptr().cast()), bytes as u32);
            if copied > 0 {
                text = String::from_utf16_lossy(&buffer[..copied as usize / 2]);
            }
        }
        let _ = ImmReleaseContext(hwnd, context);
        text
    }
}

fn is_topmost(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// 바탕화면 창 찾기.
mod desktop {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GW_HWNDPREV, GetWindow};
    use windows::core::{PCWSTR, w};

    /// 바탕화면(아이콘이 있는 Progman). 탐색기가 꺼져 있으면 없다.
    pub fn window() -> Option<HWND> {
        unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.ok().filter(|hwnd| !hwnd.is_invalid())
    }

    /// z 순서에서 `desktop` 바로 위의 창(`island` 자신이면 그대로 돌려준다). 없으면 `None`.
    pub fn window_above(desktop: HWND, island: HWND) -> Option<HWND> {
        let above = unsafe { GetWindow(desktop, GW_HWNDPREV) }.ok().filter(|hwnd| !hwnd.is_invalid())?;
        Some(if above == island { island } else { above })
    }
}

impl Drop for Island {
    fn drop(&mut self) {
        for id in [TIMER_FRAME_BACKUP, TIMER_HOVER, TIMER_LEAVE, TIMER_FLASH, TIMER_CLOCK, TIMER_SINK, TIMER_VISIBILITY] {
            self.kill_timer(id);
        }
        // 앱바·끌어 놓기 등록을 먼저 지운다
        self.hook = None;
        self.watch = None;
        self.drop_target = None;
        self.blur.clear();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// 스냅숏에서 그릴 상태.
pub enum Still {
    Compact,
    Flash(Flash),
    Expanded(Tab),
}

    /// 스냅숏용: 배경 밝기(`backdrop_light`)를 지정해 한 상태를 그린다.
pub fn render_still_for(gfx: &Gfx, data: &IslandData, still: Still, scale: f32, backdrop_light: bool) -> Option<(i32, i32, Vec<u8>)> {
    let palette = Palette::DARK.styled_for(data.settings, backdrop_light);
    let mut view = IslandView::new();
    let reveal = match still {
        Still::Compact => 0.0,
        Still::Flash(flash) => {
            view.flash = Some(flash);
            0.0
        }
        Still::Expanded(tab) => {
            view.expanded = true;
            view.selected = Some(tab);
            1.0
        }
    };
    let interaction = Interaction::default();
    view.measure(&mut Ui::measuring(gfx, &palette, &interaction), data);
    let (width, height) = if view.expanded { (EXPANDED_WIDTH as f32, view.expanded_height) } else { (view.compact_width, view.compact_height) };
    let pixel_width = (width * scale).ceil() as i32;
    let pixel_height = (height * scale).ceil() as i32;
    let surface = Surface::new(gfx, pixel_width, pixel_height).ok()?;
    surface
        .draw(gfx, scale, |canvas| {
            let mut ui = Ui::drawing(canvas, &palette, &view.interaction);
            view.paint(&mut ui, data, Rect::new(0.0, 0.0, width, height), reveal);
        })
        .ok()?;
    Some((pixel_width, pixel_height, surface.pixels().to_vec()))
}

fn allow_flash(hidden: bool, idle: bool, expanded: bool, hotzone: bool, alerts: bool) -> bool {
    hotzone && alerts && !hidden && !idle && !expanded
}

#[test]
fn notification_swipe_threshold() {
    let start = (90.0, 45.0);
    for end in [(54.0, 45.0), (126.0, 45.0), (90.0, 9.0)] {
        assert!(notice_swiped(end, start));
    }
    assert!(!notice_swiped((92.0, 44.0), start));
    assert!(!notice_swiped((90.0, 90.0), start));
}

#[test]
fn automatic_notifications_respect_hotzone_and_focus() {
    assert!(allow_flash(false, false, false, true, true));
    assert!(!allow_flash(false, false, false, false, true));
    assert!(!allow_flash(false, false, false, true, false));
    assert!(!allow_flash(true, false, false, true, true));
    assert!(!allow_flash(false, true, false, true, true));
    assert!(!allow_flash(false, false, true, true, true));
}

/// 실제 HWND와 D2D를 쓰므로 대화형 Windows 세션에서만 명시적으로 실행한다.
#[test]
#[ignore]
fn native_island_transitions() {
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;
    unsafe { OleInitialize(None).unwrap(); }
    blur_test::glass_composition();
    {
        let gfx = Gfx::new().unwrap();
        let settings = mactatus_core::settings::Settings {
            island_theme: 1, island_opacity: 70, island_slots: [10, 11, 12, 13], island_alerts: true, ..Default::default()
        };
        let options = Options { hover_expand: true, hotzone: true, hide_in_full_screen: false, on_desktop: true, raise_ms: 3000 };
        let modules = crate::modules::Modules::new(HWND::default(), std::sync::Arc::new(|_| {}));
        let (snapshot, history) = crate::metrics::sample_rounds(0, 2);
        let snap = snapshot.as_ref().unwrap();
        println!("VRAM={} disk={} network={}", snap.vram.is_some(), snap.disk.is_some(), snap.network.is_some());
        let data = IslandData { settings: &settings, usage: &Default::default(), snapshot: Some(snap), history: &history,
            modules: &modules, now: mactatus_core::time::now_ms() };
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        let mut island = Island::create(Some(proc), options).unwrap();
        island.start(&gfx, &data);
        assert!(!island.hidden);
        let short = Flash {
            icon: FlashIcon::Notice { id: 0, app_id: String::new(), logo: None, time: data.now, count: 1, body: "알림 닫기 테스트".into() },
            title: "Mactatus".into(), detail: None, level: None, tab: Some(Tab::Notifications), duration_ms: 4000,
        };
        let mut long = short.clone();
        if let FlashIcon::Notice { body, .. } = &mut long.icon { *body = "긴 알림 ".repeat(40); }
        island.flash(&gfx, &data, long);
        island.animate_to(&gfx, &data, false);
        assert_eq!((island.width.value, island.height.value), (412.0, 128.0));
        island.flash(&gfx, &data, short.clone());
        island.animate_to(&gfx, &data, false);
        assert!(island.height.value > 76.0 && island.height.value < 128.0);
        assert!(island.view.flash.is_some() && island.raised);
        assert!(island.height.value > COMPACT_HEIGHT as f32);
        for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            island.handle(&gfx, &data, msg, WPARAM(0), LPARAM((32 << 16) | 96));
        }
        island.animate_to(&gfx, &data, false);
        assert!(island.view.flash.is_none() && !island.view.expanded && island.raised);
        assert_eq!(island.height.value, COMPACT_HEIGHT as f32);
        island.mouse_left(&gfx, &data);
        island.timer(&gfx, &data, TIMER_SINK);
        assert!(!island.raised);

        let mut notice = short;
        notice.detail = Some("Test App".into());
        let down = LPARAM((32 << 16) | 96);
        let right = LPARAM((32 << 16) | 256);
        let opened = |island: &mut Island| island.take_commands().into_iter().any(|cmd|
            matches!(cmd, Command::OpenNotification { app_name, .. } if app_name == "Test App"));
        for action in [WM_TIMER, WM_MOUSEMOVE, WM_LBUTTONUP] {
            island.flash(&gfx, &data, notice.clone());
            island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), down);
            island.handle(&gfx, &data, WM_LBUTTONDOWN, WPARAM(0), down);
            match action {
                WM_TIMER => island.timer(&gfx, &data, TIMER_FLASH),
                _ => { island.handle(&gfx, &data, action, WPARAM(0), right); }
            }
            island.handle(&gfx, &data, WM_LBUTTONUP, WPARAM(0), down);
            assert!(!opened(&mut island) && !island.view.expanded);
            assert!(!island.showing_notice());
        }
        island.flash(&gfx, &data, notice.clone());
        island.handle(&gfx, &data, WM_LBUTTONDOWN, WPARAM(0), down);
        island.flash(&gfx, &data, notice);
        island.handle(&gfx, &data, WM_LBUTTONUP, WPARAM(0), down);
        assert!(!opened(&mut island) && island.showing_notice());
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            island.handle(&gfx, &data, msg, WPARAM(0), down);
        }
        assert!(opened(&mut island) && !island.showing_notice());
        island.mouse_left(&gfx, &data);
        island.animate_to(&gfx, &data, false);
        island.begin_peek(&gfx, &data);
        island.handle(&gfx, &data, hotzone::MESSAGE, WPARAM(0), LPARAM(0));
        assert!(island.peek.is_none() && !island.raised);
        island.begin_peek(&gfx, &data);
        island.peek = Some(Instant::now() - std::time::Duration::from_millis(300));
        island.frame(&gfx, &data);
        assert!(island.peek.is_none() && is_topmost(island.hwnd) && island.wheel_preview);
        assert!(island.summary_visible());
        let point = LPARAM((15 << 16) | 40);
        island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), point);
        island.timer(&gfx, &data, TIMER_HOVER);
        island.timer(&gfx, &data, TIMER_SINK);
        assert!(island.shown_tab().is_none() && island.wheel_preview);
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            island.handle(&gfx, &data, msg, WPARAM(0), point);
        }
        assert_eq!(island.shown_tab(), Some(Tab::System));
        assert!(!island.wheel_preview);
        // 펼치는 첫 프레임부터 재사용 블러 창이 즉시 따라온다.
        let t0 = Instant::now();
        let mut frames = 0;
        let mut intervals = Vec::new();
        let mut costs = Vec::new();
        let mut previous = t0;
        let mut msg = MSG::default();
        while island.needs_frame() {
            assert!(t0.elapsed().as_secs() < 3, "animation stalled");
            if unsafe { PeekMessageW(&mut msg, island.hwnd, frame_clock::FRAME, frame_clock::FRAME, PM_REMOVE).as_bool() } {
                let begin = Instant::now();
                island.handle(&gfx, &data, msg.message, msg.wParam, msg.lParam);
                let end = Instant::now();
                intervals.push((end - previous).as_micros());
                costs.push((end - begin).as_micros());
                previous = end;
                assert!(island.blur.visible());
                frames += 1;
            } else {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        assert!(frames > 1);
        for (name, mut values) in [("submit interval", intervals), ("render", costs)] {
            println!("{name} first 15 (us): {:?}", &values[..15.min(values.len())]);
            values.sort_unstable();
            println!("{name} p50={} p95={} max={} us", values[frames/2], values[frames*95/100], values[frames-1]);
        }
        println!("Expanded animation: {frames} frames in {:?}", t0.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(!unsafe { PeekMessageW(&mut msg, island.hwnd, frame_clock::FRAME, frame_clock::FRAME, PM_REMOVE).as_bool() });
        island.animate_to(&gfx, &data, false);
        println!("System tab blur={}", island.blur.visible());
        // 휠 호출을 꺼도 바깥 클릭으로 접는다. 메뉴나 파일 드래그 중에는 유지한다.
        island.options.hotzone = false;
        island.sync_hook();
        assert!(island.hook.is_some());
        island.active = true;
        island.mouse_inside = true;
        island.menu_opening();
        island.handle(&gfx, &data, OUTSIDE_CLICK, WPARAM(0), LPARAM(0));
        assert!(island.view.expanded);
        island.menu_closed(HWND::default());
        island.drop_hover = true;
        island.handle(&gfx, &data, OUTSIDE_CLICK, WPARAM(0), LPARAM(0));
        assert!(island.view.expanded);
        island.drop_hover = false;
        // 실제 HWND 좌표로 안쪽과 바깥쪽을 구분하고 원래 클릭의 위치를 전달하는지 확인한다.
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, MSG, PM_REMOVE, PeekMessageW};
        let mut bounds = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(island.hwnd, &mut bounds).unwrap(); }
        let mut msg = MSG::default();
        let hwnd = island.hwnd;
        let next_click = |msg: &mut MSG| unsafe { PeekMessageW(msg, hwnd, OUTSIDE_CLICK, OUTSIDE_CLICK, PM_REMOVE).as_bool() };
        // 애니메이션 측정 중에 들어온 실제 클릭과 아래 합성 클릭을 분리한다.
        while next_click(&mut msg) {}
        hotzone::test_click(POINT { x: (bounds.left + bounds.right) / 2, y: bounds.top + 32 });
        assert!(!next_click(&mut msg));
        hotzone::test_click(POINT { x: bounds.left - 20, y: bounds.bottom + 20 });
        assert!(next_click(&mut msg));
        assert_eq!((msg.wParam.0 as i32, msg.lParam.0 as i32), (bounds.left - 20, bounds.bottom + 20));
        island.handle(&gfx, &data, msg.message, msg.wParam, msg.lParam);
        assert!(!island.view.expanded && island.hook.is_none() && !island.active);
        assert!(island.previous_foreground.is_invalid());
        island.options.hotzone = true;
        island.sync_hook();
        island.animate_to(&gfx, &data, false);
        assert!(!island.raised);
        island.mouse_left(&gfx, &data);
        island.reduced_motion = true;
        island.handle(&gfx, &data, hotzone::MESSAGE, WPARAM(1), LPARAM(0));
        assert!(island.wheel_preview && island.shown_tab().is_none() && island.peek.is_none());
        island.timer(&gfx, &data, TIMER_SINK);
        assert!(!island.wheel_preview && !island.raised);
        island.begin_peek(&gfx, &data);
        island.set_idle(&gfx, &data, true);
        assert!(!island.blur.visible());
        island.frame(&gfx, &data);
        assert!(island.peek.is_none() && !island.raised && island.shown_tab().is_none());
    }
    shutdown_blur();
    unsafe { OleUninitialize(); }
}
