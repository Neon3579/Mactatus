//! 실제 창으로 하는 확인: 앞으로 나오고 돌아가기, 알림 카드·휠 호출·펼치기 애니메이션·바깥 클릭, 사용 안내·이름 풍선·지우기 질문.

use std::time::{Duration, Instant};

use mactatus_core::island::layout::COMPACT_HEIGHT;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOP, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_TIMER, WS_EX_TRANSPARENT,
};

use crate::gfx::Gfx;

use super::place::is_topmost;
use super::*;

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// 나오거나 들어가는 장면을 끝까지 보낸다.
fn finish_slide(island: &mut Island, gfx: &Gfx, data: &IslandData) {
    let start = Instant::now() - Duration::from_millis(300);
    if let Some(slide) = &mut island.slide {
        *slide = if slide.is_leaving() { Slide::leave(start) } else { Slide::enter(start) };
        island.frame(gfx, data);
    }
    assert!(island.slide.is_none());
}

fn clicks_pass_through(island: &Island) -> bool {
    unsafe { GetWindowLongPtrW(island.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 }
}

/// 요약이 놓이는 자리를 덮는 보통 창.
struct Cover(HWND);

impl Cover {
    fn over(island: &Island) -> Cover {
        const CLASS: PCWSTR = w!("Mactatus.TestCover");
        let place = &island.placement;
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class);
            let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(style, CLASS, None, WS_POPUP, place.center_x - 400, place.monitor_top, 800, 300, None, None, instance, None).unwrap();
            SetWindowPos(hwnd, HWND_TOP, place.center_x - 400, place.monitor_top, 800, 300, SWP_NOACTIVATE | SWP_SHOWWINDOW).unwrap();
            Cover(hwnd)
        }
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0).unwrap(); }
    }
}

/// 휠·알림·바뀐 내용·펼치기 모두 다른 창 뒤에서 같은 모습으로 나왔다가 같은 모습으로 돌아간다.
/// 유리 효과를 쓰지 않지만 실제 HWND를 만들므로 대화형 세션에서만 명시적으로 실행한다.
#[test]
#[ignore]
fn native_island_front() {
    unsafe { OleInitialize(None).unwrap(); }
    {
        let gfx = Gfx::new().unwrap();
        let settings = mactatus_core::settings::Settings { island_theme: 0, ..Default::default() };
        let options = Options { hover_expand: true, hotzone: true, hide_in_full_screen: false, on_desktop: true, raise_ms: 5000 };
        let now = mactatus_core::time::now_ms();
        // 예시 자료는 파일을 받는 중이라 요약에 다운로드가 보인다
        let modules = crate::modules::Modules::sample(now);
        let data = IslandData { settings: &settings, usage: &Default::default(), snapshot: None, history: &Default::default(),
            modules: &modules, hotkey_failed: false, now };
        let mut island = Island::create(Some(proc), options).unwrap();
        island.reduced_motion = false;
        island.start(&gfx, &data);
        let cover = Cover::over(&island);

        let behind = |island: &Island| !island.raised && !is_topmost(island.hwnd) && !clicks_pass_through(island)
            && island.slide.is_none() && island.call.is_none() && island.view.flash.is_none() && !island.view.expanded;
        let in_front = |island: &Island| island.raised && is_topmost(island.hwnd) && !clicks_pass_through(island) && !island.leaving();
        let going_back = |island: &Island| island.leaving() && is_topmost(island.hwnd) && clicks_pass_through(island);
        let warning = || Flash::usage(true, "한도 알림".into());
        let status = || Flash { tab: None, duration_ms: 1500, ..Flash::usage(false, "Caps Lock".into()) };
        let title = |island: &Island| island.view.flash.as_ref().map(|flash| flash.title.clone()).unwrap_or_default();
        let wheel = |island: &mut Island, down: bool| { island.handle(&gfx, &data, hotzone::MESSAGE, WPARAM(usize::from(down)), LPARAM(0)); };
        assert!(behind(&island) && !island.uncovered(), "평소에는 다른 창 뒤");

        // 무엇 때문에 나오든 순서가 같다: 내려오며 나타나고, 때가 되면 올라가며 사라지고, 다시 창 뒤에 있다
        for (name, timer) in [("휠", TIMER_SINK), ("알림", TIMER_FLASH), ("바뀐 내용", TIMER_SINK)] {
            match name {
                "휠" => wheel(&mut island, true),
                "알림" => assert!(island.flash(&gfx, &data, warning())),
                _ => island.glance(&gfx, &data, Tab::Downloads),
            }
            assert!(in_front(&island) && island.slide.is_some(), "{name}: 내려오며 나타남");
            assert!(!island.expands_on_hover(), "{name}: 다른 창 위에서는 눌러야 펼침");
            finish_slide(&mut island, &gfx, &data);
            assert!(in_front(&island), "{name}: 앞에 머묾");
            island.timer(&gfx, &data, timer);
            assert!(going_back(&island), "{name}: 올라가며 사라지고 클릭은 아래 창으로");
            assert_eq!(island.view.flash.is_some(), name == "알림", "카드는 카드인 채로 들어감");
            finish_slide(&mut island, &gfx, &data);
            assert!(behind(&island) && !island.uncovered(), "{name}: 다시 창 뒤");
        }

        // 요약에 보이지 않는 내용이 바뀌었거나, 끄면 나오지 않는다
        island.glance(&gfx, &data, Tab::Media);
        assert!(behind(&island), "음악은 지금 요약에 없음");
        for off in [
            mactatus_core::settings::Settings { island_changes: false, ..settings.clone() },
            mactatus_core::settings::Settings { island_alerts: false, ..settings.clone() },
        ] {
            let data = IslandData { settings: &off, usage: &Default::default(), snapshot: None, history: &Default::default(),
                modules: &modules, hotkey_failed: false, now };
            island.glance(&gfx, &data, Tab::Downloads);
            assert!(behind(&island), "설정에서 끔");
        }

        // 들어가는 중에 새 알림이 오면 그 자리에서 되돌아 나온다. 그전에 누른 클릭은 사라지던 카드의 것이 아니다
        island.flash(&gfx, &data, status());
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(going_back(&island));
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            island.handle(&gfx, &data, msg, WPARAM(0), LPARAM((15 << 16) | 40));
        }
        assert!(going_back(&island));
        island.flash(&gfx, &data, warning());
        assert!(in_front(&island) && title(&island) == "한도 알림");
        // 상태 표시에 밀린 카드는 이어서 다시 보인다. 휠을 올리면 무엇이든 돌아간다
        island.flash(&gfx, &data, status());
        assert_eq!(title(&island), "Caps Lock");
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(in_front(&island) && title(&island) == "한도 알림");
        wheel(&mut island, false);
        assert!(going_back(&island));
        finish_slide(&mut island, &gfx, &data);
        assert!(behind(&island));

        // 저절로 나온 카드가 가만히 있던 마우스 밑에 깔려도 올려 둔 것이 아니다. 움직이면 그동안 머문다
        island.flash(&gfx, &data, warning());
        let inside = LPARAM((15 << 16) | 40);
        island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), inside);
        assert!(!island.mouse_inside);
        island.resting = None;
        island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), inside);
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(island.mouse_inside && in_front(&island), "읽는 동안 머묾");
        island.mouse_left(&gfx, &data);
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(going_back(&island));
        finish_slide(&mut island, &gfx, &data);

        // 휠로 부른 요약: 알림이 와도 끝나면 요약으로 돌아오고, 다른 곳을 누르면 들어간다
        wheel(&mut island, true);
        island.flash(&gfx, &data, warning());
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(in_front(&island) && island.call == Some(Call::Wheel) && island.view.flash.is_none());
        island.handle(&gfx, &data, OUTSIDE_CLICK, WPARAM(0), LPARAM(0));
        assert!(going_back(&island));
        finish_slide(&mut island, &gfx, &data);
        assert!(behind(&island));

        // 펼쳤다 접어도 같다. 접는 사이에 온 알림은 앞에서 보여준다
        island.expand(&gfx, &data, Some(Tab::System));
        assert!(in_front(&island));
        island.animate_to(&gfx, &data, false);
        island.collapse(&gfx, &data, true);
        assert!(in_front(&island), "줄어드는 장면은 앞에서");
        island.flash(&gfx, &data, status());
        island.animate_to(&gfx, &data, false);
        assert!(in_front(&island) && island.view.flash.is_some());
        island.timer(&gfx, &data, TIMER_FLASH);
        finish_slide(&mut island, &gfx, &data);
        assert!(behind(&island));
        island.expand(&gfx, &data, Some(Tab::System));
        island.animate_to(&gfx, &data, false);
        island.collapse(&gfx, &data, true);
        island.animate_to(&gfx, &data, false);
        assert!(going_back(&island));
        finish_slide(&mut island, &gfx, &data);
        assert!(behind(&island));

        // 동작 줄이기: 장면 없이 바로
        island.reduced_motion = true;
        island.flash(&gfx, &data, warning());
        assert!(in_front(&island) && island.slide.is_none());
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(behind(&island));
        island.reduced_motion = false;

        // 화면이 잠기면 무엇이 나와 있든 바로 내려놓는다
        island.flash(&gfx, &data, warning());
        island.set_idle(&gfx, &data, true);
        assert!(behind(&island) && !island.flash(&gfx, &data, warning()));
        island.set_idle(&gfx, &data, false);

        // 바탕화면이 보이면 오르내리지 않고 그 자리에서 바뀐다(다른 창이 떠 있는 컴퓨터에서는 건너뛴다)
        drop(cover);
        if island.uncovered() {
            island.glance(&gfx, &data, Tab::Downloads);
            assert!(behind(&island), "이미 보임");
            island.flash(&gfx, &data, warning());
            assert!(in_front(&island) && island.slide.is_none());
            island.timer(&gfx, &data, TIMER_FLASH);
            assert!(behind(&island) && island.uncovered());
        } else {
            println!("바탕화면이 가려져 있어 건너뜀");
        }

        // 늘 맨 위에 두는 설정
        island.set_options(&gfx, &data, Options { on_desktop: false, ..options });
        assert!(is_topmost(island.hwnd) && !island.raised);
        island.flash(&gfx, &data, warning());
        assert!(island.slide.is_none());
        island.timer(&gfx, &data, TIMER_FLASH);
        assert!(is_topmost(island.hwnd) && island.slide.is_none() && island.view.flash.is_none());
    }
    shutdown_blur();
    unsafe { OleUninitialize(); }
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
        // 뒤에 다른 창이 있으면 올라가며 사라지고, 바탕화면이 보이면 그 자리에서 줄어든다
        finish_slide(&mut island, &gfx, &data);
        island.animate_to(&gfx, &data, false);
        assert!(island.view.flash.is_none() && !island.view.expanded && !island.raised);
        assert_eq!(island.height.value, COMPACT_HEIGHT as f32);

        let mut notice = short;
        notice.detail = Some("Test App".into());
        let down = LPARAM((32 << 16) | 96);
        let right = LPARAM((32 << 16) | 256);
        let opened = |island: &mut Island| island.take_commands().into_iter().any(|cmd|
            matches!(cmd, Command::OpenNotification { app_name, .. } if app_name == "Test App"));
        for action in [WM_TIMER, WM_MOUSEMOVE, WM_LBUTTONUP] {
            island.flash(&gfx, &data, notice.clone());
            // 합성한 메시지라 마우스는 그대로다. 움직인 것으로 친다
            island.resting = None;
            island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), down);
            island.handle(&gfx, &data, WM_LBUTTONDOWN, WPARAM(0), down);
            match action {
                WM_TIMER => island.timer(&gfx, &data, TIMER_FLASH),
                _ => { island.handle(&gfx, &data, action, WPARAM(0), right); }
            }
            island.handle(&gfx, &data, WM_LBUTTONUP, WPARAM(0), down);
            assert!(!opened(&mut island) && !island.view.expanded);
            finish_slide(&mut island, &gfx, &data);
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
        assert!(opened(&mut island));
        finish_slide(&mut island, &gfx, &data);
        assert!(!island.showing_notice());
        island.mouse_left(&gfx, &data);
        island.animate_to(&gfx, &data, false);
        island.call_summary(&gfx, &data);
        island.handle(&gfx, &data, hotzone::MESSAGE, WPARAM(0), LPARAM(0));
        finish_slide(&mut island, &gfx, &data);
        assert!(island.call.is_none() && !island.raised);
        island.call_summary(&gfx, &data);
        finish_slide(&mut island, &gfx, &data);
        assert!(is_topmost(island.hwnd) && island.call == Some(Call::Wheel));
        assert!(island.summary_visible());
        let point = LPARAM((15 << 16) | 40);
        island.handle(&gfx, &data, WM_MOUSEMOVE, WPARAM(0), point);
        island.timer(&gfx, &data, TIMER_HOVER);
        island.timer(&gfx, &data, TIMER_SINK);
        assert!(island.shown_tab().is_none() && island.call == Some(Call::Wheel));
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            island.handle(&gfx, &data, msg, WPARAM(0), point);
        }
        assert_eq!(island.shown_tab(), Some(Tab::System));
        assert!(island.call.is_none());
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
        finish_slide(&mut island, &gfx, &data);
        assert!(!island.raised);
        island.mouse_left(&gfx, &data);
        island.reduced_motion = true;
        island.handle(&gfx, &data, hotzone::MESSAGE, WPARAM(1), LPARAM(0));
        assert!(island.call == Some(Call::Wheel) && island.shown_tab().is_none() && island.slide.is_none());
        island.timer(&gfx, &data, TIMER_SINK);
        assert!(island.call.is_none() && !island.raised);
        island.call_summary(&gfx, &data);
        island.set_idle(&gfx, &data, true);
        assert!(!island.blur.visible());
        island.frame(&gfx, &data);
        assert!(island.slide.is_none() && !island.raised && island.shown_tab().is_none());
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
