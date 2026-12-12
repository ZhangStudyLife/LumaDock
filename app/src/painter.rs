//! Alpha-preserving layered-window composition. Shading runs in the GPU pass;
//! these are only the cached pixel transfers, glyphs and hit-feedback layers.
use super::*;
use crate::paint::{Icons, Op};
use resvg::tiny_skia::{PixmapMut, PixmapRef};
use std::ffi::c_void;
type Ptr = *mut c_void;
const PARGB: i32 = 0x000e200b;
const PIXEL: i32 = 2;
#[repr(C)]
struct Startup {
    version: u32,
    callback: Ptr,
    no_background: i32,
    no_external: i32,
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const Startup, output: Ptr) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateBitmapFromScan0(
        w: i32,
        h: i32,
        stride: i32,
        format: i32,
        data: *mut u8,
        image: *mut Ptr,
    ) -> i32;
    fn GdipDisposeImage(image: Ptr) -> i32;
    fn GdipGetImageGraphicsContext(image: Ptr, g: *mut Ptr) -> i32;
    fn GdipDeleteGraphics(g: Ptr) -> i32;

    fn GdipSetSmoothingMode(g: Ptr, mode: i32) -> i32;

    fn GdipSetTextRenderingHint(g: Ptr, mode: i32) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut Ptr) -> i32;
    fn GdipSetSolidFillColor(brush: Ptr, color: u32) -> i32;
    fn GdipDeleteBrush(brush: Ptr) -> i32;
    fn GdipFillRectangle(g: Ptr, brush: Ptr, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipCreatePath(mode: i32, path: *mut Ptr) -> i32;
    fn GdipResetPath(path: Ptr) -> i32;
    fn GdipAddPathArc(path: Ptr, x: f32, y: f32, w: f32, h: f32, angle: f32, sweep: f32) -> i32;
    fn GdipClosePathFigure(path: Ptr) -> i32;
    fn GdipDeletePath(path: Ptr) -> i32;
    fn GdipFillPath(g: Ptr, brush: Ptr, path: Ptr) -> i32;
    fn GdipCreateFontFamilyFromName(name: *const u16, collection: Ptr, family: *mut Ptr) -> i32;
    fn GdipGetGenericFontFamilySansSerif(family: *mut Ptr) -> i32;
    fn GdipDeleteFontFamily(family: Ptr) -> i32;
    fn GdipCreateFont(family: Ptr, size: f32, style: i32, unit: i32, font: *mut Ptr) -> i32;
    fn GdipDeleteFont(font: Ptr) -> i32;
    fn GdipCreateStringFormat(flags: i32, language: u16, f: *mut Ptr) -> i32;
    fn GdipSetStringFormatAlign(f: Ptr, mode: i32) -> i32;
    fn GdipSetStringFormatLineAlign(f: Ptr, mode: i32) -> i32;
    fn GdipSetStringFormatTrimming(f: Ptr, mode: i32) -> i32;
    fn GdipDeleteStringFormat(f: Ptr) -> i32;
    fn GdipDrawString(
        g: Ptr,
        s: *const u16,
        n: i32,
        font: Ptr,
        r: *const [f32; 4],
        format: Ptr,
        brush: Ptr,
    ) -> i32;
    fn GdipFlush(g: Ptr, intention: i32) -> i32;
}
fn check(status: i32) -> Result<()> {
    if status != 0 {
        return Err(format!("GDI+ status {status}").into());
    }
    Ok(())
}
struct Image(Ptr);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.0);
        }
    }
}
impl Image {
    unsafe fn new(width: i32, height: i32, pixels: *mut u8) -> Result<Self> {
        let mut h = null_mut();
        check(GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            PARGB,
            pixels,
            &mut h,
        ))?;
        Ok(Self(h))
    }
}

// Give each premultiplied channel a 16-bit lane so one integer multiply
// can interpolate B, R, G and A on both x86 and x64.
const LANES: u64 = 0x00ff_00ff_00ff_00ff;
const HALF: u64 = 0x0080_0080_0080_0080;
#[inline]
fn lanes(pixel: [u8; 4]) -> u64 {
    let bgra = u32::from_le_bytes(pixel) as u64;
    (bgra & 0x00ff00ff) | ((bgra & 0xff00ff00) << 24)
}
#[inline]
fn mix(a: u64, b: u64, t: u64) -> u64 {
    ((a * (256 - t) + b * t + HALF) >> 8) & LANES
}
#[inline]
fn over(foreground: u64, dst: &mut [u8; 4]) {
    let alpha = foreground >> 48;
    let mut result = foreground;
    if alpha != 255 && dst[3] != 0 {
        // Rounded division by 255, including transparent and opaque endpoints.
        let product = lanes(*dst) * (255 - alpha) + HALF;
        result += ((product + ((product >> 8) & LANES)) >> 8) & LANES;
    }
    *dst = (((result & 0x00ff00ff) | ((result >> 24) & 0xff00ff00)) as u32).to_le_bytes();
}

fn blit(canvas: &mut PixmapMut<'_>, source: PixmapRef<'_>, src: Rect, dst: Rect) {
    let width = canvas.width() as usize;
    let height = canvas.height() as usize;
    let stride = source.width() as usize;
    let x0 = (dst.x.round() as usize).min(width);
    let x1 = ((dst.x + dst.w).round() as usize).min(width);
    let y0 = (dst.y.round() as usize).min(height);
    let y1 = ((dst.y + dst.h).round() as usize).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let axis = |i: usize, origin: f32, offset: f32, scale: f32, len: usize| {
        let pos = ((i as f32 + 0.5 - origin) * scale + offset - 0.5).clamp(0., (len - 1) as f32);
        let first = pos as usize;
        (
            first,
            (first + 1).min(len - 1),
            ((pos - first as f32) * 256.) as u64,
        )
    };
    // The horizontal sample locations are identical for all rows of a slice.
    let columns: Vec<_> = (x0..x1)
        .map(|x| axis(x, dst.x, src.x, src.w / dst.w, stride))
        .collect();
    let input = source.data().as_chunks::<4>().0;
    let output = canvas.data_mut().as_chunks_mut::<4>().0;
    for y in y0..y1 {
        let (a, b, t) = axis(y, dst.y, src.y, src.h / dst.h, source.height() as usize);
        let top = &input[a * stride..(a + 1) * stride];
        let bottom = &input[b * stride..(b + 1) * stride];
        let row = &mut output[y * width + x0..y * width + x1];
        for (out, &(l, r, u)) in row.iter_mut().zip(&columns) {
            let above = mix(lanes(top[l]), lanes(top[r]), u);
            let below = mix(lanes(bottom[l]), lanes(bottom[r]), u);
            over(mix(above, below, t), out);
        }
    }
}
#[test]
fn channel_blending_has_no_carry_between_lanes() {
    for alpha in 0..=255u8 {
        let mut dst = [255, 97, 29, 255];
        let src = [alpha / 2, alpha, 0, alpha];
        let expected = std::array::from_fn::<_, 4, _>(|i| {
            src[i] + ((dst[i] as u16 * (255 - alpha as u16) + 127) / 255) as u8
        });
        over(lanes(src), &mut dst);
        assert_eq!(dst, expected);
    }
}

#[test]
fn clipped_blit_preserves_alpha_and_slice_offsets() {
    let src = [0, 0, 255, 255, 24, 64, 128, 128];
    let image = PixmapRef::from_bytes(&src, 2, 1).unwrap();
    let mut buf = [0u8; 16];
    let mut canvas = PixmapMut::from_bytes(&mut buf, 4, 1).unwrap();
    blit(
        &mut canvas,
        image,
        rect(1., 0., 1., 1.),
        rect(2., 0., 2., 1.),
    );
    assert_eq!(&buf[..8], &[0; 8]);
    assert_eq!(&buf[12..], &src[4..]);
}

struct Graphics(Ptr);
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.0);
        }
    }
}
pub(crate) struct Painter {
    pub(crate) timings: Option<[u64; 6]>,
    token: usize,
    brush: Ptr,
    path: Ptr,
    font_family: Ptr,
    format: Ptr,
    fonts: HashMap<u32, Ptr>,
    icons: Icons,
    lenses: crate::glass::Textures,
    slab: Option<(i32, i32, Op, Vec<u8>)>,
    canvas: Option<(i32, i32, Bitmap)>,
}
impl Drop for Painter {
    fn drop(&mut self) {
        unsafe {
            for font in self.fonts.values() {
                GdipDeleteFont(*font);
            }
            GdipDeleteFontFamily(self.font_family);
            GdipDeleteBrush(self.brush);
            GdipDeletePath(self.path);
            GdipDeleteStringFormat(self.format);
            GdiplusShutdown(self.token);
        }
    }
}
impl Painter {
    pub(crate) unsafe fn new() -> Result<Self> {
        let mut token = 0;
        let config = Startup {
            version: 1,
            callback: null_mut(),
            no_background: 0,
            no_external: 1,
        };
        check(GdiplusStartup(&mut token, &config, null_mut()))?;
        let mut painter = Self {
            timings: None,
            token,
            brush: null_mut(),
            path: null_mut(),
            font_family: null_mut(),
            format: null_mut(),
            fonts: HashMap::new(),
            icons: Default::default(),
            lenses: Default::default(),
            slab: None,
            canvas: None,
        };
        check(GdipCreateSolidFill(0xffffffff, &mut painter.brush))?;
        check(GdipCreatePath(0, &mut painter.path))?;
        if GdipCreateFontFamilyFromName(
            wide("Microsoft YaHei UI").as_ptr(),
            null_mut(),
            &mut painter.font_family,
        ) != 0
        {
            check(GdipGetGenericFontFamilySansSerif(&mut painter.font_family))?;
        }
        check(GdipCreateStringFormat(0x1000, 0, &mut painter.format))?;
        GdipSetStringFormatAlign(painter.format, 1);
        GdipSetStringFormatLineAlign(painter.format, 1);
        GdipSetStringFormatTrimming(painter.format, 3);
        Ok(painter)
    }
    pub(crate) unsafe fn draw(&mut self, w: HWND, s: &Scene) -> Result<()> {
        let width = s.area.w.round() as i32;
        let height = s.area.h.round() as i32;
        // Recycle the Dock DIB across pointer frames. Panel buffers are short lived.
        let temporary;
        let bitmap = if s.kind == Kind::Dock {
            if self
                .canvas
                .as_ref()
                .is_none_or(|(w, h, _)| (*w, *h) != (width, height))
            {
                self.canvas = Some((width, height, Bitmap::new(width, height)));
            }
            &self.canvas.as_ref().unwrap().2
        } else {
            temporary = Bitmap::new(width, height);
            &temporary
        };
        if bitmap.data.is_null() {
            return Err("无法分配窗口表面".into());
        }
        let dc = bitmap.dc;
        let pixels = bitmap.data;
        let bytes = (width * height * 4) as usize;
        // Cache only the fixed slab. The first icon's moving shadow used to
        // slip into this prefix and invalidate the entire surface every frame.
        if let Some(base @ Op::Glass(..)) = s
            .ops
            .first()
            .filter(|_| s.kind == Kind::Dock && bytes <= 2_000_000)
        {
            if self
                .slab
                .as_ref()
                .is_none_or(|(x, y, op, _)| *x != width || *y != height || op != base)
            {
                let mut data = vec![0u8; bytes];
                self.paint(data.as_mut_ptr(), width, height, s, &s.ops[..1])?;
                self.slab = Some((width, height, base.clone(), data));
            }
            let data = &self.slab.as_ref().unwrap().3;
            std::ptr::copy_nonoverlapping(data.as_ptr(), pixels, bytes);
            self.paint(pixels, width, height, s, &s.ops[1..])?;
        } else {
            if s.kind == Kind::Dock {
                self.slab = None;
            }
            std::ptr::write_bytes(pixels, 0, bytes);
            self.paint(pixels, width, height, s, &s.ops)?;
        }
        if let Some(out) = std::env::var_os("LUMA_BENCH_FRAMES")
            .filter(|_| std::env::args().nth(1).as_deref() == Some("--bench"))
        {
            if matches!(s.kind, Kind::Panel | Kind::Dock) {
                let layer = if s.kind == Kind::Panel {
                    "panel"
                } else if s
                    .ops
                    .iter()
                    .any(|op| matches!(op, Op::Glass(_, _, crate::glass::HOVER)))
                {
                    "hover"
                } else {
                    "dock"
                };
                let path = PathBuf::from(out).join(format!("{layer}-{width}-{height}.bgra"));
                if !path.exists() {
                    fs::write(path, std::slice::from_raw_parts(pixels, bytes))?;
                }
            }
        }
        let pt = POINT {
            x: s.area.x.round() as i32,
            y: s.area.y.round() as i32,
        };
        let sz = SIZE {
            cx: width,
            cy: height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if UpdateLayeredWindow(
            w,
            null_mut(),
            &pt,
            &sz,
            dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }

    unsafe fn paint(
        &mut self,
        data: *mut u8,
        width: i32,
        height: i32,
        s: &Scene,
        ops: &[Op],
    ) -> Result<()> {
        let canvas = || {
            let bytes = std::slice::from_raw_parts_mut(data, width as usize * height as usize * 4);
            PixmapMut::from_bytes(bytes, width as u32, height as u32).ok_or("无效的绘制区域")
        };
        let dst = Image::new(width, height, data)?;
        let mut graphics = null_mut();
        check(GdipGetImageGraphicsContext(dst.0, &mut graphics))?;
        let guard = Graphics(graphics);
        let g = guard.0;

        GdipSetSmoothingMode(g, 4);

        GdipSetTextRenderingHint(g, 3);
        let mut pending = false;
        for op in ops {
            let start = self.timings.as_ref().map(|_| Instant::now());
            // Complete any pending GDI+ writes before borrowing the DIB.
            if matches!(op, Op::Glass(..) | Op::Image(..)) {
                if pending {
                    check(GdipFlush(g, 1))?;
                    pending = false;
                }
            } else {
                pending = true;
            }
            match op {
                Op::Box(r, rad, c) => {
                    if r.w <= 0. || r.h <= 0. {
                        continue;
                    }
                    GdipSetSolidFillColor(self.brush, *c);
                    let d = (*rad * 2.).min(r.w).min(r.h);
                    if d <= 1. {
                        GdipFillRectangle(g, self.brush, r.x, r.y, r.w, r.h);
                    } else {
                        GdipResetPath(self.path);
                        for (x, y, a) in [
                            (r.x, r.y, 180.),
                            (r.x + r.w - d, r.y, 270.),
                            (r.x + r.w - d, r.y + r.h - d, 0.),
                            (r.x, r.y + r.h - d, 90.),
                        ] {
                            GdipAddPathArc(self.path, x, y, d, d, a, 90.);
                        }
                        GdipClosePathFigure(self.path);
                        GdipFillPath(g, self.brush, self.path);
                    }
                }
                Op::Text(r, text, px, color) => {
                    let size = px.round().max(1.) as u32;
                    let font = self.fonts.entry(size).or_insert_with(|| {
                        let mut font = null_mut();
                        GdipCreateFont(self.font_family, size as f32, 0, PIXEL, &mut font);
                        font
                    });
                    if !font.is_null() {
                        GdipSetSolidFillColor(self.brush, *color);
                        let utf16 = wide(text);
                        GdipDrawString(
                            g,
                            utf16.as_ptr(),
                            (utf16.len() - 1) as i32,
                            *font,
                            &[r.x, r.y, r.w, r.h],
                            self.format,
                            self.brush,
                        );
                    }
                }
                Op::Image(r, k, c) => {
                    let n = if k.starts_with("file:") || k.starts_with("brand:") {
                        (96. * s.scale).ceil().clamp(96., 256.) as u32
                    } else {
                        Icons::size(k, r.w)
                    };
                    let src = if k == "cover" {
                        s.artwork.as_deref().map(Vec::as_slice)
                    } else {
                        self.icons.pixels(k, n, *c)
                    };
                    if let Some(image) = src.and_then(|v| PixmapRef::from_bytes(v, n, n)) {
                        let mut target = canvas()?;
                        blit(&mut target, image, rect(0., 0., n as f32, n as f32), *r);
                    }
                }
                Op::Glass(r, rad, c) => {
                    let surface = self.lenses.get(*c);
                    let image = PixmapRef::from_bytes(&surface.data, surface.w, surface.h)
                        .ok_or("无效的玻璃纹理")?;
                    let mut target = canvas()?;
                    for (src, area) in surface.slices(*r, *rad) {
                        blit(&mut target, image, src, area);
                    }
                }
            }
            if let (Some(times), Some(start)) = (&mut self.timings, start) {
                let idx = match op {
                    Op::Box(..) => 0,
                    Op::Text(..) => 1,
                    Op::Image(..) => 2,
                    Op::Glass(_, _, crate::glass::HOVER) => 3,
                    Op::Glass(_, _, 0xfffbfcff) => 4,
                    Op::Glass(..) => 5,
                };
                times[idx] += start.elapsed().as_nanos() as u64;
            }
        }
        drop(guard);
        drop(dst);
        Ok(())
    }
}
