use super::*;
use crate::paint::{Icons, Op};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
};
pub(crate) struct Painter {
    lenses: crate::glass::Textures,
    target: ID2D1DCRenderTarget,
    text: IDWriteFactory,
    icons: Icons,
    formats: HashMap<u32, IDWriteTextFormat>,
}
impl Painter {
    pub(crate) unsafe fn new() -> Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        // The optical layers already came from the GPU. A second D3D device
        // for the small layered-window transfer retains the entire video driver.
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        let target = factory.CreateDCRenderTarget(&props)?;
        let text = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        Ok(Self {
            target,
            lenses: Default::default(),
            text,
            icons: Icons::default(),
            formats: HashMap::new(),
        })
    }
    pub(crate) unsafe fn draw(&mut self, w: HWND, s: &Scene) -> Result<()> {
        use windows::core::w;
        let r = s.area;
        let width = r.w.round() as i32;
        let height = r.h.round() as i32;
        let b = Bitmap::new(width, height);
        let t = &self.target;
        t.BindDC(
            windows::Win32::Graphics::Gdi::HDC(b.dc),
            &windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
        )?;
        let color = |c: u32| D2D1_COLOR_F {
            r: ((c >> 16) & 255) as f32 / 255.,
            g: ((c >> 8) & 255) as f32 / 255.,
            b: (c & 255) as f32 / 255.,
            a: (c >> 24) as f32 / 255.,
        };
        let boxf = |r: &Rect| D2D_RECT_F {
            left: r.x,
            top: r.y,
            right: r.x + r.w,
            bottom: r.y + r.h,
        };
        let brush = t.CreateSolidColorBrush(&color(0xffffffff), None)?;
        t.BeginDraw();
        t.Clear(Some(&color(0)));
        t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        for op in &s.ops {
            match op {
                Op::Glass(r, rad, c) => {
                    let surface = self.lenses.get(*c);
                    let props = D2D1_BITMAP_PROPERTIES {
                        pixelFormat: t.GetPixelFormat(),
                        dpiX: 96.,
                        dpiY: 96.,
                    };
                    let (x, y) = (surface.w, surface.h);
                    if let Ok(bitmap) = t.CreateBitmap(
                        D2D_SIZE_U {
                            width: x,
                            height: y,
                        },
                        Some(surface.data.as_ptr().cast()),
                        x * 4,
                        &props,
                    ) {
                        let alpha = (*c >> 24) as f32 / 255.;
                        {
                            for (src, dst) in surface.slices(*r, *rad) {
                                t.DrawBitmap(
                                    &bitmap,
                                    Some(&boxf(&dst)),
                                    alpha,
                                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                    Some(&boxf(&src)),
                                )
                            }
                        }
                    }
                }
                Op::Box(r, rad, c) => {
                    brush.SetColor(&color(*c));
                    t.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: boxf(r),
                            radiusX: *rad,
                            radiusY: *rad,
                        },
                        &brush,
                    )
                }
                Op::Text(r, str, size, c) => {
                    let id = size.to_bits();
                    if let std::collections::hash_map::Entry::Vacant(v) = self.formats.entry(id) {
                        if let Ok(f) = self.text.CreateTextFormat(
                            w!("Microsoft YaHei UI"),
                            None,
                            DWRITE_FONT_WEIGHT_NORMAL,
                            DWRITE_FONT_STYLE_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            *size,
                            w!("zh-CN"),
                        ) {
                            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                            v.insert(f);
                        }
                    }
                    if let Some(f) = self.formats.get(&id) {
                        brush.SetColor(&color(*c));
                        t.DrawText(
                            &str.encode_utf16().collect::<Vec<_>>(),
                            f,
                            &boxf(r),
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        )
                    }
                }
                Op::Image(r, k, c) => {
                    let size = if k.starts_with("file:") || k.starts_with("brand:") {
                        (96. * s.scale).ceil().clamp(96., 256.) as u32
                    } else {
                        Icons::size(k, r.w)
                    };
                    let image = if k == "cover" {
                        s.artwork.as_deref().map(Vec::as_slice)
                    } else {
                        self.icons.pixels(k, size, *c)
                    };
                    if let Some(data) = image {
                        let props = D2D1_BITMAP_PROPERTIES {
                            pixelFormat: t.GetPixelFormat(),
                            dpiX: 96.,
                            dpiY: 96.,
                        };
                        if let Ok(bitmap) = t.CreateBitmap(
                            D2D_SIZE_U {
                                width: size,
                                height: size,
                            },
                            Some(data.as_ptr().cast()),
                            size * 4,
                            &props,
                        ) {
                            t.DrawBitmap(
                                &bitmap,
                                Some(&boxf(r)),
                                1.,
                                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            )
                        }
                    }
                }
            }
        }
        t.EndDraw(None, None)?;
        let dst = POINT {
            x: r.x.round() as i32,
            y: r.y.round() as i32,
        };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if UpdateLayeredWindow(
            w,
            null_mut(),
            &dst,
            &size,
            b.dc,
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
}
