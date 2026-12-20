//! 그림 읽기·쓰기(Windows 이미징 구성 요소 WIC, 셸 미리보기). 부르는 스레드에서 COM이 켜져 있어야 한다.
//! 읽은 그림은 알파를 곱한 BGRA 픽셀([`Image`])이라 어느 스레드에서 만들든 UI 스레드로 보내 그릴 수 있다.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::{E_FAIL, GENERIC_WRITE, SIZE};
use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
    IWICImagingFactory, WICBitmapAlphaChannelOption, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICBitmapUsePremultipliedAlpha, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
};
use windows::core::{Error, HSTRING, Interface, Result};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// 그릴 그림(알파를 곱한 BGRA, 위에서 아래로). `id`로 그림판이 바꿔 둔 것을 찾는다.
#[derive(Clone)]
pub struct Image {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<Vec<u8>>,
}

/// BGRA 행 간격과 전체 바이트 수. WIC와 Direct2D에 넘기기 전에 같은 한도를 적용한다.
pub fn pixel_layout(width: u32, height: u32) -> Option<(u32, usize)> {
    let stride = width.checked_mul(4)?;
    let total = stride.checked_mul(height)?;
    (1..=256 << 20).contains(&total).then_some((stride, total as usize))
}

impl Image {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Image> {
        let (_, size) = pixel_layout(width, height)?;
        (pixels.len() >= size).then(|| Image { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), width, height, pixels: Arc::new(pixels) })
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Image) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image#{}({}x{})", self.id, self.width, self.height)
    }
}

fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// 그림 파일 내용(PNG·JPEG·BMP 등)을 읽는다. 긴 변이 `max` 픽셀을 넘으면 줄인다(0이면 그대로).
pub fn decode(bytes: &[u8], max: u32) -> Option<Image> {
    unsafe {
        let factory = factory().ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        to_image(&factory, &frame.cast().ok()?, max)
    }
}

/// GDI 비트맵(셸 미리보기)을 읽는다.
pub fn from_hbitmap(bitmap: HBITMAP, alpha: WICBitmapAlphaChannelOption) -> Option<Image> {
    unsafe {
        let factory = factory().ok()?;
        let source = factory.CreateBitmapFromHBITMAP(bitmap, None, alpha).ok()?;
        to_image(&factory, &source.cast().ok()?, 0)
    }
}

/// 크기를 맞추고 알파를 곱한 BGRA로 바꿔 픽셀을 꺼낸다.
unsafe fn to_image(factory: &IWICImagingFactory, source: &IWICBitmapSource, max: u32) -> Option<Image> {
    unsafe {
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let mut source = source.clone();
        if max > 0 && width.max(height) > max {
            let ratio = f64::from(max) / f64::from(width.max(height));
            let (w, h) = (((f64::from(width) * ratio).round() as u32).max(1), ((f64::from(height) * ratio).round() as u32).max(1));
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant).ok()?;
            source = scaler.cast().ok()?;
            (width, height) = (w, h);
        }
        let converter = factory.CreateFormatConverter().ok()?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (stride, byte_len) = pixel_layout(width, height)?;
        let mut pixels = vec![0u8; byte_len];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        Image::new(width, height, pixels)
    }
}

/// 탐색기의 미리보기(그림·동영상) 또는 아이콘. `thumbnail_only`면 미리보기가 없을 때 `None`.
pub fn shell_image(path: &str, size: i32, thumbnail_only: bool) -> Option<Image> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let flags: SIIGBF = if thumbnail_only { SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK } else { SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK };
        let bitmap = factory.GetImage(SIZE { cx: size, cy: size }, flags).ok()?;
        let image = from_hbitmap(bitmap, WICBitmapUsePremultipliedAlpha);
        let _ = DeleteObject(bitmap);
        image
    }
}

/// 파일 형식 아이콘만(미리보기를 만들지 않아 빠르다).
pub fn shell_icon(path: &str, size: i32) -> Option<Image> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bitmap = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY).ok()?;
        let image = from_hbitmap(bitmap, WICBitmapUsePremultipliedAlpha);
        let _ = DeleteObject(bitmap);
        image
    }
}

/// 알파를 곱한 BGRA 픽셀을 PNG 내용으로.
pub fn encode_png(width: u32, height: u32, premultiplied: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let stream = CreateStreamOnHGlobal(None, true)?;
        write_png(&stream, width, height, premultiplied)?;
        let memory = GetHGlobalFromStream(&stream)?;
        let size = GlobalSize(memory);
        let pointer = GlobalLock(memory);
        if pointer.is_null() {
            return Err(Error::from(E_FAIL));
        }
        let bytes = std::slice::from_raw_parts(pointer.cast::<u8>(), size).to_vec();
        let _ = GlobalUnlock(memory);
        // 스트림이 실제로 쓴 만큼만
        let mut stat = Default::default();
        stream.Stat(&mut stat, windows::Win32::System::Com::STATFLAG_NONAME)?;
        Ok(bytes[..(stat.cbSize as usize).min(bytes.len())].to_vec())
    }
}

/// 알파를 곱한 BGRA 픽셀을 PNG로 저장한다.
pub fn save_png(path: &Path, width: u32, height: u32, premultiplied: &[u8]) -> Result<()> {
    unsafe {
        let factory = factory()?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        write_png(&stream.cast()?, width, height, premultiplied)
    }
}

fn write_png(stream: &IStream, width: u32, height: u32, premultiplied: &[u8]) -> Result<()> {
    let (stride, total) = pixel_layout(width, height).ok_or_else(|| Error::from(E_FAIL))?;
    if premultiplied.len() < total {
        return Err(Error::from(E_FAIL));
    }
    // PNG는 알파를 곱하지 않은 값을 쓴다
    let mut pixels = premultiplied[..total].to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    unsafe {
        let factory = factory()?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut options = None;
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
        frame.Initialize(options.as_ref())?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(height, stride, &pixels)?;
        frame.Commit()?;
        encoder.Commit()
    }
}

#[test]
fn validates_pixel_buffers() {
    assert_eq!(pixel_layout(1, 1), Some((4, 4)));
    assert_eq!(pixel_layout(0, 1), None);
    assert_eq!(pixel_layout(u32::MAX, 2), None);
    assert_eq!(pixel_layout(8192, 8193), None);
    assert!(Image::new(1, 2, vec![0; 7]).is_none());
}
