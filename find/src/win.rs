//! Windows에 들어 있는 글자 인식과 미리보기 그림. 둘 다 이 컴퓨터 안에서 처리한다.

use std::path::Path;
use windows::core::{Interface, HSTRING};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ};
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};

/// 스캔한 PDF는 앞쪽 몇 장만 읽는다.
const PAGES: u32 = 5;

/// COM을 앱이 끝날 때까지 켜 둔다. 스레드마다 켜고 끄면 기억해 둔 Windows 기능이 사라져 앱이 멈춘다.
fn com() {
    static ON: std::sync::Once = std::sync::Once::new();
    // SAFETY: 돌려받은 값은 앱이 끝날 때까지 필요하므로 일부러 돌려주지 않는다.
    ON.call_once(|| unsafe { let _ = CoIncrementMTAUsage(); });
}

/// 다른 작업을 느리게 하지 않도록 이 스레드의 순서를 뒤로 미룬다.
pub fn background() {
    // SAFETY: 현재 스레드에만 적용된다.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

pub fn ocr_available() -> bool {
    std::thread::spawn(|| {
        com();
        OcrEngine::TryCreateFromUserProfileLanguages().is_ok()
    }).join().unwrap_or(false)
}

fn stream(bytes: &[u8]) -> windows::core::Result<IRandomAccessStream> {
    let s = InMemoryRandomAccessStream::new()?;
    let w = DataWriter::CreateDataWriter(&s)?;
    w.WriteBytes(bytes)?;
    w.StoreAsync()?.join()?;
    w.DetachStream()?;
    s.Seek(0)?;
    s.cast()
}

fn read(engine: &OcrEngine, s: &IRandomAccessStream) -> windows::core::Result<String> {
    let d = BitmapDecoder::CreateAsync(s)?.join()?;
    let (w, h) = (d.PixelWidth()?, d.PixelHeight()?);
    let max = OcrEngine::MaxImageDimension()?.min(2600);
    let t = BitmapTransform::new()?;
    let big = w.max(h);
    if big > max {
        t.SetScaledWidth(((w as u64 * max as u64) / big as u64).max(1) as u32)?;
        t.SetScaledHeight(((h as u64 * max as u64) / big as u64).max(1) as u32)?;
    }
    let b = d.GetSoftwareBitmapTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?.join()?;
    Ok(engine.RecognizeAsync(&b)?.join()?.Text()?.to_string())
}

pub fn ocr(path: &Path, ext: &str) -> Option<String> {
    com();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let s = stream(&std::fs::read(path).ok()?).ok()?;
    if ext != "pdf" {
        return read(&engine, &s).ok();
    }
    let pdf = PdfDocument::LoadFromStreamAsync(&s).ok()?.join().ok()?;
    let mut out = String::new();
    for i in 0..pdf.PageCount().ok()?.min(PAGES) {
        let page = || -> windows::core::Result<String> {
            let p = pdf.GetPage(i)?;
            let shot = InMemoryRandomAccessStream::new()?;
            let o = PdfPageRenderOptions::new()?;
            o.SetDestinationWidth(1700)?;
            p.RenderWithOptionsToStreamAsync(&shot, &o)?.join()?;
            read(&engine, &shot.cast()?)
        };
        out.push_str(&page().unwrap_or_default());
        out.push(' ');
    }
    Some(out)
}

pub fn thumbnail(path: &Path, side: i32) -> Option<Vec<u8>> {
    com();
    // SAFETY: 받은 비트맵은 크기를 확인해 읽고, 만든 GDI 개체는 모두 돌려준다.
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let bmp = f.GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let obj = HGDIOBJ(bmp.0);
        let mut b = BITMAP::default();
        GetObjectW(obj, size_of::<BITMAP>() as i32, Some((&mut b as *mut BITMAP).cast()));
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            let _ = DeleteObject(obj);
            return None;
        }
        let mut px = vec![0u8; w as usize * h as usize * 4];
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let dc = GetDC(None);
        let got = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(obj);
        if got == 0 {
            return None;
        }
        // BGRA를 RGB로 바꾸고 투명한 곳은 흰색으로 채운다.
        let solid = px.iter().skip(3).step_by(4).all(|a| *a == 0);
        let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|p| {
            let rest = if solid { 0 } else { 255 - p[3] };
            [p[2].saturating_add(rest), p[1].saturating_add(rest), p[0].saturating_add(rest)]
        }).collect();
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_compression(png::Compression::Fast);
        e.write_header().ok()?.write_image_data(&rgb).ok()?;
        Some(out)
    }
}
