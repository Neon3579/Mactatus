//! Windows 설정에서 읽는 모양: 작업 표시줄(시스템) 밝기·고대비·알림 영역 아이콘 크기.

use windows::Win32::Foundation::BOOL;
use windows::Win32::Graphics::Gdi::{COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SM_CXSMICON, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SPI_GETMESSAGEDURATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};
use mactatus_core::island::front::WINDOWS_MESSAGE_SECONDS;
use windows::core::{PCWSTR, w};

use crate::gfx::Color;
use crate::win::registry_dword;

/// 알림 영역 아이콘 색(작업 표시줄 밝기에 맞춤). Windows 11 알림 영역 아이콘처럼 단색 글리프로 그리고,
/// 70% 이상이면 노랑, 90% 이상이면 빨강(Fluent 테마의 SystemFillColorCaution·Critical과 같은 값)을 쓴다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub glyph: Color,
    pub caution: Color,
    pub critical: Color,
    pub high_contrast: bool,
}

impl Look {
    /// 밝은 작업 표시줄(Fluent 라이트 테마의 글자·주의·위험 색).
    pub const LIGHT: Look =
        Look { glyph: Color { r: 0.0, g: 0.0, b: 0.0, a: 0xE4 as f32 / 255.0 }, caution: Color::hex(0x9D5D00), critical: Color::hex(0xC42B1C), high_contrast: false };

    /// 어두운 작업 표시줄(Fluent 다크 테마의 글자·주의·위험 색).
    pub const DARK: Look = Look { glyph: Color::WHITE, caution: Color::hex(0xFCE100), critical: Color::hex(0xFF99A4), high_contrast: false };

    /// 지금 작업 표시줄의 모양. 작업 표시줄 테마는 앱 테마와 따로 정할 수 있어서 SystemUsesLightTheme를 본다.
    pub fn current() -> Look {
        if high_contrast() {
            let text = window_text_color();
            return Look { glyph: text, caution: text, critical: text, high_contrast: true };
        }
        // 못 읽으면 어두운 작업 표시줄로 본다
        let light = registry_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme")
            .is_some_and(|value| value != 0);
        if light { Look::LIGHT } else { Look::DARK }
    }

    /// 흐린 바탕(게이지의 빈 부분·그래프 테두리).
    pub fn track(&self) -> Color {
        self.glyph.alpha(0.35)
    }

    /// 사용률에 맞는 색(고대비에서는 늘 글자 색).
    pub fn status(&self, fraction: f64) -> Color {
        if self.high_contrast {
            self.glyph
        } else if fraction >= 0.9 {
            self.critical
        } else if fraction >= 0.7 {
            self.caution
        } else {
            self.glyph
        }
    }
}

/// 고대비 테마가 켜져 있는지.
pub fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let read = unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.cbSize, Some(std::ptr::from_mut(&mut info).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && info.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0
}

/// 고대비 테마의 글자 색.
fn window_text_color() -> Color {
    system_color(COLOR_WINDOWTEXT)
}

/// 시스템 색(고대비 테마에서 쓴다).
pub fn system_color(index: SYS_COLOR_INDEX) -> Color {
    // COLORREF: 0x00BBGGRR
    let value = unsafe { GetSysColor(index) };
    Color::rgb(value as u8, (value >> 8) as u8, (value >> 16) as u8)
}

/// Windows 설정 → 접근성 → 시각 효과의 "애니메이션 효과"를 껐는지(동작 줄이기).
pub fn reduced_motion() -> bool {
    let mut enabled = BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(std::ptr::from_mut(&mut enabled).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && !enabled.as_bool()
}

/// Windows 설정 → 접근성 → 시각 효과에서 정한, 알림을 보여주는 시간(초). 못 읽으면 기본값.
pub fn message_seconds() -> u32 {
    let mut seconds = WINDOWS_MESSAGE_SECONDS;
    let read = unsafe {
        SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, Some(std::ptr::from_mut(&mut seconds).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    if read.is_ok() { seconds } else { WINDOWS_MESSAGE_SECONDS }
}

/// 작업 표시줄 배율에 맞는 작은 아이콘 크기(100%에서 16픽셀).
pub fn icon_size() -> i32 {
    let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.unwrap_or_default();
    let mut dpi = if taskbar.is_invalid() { 0 } else { unsafe { GetDpiForWindow(taskbar) } };
    if dpi == 0 {
        dpi = 96;
    }
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    if size > 0 { size } else { (16.0 * dpi as f64 / 96.0).round() as i32 }
}
