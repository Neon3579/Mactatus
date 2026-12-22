use super::*;
use crate::gfx::{Color, Rect};
use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, BitBlt, CAPTUREBLT, GetDC, HDC, ReleaseDC, SRCCOPY};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WS_EX_TOPMOST,
};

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
            Color::hex(0xF6FAFF).alpha(0.24),
        );
    })
    .unwrap();
    let front = popup();
    present(front.0, &tint, p);
    let mut blur = blur::Blur::default();
    let before = sample(&gfx, p, w, h);
    // 그림자 없이 순수 블러·채도 효과와 모서리 바깥 픽셀 무결성을 검증한다.
    blur.apply(front.0, 56, blur::GlassMode::Liquid, true, 1.0, false, false, None);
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
    assert!(contrast(&before) > 100);
    assert!(contrast(&after) < contrast(&before) / 5);
    assert!(px(&changed, 380, 80) - px(&changed, 100, 80) > 120);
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

    // 실제 파란 웨이브 배경 위에 Liquid Glass(블러+채도+둥근 그림자+입체 스페큘러)를 합성해 시각 확인한다.
    if let Some(shot_dir) = std::env::var_os("MACTATUS_REAL_GLASS_SHOT") {
        let dir = std::path::PathBuf::from(shot_dir);
        let _ = std::fs::create_dir_all(&dir);
        for (name, light_bg) in [("light-wave", true), ("dark-wave", false)] {
            let (bw, bh) = (760, 440);
            let wave_surf = Surface::new(&gfx, bw, bh).unwrap();
            wave_surf
                .draw(&gfx, 1.0, |canvas| {
                    canvas.glass_preview_backdrop(
                        Rect::new(0.0, 0.0, bw as f32, bh as f32),
                        0.0,
                        Color::hex(0x00A8FF),
                        !light_bg,
                    );
                    // 날카로운 대각선 리본을 그려 블러·투명도가 한눈에 보이게 한다.
                    let ribbon = if light_bg { Color::hex(0x0B5BFF) } else { Color::hex(0x22B8FF) };
                    for i in 0..7 {
                        let y0 = 90.0 + i as f32 * 44.0;
                        canvas.line(0.0, y0 + 80.0, bw as f32, y0 - 70.0, ribbon.alpha(0.85), 14.0);
                    }
                    let accent_line = if light_bg { Color::hex(0xFF5CA8) } else { Color::hex(0xA855F7) };
                    canvas.line(0.0, 320.0, bw as f32, 110.0, accent_line.alpha(0.75), 18.0);
                })
                .unwrap();
            let wave_win = popup();
            let wave_at = POINT { x: 160, y: 120 };
            present(wave_win.0, &wave_surf, wave_at);

            let settings = mactatus_core::settings::Settings {
                island_theme: 1,
                island_opacity: 70,
                island_rings: true,
                island_colors: true,
                ..Default::default()
            };
            let modules = crate::modules::Modules::new(HWND::default(), std::sync::Arc::new(|_| {}));
            let (snap, hist) = crate::metrics::sample_rounds(5, 2);
            let data = IslandData {
                settings: &settings,
                usage: &Default::default(),
                snapshot: snap.as_ref(),
                history: &hist,
                modules: &modules,
                hotkey_failed: false,
                now: mactatus_core::time::now_ms(),
            };
            for (kind, still) in [("pill", Still::Compact), ("system", Still::Expanded(Tab::System))] {
                let (iw, ih, px_buf) = render_still_for(&gfx, &data, still, 1.0, light_bg).unwrap();
                let card_surf = Surface::new(&gfx, iw, ih).unwrap();
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        px_buf.as_ptr(),
                        card_surf.pixels().as_ptr().cast_mut(),
                        px_buf.len(),
                    );
                }
                let card_win = popup();
                let at = POINT {
                    x: wave_at.x + (bw - iw) / 2,
                    y: wave_at.y + (bh - ih) / 2,
                };
                present(card_win.0, &card_surf, at);
                let mut gblur = blur::Blur::default();
                let d = ih.min(56);
                gblur.apply(card_win.0, d, blur::GlassMode::Liquid, light_bg, 1.0, true, false, None);
                let captured = sample(&gfx, wave_at, bw, bh);
                // BitBlt 결과의 알파를 불투명(255)으로 맞춰 PNG로 저장한다.
                let mut out = captured.pixels().to_vec();
                for chunk in out.as_chunks_mut::<4>().0 {
                    chunk[3] = 255;
                }
                let _ = crate::image::save_png(
                    &dir.join(format!("real-{name}-{kind}.png")),
                    bw as u32,
                    bh as u32,
                    &out,
                );
                gblur.clear();
            }
        }
    }

    blur.clear();
    assert!(!blur.visible());
    let plain = sample(&gfx, p, w, h);
    assert_eq!(px(&plain, 2, 2), 20);
    assert_eq!(px(&plain, w - 3, 2), 255);
}
