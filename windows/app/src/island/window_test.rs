//! 실제 창으로 하는 확인: 알림 카드·휠 호출·펼치기 애니메이션·바깥 클릭·높이, 사용 안내·이름 풍선·지우기 질문.

use std::time::Instant;

use mactatus_core::island::layout::COMPACT_HEIGHT;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_TIMER};

use crate::gfx::Gfx;

use super::place::is_topmost;
use super::*;

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// 실제 HWND와 D2D를 쓰므로 대화형 Windows 세션에서만 명시적으로 실행한다.
#[test]
#[ignore]
fn native_island_transitions() {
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
            modules: &modules, hotkey_failed: false, now: mactatus_core::time::now_ms() };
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

/// 사용 안내는 닫을 때까지 남아 있고 닫은 것을 한 번만 알린다. 글자 없는 버튼은 이름이 뜨고, 클립보드 지우기는 먼저 묻는다.
/// 유리 효과를 쓰지 않지만 실제 HWND를 만들므로 대화형 세션에서만 명시적으로 실행한다.
#[test]
#[ignore]
fn native_island_guide() {
    unsafe { OleInitialize(None).unwrap(); }
    {
        let gfx = Gfx::new().unwrap();
        let settings = mactatus_core::settings::Settings { island_theme: 0, ..Default::default() };
        let options = Options { hover_expand: false, hotzone: false, hide_in_full_screen: false, on_desktop: true, raise_ms: 3000 };
        let now = mactatus_core::time::now_ms();
        let modules = crate::modules::Modules::sample(now);
        let data = IslandData { settings: &settings, usage: &Default::default(), snapshot: None, history: &Default::default(),
            modules: &modules, hotkey_failed: false, now };
        let mut island = Island::create(Some(proc), options).unwrap();
        island.reduced_motion = true;
        island.start(&gfx, &data);
        let key = |island: &mut Island, key: VIRTUAL_KEY| { island.handle(&gfx, &data, WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(0)); };
        let closed = |island: &mut Island| island.take_commands().into_iter().filter(|command| matches!(command, Command::GuideClosed)).count();

        // 마우스가 벗어나거나 다른 곳을 눌러도, 화면이 잠겼다 풀려도 남아 있다
        island.show_guide(&gfx, &data);
        assert!(island.guiding() && island.view.interaction.focus == Some(guide_tab::START));
        island.active = false;
        island.mouse_left(&gfx, &data);
        island.timer(&gfx, &data, TIMER_LEAVE);
        island.handle(&gfx, &data, OUTSIDE_CLICK, WPARAM(0), LPARAM(0));
        assert!(island.guiding());
        island.set_idle(&gfx, &data, true);
        assert!(!island.view.expanded);
        island.set_idle(&gfx, &data, false);
        assert!(island.guiding() && closed(&mut island) == 0, "잠금이 풀리면 이어서 보여준다");
        // 시작하기(Enter) · Esc · 다른 탭으로 넘어가기는 닫은 것
        island.view.interaction.focus = Some(guide_tab::START);
        key(&mut island, VK_RETURN);
        assert!(!island.view.expanded && closed(&mut island) == 1);
        island.set_idle(&gfx, &data, true);
        island.set_idle(&gfx, &data, false);
        assert!(!island.view.expanded && closed(&mut island) == 0, "닫은 뒤에는 저절로 뜨지 않는다");
        island.show_guide(&gfx, &data);
        key(&mut island, VK_ESCAPE);
        assert!(!island.view.expanded && closed(&mut island) == 1);
        let tabs = data.tabs();
        for (key_code, tab) in [(VK_RIGHT, tabs[0]), (VK_LEFT, tabs[tabs.len() - 1])] {
            island.show_guide(&gfx, &data);
            island.view.interaction.focus = Some(Target::Tab(tabs[1]));
            key(&mut island, key_code);
            assert_eq!((island.shown_tab(), closed(&mut island)), (Some(tab), 1), "안내에서 화살표는 첫 탭·마지막 탭으로");
        }

        // 이름 풍선: 잠시 올려 두면 뜨고, 옮기거나 누르면 사라진다
        island.select(&gfx, &data, Tab::Clipboard);
        let at = |island: &Island, target: Target| {
            let rect = island.view.hits.iter().find(|hit| hit.target == target).unwrap().rect;
            let [x, y] = [rect.center_x(), rect.center_y()].map(|value| (value * island.placement.scale) as isize);
            LPARAM((y << 16) | x)
        };
        let (layout, clear) = (Target::Action(Tab::Clipboard, 1), clipboard_tab::CLEAR);
        for target in [layout, clear] {
            let point = at(&island, target);
            island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), point);
            assert_eq!(island.view.interaction.tip, None, "옮기면 앞의 이름은 사라진다");
            island.timer(&gfx, &data, TIMER_TIP);
            assert_eq!(island.view.interaction.tip, Some(target));
        }
        let point = at(&island, clear);
        island.handle(&gfx, &data, WM_LBUTTONDOWN, WPARAM(0), point);
        island.timer(&gfx, &data, TIMER_TIP);
        assert_eq!(island.view.interaction.tip, None);

        // 지우기는 먼저 묻고, 같은 자리를 또 누르면 취소다
        let asked = |island: &mut Island| island.take_commands().iter().any(|command| matches!(command, Command::Activate(target) if *target == clipboard_tab::CLEAR_YES));
        island.handle(&gfx, &data, WM_LBUTTONUP, WPARAM(0), point);
        assert!(island.view.clip_clearing && !asked(&mut island));
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            island.handle(&gfx, &data, msg, WPARAM(0), point);
        }
        assert!(!island.view.clip_clearing && !asked(&mut island));
        // Esc와 탭 바꾸기는 질문만 닫는다
        island.activate(&gfx, &data, clear);
        key(&mut island, VK_ESCAPE);
        assert!(!island.view.clip_clearing && island.view.expanded && !asked(&mut island));
        island.activate(&gfx, &data, clear);
        island.select(&gfx, &data, Tab::System);
        island.select(&gfx, &data, Tab::Clipboard);
        assert!(!island.view.clip_clearing && !asked(&mut island));
        island.activate(&gfx, &data, clear);
        island.activate(&gfx, &data, clipboard_tab::CLEAR_YES);
        assert!(!island.view.clip_clearing && asked(&mut island));
    }
    shutdown_blur();
    unsafe { OleUninitialize(); }
}
