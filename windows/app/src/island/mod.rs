//! 다이나믹 아일랜드 창: 주 모니터 위쪽 가운데의 검은 모양(맥 노치와 같은 규칙).
//! 이 파일은 창을 만들고, 앱이 부르는 것과 창 메시지를 받아 나눈다. 앞으로 나오고 돌아가는 규칙은 front.rs, 자리·높이는 place.rs,
//! 움직임은 motion.rs, 그리기는 paint.rs, 마우스는 pointer.rs, 키보드는 keyboard.rs, 일시 알림은 flash.rs에 있다.
//! - 평소에는 다른 창 뒤(바탕화면 바로 위)에 있고, 휠 호출·알림·바뀐 내용·펼치기 때만 잠깐 앞으로 나왔다가 돌아간다(front.rs)
//! - 미니: 일시 알림이 있으면 그것, 없으면 설정한 요약 칸(기본 CPU·RAM·GPU, 최대 4칸)
//! - 화면 맨 위 가운데(핫존)에서 휠을 내리면 요약을 부르고, 누르면 펼치고 휠을 올리면 돌려보낸다(hotzone.rs). 클릭·끌기는 그대로 아래 창에 간다
//! - 바탕화면에 놓인 요약은 마우스를 0.2초 올려 두거나 누르면 해당 미리보기 탭을 펼치고, 벗어나면 0.4초 뒤 접는다.
//!   잠깐 앞으로 나온 요약은 다른 창 위라서 눌러야 펼친다
//! - 알림 영역 아이콘·메뉴·두 번째 실행으로 열면 창이 키보드를 받는다(Tab·화살표·Enter·스페이스·Esc).
//!   접으면 원래 앱에 키보드를 돌려준다
//! - 전체 화면 앱이 아일랜드가 있는 모니터를 덮으면 숨는다
//! - 펼친 동안에는 항상 맨 위에 두고, 접히는 장면이 끝나면 바로 돌아간다. 설정에서 "바탕화면에 두기"를 끄면 늘 맨 위
//! - 처음 켜면 사용 안내(guide_tab.rs)를 펼친다. 마우스가 벗어나거나 다른 곳을 눌러도 접지 않고, 닫으면 앱에 알린다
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
mod flash;
mod frame_clock;
mod front;
mod fullscreen;
mod guide_tab;
mod hotzone;
pub use hotzone::OUTSIDE_CLICK;
mod keyboard;
mod media_tab;
mod motion;
mod notifications_tab;
mod paint;
pub use paint::{Still, render_still_for};
mod place;
mod pointer;
mod system_tab;
mod ui;
mod usage_tab;
mod view;
#[cfg(test)]
mod window_test;

use std::time::Instant;

use mactatus_core::island::front::Slide;
use mactatus_core::island::layout::COMPACT_HEIGHT;
use mactatus_core::{log, t};
use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::Ime::GCS_COMPSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetForegroundWindow, IDC_ARROW, KillTimer, LoadCursorW, RegisterClassExW, SW_SHOWNOACTIVATE,
    SetCoalescableTimer, SetForegroundWindow, SetTimer, ShowWindow, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_DPICHANGED, WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WNDPROC,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::gfx::{Gfx, Surface};
use crate::spring::Spring;
use crate::theme;
use crate::win::{set_title, wide};
use flash::Waiting;
use front::Call;
use fullscreen::FullScreenWatch;
use keyboard::composition;
use motion::Fade;
use place::Placement;
pub(crate) use view::IslandView;

pub use ui::{Palette, Target};
pub use view::{Flash, FlashIcon, IslandData, Tab, Tint};

/// 창이 활성·비활성이 됨(WM_ACTIVATE를 앱 상태를 빌리지 않은 때 처리하려고 다시 보낸다).
pub const WM_ISLAND_ACTIVATE: u32 = WM_APP + 10;
const WM_ISLAND_APPBAR: u32 = WM_APP + 11;
const WM_ISLAND_FOREGROUND: u32 = WM_APP + 12;
/// 파일을 끌어 오는 중(wParam: [`drop::DROP_ENTER`] 등)
const WM_ISLAND_DROP: u32 = WM_APP + 13;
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
/// 앞에 나온 요약이 돌아갈 때가 됐는지 본다
const TIMER_SINK: usize = 6;
const TIMER_VISIBILITY: usize = 7;
/// 마우스를 올려 둔 버튼의 이름을 띄울 때가 됨
const TIMER_TIP: usize = 8;

/// AI 사용량 탭의 "n분 전 업데이트"·리셋까지 남은 시간, 목록의 "n분 전"
const CLOCK_MS: u32 = 30_000;
/// 음악 재생 위치
const MEDIA_CLOCK_MS: u32 = 1_000;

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
    /// 앞에 나온 요약을 마지막으로 쓴 뒤 돌아가기까지(밀리초)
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
    /// 사용 안내를 닫음(다음부터는 저절로 띄우지 않는다)
    GuideClosed,
    /// 전체 화면 앱 때문에 숨거나 다시 보임
    VisibilityChanged,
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
    /// 앞으로 나오거나 돌아가는 장면
    slide: Option<Slide>,
    /// 요약을 잠깐 앞으로 부른 까닭
    call: Option<Call>,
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
    /// 바탕화면 높이에서 잠깐 맨 위로 올라와 있음(돌아가는 장면이 끝날 때까지)
    raised: bool,
    /// 접는 중: 줄어드는 장면이 다른 창에 가리지 않게 맨 위에 두었다가, 다 접히면 돌아간다
    sink_when_settled: bool,
    /// 지금 알림을 닫을 때
    flash_until: Instant,
    /// 다른 알림에 밀려 기다리는 카드
    waiting: Option<Waiting>,
    /// 저절로 앞으로 나왔을 때의 마우스 위치(움직이기 전에는 올려 둔 것으로 치지 않는다)
    resting: Option<POINT>,
    /// 창이 키보드를 받는 중(접지 않고 붙잡아 둔다)
    active: bool,
    /// 열려 있는 오른쪽 클릭 메뉴·끌기 수(그동안 접지 않는다)
    menus: u32,
    /// 사용 안내를 아직 닫지 않음. 전체 화면·화면 잠금 때문에 접혔으면 다시 보일 때 펼친다
    guide: bool,
    /// 이름 풍선을 띄웠거나 띄우려고 기다리는 버튼(마우스가 위에 있는 것)
    tip_target: Option<Target>,
    /// 이름 풍선이 사라진 때(보던 중이면 옆 버튼의 이름은 바로 띄운다)
    tip_closed: Option<Instant>,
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

fn window_title() -> String {
    format!("Mactatus {}", t!("다이나믹 아일랜드"))
}

impl Island {
    /// 창을 만든다(아직 보이지 않음, [`start`](Self::start)로 띄운다). 메시지는 `wndproc`이 받아 [`handle`](Self::handle)에 넘긴다.
    pub fn create(wndproc: WNDPROC, options: Options) -> Option<Island> {
        let title = wide(window_title());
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
                PCWSTR(title.as_ptr()),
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
            slide: None,
            call: None,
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
            sink_when_settled: false,
            flash_until: Instant::now(),
            waiting: None,
            resting: None,
            active: false,
            menus: 0,
            guide: false,
            tip_target: None,
            tip_closed: None,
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
        // 화면 언어가 바뀌었을 수도 있다
        set_title(self.hwnd, &window_title());
        self.palette = Palette::current().styled_for(data.settings, self.backdrop_light);
        self.painted_key = None;
        self.blur.reset();
        let previous = std::mem::replace(&mut self.options, options);
        // 나와 있던 까닭을 껐거나 놓는 높이를 바꿨으면 바로 내려놓는다
        let alerts = options.hotzone && data.settings.island_alerts;
        let flash_off = self.view.flash.as_ref().is_some_and(|flash| {
            !alerts || (!data.settings.island_preview && flash.tab == Some(Tab::Notifications))
        });
        let call_off = match self.call {
            Some(Call::Wheel) => !options.hotzone,
            Some(Call::Change { .. }) => !alerts || !data.settings.island_changes,
            None => false,
        };
        let moved = previous.on_desktop != options.on_desktop;
        if flash_off || call_off || moved { self.lower(); }
        if moved { self.apply_z_order(); }
        if previous.hide_in_full_screen != options.hide_in_full_screen {
            self.evaluate_full_screen(gfx, data);
        }
        self.sync_hook();
        self.data_changed(gfx, data);
    }

    fn sync_hook(&mut self) {
        if (!self.options.hotzone && !self.view.expanded) || self.hidden || self.idle {
            self.hook = None;
            return;
        }
        if self.hook.is_none() { self.hook = hotzone::MouseHook::install(); }
        if let Some(hook) = &self.hook {
            let p = &self.placement;
            let zone = mactatus_core::island::layout::wheel_zone(p.center_x, p.monitor_top, p.scale);
            let summoned = self.view.expanded || self.call == Some(Call::Wheel);
            let front = summoned || self.call.is_some() || (self.view.flash.is_some() && !self.leaving());
            hook.update(self.hwnd, self.options.hotzone.then_some(zone), summoned, front);
        }
    }

    /// 펼쳐서 보고 있는 탭(접혀 있으면 `None`).
    pub fn shown_tab(&self) -> Option<Tab> {
        self.visible_tab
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
        // 지울지 묻는 사이에 지울 기록이 없어졌으면 그만 묻는다
        if clipboard_tab::unpinned(data) == 0 { self.view.clip_clearing = false; }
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
        self.kill_timer(TIMER_SINK);
        self.call = None;
        self.waiting = None;
        self.sink_when_settled = false;
        self.raise();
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
        // 전체 화면 앱이나 화면 잠금 때문에 접히는 것은 안내를 닫은 것이 아니다
        if self.guiding() && !self.hidden && !self.idle { self.close_guide(); }
        self.follow_tip(None);
        self.view.expanded = false;
        self.sync_hook();
        self.return_foreground();
        self.set_visible_tab(None);
        self.clear_search();
        self.view.interaction.focus = None;
        self.view.interaction.pressed = None;
        self.view.interaction.show_focus = false;
        // 줄어드는 장면은 맨 위에서 보여주고, 다 접히면(finish_collapse) 바로 돌아간다.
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
        self.view.interaction.focus = self.view.selected.map(|tab| if tab == Tab::Guide { guide_tab::START } else { Target::Tab(tab) });
        self.render_if_settled(gfx, data);
    }

    /// 사용 안내를 펼친다(처음 켰을 때 · 설정의 "사용 안내 보기"). 지금 숨어 있으면 다시 보일 때 펼친다.
    pub fn show_guide(&mut self, gfx: &Gfx, data: &IslandData) {
        self.guide = true;
        self.open_with_keyboard(gfx, data, Some(Tab::Guide));
    }

    /// 전체 화면·화면 잠금 때문에 접힌 사용 안내를 다시 펼친다(이때는 키보드를 가져오지 않는다).
    fn resume_guide(&mut self, gfx: &Gfx, data: &IslandData) {
        if self.guide && !self.hidden && !self.idle {
            self.expand(gfx, data, Some(Tab::Guide));
        }
    }

    /// 사용 안내를 보고 있는지.
    fn guiding(&self) -> bool {
        self.view.expanded && self.view.selected == Some(Tab::Guide)
    }

    fn close_guide(&mut self) {
        if std::mem::take(&mut self.guide) {
            self.commands.push(Command::GuideClosed);
        }
    }

    /// 알림 영역 아이콘을 누름: 그 탭이 열려 있으면 접고, 아니면 키보드로 연다.
    pub fn toggle(&mut self, gfx: &Gfx, data: &IslandData, tab: Tab) {
        if self.view.expanded && self.view.selected == Some(tab) {
            self.collapse(gfx, data, true);
        } else {
            self.open_with_keyboard(gfx, data, Some(tab));
        }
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
        self.linger();
    }

    /// 화면이 잠기거나 꺼지면 접는다.
    pub fn set_idle(&mut self, gfx: &Gfx, data: &IslandData, idle: bool) {
        self.idle = idle;
        if idle { self.blur.clear(); }
        self.sync_hook();
        if idle {
            self.collapse(gfx, data, false);
            self.lower();
            self.data_changed(gfx, data);
        } else {
            self.resume_guide(gfx, data);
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
        // 돌아가는 중에는 그 자리가 이미 아래 창의 것이다. 그전에 와 있던 클릭으로 사라지는 카드를 누르지 않는다
        if self.leaving() && matches!(message, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL) {
            return Some(LRESULT(0));
        }
        match message {
            WM_MOUSEMOVE => self.mouse_move(gfx, data, self.client_point(lparam)),
            WM_MOUSELEAVE => self.mouse_left(gfx, data),
            WM_CAPTURECHANGED => {
                if self.showing_notice() {
                    self.press_point = None;
                    self.view.interaction.pressed = None;
                }
            }
            WM_LBUTTONDOWN => self.left_down(gfx, data, self.client_point(lparam)),
            WM_LBUTTONUP => self.left_up(gfx, data, self.client_point(lparam)),
            WM_RBUTTONUP => {
                if self.hide_tip() { self.render_if_settled(gfx, data); }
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
                if self.view.expanded {
                    if self.view.scroll_by(-delta * WHEEL_STEP) {
                        if self.visible_tab == Some(Tab::Notifications) { self.stop_notice_fade(); }
                        self.follow_tip(None);
                        self.render_if_settled(gfx, data);
                    }
                } else if delta > 0.0 && self.call == Some(Call::Wheel) && self.view.flash.is_none() {
                    // 휠로 부른 요약은 그 위에서 올려도 들어간다. 알림은 읽던 글을 넘기던 휠에 닫히지 않게 화면 맨 위에서만 닫는다
                    self.go_back(gfx, data);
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
                if self.view.expanded && self.menus == 0 && !self.drop_hover && !self.guiding() {
                    // 바깥 클릭이 선택한 창에 포커스를 맡긴다.
                    self.previous_foreground = HWND::default();
                    self.press_point = None;
                    self.collapse(gfx, data, true);
                } else if self.call == Some(Call::Wheel) && self.menus == 0 {
                    // 불러 본 요약은 다른 곳을 누르면 돌아간다. 저절로 나온 알림은 하던 일을 하는 사이에 사라지지 않게 제 시간을 채운다
                    if self.view.flash.is_some() {
                        self.call = None;
                        self.sync_hook();
                    } else {
                        self.go_back(gfx, data);
                    }
                }
            }
            hotzone::MESSAGE => {
                self.evaluate_full_screen(gfx, data);
                if self.options.hotzone && !self.idle && !self.hidden {
                    match (wparam.0 == 1, self.view.expanded) {
                        (true, false) => {
                            self.remember_foreground();
                            self.call_summary(gfx, data);
                        }
                        (true, true) => {}
                        (false, true) => self.collapse(gfx, data, true),
                        // 앞에 나와 있는 것이 무엇이든 돌려보낸다
                        (false, false) => self.go_back(gfx, data),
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
                    self.linger();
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
            if self.guiding() { self.close_guide(); }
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
            guide_tab::START => self.collapse(gfx, data, true),
            Target::Settings | guide_tab::SETTINGS => {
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
            clipboard_tab::CLEAR => self.ask_clear(gfx, data, true),
            clipboard_tab::CLEAR_NO => self.ask_clear(gfx, data, false),
            clipboard_tab::CLEAR_YES => {
                self.ask_clear(gfx, data, false);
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

    /// 고정하지 않은 클립보드 기록을 지울지 묻거나(머리 줄이 질문으로 바뀐다) 그만 묻는다.
    fn ask_clear(&mut self, gfx: &Gfx, data: &IslandData, ask: bool) {
        self.view.clip_clearing = ask && clipboard_tab::unpinned(data) > 0;
        // 키보드를 쓰는 중이면 초점은 취소에 두었다가 지우기 버튼으로 돌려놓는다
        if let Some(focus) = &mut self.view.interaction.focus {
            if self.view.clip_clearing {
                *focus = clipboard_tab::CLEAR_NO;
            } else if matches!(*focus, clipboard_tab::CLEAR_YES | clipboard_tab::CLEAR_NO) {
                *focus = clipboard_tab::CLEAR;
            }
        }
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
            Some(Tab::System | Tab::Guide) | None => {
                self.kill_timer(TIMER_CLOCK);
                0
            }
            Some(_) => unsafe { SetTimer(self.hwnd, TIMER_CLOCK, CLOCK_MS, None) },
        };
        self.commands.push(Command::TabChanged(tab));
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
                if self.mouse_inside && self.expands_on_hover() {
                    let tab = self.view.interaction.pointer.and_then(|point| match self.target_at(point) {
                        Some(Target::Compact(tab)) => Some(tab),
                        _ => None,
                    });
                    self.expand(gfx, data, tab);
                }
            }
            TIMER_TIP => self.show_tip(gfx, data),
            TIMER_LEAVE => {
                self.kill_timer(TIMER_LEAVE);
                if !self.pinned() && !self.mouse_inside {
                    self.collapse(gfx, data, true);
                }
            }
            TIMER_FLASH => {
                if self.view.flash.is_none() || self.leaving() { self.kill_timer(TIMER_FLASH); return; }
                // Windows 알림은 마우스를 올려 두어도 처음 정한 시간에 닫는다. 메뉴가 열려 있으면 닫힐 때 다시 센다(linger).
                if self.menus > 0 || (self.mouse_inside && !self.showing_notice()) { return; }
                self.end_flash(gfx, data);
            }
            TIMER_SINK => {
                if !self.busy() {
                    self.go_back(gfx, data);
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
}

impl Drop for Island {
    fn drop(&mut self) {
        for id in [TIMER_FRAME_BACKUP, TIMER_HOVER, TIMER_LEAVE, TIMER_FLASH, TIMER_CLOCK, TIMER_SINK, TIMER_VISIBILITY, TIMER_TIP] {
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
