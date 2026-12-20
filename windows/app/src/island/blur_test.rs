use super::*;
use crate::gfx::Color;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{BitBlt, CAPTUREBLT, GetDC, ReleaseDC, SRCCOPY};

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn popup() -> Window {
    unsafe {
        Window(
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap(),
        )
    }
}

fn present(hwnd: HWND, pixels: &Surface, at: POINT) {
    let size = SIZE {
        cx: pixels.width,
        cy: pixels.height,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            HDC::default(),
            Some(&at),
            Some(&size),
            pixels.hdc(),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap();
    }
}

// 테스트 패턴을 덮은 작은 사각형에서만 실제 DWM 합성 결과를 읽는다.
fn sample(gfx: &Gfx, at: POINT, w: i32, h: i32) -> Surface {
    for _ in 0..35 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
    }
    let result = Surface::new(gfx, w, h).unwrap();
    unsafe {
        DwmFlush().unwrap();
        let dc = GetDC(None);
        let copy = BitBlt(result.hdc(), 0, 0, w, h, dc, at.x, at.y, SRCCOPY | CAPTUREBLT);
        ReleaseDC(None, dc);
        copy.unwrap();
        let _ = windows::Win32::Graphics::Gdi::GdiFlush();
    }
    result
}

// WinRT 합성기와 OLE는 앱과 마찬가지로 단일 UI 스레드에서 함께 검증한다.
pub(super) fn glass_composition() {
    let gfx = Gfx::new().unwrap();
    let p = POINT { x: 200, y: 180 };
    let (w, h) = (480, 160);
    let pattern = Surface::new(&gfx, w + 160, h + 160).unwrap();
    pattern
        .draw(&gfx, 1.0, |canvas| {
            canvas.fill_rect(
                Rect::new(0.0, 0.0, (w + 160) as f32, (h + 160) as f32),
                Color::hex(0x061424),
            );
            for x in (4..640).step_by(8) {
                canvas.fill_rect(Rect::new(x as f32, 0.0, 4.0, (h + 160) as f32), Color::WHITE);
            }
        })
        .unwrap();
    let back = popup();
    present(
        back.0,
        &pattern,
        POINT {
            x: p.x - 80,
            y: p.y - 80,
        },
    );
    let tint = Surface::new(&gfx, w, h).unwrap();
    tint.draw(&gfx, 1.0, |canvas| {
        canvas.fill_rounded(
            Rect::new(0.0, 0.0, w as f32, h as f32),
            28.0,
            Color::hex(0x192436).alpha(0.7),
        );
    })
    .unwrap();
    let front = popup();
    present(front.0, &tint, p);
    let mut blur = blur::Blur::default();
    let before = sample(&gfx, p, w, h);
    blur.apply(front.0, 56);
    assert!(blur.visible());
    let after = sample(&gfx, p, w, h);
    // 큰 면의 색은 바뀌고 가는 줄무늬만 사라져야 한다.
    pattern
        .draw(&gfx, 1.0, |canvas| {
            canvas.fill_rect(
                Rect::new(0.0, 0.0, (w + 160) as f32, (h + 160) as f32),
                Color::hex(0x061424),
            );
            canvas.fill_rect(Rect::new(320.0, 0.0, 320.0, 320.0), Color::WHITE);
        })
        .unwrap();
    // 배경의 z 순서는 유지한 채 내용만 갱신한다.
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    unsafe {
        UpdateLayeredWindow(
            back.0,
            HDC::default(),
            None,
            Some(&SIZE {
                cx: pattern.width,
                cy: pattern.height,
            }),
            pattern.hdc(),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .unwrap();
    }
    let changed = sample(&gfx, p, w, h);
    let px = |s: &Surface, x: i32, y: i32| s.pixels()[((y * w + x) * 4 + 1) as usize] as i32;
    let contrast = |s: &Surface| (px(s, 222, 80) - px(s, 226, 80)).abs();
    for s in [&before, &after] {
        println!(
            "corners={:?}, stripe={:?} solid={} contrast={}",
            [(2, 2), (w - 3, 2), (2, h - 3), (w - 3, h - 3)].map(|(x, y)| px(s, x, y)),
            (220..228).map(|x| px(s, x, 80)).collect::<Vec<_>>(),
            px(s, 30, 80),
            contrast(s)
        );
    }
    println!("changed left={} right={}", px(&changed, 100, 80), px(&changed, 380, 80));
    assert!(contrast(&before) > 45);
    assert!(contrast(&after) < contrast(&before) / 3);
    assert!(px(&changed, 380, 80) - px(&changed, 100, 80) > 35);
    for x in 0..28 {
        for y in 0..28 {
            if (28 - x) * (28 - x) + (28 - y) * (28 - y) <= 30 * 30 {
                continue;
            }
            for (i, j) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                let k = ((j * w + i) * 4) as usize;
                assert_eq!(&before.pixels()[k..k + 3], &after.pixels()[k..k + 3]);
            }
        }
    }
    blur.clear();
    assert!(!blur.visible());
    let plain = sample(&gfx, p, w, h);
    assert_eq!(px(&plain, 2, 2), 20);
    assert_eq!(px(&plain, w - 3, 2), 255);
}
