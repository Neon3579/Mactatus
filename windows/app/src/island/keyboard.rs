//! 아일랜드의 키보드: 단축키, 포커스 이동, 클립보드 검색 칸의 글자, 쓰던 앱에 키보드 돌려주기.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::Ime::{GCS_COMPSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};

use crate::gfx::Gfx;

use super::{Island, IslandData, Tab, Target, clipboard_tab};

/// 검색어 최대 길이(글자)
const SEARCH_MAX: usize = 200;

impl Island {
    /// 처리했으면 true.
    pub(super) fn key_down(&mut self, gfx: &Gfx, data: &IslandData, key: u16) -> bool {
        let pressed = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
        if self.hide_tip() {
            self.render_if_settled(gfx, data);
        }
        match key {
            _ if key == VK_ESCAPE.0 && self.view.clip_clearing => self.ask_clear(gfx, data, false),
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

    /// 검색 칸에 글자를 치는 중.
    pub(super) fn typing(&self) -> bool {
        self.view.expanded && self.view.selected == Some(Tab::Clipboard) && self.view.interaction.focus == Some(Target::Search)
    }

    /// WM_CHAR: 검색어를 고친다(Backspace 지우기 · Ctrl+V 붙여넣기 · Ctrl+Backspace 모두 지우기).
    pub(super) fn typed(&mut self, gfx: &Gfx, data: &IslandData, code: u32) {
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

    pub(super) fn search_changed(&mut self, gfx: &Gfx, data: &IslandData) {
        self.view.clip_clearing = false;
        self.view.scroll = 0.0;
        self.measure(gfx, data);
        self.animate_to(gfx, data, true);
    }

    pub(super) fn clear_search(&mut self) {
        self.view.clip_clearing = false;
        self.view.clip_preview = None;
        self.view.search.clear();
        self.view.composing.clear();
    }

    /// 클립보드 검색 칸: 글자를 받으려면 창이 키보드를 가져야 한다.
    pub(super) fn focus_search(&mut self, gfx: &Gfx, data: &IslandData) {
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

    /// 옆 탭으로(끝에서는 반대쪽 끝으로). 탭 줄에 없는 사용 안내에서는 첫 탭이나 마지막 탭으로.
    fn select_neighbor(&mut self, gfx: &Gfx, data: &IslandData, step: isize) {
        let Some(current) = self.view.selected else { return };
        let tabs = data.tabs();
        let index = tabs.iter().position(|tab| *tab == current).map_or(if step > 0 { -1 } else { 0 }, |index| index as isize);
        let next = tabs[(index + step).rem_euclid(tabs.len() as isize) as usize];
        self.view.interaction.focus = Some(Target::Tab(next));
        self.select(gfx, data, next);
    }

    /// 지금 키보드를 가진 앱(아일랜드는 평소 키보드를 빼앗지 않는다).
    pub(super) fn remember_foreground(&mut self) {
        let foreground = unsafe { GetForegroundWindow() };
        if !foreground.is_invalid() && foreground != self.hwnd {
            self.previous_foreground = foreground;
        }
    }

    pub(super) fn previous_foreground_alive(&self) -> bool {
        !self.previous_foreground.is_invalid() && unsafe { IsWindow(self.previous_foreground) }.as_bool()
    }

    /// 아일랜드가 키보드를 받았다면 원래 앱에 돌려준다(바로 이어서 쓸 수 있게).
    pub(super) fn return_foreground(&mut self) {
        unsafe {
            if GetForegroundWindow() == self.hwnd && self.previous_foreground_alive() {
                let _ = SetForegroundWindow(self.previous_foreground);
            }
        }
        self.active = false;
    }
}

/// 입력기로 조합 중인 글자.
pub(super) fn composition(hwnd: HWND) -> String {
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
