//! 설정 창(Windows 11 설정 앱처럼 왼쪽 목록 + 오른쪽 카드). Direct2D 소프트웨어 렌더링으로 DIB에 그려 BitBlt로 내보낸다.
//! 무엇을 보일지는 core의 `settings_ui`가 정하고, 이 창은 그리기·마우스·키보드만 한다. 바꾼 것은 [`Request`]로 앱에 넘긴다.
//! 색은 Windows 설정(앱 다크·라이트, 고대비, 강조 색)을 따른다. 고르기는 Win32 팝업 메뉴로 연다(메뉴가 떠 있는 동안
//! 앱 상태를 빌리지 않도록 [`Modal`]로 돌려준다).

use mactatus_core::hotkey::Hotkey;
use mactatus_core::settings_ui::{Control, Item, Page, Row, RowId};
use mactatus_core::t;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::{BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, ClientToScreen, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
    SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::Ime::{HIMC, ImmAssociateContextEx};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME,
    VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyIcon, DestroyWindow, GetClientRect, GetCursorPos, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IsIconic, IsWindowVisible, LoadCursorW, MINMAXINFO,
    RegisterClassExW, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    WINDOW_EX_STYLE, WM_CHAR, WM_DESTROY, WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCHAR,
    WM_SYSCOLORCHANGE, WM_SYSKEYDOWN, WM_THEMECHANGED, WNDCLASSEXW, WNDPROC, WS_OVERLAPPEDWINDOW,
};
use windows::core::{PCWSTR, w};

use crate::gfx::{Align, Canvas, Color, Font, Gfx, Rect, Surface, Weight};
use crate::theme::{high_contrast, system_color};
use crate::win::{registry_dword, set_title, wide};

const CLASS_NAME: PCWSTR = w!("Mactatus.Settings");
const WM_MOUSELEAVE: u32 = 0x02A3;

// 크기(DIP)
const DEFAULT_SIZE: (f32, f32) = (884.0, 666.0);
const MIN_SIZE: (f32, f32) = (620.0, 420.0);
const NAV_WIDTH: f32 = 212.0;
const HEADER: f32 = 68.0;
const CONTENT_MAX: f32 = 780.0;
const CARD_PADDING: f32 = 18.0;
const CARD_GAP: f32 = 4.0;
const NESTED_INSET: f32 = 18.0;
const CONTROL_HEIGHT: f32 = 32.0;
const SWITCH: (f32, f32) = (40.0, 20.0);
const WHEEL_STEP: f32 = 48.0;
const SCROLLBAR_ZONE: f32 = 14.0;

const TITLE_FONT: Font = Font::display(24.0, Weight::Semibold);
const SECTION_FONT: Font = Font::semibold(13.0);
const BODY: Font = Font::text(14.0);
const CAPTION: Font = Font::text(12.5);

const CHEVRON_DOWN: char = '\u{E70D}';
const WARNING: char = '\u{E7BA}';
const KEYBOARD: char = '\u{E765}';

/// 앱에 넘기는 바꿈.
pub enum Request {
    Toggle(RowId, bool),
    Choose(RowId, usize),
    Button(RowId),
    Hotkey(Hotkey),
    /// 새 단축키를 받는 중(그동안 앱은 단축키 등록을 풀어 둔다)
    Capturing(bool),
    /// 창이 닫힘
    Closed,
}

/// 앱 상태를 놓고 띄워야 하는 것(메뉴·확인 창).
pub enum Modal {
    /// 고르기 목록. `x`·`y`는 화면 좌표(픽셀)
    Menu { row: RowId, x: i32, y: i32, options: Vec<String>, selected: usize },
    /// "정말 지울까요?"
    Confirm(RowId),
    ColorPicker(RowId),
}

#[derive(Default)]
pub struct Response {
    pub result: Option<LRESULT>,
    pub modal: Option<Modal>,
    /// 앱 상태를 빌린 채로 `DestroyWindow`를 부르면 `WM_DESTROY`가 재진입해서
    /// 무시되므로, 빌림을 푼 뒤(`settings_wndproc`)에 창을 닫을 때만 켠다.
    pub close: bool,
}

impl Response {
    fn handled() -> Response {
        Response { result: Some(LRESULT(0)), modal: None, close: false }
    }
}

/// Windows 11 테마 색(Fluent 기본 값). 고대비면 시스템 색.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    dark: bool,
    high_contrast: bool,
    background: Color,
    nav_hover: Color,
    nav_selected: Color,
    nav_selected_text: Color,
    card: Color,
    card_hover: Color,
    card_stroke: Color,
    text: Color,
    text_secondary: Color,
    control: Color,
    control_hover: Color,
    control_stroke: Color,
    control_text: Color,
    strong_stroke: Color,
    accent: Color,
    on_accent: Color,
    caution: Color,
    focus: Color,
}

impl Palette {
    fn current() -> Palette {
        if high_contrast() {
            let window = system_color(COLOR_WINDOW);
            let text = system_color(COLOR_WINDOWTEXT);
            let highlight = system_color(COLOR_HIGHLIGHT);
            return Palette {
                dark: false,
                high_contrast: true,
                background: window,
                nav_hover: Color::TRANSPARENT,
                nav_selected: highlight,
                nav_selected_text: system_color(COLOR_HIGHLIGHTTEXT),
                card: window,
                card_hover: window,
                card_stroke: text,
                text,
                text_secondary: text,
                control: system_color(COLOR_BTNFACE),
                control_hover: system_color(COLOR_BTNFACE),
                control_stroke: system_color(COLOR_BTNTEXT),
                control_text: system_color(COLOR_BTNTEXT),
                strong_stroke: text,
                accent: highlight,
                on_accent: system_color(COLOR_HIGHLIGHTTEXT),
                caution: text,
                focus: system_color(COLOR_HOTLIGHT),
            };
        }
        // 앱 모드(작업 표시줄 모드와 따로 정할 수 있다). 못 읽으면 라이트
        let dark = registry_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(0);
        Palette::themed(dark)
    }

    /// 다크·라이트 테마 색(강조 색은 사용자 설정).
    fn themed(dark: bool) -> Palette {
        let accent = accent_color(dark);
        if dark {
            let white = Color::WHITE;
            Palette {
                dark,
                high_contrast: false,
                background: Color::hex(0x212226),
                nav_hover: white.alpha(0.0605),
                nav_selected: white.alpha(0.0605),
                nav_selected_text: white,
                card: Color::hex(0x2B2D32),
                card_hover: Color::hex(0x33363D),
                card_stroke: Color::BLACK.alpha(0.1),
                text: white,
                text_secondary: white.alpha(0.786),
                control: white.alpha(0.0605),
                control_hover: white.alpha(0.0837),
                control_stroke: white.alpha(0.0698),
                control_text: white,
                strong_stroke: white.alpha(0.5442),
                accent: accent.unwrap_or(Color::hex(0x60CDFF)),
                on_accent: Color::BLACK,
                caution: Color::hex(0xFCE100),
                focus: white,
            }
        } else {
            let black = Color::BLACK;
            Palette {
                dark,
                high_contrast: false,
                background: Color::hex(0xF5F6F8),
                nav_hover: black.alpha(0.0373),
                nav_selected: black.alpha(0.0373),
                nav_selected_text: black.alpha(0.8956),
                card: Color::hex(0xFFFFFF),
                card_hover: Color::hex(0xF6F6F6),
                card_stroke: black.alpha(0.0578),
                text: black.alpha(0.8956),
                text_secondary: black.alpha(0.6063),
                control: Color::WHITE.alpha(0.7),
                control_hover: Color::hex(0xF9F9F9).alpha(0.5),
                control_stroke: black.alpha(0.0578),
                control_text: black.alpha(0.8956),
                strong_stroke: black.alpha(0.4458),
                accent: accent.unwrap_or(Color::hex(0x005FB8)),
                on_accent: Color::WHITE,
                caution: Color::hex(0x9D5D00),
                focus: black.alpha(0.8956),
            }
        }
    }
}

/// 사용자의 강조 색(다크는 밝은 쪽, 라이트는 어두운 쪽: Windows 11 컨트롤과 같다).
fn accent_color(dark: bool) -> Option<Color> {
    let settings = UISettings::new().ok()?;
    let kind = if dark { UIColorType::AccentLight2 } else { UIColorType::AccentDark1 };
    let color = settings.GetColorValue(kind).ok()?;
    Some(Color::rgb(color.R, color.G, color.B))
}

fn colorref(color: Color) -> COLORREF {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    COLORREF(byte(color.r) | (byte(color.g) << 8) | (byte(color.b) << 16))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Nav(usize),
    Row(usize),
    Scrollbar,
}

/// 항목 하나의 자리(DIP, 내용 좌표: 스크롤 전).
#[derive(Clone, Copy, Default)]
struct Placed {
    rect: Rect,
    control: Rect,
    text_width: f32,
    title_height: f32,
    text_height: f32,
    stacked: bool,
}

pub struct SettingsWindow {
    hwnd: HWND,
    page: usize,
    items: Vec<Item>,
    placed: Vec<Placed>,
    content_height: f32,
    scroll: f32,
    scale: f32,
    /// 창 안쪽 크기(DIP)
    width: f32,
    height: f32,
    hover: Option<Target>,
    pressed: Option<Target>,
    focus: Option<Target>,
    /// 키보드로 움직였을 때만 초점 테두리를 그린다
    focus_visible: bool,
    /// 새 단축키를 받는 중
    capturing: bool,
    /// 받을 수 없는 키를 눌렀음(안내를 보인다)
    capture_hint: bool,
    /// 스크롤 막대를 끄는 중: 시작 마우스 y, 시작 스크롤
    drag: Option<(f32, f32)>,
    tracking: bool,
    mouse: (f32, f32),
    palette: Palette,
    accent_override: Option<Color>,
    surface: Option<Surface>,
    requests: Vec<Request>,
    icons: Vec<HICON>,
    destroyed: bool,
}

impl SettingsWindow {
    /// 창을 띄운다. `source`는 쪽의 항목을 만든다.
    pub fn open(gfx: &Gfx, wndproc: WNDPROC, source: &dyn Fn(Page) -> Vec<Item>, page: Page) -> Option<SettingsWindow> {
        let title = wide(t!("Mactatus 설정"));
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
            if RegisterClassExW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS_NAME,
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                HWND::default(),
                None,
                instance,
                None,
            )
            .ok()?
        };
        let page_index = Page::ALL.iter().position(|candidate| *candidate == page).unwrap_or(0);
        let mut window = SettingsWindow {
            hwnd,
            page: page_index,
            items: source(page),
            placed: Vec::new(),
            content_height: 0.0,
            scroll: 0.0,
            scale: 1.0,
            width: DEFAULT_SIZE.0,
            height: DEFAULT_SIZE.1,
            hover: None,
            pressed: None,
            focus: None,
            focus_visible: false,
            capturing: false,
            capture_hint: false,
            drag: None,
            tracking: false,
            mouse: (-1.0, -1.0),
            palette: Palette::current(),
            accent_override: None,
            surface: None,
            requests: Vec::new(),
            icons: Vec::new(),
            destroyed: false,
        };
        unsafe {
            // 글을 받는 칸이 없어서 입력기를 끈다(단축키를 받을 때 한글 입력 중이어도 키가 그대로 온다)
            let _ = ImmAssociateContextEx(hwnd, HIMC::default(), 0);
        }
        window.place_on_screen();
        window.apply_frame_colors();
        window.set_icons(gfx);
        window.layout(gfx);
        window.bring_to_front();
        window.read_client_size(gfx);
        Some(window)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// 닫힌 것으로 표시한다(`Drop`이 `DestroyWindow`를 다시 부르지 않게).
    pub fn mark_destroyed(&mut self) {
        self.destroyed = true;
    }

    /// 이미 열려 있으면 앞으로 가져온다(`page`가 있으면 그 쪽으로).
    pub fn focus(&mut self, gfx: &Gfx, source: &dyn Fn(Page) -> Vec<Item>, page: Option<Page>) {
        if let Some(page) = page {
            self.show_page(gfx, source, Page::ALL.iter().position(|candidate| *candidate == page).unwrap_or(0));
        }
        self.bring_to_front();
    }

    fn bring_to_front(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            // 숨김 모드로 실행되면 첫 ShowWindow 호출에 시작 옵션이 적용될 수 있다.
            // 새 창과 숨겨진 기존 창 모두 크기와 위치를 유지하며 명시적으로 표시한다.
            if !IsWindowVisible(self.hwnd).as_bool() {
                let _ = SetWindowPos(self.hwnd, HWND::default(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    /// 설정이 바뀜: 항목을 다시 만들어 그린다(화면 언어가 바뀌었을 수도 있다).
    pub fn refresh(&mut self, gfx: &Gfx, source: &dyn Fn(Page) -> Vec<Item>) {
        set_title(self.hwnd, t!("Mactatus 설정"));
        self.items = source(Page::ALL[self.page]);
        self.layout(gfx);
        self.invalidate();
    }

    pub fn set_accent(&mut self, gfx: &Gfx, rgb: i32) {
        self.accent_override = Some(Color::hex(rgb as u32));
        let palette = self.current_palette();
        if self.palette != palette {
            self.palette = palette;
            self.set_icons(gfx);
            self.invalidate();
        }
    }

    fn current_palette(&self) -> Palette {
        let mut palette = Palette::current();
        if !palette.high_contrast && let Some(accent) = self.accent_override {
            let ink = if palette.dark { Color::WHITE } else { Color::BLACK };
            palette.accent = accent.readable(palette.card.over(palette.background), ink, 3.0);
            palette.on_accent = if palette.accent.contrast(Color::BLACK) > palette.accent.contrast(Color::WHITE) {
                Color::BLACK
            } else { Color::WHITE };
        }
        palette
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// 마우스가 있는 모니터의 작업 영역 가운데에 기본 크기로.
    fn place_on_screen(&mut self) {
        unsafe {
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            // 그 모니터로 옮긴 뒤 배율을 읽는다
            let area = info.rcWork;
            let _ = SetWindowPos(self.hwnd, None, area.left, area.top, 100, 100, SWP_NOZORDER | SWP_NOACTIVATE);
            let dpi = GetDpiForWindow(self.hwnd).max(96);
            self.scale = dpi as f32 / 96.0;
            let mut frame = RECT {
                left: 0,
                top: 0,
                right: (DEFAULT_SIZE.0 * self.scale).round() as i32,
                bottom: (DEFAULT_SIZE.1 * self.scale).round() as i32,
            };
            let _ = AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi);
            let width = (frame.right - frame.left).min(area.right - area.left);
            let height = (frame.bottom - frame.top).min(area.bottom - area.top);
            let x = area.left + (area.right - area.left - width) / 2;
            let y = area.top + (area.bottom - area.top - height) / 2;
            let _ = SetWindowPos(self.hwnd, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn read_client_size(&mut self, gfx: &Gfx) {
        let mut rect = RECT::default();
        unsafe {
            self.scale = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0;
            let _ = GetClientRect(self.hwnd, &mut rect);
        }
        self.width = (rect.right - rect.left) as f32 / self.scale;
        self.height = (rect.bottom - rect.top) as f32 / self.scale;
        self.layout(gfx);
        self.invalidate();
    }

    /// 제목 표시줄을 앱 테마에 맞춘다(다크 모드 · 바탕과 같은 색).
    fn apply_frame_colors(&self) {
        unsafe {
            let dark = BOOL::from(self.palette.dark);
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, std::ptr::from_ref(&dark).cast(), size_of::<BOOL>() as u32);
            // 고대비면 시스템 기본(DWMWA_COLOR_DEFAULT)
            let caption = if self.palette.high_contrast { COLORREF(0xFFFF_FFFF) } else { colorref(self.palette.background) };
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_CAPTION_COLOR, std::ptr::from_ref(&caption).cast(), size_of::<COLORREF>() as u32);
        }
    }

    /// 제목 표시줄·작업 표시줄 아이콘(설정 글리프, 강조 색).
    fn set_icons(&mut self, gfx: &Gfx) {
        for icon in self.icons.drain(..) {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
        let small = (16.0 * self.scale).round() as i32;
        let big = (32.0 * self.scale).round() as i32;
        for (kind, size) in [(ICON_SMALL, small), (ICON_BIG, big)] {
            if let Some(icon) = crate::tray_icons::glyph_icon(gfx, Page::General.glyph(), size, self.palette.accent) {
                unsafe { SendMessageW(self.hwnd, WM_SETICON, WPARAM(kind as usize), LPARAM(icon.0 as isize)) };
                self.icons.push(icon);
            }
        }
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn show_page(&mut self, gfx: &Gfx, source: &dyn Fn(Page) -> Vec<Item>, index: usize) {
        if index >= Page::ALL.len() {
            return;
        }
        if index != self.page {
            self.cancel_capture();
            self.page = index;
            self.scroll = 0.0;
        }
        self.items = source(Page::ALL[index]);
        self.layout(gfx);
        self.invalidate();
    }

    // 배치

    fn content_width(&self) -> f32 {
        let margin = if self.width < 740.0 { 18.0 } else { 32.0 };
        (self.width - NAV_WIDTH - 2.0 * margin).clamp(240.0, CONTENT_MAX)
    }

    fn content_left(&self) -> f32 {
        NAV_WIDTH + ((self.width - NAV_WIDTH - self.content_width()) / 2.0).floor()
    }

    fn layout(&mut self, gfx: &Gfx) {
        let left = self.content_left();
        let width = self.content_width();
        let mut y = HEADER;
        let mut placed = Vec::with_capacity(self.items.len());
        for (index, item) in self.items.iter().enumerate() {
            let mut place = Placed::default();
            match item {
                Item::IslandPreview(_) => {
                    place.rect = Rect::new(left, y, width, 82.0);
                    y += 82.0 + CARD_GAP;
                }
                Item::Section(_) => {
                    y += if index == 0 { 4.0 } else { 20.0 };
                    let height = gfx.line_height(SECTION_FONT);
                    place.rect = Rect::new(left + 2.0, y, width - 2.0, height);
                    y += height + 8.0;
                }
                Item::Row(row) => {
                    let inset = if row.nested { NESTED_INSET } else { 0.0 };

                    let control_width = self.control_width(gfx, row);
                    let inner = width - inset - CARD_PADDING * 2.0;
                    let remaining = inner - if control_width > 0.0 { control_width + 16.0 } else { 0.0 };
                    place.stacked = remaining < 136.0;
                    let text_width = if place.stacked { inner } else { remaining };
                    place.title_height = gfx.paragraph_height(&row.title, BODY, text_width);
                    let mut text_height = place.title_height;
                    if let Some(description) = &row.description {
                        text_height += 3.0 + gfx.paragraph_height(description, CAPTION, text_width);
                    }
                    place.text_height = text_height;
                    let height = (text_height + 24.0).max(52.0) + if place.stacked { CONTROL_HEIGHT + 10.0 } else { 0.0 };
                    place.rect = Rect::new(left, y, width, height);
                    let control_height = if matches!(row.control, Control::Toggle(_)) { SWITCH.1 } else { CONTROL_HEIGHT };
                    place.control = Rect::new(
                        place.rect.right() - CARD_PADDING - control_width,
                        if place.stacked { place.rect.bottom() - control_height - 12.0 } else { place.rect.center_y() - control_height / 2.0 },
                        control_width,
                        control_height,
                    );
                    place.text_width = text_width;
                    y += height;
                    if !matches!(self.items.get(index + 1), Some(Item::Row(_))) { y += CARD_GAP; }
                }
                Item::Notice(text) => {
                    let text_width = width - 32.0 - 4.0;
                    let height = gfx.paragraph_height(text, CAPTION, text_width).max(gfx.line_height(CAPTION));
                    place.rect = Rect::new(left, y + 2.0, width, height + 12.0);
                    place.text_width = text_width;
                    y += height + 12.0 + CARD_GAP + 2.0;
                }
                Item::Note(text) => {
                    let height = gfx.paragraph_height(text, CAPTION, width - 4.0);
                    place.rect = Rect::new(left + 2.0, y + 6.0, width - 4.0, height);
                    y += height + 10.0;
                }
            }
            placed.push(place);
        }
        self.placed = placed;
        self.content_height = y + 28.0;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    fn control_width(&self, gfx: &Gfx, row: &Row) -> f32 {
        match &row.control {
            Control::Toggle(_) => {
                let label = gfx.measure(t!("켬"), BODY).0.max(gfx.measure(t!("끔"), BODY).0);
                label.ceil() + 12.0 + SWITCH.0
            }
            Control::Choice(options, _) => {
                let widest = options.iter().map(|option| gfx.measure(option, BODY).0).fold(0.0, f32::max);
                (widest.ceil() + 52.0).max(148.0)
            }
            Control::Color(_) => (gfx.measure(t!("색 선택"), BODY).0.ceil() + 50.0).max(96.0),
            Control::Button(label) => (gfx.measure(label, BODY).0.ceil() + 40.0).max(96.0),
            Control::Hotkey(hotkey) => {
                let current = hotkey_label(*hotkey);
                let widest = [current.as_str(), t!("새 단축키를 눌러요"), t!("Ctrl·Alt·Win과 함께")].map(|text| gfx.measure(text, BODY).0).into_iter().fold(0.0, f32::max);
                (widest.ceil() + 56.0).max(160.0)
            }
            Control::Value(value) => gfx.measure(value, BODY).0.ceil(),
            Control::None => 0.0,
        }
    }

    fn max_scroll(&self) -> f32 {
        (self.content_height - self.height).max(0.0)
    }

    fn nav_rect(&self, index: usize) -> Rect {
        let top = if self.height >= 470.0 { HEADER } else { 10.0 };
        let step = ((self.height - top - 44.0) / Page::ALL.len() as f32).floor().clamp(30.0, 42.0);
        let gap = if index >= 7 { 32.0 } else if index >= 3 { 16.0 } else { 0.0 };
        Rect::new(12.0, top + index as f32 * step + gap, NAV_WIDTH - 24.0, step - 3.0)
    }

    /// 눌러서 바꿀 수 있는 항목인지.
    fn interactive(&self, index: usize) -> bool {
        matches!(self.items.get(index), Some(Item::Row(row)) if row.enabled && matches!(row.control, Control::Toggle(_) | Control::Choice(..) | Control::Button(_) | Control::Color(_) | Control::Hotkey(_)))
    }

    /// 마우스가 닿는 곳: 켬·끔은 카드 전체, 나머지는 컨트롤만.
    fn hit_rect(&self, index: usize) -> Option<Rect> {
        let Some(Item::Row(row)) = self.items.get(index) else { return None };
        let place = self.placed.get(index)?;
        Some(match row.control {
            Control::Toggle(_) => place.rect,
            _ => place.control.inset(-2.0, -4.0),
        })
    }

    fn scrollbar(&self) -> Option<(Rect, Rect)> {
        let max = self.max_scroll();
        if max <= 0.0 {
            return None;
        }
        let track = Rect::new(self.width - SCROLLBAR_ZONE, HEADER, SCROLLBAR_ZONE, self.height - HEADER - 4.0);
        let length = (track.h * (self.height - HEADER) / (self.content_height - HEADER)).max(32.0);
        let top = track.y + (track.h - length) * (self.scroll / max);
        Some((track, Rect::new(self.width - 8.0, top, 4.0, length)))
    }

    fn hit(&self, x: f32, y: f32) -> Option<Target> {
        if x < NAV_WIDTH {
            return (0..Page::ALL.len()).find(|index| self.nav_rect(*index).contains(x, y)).map(Target::Nav);
        }
        if let Some((track, _)) = self.scrollbar()
            && track.contains(x, y)
        {
            return Some(Target::Scrollbar);
        }
        if y < HEADER { return None; }
        let content_y = y + self.scroll;
        (0..self.items.len()).find(|index| self.interactive(*index) && self.hit_rect(*index).is_some_and(|rect| rect.contains(x, content_y))).map(Target::Row)
    }

    /// 키보드로 옮겨 다닐 곳(왼쪽 목록 → 항목 순서).
    fn focusables(&self) -> Vec<Target> {
        (0..Page::ALL.len()).map(Target::Nav).chain((0..self.items.len()).filter(|index| self.interactive(*index)).map(Target::Row)).collect()
    }

    fn ensure_visible(&mut self, target: Target) {
        let Target::Row(index) = target else { return };
        let Some(place) = self.placed.get(index) else { return };
        let (top, bottom) = (place.rect.y - HEADER - 8.0, place.rect.bottom() + 8.0);
        if top < self.scroll {
            self.scroll = top.max(0.0);
        } else if bottom > self.scroll + self.height {
            self.scroll = (bottom - self.height).min(self.max_scroll());
        }
    }

    // 메시지

    pub fn handle(&mut self, gfx: &Gfx, source: &dyn Fn(Page) -> Vec<Item>, message: u32, wparam: WPARAM, lparam: LPARAM) -> Response {
        match message {
            WM_PAINT => {
                self.paint(gfx);
                Response::handled()
            }
            WM_ERASEBKGND => Response { result: Some(LRESULT(1)), modal: None, close: false },
            WM_SIZE => {
                self.read_client_size(gfx);
                Response::handled()
            }
            WM_DPICHANGED => {
                let suggested = unsafe { &*(lparam.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                self.surface = None;
                self.read_client_size(gfx);
                self.set_icons(gfx);
                Response::handled()
            }
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                let scale = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
                info.ptMinTrackSize = POINT { x: (MIN_SIZE.0 * scale) as i32, y: (MIN_SIZE.1 * scale) as i32 };
                Response::handled()
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                let palette = self.current_palette();
                if palette != self.palette {
                    self.palette = palette;
                    self.apply_frame_colors();
                    self.set_icons(gfx);
                    self.invalidate();
                }
                Response::default()
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.point(lparam);
                self.mouse = (x, y);
                if !self.tracking {
                    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    self.tracking = unsafe { TrackMouseEvent(&mut track) }.is_ok();
                }
                if let Some((start_y, start_scroll)) = self.drag {
                    if let Some((track, thumb)) = self.scrollbar() {
                        let room = (track.h - thumb.h).max(1.0);
                        self.scroll = (start_scroll + (y - start_y) * self.max_scroll() / room).clamp(0.0, self.max_scroll());
                        self.invalidate();
                    }
                    return Response::handled();
                }
                self.set_hover(self.hit(x, y));
                Response::handled()
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.mouse = (-1.0, -1.0);
                self.set_hover(None);
                Response::handled()
            }
            WM_MOUSEWHEEL => {
                let delta = f32::from((wparam.0 >> 16) as u16 as i16) / 120.0;
                self.scroll_to(self.scroll - delta * WHEEL_STEP);
                self.set_hover(self.hit(self.mouse.0, self.mouse.1));
                Response::handled()
            }
            WM_LBUTTONDOWN => {
                let (x, y) = self.point(lparam);
                unsafe {
                    let _ = SetFocus(self.hwnd);
                    SetCapture(self.hwnd);
                }
                let target = self.hit(x, y);
                self.focus_visible = false;
                if self.capturing && target != self.focus {
                    self.cancel_capture();
                }
                self.pressed = target;
                if target == Some(Target::Scrollbar)
                    && let Some((track, thumb)) = self.scrollbar()
                {
                    if !thumb.inset(-4.0, 0.0).contains(x, y) {
                        // 막대 밖을 누르면 그 자리로
                        let room = (track.h - thumb.h).max(1.0);
                        self.scroll_to((y - track.y - thumb.h / 2.0) / room * self.max_scroll());
                    }
                    self.drag = Some((y, self.scroll));
                }
                self.invalidate();
                Response::handled()
            }
            WM_LBUTTONUP => {
                let (x, y) = self.point(lparam);
                unsafe {
                    let _ = ReleaseCapture();
                }
                let pressed = self.pressed.take();
                self.drag = None;
                let released = self.hit(x, y);
                let mut response = Response::handled();
                if let Some(target) = pressed
                    && released == Some(target)
                    && target != Target::Scrollbar
                {
                    self.focus = Some(target);
                    response.modal = self.activate(gfx, source, target);
                }
                self.invalidate();
                response
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = wparam.0 as u16;
                if self.capturing {
                    self.capture_key(key);
                    return Response::handled();
                }
                if message == WM_SYSKEYDOWN {
                    // Alt+F4 등은 Windows가 처리한다
                    return Response::default();
                }
                self.key(gfx, source, key)
            }
            // 단축키를 받는 동안 Alt+글자에 경고음이 나지 않게
            WM_SYSCHAR if self.capturing => Response::handled(),
            WM_CHAR => Response::handled(),
            WM_KILLFOCUS => {
                self.cancel_capture();
                self.pressed = None;
                self.drag = None;
                self.invalidate();
                Response::default()
            }
            WM_DESTROY => {
                self.destroyed = true;
                self.cancel_capture();
                self.requests.push(Request::Closed);
                Response::handled()
            }
            _ => Response::default(),
        }
    }

    fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let x = f32::from(lparam.0 as u16 as i16);
        let y = f32::from((lparam.0 >> 16) as u16 as i16);
        (x / self.scale, y / self.scale)
    }

    fn set_hover(&mut self, hover: Option<Target>) {
        if hover != self.hover {
            self.hover = hover;
            self.invalidate();
        }
    }

    fn scroll_to(&mut self, value: f32) {
        let value = value.clamp(0.0, self.max_scroll());
        if (value - self.scroll).abs() > 0.1 {
            self.scroll = value;
            self.invalidate();
        }
    }

    fn key(&mut self, gfx: &Gfx, source: &dyn Fn(Page) -> Vec<Item>, key: u16) -> Response {
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let focusables = self.focusables();
        let position = self.focus.and_then(|focus| focusables.iter().position(|candidate| *candidate == focus));
        let mut response = Response::handled();
        match key {
            _ if key == VK_TAB.0 => {
                let next = match position {
                    Some(index) if shift => (index + focusables.len() - 1) % focusables.len(),
                    Some(index) => (index + 1) % focusables.len(),
                    None if shift => focusables.len() - 1,
                    None => self.page,
                };
                self.move_focus(focusables[next]);
            }
            _ if key == VK_UP.0 || key == VK_DOWN.0 => {
                let down = key == VK_DOWN.0;
                match self.focus {
                    Some(Target::Nav(index)) => {
                        let next = if down { (index + 1).min(Page::ALL.len() - 1) } else { index.saturating_sub(1) };
                        self.show_page(gfx, source, next);
                        self.move_focus(Target::Nav(next));
                    }
                    Some(Target::Row(_)) => {
                        let rows: Vec<Target> = focusables.iter().copied().filter(|target| matches!(target, Target::Row(_))).collect();
                        if let Some(index) = rows.iter().position(|target| Some(*target) == self.focus) {
                            let next = if down { (index + 1).min(rows.len() - 1) } else { index.saturating_sub(1) };
                            self.move_focus(rows[next]);
                        }
                    }
                    _ => self.move_focus(Target::Nav(self.page)),
                }
            }
            _ if key == VK_SPACE.0 || key == VK_RETURN.0 => {
                if let Some(target) = self.focus {
                    self.focus_visible = true;
                    response.modal = self.activate(gfx, source, target);
                }
            }
            _ if key == VK_PRIOR.0 => self.scroll_to(self.scroll - (self.height - HEADER) * 0.9),
            _ if key == VK_NEXT.0 => self.scroll_to(self.scroll + (self.height - HEADER) * 0.9),
            _ if key == VK_HOME.0 => self.scroll_to(0.0),
            _ if key == VK_END.0 => self.scroll_to(self.max_scroll()),
            _ if key == VK_ESCAPE.0 => response.close = true,
            _ => return Response::default(),
        }
        self.invalidate();
        response
    }

    fn move_focus(&mut self, target: Target) {
        self.focus = Some(target);
        self.focus_visible = true;
        self.ensure_visible(target);
    }

    /// 누름(마우스·Space·Enter).
    fn activate(&mut self, gfx: &Gfx, source: &dyn Fn(Page) -> Vec<Item>, target: Target) -> Option<Modal> {
        match target {
            Target::Nav(index) => {
                self.show_page(gfx, source, index);
                None
            }
            Target::Scrollbar => None,
            Target::Row(index) => {
                if !self.interactive(index) {
                    return None;
                }
                let Some(Item::Row(row)) = self.items.get(index) else { return None };
                match &row.control {
                    Control::Toggle(value) => {
                        self.requests.push(Request::Toggle(row.id, !value));
                        None
                    }
                    Control::Choice(options, selected) => {
                        let control = self.placed[index].control;
                        let mut point = POINT {
                            x: (control.x * self.scale).round() as i32,
                            y: ((control.bottom() - self.scroll + 2.0) * self.scale).round() as i32,
                        };
                        unsafe {
                            let _ = ClientToScreen(self.hwnd, &mut point);
                        }
                        Some(Modal::Menu { row: row.id, x: point.x, y: point.y, options: options.clone(), selected: *selected })
                    }
                    Control::Color(_) => Some(Modal::ColorPicker(row.id)),
                    Control::Button(_) if row.id == RowId::ClearClipboard => Some(Modal::Confirm(row.id)),
                    Control::Button(_) => {
                        self.requests.push(Request::Button(row.id));
                        None
                    }
                    Control::Hotkey(_) => {
                        if self.capturing {
                            self.cancel_capture();
                        } else {
                            self.capturing = true;
                            self.capture_hint = false;
                            self.requests.push(Request::Capturing(true));
                        }
                        None
                    }
                    Control::Value(_) | Control::None => None,
                }
            }
        }
    }

    fn cancel_capture(&mut self) {
        if self.capturing {
            self.capturing = false;
            self.capture_hint = false;
            self.requests.push(Request::Capturing(false));
            self.invalidate();
        }
    }

    /// 단축키를 받는 중 누른 키. 보조 키만 누른 것은 기다리고, Esc는 그만둔다.
    fn capture_key(&mut self, key: u16) {
        const MODIFIERS: [u16; 11] = [0x10, 0x11, 0x12, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
        if MODIFIERS.contains(&key) {
            return;
        }
        let down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
        let hotkey = Hotkey {
            ctrl: down(VK_CONTROL.0),
            alt: down(VK_MENU.0),
            shift: down(VK_SHIFT.0),
            win: down(VK_LWIN.0) || down(VK_RWIN.0),
            key,
        };
        if key == VK_ESCAPE.0 && !(hotkey.ctrl || hotkey.alt || hotkey.shift || hotkey.win) {
            self.cancel_capture();
            return;
        }
        if hotkey.is_valid() {
            self.capturing = false;
            self.capture_hint = false;
            self.requests.push(Request::Hotkey(hotkey));
            self.requests.push(Request::Capturing(false));
        } else {
            self.capture_hint = true;
        }
        self.invalidate();
    }

    // 그리기

    fn paint(&mut self, gfx: &Gfx) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut paint);
            let width = (self.width * self.scale).round().max(1.0) as i32;
            let height = (self.height * self.scale).round().max(1.0) as i32;
            if self.surface.as_ref().is_none_or(|surface| surface.width != width || surface.height != height) {
                self.surface = Surface::new(gfx, width, height).ok();
            }
            if let Some(surface) = &self.surface {
                let drawn = surface.draw(gfx, self.scale, |canvas| self.draw(canvas));
                if drawn.is_ok() {
                    let _ = BitBlt(hdc, 0, 0, width, height, surface.hdc(), 0, 0, SRCCOPY);
                }
            }
            let _ = EndPaint(self.hwnd, &paint);
        }
    }

    fn draw(&self, canvas: &Canvas) {
        let palette = &self.palette;
        canvas.fill_rect(Rect::new(0.0, 0.0, self.width, self.height), palette.background);
        self.draw_navigation(canvas);

        let scroll = self.scroll;
        let title = Rect::new(self.content_left(), 2.0, self.content_width(), HEADER - 2.0);
        canvas.text(Page::ALL[self.page].title(), title, TITLE_FONT, palette.text, Align::Start);
        if scroll > 0.0 {
            canvas.fill_rect(Rect::new(title.x, HEADER - 1.0, title.w, 1.0), palette.control_stroke);
        }
        canvas.push_clip(Rect::new(NAV_WIDTH, HEADER, self.width - NAV_WIDTH, self.height - HEADER));
        for (index, item) in self.items.iter().enumerate() {
            let Some(place) = self.placed.get(index) else { continue };
            let rect = Rect::new(place.rect.x, place.rect.y - scroll, place.rect.w, place.rect.h);
            if rect.bottom() < HEADER || rect.y > self.height {
                continue;
            }
            match item {
                Item::IslandPreview(settings) => {
                    if !palette.high_contrast
                        && (matches!(settings.island_theme, 1 | 2)
                            || (settings.island_theme == 5 && settings.island_opacity < 100))
                    {
                        canvas.glass_preview_backdrop(rect, 8.0, palette.accent, palette.dark);
                    } else {
                        canvas.fill_rounded(rect, 8.0, palette.card);
                    }
                    crate::island::IslandView::preview(canvas, settings, rect, !palette.dark);
                    canvas.stroke_rounded(rect, 8.0, palette.card_stroke, 1.0);
                }
                Item::Section(title) => {
                    canvas.text(title, rect, SECTION_FONT, palette.text_secondary, Align::Start);
                }
                Item::Row(row) => self.draw_row(canvas, index, row, place, rect),
                Item::Notice(text) => {
                    let line = canvas.gfx.line_height(CAPTION);
                    canvas.glyph(WARNING, Rect::new(rect.x + 4.0, rect.y + 6.0, 20.0, line), 14.0, palette.caution);
                    canvas.paragraph(text, Rect::new(rect.x + 32.0, rect.y + 6.0, place.text_width, rect.h), CAPTION, palette.text, Align::Start);
                }
                Item::Note(text) => {
                    canvas.paragraph(text, rect, CAPTION, palette.text_secondary, Align::Start);
                }
            }
        }
        if let Some((_, thumb)) = self.scrollbar() {
            let active = self.hover == Some(Target::Scrollbar) || self.drag.is_some();
            let thumb = if active { Rect::new(thumb.x - 1.0, thumb.y, thumb.w + 2.0, thumb.h) } else { thumb };
            canvas.fill_rounded(thumb, thumb.w / 2.0, palette.text_secondary.alpha(if active { 0.8 } else { 0.5 }));
        }
        canvas.pop_clip();
    }

    fn draw_navigation(&self, canvas: &Canvas) {
        let palette = &self.palette;
        if !palette.high_contrast {
            let sidebar = if palette.dark { Color::hex(0x1A1B1E) } else { Color::hex(0xEBEDF1) };
            canvas.fill_rect(Rect::new(0.0, 0.0, NAV_WIDTH, self.height), sidebar);
        }
        canvas.fill_rect(Rect::new(NAV_WIDTH - 1.0, 0.0, 1.0, self.height), palette.control_stroke);
        if self.height >= 470.0 {
            let mark = Rect::new(25.0, 26.0, 28.0, 16.0);
            canvas.fill_rounded(mark, 8.0, palette.accent);
            canvas.fill_rounded(Rect::new(41.0, 31.0, 6.0, 6.0), 3.0, palette.on_accent);
            canvas.text("Mactatus", Rect::new(63.0, 0.0, 136.0, HEADER), Font::display(18.0, Weight::Semibold), palette.text, Align::Start);
        }
        for (index, page) in Page::ALL.iter().enumerate() {
            let rect = self.nav_rect(index);
            if matches!(index, 3 | 7) {
                canvas.fill_rect(Rect::new(24.0, rect.y - 10.0, NAV_WIDTH - 48.0, 1.0), palette.control_stroke);
            }
            let selected = index == self.page;
            let hovered = self.hover == Some(Target::Nav(index));
            let mut text = palette.text;
            if palette.high_contrast {
                if selected {
                    canvas.fill_rounded(rect, 4.0, palette.nav_selected);
                    text = palette.nav_selected_text;
                } else if hovered {
                    canvas.stroke_rounded(rect, 4.0, palette.focus, 1.0);
                }
            } else {
                if selected || hovered {
                    let fill = if selected { palette.accent.alpha(if palette.dark { 0.14 } else { 0.10 }) } else { palette.nav_hover };
                    canvas.fill_rounded(rect, 8.0, fill);
                }
                if selected {
                    canvas.fill_rounded(Rect::new(rect.x, rect.center_y() - 8.0, 3.0, 16.0), 1.5, palette.accent);
                }
            }
            let icon = if selected && !palette.high_contrast { palette.accent } else { text };
            canvas.glyph(page.glyph(), Rect::new(rect.x + 10.0, rect.y, 24.0, rect.h), 16.0, icon);
            canvas.text(page.title(), Rect::new(rect.x + 42.0, rect.y, rect.w - 48.0, rect.h), if selected { Font::semibold(14.0) } else { BODY }, text, Align::Start);
            if self.focus_visible && self.focus == Some(Target::Nav(index)) {
                canvas.stroke_rounded(rect.inset(-2.0, -2.0), 6.0, palette.focus, 2.0);
            }
        }
    }

    fn draw_row(&self, canvas: &Canvas, index: usize, row: &Row, place: &Placed, rect: Rect) {
        let palette = &self.palette;
        let hovered = self.hover == Some(Target::Row(index));
        let whole_card = matches!(row.control, Control::Toggle(_)) && row.enabled;
        let card = if hovered && whole_card { palette.card_hover } else { palette.card };
        // 같은 묶음 안에서는 바깥 모서리만 둥글게 하고 행 사이에는 한 줄만 그린다.
        let joined_top = index > 0 && matches!(self.items[index - 1], Item::Row(_));
        let joined_bottom = matches!(self.items.get(index + 1), Some(Item::Row(_)));
        let above = if joined_top { 10.0 } else { 0.0 };
        let below = if joined_bottom { 10.0 } else { 0.0 };
        let group = Rect::new(rect.x, rect.y - above, rect.w, rect.h + above + below);
        canvas.push_clip(Rect::new(rect.x - 1.0, rect.y - if joined_top { 0.0 } else { 1.0 }, rect.w + 2.0, rect.h + 2.0));
        canvas.fill_rounded(group, 10.0, card);
        canvas.stroke_rounded(group, 10.0, palette.card_stroke, 1.0);
        canvas.pop_clip();
        let inset = if row.nested { NESTED_INSET } else { 0.0 };
        let left = rect.x + CARD_PADDING + inset;
        if joined_top {
            canvas.fill_rect(Rect::new(left, rect.y, rect.right() - CARD_PADDING - left, 1.0), palette.control_stroke);
        }
        canvas.set_opacity(if row.enabled { 1.0 } else { 0.5 });
        let top = if place.stacked { rect.y + 12.0 } else { (rect.center_y() - place.text_height / 2.0).round() };
        canvas.paragraph(&row.title, Rect::new(left, top, place.text_width, place.title_height), BODY, palette.text, Align::Start);
        if let Some(description) = &row.description {
            let subtitle = Rect::new(left, top + place.title_height + 3.0, place.text_width, place.text_height - place.title_height - 3.0);
            canvas.paragraph(description, subtitle, CAPTION, palette.text_secondary, Align::Start);
        }
        let control = Rect::new(place.control.x, place.control.y - self.scroll, place.control.w, place.control.h);
        let control_hovered = hovered && !whole_card;
        match &row.control {
            Control::Toggle(on) => self.draw_toggle(canvas, control, *on, hovered),
            Control::Choice(options, selected) => {
                self.draw_box(canvas, control, control_hovered, false);
                let label = options.get(*selected).map_or("", String::as_str);
                canvas.text(label, Rect::new(control.x + 12.0, control.y, control.w - 44.0, control.h), BODY, palette.control_text, Align::Start);
                canvas.glyph(CHEVRON_DOWN, Rect::new(control.right() - 34.0, control.y, 24.0, control.h), 10.0, palette.text_secondary);
            }
            Control::Color(rgb) => {
                self.draw_box(canvas, control, control_hovered, false);
                let sample = Rect::new(control.x + 12.0, control.center_y() - 8.0, 16.0, 16.0);
                canvas.fill_rounded(sample, 8.0, Color::hex(*rgb));
                canvas.stroke_rounded(sample, 8.0, palette.strong_stroke, 1.0);
                canvas.text(t!("색 선택"), Rect::new(control.x + 36.0, control.y, control.w - 40.0, control.h), BODY, palette.control_text, Align::Start);
            }
            Control::Button(label) => {
                self.draw_box(canvas, control, control_hovered, false);
                canvas.text(label, control, BODY, palette.control_text, Align::Center);
            }
            Control::Hotkey(hotkey) => {
                self.draw_box(canvas, control, control_hovered, self.capturing);
                let current = hotkey_label(*hotkey);
                let (label, color) = if self.capturing {
                    (if self.capture_hint { t!("Ctrl·Alt·Win과 함께") } else { t!("새 단축키를 눌러요") }, palette.text_secondary)
                } else {
                    (current.as_str(), palette.control_text)
                };
                canvas.text(label, Rect::new(control.x + 12.0, control.y, control.w - 44.0, control.h), BODY, color, Align::Start);
                canvas.glyph(KEYBOARD, Rect::new(control.right() - 36.0, control.y, 24.0, control.h), 14.0, palette.text_secondary);
            }
            Control::Value(value) => {
                canvas.text(value, control, BODY, palette.text_secondary, Align::End);
            }
            Control::None => {}
        }
        canvas.set_opacity(1.0);
        if self.focus_visible && self.focus == Some(Target::Row(index)) {
            let ring = if whole_card { rect.inset(6.0, 6.0) } else { control };
            canvas.stroke_rounded(ring.inset(-3.0, -3.0), 7.0, palette.focus, 2.0);
        }
    }

    /// Windows 11 켬·끔 스위치(왼쪽에 "켬"/"끔").
    fn draw_toggle(&self, canvas: &Canvas, control: Rect, on: bool, hovered: bool) {
        let palette = &self.palette;
        let switch = Rect::new(control.right() - SWITCH.0, control.center_y() - SWITCH.1 / 2.0, SWITCH.0, SWITCH.1);
        let label = Rect::new(control.x, control.y - 6.0, control.w - SWITCH.0 - 12.0, control.h + 12.0);
        canvas.text(if on { t!("켬") } else { t!("끔") }, label, BODY, palette.text, Align::End);
        let knob = if hovered { 7.0 } else { 6.0 };
        if on {
            canvas.fill_rounded(switch, SWITCH.1 / 2.0, palette.accent);
            let x = switch.right() - SWITCH.1 / 2.0;
            canvas.fill_rounded(Rect::new(x - knob, switch.center_y() - knob, knob * 2.0, knob * 2.0), knob, palette.on_accent);
        } else {
            canvas.fill_rounded(switch, SWITCH.1 / 2.0, if hovered { palette.control_hover } else { palette.control });
            canvas.stroke_rounded(switch, SWITCH.1 / 2.0, palette.strong_stroke, 1.0);
            let x = switch.x + SWITCH.1 / 2.0;
            canvas.fill_rounded(Rect::new(x - knob, switch.center_y() - knob, knob * 2.0, knob * 2.0), knob, palette.text_secondary);
        }
    }

    /// 단추·고르기 상자 바탕.
    fn draw_box(&self, canvas: &Canvas, rect: Rect, hovered: bool, active: bool) {
        let palette = &self.palette;
        canvas.fill_rounded(rect, 4.0, if hovered { palette.control_hover } else { palette.control });
        if active {
            canvas.stroke_rounded(rect, 4.0, palette.accent, 2.0);
        } else {
            canvas.stroke_rounded(rect, 4.0, palette.control_stroke, 1.0);
        }
    }
}

/// 스냅숏: 창 없이 한 쪽 전체를 그린다(다크·라이트를 정해서). 알파를 곱한 BGRA 픽셀과 크기(픽셀).
pub fn still(gfx: &Gfx, items: Vec<Item>, page: Page, dark: bool, scale: f32) -> Option<(Vec<u8>, i32, i32)> {
    let mut window = preview_window(items, page, dark, scale);
    window.layout(gfx);
    window.height = window.content_height.max(DEFAULT_SIZE.1);
    let width = (window.width * scale).round() as i32;
    let height = (window.height * scale).round() as i32;
    let surface = Surface::new(gfx, width, height).ok()?;
    surface.draw(gfx, scale, |canvas| window.draw(canvas)).ok()?;
    Some((surface.pixels().to_vec(), width, height))
}

fn preview_window(items: Vec<Item>, page: Page, dark: bool, scale: f32) -> SettingsWindow {
    SettingsWindow {
        hwnd: HWND::default(),
        page: Page::ALL.iter().position(|candidate| *candidate == page).unwrap_or(0),
        items,
        placed: Vec::new(),
        content_height: 0.0,
        scroll: 0.0,
        scale,
        width: DEFAULT_SIZE.0,
        height: DEFAULT_SIZE.1,
        hover: None,
        pressed: None,
        focus: None,
        focus_visible: false,
        capturing: false,
        capture_hint: false,
        drag: None,
        tracking: false,
        mouse: (-1.0, -1.0),
        accent_override: None,
        palette: if high_contrast() { Palette::current() } else { Palette::themed(dark) },
        surface: None,
        requests: Vec::new(),
        icons: Vec::new(),
        destroyed: true,
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.destroyed {
                let _ = DestroyWindow(self.hwnd);
            }
            for icon in self.icons.drain(..) {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

/// "Ctrl + Alt + I"
fn hotkey_label(hotkey: Hotkey) -> String {
    hotkey.to_string().replace('+', " + ")
}

#[test]
#[ignore] // 실제 설정 창을 표시하므로 대화형 Windows 세션에서만 실행한다.
fn settings_reopens_hidden_and_minimized_window() {
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, SW_HIDE, SW_MINIMIZE};

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }

    let gfx = Gfx::new().unwrap();
    let source = |_| Vec::new();
    let mut window = SettingsWindow::open(&gfx, Some(proc), &source, Page::General).unwrap();
    let hwnd = window.hwnd();
    assert!(unsafe { IsWindowVisible(hwnd) }.as_bool());
    for state in [SW_HIDE, SW_MINIMIZE] {
        unsafe { let _ = ShowWindow(hwnd, state); }
        assert!(unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() });
        window.focus(&gfx, &source, None);
        assert!(unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() });
    }
}

#[test]
fn settings_layout_fits_and_scrolls() {
    use mactatus_core::{settings::Settings, settings_ui::{self, Environment}};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
    let gfx = Gfx::new().unwrap();
    let settings = Settings { island_slots: [4, 5, 6, 1], ..Settings::default() };
    let env = Environment { version: env!("CARGO_PKG_VERSION").into(), ..Environment::default() };
    for page in Page::ALL {
        let items = settings_ui::page(page, &settings, &env);
        for (width, height) in [(600.0, 372.0), DEFAULT_SIZE, (1280.0, 800.0)] {
            let mut window = preview_window(items.clone(), page, true, 1.0);
            window.width = width;
            window.height = height;
            window.layout(&gfx);
            assert!(window.nav_rect(Page::ALL.len() - 1).bottom() <= height);
            for index in 0..window.items.len() {
                if !window.interactive(index) { continue; }
                let target = Target::Row(index);
                window.ensure_visible(target);
                let place = window.placed[index];
                assert!(place.text_width >= 136.0 && place.control.right() <= place.rect.right());
                assert!(place.rect.y - window.scroll >= HEADER && place.rect.bottom() - window.scroll <= height);
                assert_eq!(window.hit(place.control.center_x(), place.control.center_y() - window.scroll), Some(target));
                assert_eq!(window.hit(place.control.center_x(), HEADER - 1.0), None);
            }
        }
        for dark in [false, true] {
            let (pixels, w, h) = still(&gfx, items.clone(), page, dark, 1.0).unwrap();
            assert_eq!(pixels.len(), (w * h * 4) as usize);
        }
    }
    drop(gfx);
    unsafe { CoUninitialize(); }
}
