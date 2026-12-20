//! Windows Composition으로 실시간 GPU 배경 흐림·채도 보정·가장자리 광학 베젤·둥근 그림자를 합성한다.
//! - 중심 본체: `HostBackdropBrush` → `GaussianBlur(SPEED)` → `Saturation`
//! - Liquid Glass 가장자리 광학 띠: `HostBackdropBrush` → 약한 `GaussianBlur` → 높은 `Saturation`
//!   → `ColorMatrix`(가장자리 광학 휘도 보정)
//!
//! 하나의 재사용 창과 캐시된 효과 브러시로 펼침·접힘·탭 전환 애니메이션 중에도 60 FPS로 갱신한다.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::atomic::{AtomicU32, Ordering, fence};

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffect_Vtbl, IGraphicsEffectSource,
};
use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::UI::Color as UiColor;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectSourceParameter, CompositionRoundedRectangleGeometry,
    CompositionVisualSurface, Compositor, ContainerVisual, DropShadow, ShapeVisual, SpriteVisual,
};
use windows::Win32::Foundation::{BOOL, E_INVALIDARG, E_NOINTERFACE, E_POINTER, HWND, RECT, S_OK};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED;
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation,
    D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Vtbl,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
    DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{
    GUID, HRESULT, HSTRING, IInspectable, IInspectable_Vtbl, IUnknown, IUnknown_Vtbl, Interface,
    PCWSTR, Result, w,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlassMode {
    Liquid,
    Frosted,
}

// 아일랜드를 껐다 켜도 UI 스레드 큐·합성기·효과 브러시를 재사용한다.
thread_local! {
    static BRUSHES: std::cell::RefCell<HashMap<(GlassMode, i32), CompositionBrush>> =
        std::cell::RefCell::new(HashMap::new());
    static RIM_BRUSHES: std::cell::RefCell<HashMap<i32, CompositionBrush>> =
        std::cell::RefCell::new(HashMap::new());
    static COMPOSITOR: std::cell::RefCell<Option<Compositor>> = const { std::cell::RefCell::new(None) };
    static QUEUE: std::cell::RefCell<Option<DispatcherQueueController>> = const { std::cell::RefCell::new(None) };
}

pub fn shutdown() {
    RIM_BRUSHES.with(|slot| slot.borrow_mut().clear());
    BRUSHES.with(|slot| slot.borrow_mut().clear());
    if let Some(c) = COMPOSITOR.with(|slot| slot.take()) {
        let _ = c.Close();
    }
    let Some(queue) = QUEUE.with(|slot| slot.take()) else {
        return;
    };
    let Ok(task) = queue.ShutdownQueueAsync() else { return };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut msg = MSG::default();
    while task.Status().ok() == Some(windows::Foundation::AsyncStatus::Started)
        && std::time::Instant::now() < deadline
    {
        unsafe {
            if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }
}

/// 아일랜드 바로 아래 바깥 1픽셀 가로 띠를 한 번만 BitBlt해 평균 밝기(0.0~1.0)를 계산한다.
/// GetPixel 반복 대신 단일 전송을 써서 DWM 스톨을 ~10배 줄이고, 픽셀은 저장하지 않는다.
pub fn sample_backdrop_luminance(front: HWND, scale: f32) -> Option<f32> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(front, &mut r).ok()? };
    let pad = (10.0 * scale.max(1.0)).round() as i32;
    let width = (r.right - r.left).clamp(16, 1280);
    let sample_y = r.bottom + pad;
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        if mem.is_invalid() {
            ReleaseDC(None, screen);
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return None;
        };
        let old = SelectObject(mem, bitmap);
        let ok = BitBlt(mem, 0, 0, width, 1, screen, r.left, sample_y, SRCCOPY).is_ok();
        let lum = if ok && !bits.is_null() {
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (width * 4) as usize);
            let mut sum = 0.0_f32;
            let samples = 8;
            for i in 0..samples {
                let x = ((width - 1) * i) / (samples - 1);
                let p = (x * 4) as usize;
                let b = pixels[p] as f32 / 255.0;
                let g = pixels[p + 1] as f32 / 255.0;
                let red = pixels[p + 2] as f32 / 255.0;
                sum += 0.2126 * red + 0.7152 * g + 0.0722 * b;
            }
            Some(sum / samples as f32)
        } else {
            None
        };
        SelectObject(mem, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        lum
    }
}

#[derive(Default)]
pub struct Blur {
    layer: Option<Layer>,
    shown: bool,
    unavailable: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct State {
    bounds: RECT,
    diameter: i32,
    mode: GlassMode,
    light: bool,
    shadow: bool,
    inset_px: i32,
    scale_x100: i32,
}

struct Layer {
    hwnd: HWND,
    win_rect: RECT,
    state: State,
    target: Option<DesktopWindowTarget>,
    root: ContainerVisual,
    rim_sprite: SpriteVisual,
    rim_clip_geo: CompositionRoundedRectangleGeometry,
    has_rim: bool,
    sprite: SpriteVisual,
    clip_geo: CompositionRoundedRectangleGeometry,
    shadow_host: SpriteVisual,
    shadow_visual: ShapeVisual,
    shadow_geo: CompositionRoundedRectangleGeometry,
    shadow_surface: CompositionVisualSurface,
    shadow: DropShadow,
    shadow_size: (i32, i32, i32),
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            if let Some(target) = self.target.take() {
                let _ = target.Close();
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Blur {
    /// 창을 파괴하지 않고 숨겨 다음 펼침 때 즉시(0.1ms 미만) 재표시한다.
    pub fn clear(&mut self) {
        if self.shown
            && let Some(layer) = &self.layer
        {
            unsafe {
                let _ = ShowWindow(layer.hwnd, SW_HIDE);
            }
        }
        self.shown = false;
    }

    #[cfg(test)]
    pub fn visible(&self) -> bool {
        self.shown && self.layer.is_some()
    }

    /// 디스플레이 배율 변경이나 종료 시에만 창과 브러시를 완전히 재생성한다.
    pub fn reset(&mut self) {
        self.shown = false;
        self.layer = None;
        self.unavailable = false;
    }

    pub fn align(&self, front: HWND) {
        if self.shown
            && let Some(layer) = &self.layer
        {
            unsafe {
                let _ = SetWindowPos(
                    layer.hwnd,
                    front,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }

    /// 현재 아일랜드 창에 맞춰 블러·광학 가장자리·채도·그림자를 즉시 갱신한다.
    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        &mut self,
        front: HWND,
        d: i32,
        mode: GlassMode,
        light: bool,
        scale: f32,
        shadow: bool,
        animating: bool,
        envelope: Option<RECT>,
    ) {
        if self.unavailable {
            return;
        }
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(front, &mut bounds) }.is_err() {
            self.clear();
            return;
        }
        let scale = scale.max(0.5);
        let scale_x100 = (scale * 100.0).round() as i32;
        let state = State {
            bounds,
            diameter: d,
            mode,
            light,
            shadow: shadow && !animating,
            inset_px: if animating { 2 } else { 1 },
            scale_x100,
        };
        if self.shown && self.layer.as_ref().is_some_and(|layer| layer.state == state) {
            return;
        }
        let need_rect = window_rect_for(bounds, envelope, shadow, scale);
        if self.layer.is_none() {
            match create_layer(front, need_rect, state, scale) {
                Ok(layer) => {
                    self.layer = Some(layer);
                    self.shown = true;
                }
                Err(_) => {
                    self.unavailable = true;
                    mactatus_core::log::error(
                        "island",
                        "Windows 배경 흐림을 사용할 수 없어 반투명 표면으로 표시합니다.",
                    );
                }
            }
            return;
        }
        let Some(layer) = self.layer.as_mut() else { return };
        if update_layer(layer, front, need_rect, state, scale, animating, !self.shown).is_ok() {
            self.shown = true;
        } else {
            self.reset();
        }
    }
}

fn window_rect_for(bounds: RECT, envelope: Option<RECT>, shadow: bool, scale: f32) -> RECT {
    let base = match envelope {
        Some(env) => RECT {
            left: bounds.left.min(env.left),
            top: bounds.top.min(env.top),
            right: bounds.right.max(env.right),
            bottom: bounds.bottom.max(env.bottom),
        },
        None => bounds,
    };
    if !shadow {
        return base;
    }
    let pad_x = (16.0 * scale).round() as i32;
    let pad_top = (6.0 * scale).round() as i32;
    let pad_bottom = (22.0 * scale).round() as i32;
    RECT {
        left: base.left - pad_x,
        top: base.top - pad_top,
        right: base.right + pad_x,
        bottom: base.bottom + pad_bottom,
    }
}

fn contains_rect(outer: RECT, inner: RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

fn compositor() -> Result<Compositor> {
    unsafe {
        if DispatcherQueue::GetForCurrentThread().is_err() {
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            QUEUE.with(|slot| *slot.borrow_mut() = Some(queue));
        }
    }
    COMPOSITOR.with(|slot| -> Result<Compositor> {
        if let Some(c) = slot.borrow().as_ref() {
            return Ok(c.clone());
        }
        let c = Compositor::new()?;
        *slot.borrow_mut() = Some(c.clone());
        Ok(c)
    })
}

fn cached_brush(c: &Compositor, mode: GlassMode, scale: f32, scale_x100: i32) -> Result<CompositionBrush> {
    if let Some(brush) = BRUSHES.with(|slot| slot.borrow().get(&(mode, scale_x100)).cloned()) {
        return Ok(brush);
    }
    let brush = match create_glass_backdrop_brush(c, mode, scale) {
        Ok(brush) => brush,
        Err(err) => {
            #[cfg(test)]
            eprintln!("create_glass_backdrop_brush fallback: {err:?}");
            let _ = err;
            c.CreateHostBackdropBrush()?.cast()?
        }
    };
    BRUSHES.with(|slot| {
        slot.borrow_mut().insert((mode, scale_x100), brush.clone());
    });
    Ok(brush)
}

fn cached_rim_brush(c: &Compositor, scale: f32, scale_x100: i32) -> Option<CompositionBrush> {
    if let Some(brush) = RIM_BRUSHES.with(|slot| slot.borrow().get(&scale_x100).cloned()) {
        return Some(brush);
    }
    match create_optical_rim_brush(c, scale) {
        Ok(brush) => {
            RIM_BRUSHES.with(|slot| {
                slot.borrow_mut().insert(scale_x100, brush.clone());
            });
            Some(brush)
        }
        Err(err) => {
            #[cfg(test)]
            eprintln!("create_optical_rim_brush fallback: {err:?}");
            let _ = err;
            None
        }
    }
}

fn create_layer(front: HWND, win_rect: RECT, state: State, scale: f32) -> Result<Layer> {
    unsafe {
        let c = compositor()?;
        let win_w = (win_rect.right - win_rect.left).max(1);
        let win_h = (win_rect.bottom - win_rect.top).max(1);
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            None,
            WS_POPUP | WS_DISABLED,
            win_rect.left,
            win_rect.top,
            win_w,
            win_h,
            None,
            None,
            None,
            None,
        )?;
        let yes = BOOL(1);
        for attr in [DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_TRANSITIONS_FORCEDISABLED] {
            DwmSetWindowAttribute(
                hwnd,
                attr,
                std::ptr::from_ref(&yes).cast(),
                size_of::<BOOL>() as u32,
            )?;
        }
        let interop: ICompositorDesktopInterop = c.cast()?;
        let target = interop.CreateDesktopWindowTarget(hwnd, true)?;

        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 { X: win_w as f32, Y: win_h as f32 })?;
        let children = root.Children()?;

        // 1) 그림자 비주얼(한 번 만들어 두고 크기·투명도만 바꾼다).
        let shadow_visual = c.CreateShapeVisual()?;
        let shadow_geo = c.CreateRoundedRectangleGeometry()?;
        let sprite_shape = c.CreateSpriteShapeWithGeometry(&shadow_geo)?;
        let white = UiColor { A: 255, R: 255, G: 255, B: 255 };
        sprite_shape.SetFillBrush(&c.CreateColorBrushWithColor(white)?)?;
        shadow_visual.Shapes()?.Append(&sprite_shape)?;
        let shadow_surface = c.CreateVisualSurface()?;
        shadow_surface.SetSourceVisual(&shadow_visual)?;
        let shadow_mask = c.CreateSurfaceBrushWithSurface(&shadow_surface)?;
        let shadow = c.CreateDropShadow()?;
        shadow.SetMask(&shadow_mask)?;
        let shadow_host = c.CreateSpriteVisual()?;
        shadow_host.SetShadow(&shadow)?;
        children.InsertAtTop(&shadow_host)?;

        // 2) Liquid Glass 외곽 광학 띠(약한 블러 + 높은 채도 + 미세 휘도 상승으로 볼록 유리 베젤감 구현).
        let rim_clip_geo = c.CreateRoundedRectangleGeometry()?;
        let rim_clip = c.CreateGeometricClipWithGeometry(&rim_clip_geo)?;
        let rim_brush = cached_rim_brush(&c, scale, state.scale_x100);
        let rim_sprite = c.CreateSpriteVisual()?;
        rim_sprite.SetClip(&rim_clip)?;
        let has_rim = if let Some(brush) = &rim_brush {
            rim_sprite.SetBrush(brush)?;
            true
        } else {
            false
        };
        children.InsertAtTop(&rim_sprite)?;

        // 3) 중심 본체 블러+채도 비주얼(Liquid Glass에서는 광학 띠 안쪽으로 3.6~4.8 DIP 들여 배치).
        let clip_geo = c.CreateRoundedRectangleGeometry()?;
        let clip = c.CreateGeometricClipWithGeometry(&clip_geo)?;
        let brush = cached_brush(&c, state.mode, scale, state.scale_x100)?;
        let sprite = c.CreateSpriteVisual()?;
        sprite.SetClip(&clip)?;
        sprite.SetBrush(&brush)?;
        children.InsertAtTop(&sprite)?;

        target.SetRoot(&root)?;

        let mut layer = Layer {
            hwnd,
            win_rect,
            state,
            target: Some(target),
            root,
            rim_sprite,
            rim_clip_geo,
            has_rim,
            sprite,
            clip_geo,
            shadow_host,
            shadow_visual,
            shadow_geo,
            shadow_surface,
            shadow,
            shadow_size: (0, 0, 0),
        };
        apply_visuals(&mut layer, state, scale)?;
        SetWindowPos(
            hwnd,
            front,
            win_rect.left,
            win_rect.top,
            win_w,
            win_h,
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )?;
        Ok(layer)
    }
}

fn update_layer(
    layer: &mut Layer,
    front: HWND,
    need_rect: RECT,
    state: State,
    scale: f32,
    animating: bool,
    was_hidden: bool,
) -> Result<()> {
    let c = compositor()?;
    if layer.state.mode != state.mode || layer.state.scale_x100 != state.scale_x100 {
        let brush = cached_brush(&c, state.mode, scale, state.scale_x100)?;
        layer.sprite.SetBrush(&brush)?;
        if layer.state.scale_x100 != state.scale_x100 {
            if let Some(rb) = cached_rim_brush(&c, scale, state.scale_x100) {
                layer.rim_sprite.SetBrush(&rb)?;
                layer.has_rim = true;
            } else {
                layer.has_rim = false;
            }
        }
    }

    let must_move = was_hidden
        || !contains_rect(layer.win_rect, need_rect)
        || (!animating && layer.win_rect != need_rect);

    if must_move {
        layer.win_rect = need_rect;
        let win_w = (need_rect.right - need_rect.left).max(1);
        let win_h = (need_rect.bottom - need_rect.top).max(1);
        layer.root.SetSize(Vector2 { X: win_w as f32, Y: win_h as f32 })?;
    }

    apply_visuals(layer, state, scale)?;
    layer.state = state;

    if must_move {
        let win_w = (layer.win_rect.right - layer.win_rect.left).max(1);
        let win_h = (layer.win_rect.bottom - layer.win_rect.top).max(1);
        let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if was_hidden {
            flags |= SWP_SHOWWINDOW;
        }
        unsafe {
            SetWindowPos(
                layer.hwnd,
                front,
                layer.win_rect.left,
                layer.win_rect.top,
                win_w,
                win_h,
                flags,
            )?;
        }
    }
    Ok(())
}

fn apply_visuals(layer: &mut Layer, state: State, scale: f32) -> Result<()> {
    let w = (state.bounds.right - state.bounds.left).max(1);
    let h = (state.bounds.bottom - state.bounds.top).max(1);
    let ox = (state.bounds.left - layer.win_rect.left) as f32;
    let oy = (state.bounds.top - layer.win_rect.top) as f32;
    let size = Vector2 { X: w as f32, Y: h as f32 };
    let origin = Vector3 { X: ox, Y: oy, Z: 0.0 };
    let inset = state.inset_px as f32;
    let outer_radius = (state.diameter as f32 * 0.5 - inset).max(0.0);

    let use_optical_rim = state.mode == GlassMode::Liquid
        && layer.has_rim
        && w as f32 > 28.0 * scale
        && h as f32 > 20.0 * scale;

    if use_optical_rim {
        // gfx.rs의 유리 벽 두께 밴드(컴팩트 3.2 / 펼침 4.8 DIP) 중심에 맞춰 경계를 자연스럽게 녹인다.
        let rim_band = if h as f32 <= 60.0 * scale { 3.6 * scale } else { 4.8 * scale };
        layer.rim_sprite.SetIsVisible(true)?;
        layer.rim_sprite.SetOffset(origin)?;
        layer.rim_sprite.SetSize(size)?;
        layer.rim_clip_geo.SetOffset(Vector2 { X: inset, Y: inset })?;
        layer.rim_clip_geo.SetSize(Vector2 {
            X: (size.X - inset * 2.0).max(1.0),
            Y: (size.Y - inset * 2.0).max(1.0),
        })?;
        layer.rim_clip_geo.SetCornerRadius(Vector2 { X: outer_radius, Y: outer_radius })?;

        let core_inset = inset + rim_band;
        let core_radius = (outer_radius - rim_band).max(0.0);
        layer.sprite.SetOffset(origin)?;
        layer.sprite.SetSize(size)?;
        layer.clip_geo.SetOffset(Vector2 { X: core_inset, Y: core_inset })?;
        layer.clip_geo.SetSize(Vector2 {
            X: (size.X - core_inset * 2.0).max(1.0),
            Y: (size.Y - core_inset * 2.0).max(1.0),
        })?;
        layer.clip_geo.SetCornerRadius(Vector2 { X: core_radius, Y: core_radius })?;
    } else {
        layer.rim_sprite.SetIsVisible(false)?;
        layer.sprite.SetOffset(origin)?;
        layer.sprite.SetSize(size)?;
        layer.clip_geo.SetOffset(Vector2 { X: inset, Y: inset })?;
        layer.clip_geo.SetSize(Vector2 {
            X: (size.X - inset * 2.0).max(1.0),
            Y: (size.Y - inset * 2.0).max(1.0),
        })?;
        layer.clip_geo.SetCornerRadius(Vector2 { X: outer_radius, Y: outer_radius })?;
    }

    if state.shadow {
        layer.shadow_host.SetOffset(origin)?;
        layer.shadow_host.SetSize(size)?;
        let mask_key = (w, h, state.diameter);
        if layer.shadow_size != mask_key {
            let sr = (state.diameter as f32 * 0.5 - 1.0).max(0.0);
            layer.shadow_visual.SetSize(size)?;
            layer.shadow_geo.SetOffset(Vector2 { X: 1.0, Y: 1.0 })?;
            layer.shadow_geo.SetSize(Vector2 {
                X: (size.X - 2.0).max(1.0),
                Y: (size.Y - 2.0).max(1.0),
            })?;
            layer.shadow_geo.SetCornerRadius(Vector2 { X: sr, Y: sr })?;
            layer.shadow_surface.SetSourceSize(size)?;
            layer.shadow_size = mask_key;
        }
        layer.shadow.SetBlurRadius(16.0 * scale)?;
        layer.shadow.SetOffset(Vector3 { X: 0.0, Y: 6.0 * scale, Z: 0.0 })?;
        layer.shadow.SetColor(UiColor {
            A: if state.light { 50 } else { 84 },
            R: 8,
            G: 16,
            B: 32,
        })?;
        layer.shadow.SetOpacity(1.0)?;
    } else {
        layer.shadow.SetOpacity(0.0)?;
    }
    Ok(())
}

/// DWM GPU `HostBackdropBrush` → `GaussianBlur(SPEED)` → `Saturation` 중심 본체 파이프라인.
fn create_glass_backdrop_brush(
    c: &Compositor,
    mode: GlassMode,
    scale: f32,
) -> Result<CompositionBrush> {
    let (sigma, saturation) = match mode {
        GlassMode::Liquid => (11.0 * scale, 1.55_f32),
        GlassMode::Frosted => (20.0 * scale, 1.25_f32),
    };
    let key = HSTRING::from("backdrop");
    let source = CompositionEffectSourceParameter::Create(&key)?;
    let source_iface: IGraphicsEffectSource = source.cast()?;

    const D2D1_BORDER_MODE_HARD: u32 = 1;
    let blur = d2d_effect(
        CLSID_D2D1GaussianBlur,
        "Blur",
        vec![source_iface],
        vec![
            PropertyValue::CreateSingle(sigma)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD)?.cast()?,
        ],
    );
    let blur_source: IGraphicsEffectSource = blur.cast()?;
    let sat = d2d_effect(
        CLSID_D2D1Saturation,
        "Saturation",
        vec![blur_source],
        vec![PropertyValue::CreateSingle(saturation)?.cast()?],
    );

    let factory = c.CreateEffectFactory(&sat)?;
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(&key, &c.CreateHostBackdropBrush()?)?;
    brush.cast()
}

/// DWM GPU `HostBackdropBrush` → 약한 `GaussianBlur(2.6)` → 높은 `Saturation(1.95)` → `ColorMatrix(광학 휘도 보정)`.
fn create_optical_rim_brush(c: &Compositor, scale: f32) -> Result<CompositionBrush> {
    let key = HSTRING::from("backdrop");
    let source = CompositionEffectSourceParameter::Create(&key)?;
    let source_iface: IGraphicsEffectSource = source.cast()?;

    const BORDER_HARD: u32 = 1;
    let blur = d2d_effect(
        CLSID_D2D1GaussianBlur,
        "RimBlur",
        vec![source_iface],
        vec![
            PropertyValue::CreateSingle(2.6 * scale)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32)?.cast()?,
            PropertyValue::CreateUInt32(BORDER_HARD)?.cast()?,
        ],
    );
    let blur_source: IGraphicsEffectSource = blur.cast()?;
    let sat = d2d_effect(
        CLSID_D2D1Saturation,
        "RimSaturation",
        vec![blur_source],
        vec![PropertyValue::CreateSingle(1.95)?.cast()?],
    );
    let sat_source: IGraphicsEffectSource = sat.cast()?;

    // 볼록 유리 가장자리가 빛을 모으는 미세한 휘도·명암 상승(단색 배경에서 액자선이 생기지 않게 절제).
    let matrix: [f32; 20] = [
        1.06, 0.0, 0.0, 0.0,
        0.0, 1.07, 0.0, 0.0,
        0.0, 0.0, 1.09, 0.0,
        0.0, 0.0, 0.0, 1.0,
        0.008, 0.010, 0.014, 0.0,
    ];
    let boost = d2d_effect(
        CLSID_D2D1ColorMatrix,
        "RimBoost",
        vec![sat_source],
        vec![
            PropertyValue::CreateSingleArray(&matrix)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED.0 as u32)?.cast()?,
            PropertyValue::CreateBoolean(false)?.cast()?,
        ],
    );

    let factory = c.CreateEffectFactory(&boost)?;
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(&key, &c.CreateHostBackdropBrush()?)?;
    brush.cast()
}

// --- Windows.UI.Composition 효과 그래프용 최소 COM 구현 (외부 크레이트 없음) ---

struct EffectData {
    id: GUID,
    name: std::sync::Mutex<HSTRING>,
    sources: Vec<IGraphicsEffectSource>,
    props: Vec<IPropertyValue>,
}

#[repr(C)]
struct EffectCom {
    vtbl_effect: *const IGraphicsEffect_Vtbl,
    vtbl_interop: *const IGraphicsEffectD2D1Interop_Vtbl,
    refs: AtomicU32,
    data: EffectData,
}

fn d2d_effect(
    id: GUID,
    name: &str,
    sources: Vec<IGraphicsEffectSource>,
    props: Vec<IPropertyValue>,
) -> IGraphicsEffect {
    let obj = Box::new(EffectCom {
        vtbl_effect: &EFFECT_VTBL,
        vtbl_interop: &INTEROP_VTBL,
        refs: AtomicU32::new(1),
        data: EffectData {
            id,
            name: std::sync::Mutex::new(HSTRING::from(name)),
            sources,
            props,
        },
    });
    unsafe { IGraphicsEffect::from_raw(Box::into_raw(obj).cast()) }
}

const AGILE_IID: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);

static EFFECT_VTBL: IGraphicsEffect_Vtbl = IGraphicsEffect_Vtbl {
    base__: IInspectable_Vtbl {
        base: IUnknown_Vtbl {
            QueryInterface: effect_qi,
            AddRef: effect_add_ref,
            Release: effect_release,
        },
        GetIids: effect_get_iids,
        GetRuntimeClassName: effect_get_runtime_class_name,
        GetTrustLevel: effect_get_trust_level,
    },
    Name: effect_name,
    SetName: effect_set_name,
};

static INTEROP_VTBL: IGraphicsEffectD2D1Interop_Vtbl = IGraphicsEffectD2D1Interop_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: interop_qi,
        AddRef: interop_add_ref,
        Release: interop_release,
    },
    GetEffectId: interop_get_effect_id,
    GetNamedPropertyMapping: interop_get_named_property_mapping,
    GetPropertyCount: interop_get_property_count,
    GetProperty: interop_get_property,
    GetSource: interop_get_source,
    GetSourceCount: interop_get_source_count,
};

unsafe fn from_interop(this: *mut c_void) -> *mut EffectCom {
    unsafe { this.cast::<u8>().sub(offset_of!(EffectCom, vtbl_interop)).cast() }
}

unsafe extern "system" fn effect_qi(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    unsafe {
        let obj = this.cast::<EffectCom>();
        if *iid == IUnknown::IID
            || *iid == IInspectable::IID
            || *iid == IGraphicsEffect::IID
            || *iid == IGraphicsEffectSource::IID
            || *iid == AGILE_IID
        {
            (*obj).refs.fetch_add(1, Ordering::Relaxed);
            *out = obj.cast();
            S_OK
        } else if *iid == IGraphicsEffectD2D1Interop::IID {
            (*obj).refs.fetch_add(1, Ordering::Relaxed);
            *out = std::ptr::addr_of_mut!((*obj).vtbl_interop).cast();
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn effect_add_ref(this: *mut c_void) -> u32 {
    unsafe { (*this.cast::<EffectCom>()).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn effect_release(this: *mut c_void) -> u32 {
    unsafe {
        let obj = this.cast::<EffectCom>();
        let left = (*obj).refs.fetch_sub(1, Ordering::Release) - 1;
        if left == 0 {
            fence(Ordering::Acquire);
            drop(Box::from_raw(obj));
        }
        left
    }
}

unsafe extern "system" fn interop_qi(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { effect_qi(from_interop(this).cast(), iid, out) }
}

unsafe extern "system" fn interop_add_ref(this: *mut c_void) -> u32 {
    unsafe { effect_add_ref(from_interop(this).cast()) }
}

unsafe extern "system" fn interop_release(this: *mut c_void) -> u32 {
    unsafe { effect_release(from_interop(this).cast()) }
}

unsafe extern "system" fn effect_get_iids(
    _this: *mut c_void,
    count: *mut u32,
    values: *mut *mut GUID,
) -> HRESULT {
    if count.is_null() || values.is_null() {
        return E_POINTER;
    }
    unsafe {
        *count = 0;
        *values = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn effect_get_runtime_class_name(
    _this: *mut c_void,
    value: *mut *mut c_void,
) -> HRESULT {
    if value.is_null() {
        return E_POINTER;
    }
    unsafe {
        *value = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn effect_get_trust_level(_this: *mut c_void, value: *mut i32) -> HRESULT {
    if value.is_null() {
        return E_POINTER;
    }
    unsafe {
        *value = 0;
    }
    S_OK
}

unsafe extern "system" fn effect_name(
    this: *mut c_void,
    out: *mut std::mem::MaybeUninit<HSTRING>,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    unsafe {
        let obj = &*this.cast::<EffectCom>();
        let name = obj.data.name.lock().map(|g| g.clone()).unwrap_or_default();
        (*out).write(name);
    }
    S_OK
}

unsafe extern "system" fn effect_set_name(
    this: *mut c_void,
    value: std::mem::MaybeUninit<HSTRING>,
) -> HRESULT {
    unsafe {
        let obj = &*this.cast::<EffectCom>();
        let incoming = value.assume_init_ref().clone();
        if let Ok(mut guard) = obj.data.name.lock() {
            *guard = incoming;
        }
    }
    S_OK
}

unsafe extern "system" fn interop_get_effect_id(this: *mut c_void, id: *mut GUID) -> HRESULT {
    if id.is_null() {
        return E_POINTER;
    }
    unsafe {
        *id = (*from_interop(this)).data.id;
    }
    S_OK
}

unsafe extern "system" fn interop_get_named_property_mapping(
    _this: *mut c_void,
    _name: PCWSTR,
    index: *mut u32,
    mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
) -> HRESULT {
    if !index.is_null() {
        unsafe { *index = 0 };
    }
    if !mapping.is_null() {
        unsafe { *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT };
    }
    E_INVALIDARG
}

unsafe extern "system" fn interop_get_property_count(this: *mut c_void, count: *mut u32) -> HRESULT {
    if count.is_null() {
        return E_POINTER;
    }
    unsafe {
        *count = (*from_interop(this)).data.props.len() as u32;
    }
    S_OK
}

unsafe extern "system" fn interop_get_property(
    this: *mut c_void,
    index: u32,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    unsafe {
        let props = &(*from_interop(this)).data.props;
        let Some(prop) = props.get(index as usize) else {
            *out = std::ptr::null_mut();
            return E_INVALIDARG;
        };
        *out = prop.clone().into_raw();
    }
    S_OK
}

unsafe extern "system" fn interop_get_source(
    this: *mut c_void,
    index: u32,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    unsafe {
        let sources = &(*from_interop(this)).data.sources;
        let Some(src) = sources.get(index as usize) else {
            *out = std::ptr::null_mut();
            return E_INVALIDARG;
        };
        *out = src.clone().into_raw();
    }
    S_OK
}

unsafe extern "system" fn interop_get_source_count(this: *mut c_void, count: *mut u32) -> HRESULT {
    if count.is_null() {
        return E_POINTER;
    }
    unsafe {
        *count = (*from_interop(this)).data.sources.len() as u32;
    }
    S_OK
}
