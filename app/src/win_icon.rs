// The caller owns the worker thread's COM apartment.
use super::*;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::SIZE as ShellSize,
        Graphics::{
            Gdi::HPALETTE,
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
                IWICImagingFactory, WICBitmapInterpolationModeFant,
                WICBitmapInterpolationModeHighQualityCubic, WICBitmapUsePremultipliedAlpha,
                WICConvertBitmapSource,
            },
        },
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK,
            SIIGBF_ICONONLY,
        },
    },
};

pub fn icon(path: &str, size: u32) -> Option<Vec<u8>> {
    if !(1..=512).contains(&size) {
        return None;
    }
    let pixels = unsafe { shell_icon(path, size) };
    let mut pixels = pixels.or_else(|| super::small_icon(path, size))?;
    // Some shell extensions return straight BGRA despite the HBITMAP contract.
    // PARGB requires transparent pixels to be black and every channel <= alpha.
    let straight = pixels
        .chunks_exact(4)
        .any(|p| p[3] > 0 && p[..3].iter().any(|&v| v.saturating_sub(p[3]) > 8));
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        for c in &mut px[..3] {
            *c = if straight {
                ((*c as u16 * a as u16 + 127) / 255) as u8
            } else {
                (*c).min(a)
            };
        }
    }
    pixels.chunks_exact(4).any(|p| p[3] > 0).then_some(pixels)
}

unsafe fn shell_icon(path: &str, size: u32) -> Option<Vec<u8>> {
    let item: IShellItemImageFactory =
        SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None).ok()?;
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    // Ask for the jumbo artwork even when the idle Dock is small. Do not let
    // the Shell scale a 32px icon up or substitute a file-content thumbnail.
    let edge = size.max(256) as i32;
    let bitmap = item
        .GetImage(
            ShellSize { cx: edge, cy: edge },
            SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0),
        )
        .ok()?;
    let copy = factory.CreateBitmapFromHBITMAP(
        bitmap,
        HPALETTE::default(),
        WICBitmapUsePremultipliedAlpha,
    );
    DeleteObject(bitmap.0);
    let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &copy.ok()?).ok()?;
    render(&factory, &source, size)
}

unsafe fn render(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    size: u32,
) -> Option<Vec<u8>> {
    let (mut width, mut height) = (0, 0);
    source.GetSize(&mut width, &mut height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let edge = width.max(height);
    let fit = |n: u32| ((n as f64 * size as f64 / edge as f64).round() as u32).max(1);
    let (w, h) = (fit(width), fit(height));
    let mut pixels = vec![0; (w * h * 4) as usize];
    if edge == size {
        source.CopyPixels(null(), w * 4, &mut pixels).ok()?;
    } else {
        let mode = if edge > size {
            WICBitmapInterpolationModeFant
        } else {
            WICBitmapInterpolationModeHighQualityCubic
        };
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(source, w, h, mode).ok()?;
        scaler.CopyPixels(null(), w * 4, &mut pixels).ok()?;
    }
    if !pixels.chunks_exact(4).any(|pixel| pixel[3] != 0) {
        return None;
    }
    if w == size && h == size {
        return Some(pixels);
    }
    let mut canvas = vec![0; (size * size * 4) as usize];
    let x = (size - w) / 2;
    let y = (size - h) / 2;
    for (i, row) in pixels.chunks_exact(w as usize * 4).enumerate() {
        let start = (((y as usize + i) * size as usize) + x as usize) * 4;
        canvas[start..start + row.len()].copy_from_slice(row);
    }
    Some(canvas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    #[test]
    fn scale_preserves_premultiplied_channels_and_aspect() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            {
                let factory: IWICImagingFactory =
                    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
                let pixel = [4u8, 32, 96, 128];
                let data = pixel.repeat(256 * 128);
                let source = factory
                    .CreateBitmapFromMemory(
                        256,
                        128,
                        &GUID_WICPixelFormat32bppPBGRA,
                        256 * 4,
                        &data,
                    )
                    .unwrap();
                for size in [64, 128, 192, 256, 512] {
                    let out = render(&factory, &source, size).unwrap();
                    assert_eq!(out.len(), (size * size * 4) as usize);
                    assert_eq!(&out[..4], &[0; 4]);
                    let middle = (size * size * 2 + size * 2) as usize;
                    for (actual, expected) in out[middle..middle + 4].iter().zip(pixel) {
                        assert!(actual.abs_diff(expected) <= 1);
                    }
                }
            }
            CoUninitialize();
        }
    }
}
