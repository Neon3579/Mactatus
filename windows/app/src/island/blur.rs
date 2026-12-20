//! HostBackdropBrush는 DWM이 합성하는 배경을 실시간으로 흐린다.
//! HWND의 사각 영역이 아닌 브러시가 그려지는 시각 요소에 둥근 클립을 건다.
//! 앱은 바탕화면 픽셀을 읽거나 저장하지 않는다.
use windows::Foundation::Numerics::Vector2;
use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::UI::Composition::{Compositor, Desktop::DesktopWindowTarget};
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute,
};
use windows::Win32::System::WinRT::{
    Composition::ICompositorDesktopInterop, CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
    DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

// 아일랜드를 껐다 켜도 UI 스레드 큐는 재사용한다. 직접 만든 큐만 종료한다.
thread_local! {
    static COMPOSITOR: std::cell::RefCell<Option<Compositor>> = const { std::cell::RefCell::new(None) };
    static QUEUE: std::cell::RefCell<Option<DispatcherQueueController>> = const { std::cell::RefCell::new(None) };
}

pub fn shutdown() {
    if let Some(c) = COMPOSITOR.with(|slot| slot.take()) {
        let _ = c.Close();
    }
    let Some(queue) = QUEUE.with(|slot| slot.take()) else {
        return;
    };
    let Ok(task) = queue.ShutdownQueueAsync() else { return };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut msg = MSG::default();
    while task.Status().ok() == Some(windows::Foundation::AsyncStatus::Started) && std::time::Instant::now() < deadline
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

#[derive(Default)]
pub struct Blur {
    active: Option<Layer>,
    unavailable: bool,
}

struct Layer {
    hwnd: HWND,
    bounds: RECT,
    diameter: i32,
    target: Option<DesktopWindowTarget>,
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
    pub fn clear(&mut self) {
        self.active = None;
    }

    #[cfg(test)]
    pub fn visible(&self) -> bool {
        self.active.is_some()
    }

    pub fn reset(&mut self) {
        self.clear();
        self.unavailable = false;
    }

    pub fn align(&self, front: HWND) {
        if let Some(layer) = &self.active {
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
    pub fn apply(&mut self, front: HWND, d: i32) {
        if self.unavailable {
            return;
        }
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(front, &mut bounds) }.is_err() {
            self.clear();
            return;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|layer| layer.bounds == bounds && layer.diameter == d)
        {
            return;
        }
        self.clear();
        match self.create(front, bounds, d) {
            Ok(layer) => self.active = Some(layer),
            Err(_) => {
                // 다음 디스플레이·설정 변경 전까지 기본 반투명 표면을 사용한다.
                self.unavailable = true;
                mactatus_core::log::error(
                    "island",
                    "Windows 배경 흐림을 사용할 수 없어 반투명 표면으로 표시합니다.",
                );
            }
        }
    }

    fn create(&mut self, front: HWND, bounds: RECT, d: i32) -> Result<Layer> {
        unsafe {
            if DispatcherQueue::GetForCurrentThread().is_err() {
                let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                })?;
                QUEUE.with(|slot| *slot.borrow_mut() = Some(queue));
            }
            let c = COMPOSITOR.with(|slot| -> Result<Compositor> {
                if let Some(c) = slot.borrow().as_ref() {
                    return Ok(c.clone());
                }
                let c = Compositor::new()?;
                *slot.borrow_mut() = Some(c.clone());
                Ok(c)
            })?;
            let w = bounds.right - bounds.left;
            let h = bounds.bottom - bounds.top;
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
                w!("STATIC"),
                None,
                WS_POPUP | WS_DISABLED,
                bounds.left,
                bounds.top,
                w,
                h,
                None,
                None,
                None,
                None,
            )?;
            let mut layer = Layer {
                hwnd,
                bounds,
                diameter: d,
                target: None,
            };
            let yes = BOOL(1);
            for attr in [DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_TRANSITIONS_FORCEDISABLED] {
                DwmSetWindowAttribute(hwnd, attr, std::ptr::from_ref(&yes).cast(), size_of::<BOOL>() as u32)?;
            }
            let interop: ICompositorDesktopInterop = c.cast()?;
            let target = interop.CreateDesktopWindowTarget(hwnd, true)?;
            let size = Vector2 {
                X: w as f32,
                Y: h as f32,
            };
            let geo = c.CreateRoundedRectangleGeometry()?;
            // 반투명 외곽선보다 한 물리 픽셀 안쪽에서 끝낸다.
            geo.SetOffset(Vector2 { X: 1.0, Y: 1.0 })?;
            geo.SetSize(Vector2 {
                X: size.X - 2.0,
                Y: size.Y - 2.0,
            })?;
            let radius = (d as f32 * 0.5 - 1.0).max(0.0);
            geo.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetSize(size)?;
            sprite.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
            sprite.SetBrush(&c.CreateHostBackdropBrush()?)?;
            target.SetRoot(&sprite)?;
            layer.target = Some(target);
            SetWindowPos(
                hwnd,
                front,
                bounds.left,
                bounds.top,
                w,
                h,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )?;
            Ok(layer)
        }
    }
}
