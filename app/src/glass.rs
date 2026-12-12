//! Native port of Liquid Glass UI's tinted card pass (LICENSE-liquid-glass).
//! A surface only needs a shader pass when its geometry or tint changes.
use crate::*;
use paint::rect;
use std::{
    ffi::{CStr, CString},
    ptr::{null, null_mut},
};
#[cfg(not(windows))]
#[path = "egl.rs"]
mod egl;
#[cfg(not(windows))]
use egl::*;
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, OpenGL::*},
    UI::WindowsAndMessaging::*,
};

pub struct Surface {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}
impl Surface {
    fn baked(color: u32) -> Self {
        let bytes: &[u8] = match color {
            0x243e5b => include_bytes!("../glass/243e5b.png"),
            0xedf5ff => include_bytes!("../glass/edf5ff.png"),
            0x181921 => include_bytes!("../glass/181921.png"),
            0x19324c => include_bytes!("../glass/19324c.png"),
            0xf4f8ff => include_bytes!("../glass/f4f8ff.png"),
            0x10121b => include_bytes!("../glass/10121b.png"),
            0xfbfcff | 0xa0cfff => include_bytes!("../glass/fbfcff.png"),
            _ => include_bytes!("../glass/edf4ff.png"),
        };
        let mut decoder = png::Decoder::new(bytes).read_info().unwrap();
        let mut data = vec![0; decoder.output_buffer_size()];
        let info = decoder.next_frame(&mut data).unwrap();
        for pixel in data.chunks_exact_mut(4) {
            pixel.swap(0, 2)
        }
        Self {
            w: info.width,
            h: info.height,
            data,
        }
    }
    pub fn slices(&self, r: Rect, rad: f32) -> Vec<(Rect, Rect)> {
        if self.w == 96 {
            return vec![(rect(0., 0., 96., 96.), r)];
        }
        let cut = if self.h == 68 { 26. } else { 54. };
        let dx = rad.min(r.w * 0.49).min(r.h * 0.49);
        let x = [0., cut, self.w as f32 - cut, self.w as f32];
        let y = [0., cut, self.h as f32 - cut, self.h as f32];
        let u = [r.x, r.x + dx, r.x + r.w - dx, r.x + r.w];
        let v = [r.y, r.y + dx, r.y + r.h - dx, r.y + r.h];
        let mut out = vec![];
        for j in 0..3 {
            for i in 0..3 {
                out.push((
                    rect(x[i], y[j], x[i + 1] - x[i], y[j + 1] - y[j]),
                    rect(u[i], v[j], u[i + 1] - u[i], v[j + 1] - v[j]),
                ));
            }
        }
        out
    }
}
// Generate the fixed optical layers together. Destroying an OpenGL context alone
// does not release vendor driver heaps; the shader process ends after the pass.
pub const HOVER: u32 = 0xbaa0cfff;
const CARDS: [(u32, u32, u32, u32); 9] = [
    (0x243e5b, 512, 156, 52),
    (0xedf5ff, 512, 156, 52),
    (0x181921, 512, 156, 52),
    (0x19324c, 512, 68, 24),
    (0xf4f8ff, 512, 68, 24),
    (0x10121b, 512, 68, 24),
    (0xedf4ff, 320, 320, 50),
    (0xfbfcff, 96, 96, 47),
    (HOVER & 0xffffff, 96, 96, 47),
];
pub fn generate() -> Result<()> {
    use std::io::Write;
    let _ctx = unsafe { Context::open() }.ok_or("OpenGL not available")?;
    for (color, w, h, r) in CARDS {
        let pixels = unsafe { shade(w, h, r as f32, color, 2.) }.ok_or("glass shader failed")?;
        fs::File::create_new(format!("glass-{color:x}.bgra"))?.write_all(&pixels.data)?;
    }
    Ok(())
}
pub struct Textures {
    dir: Option<tempfile::TempDir>,
    cache: HashMap<u32, (Surface, u8)>,
}
impl Default for Textures {
    fn default() -> Self {
        let dir = tempfile::tempdir().ok().and_then(|dir| {
            let ok = std::process::Command::new(std::env::current_exe().ok()?)
                .arg("--glass-pass")
                .current_dir(dir.path())
                .status()
                .ok()?
                .success();
            ok.then_some(dir)
        });
        if let Some(out) = std::env::var_os("LUMA_BENCH_DIR") {
            let _ = fs::write(
                PathBuf::from(out).join("pass.txt"),
                if dir.is_some() { "native" } else { "atlas" },
            );
        }
        Self {
            dir,
            cache: HashMap::new(),
        }
    }
}
impl Textures {
    pub fn get(&mut self, c: u32) -> &Surface {
        let (color, w, h, _) = CARDS
            .into_iter()
            .find(|v| v.0 == (c & 0xffffff))
            .unwrap_or(CARDS[6]);
        let alpha = (c >> 24) as u8;
        if self.cache.get(&color).is_none_or(|entry| entry.1 != alpha) {
            let loaded = self
                .dir
                .as_ref()
                .and_then(|dir| fs::read(dir.path().join(format!("glass-{color:x}.bgra"))).ok());
            let mut image = match loaded {
                Some(data) if data.len() == (w * h * 4) as usize => Surface { w, h, data },
                _ => Surface::baked(color),
            };
            if alpha != 255 {
                for value in &mut image.data {
                    *value = ((*value as u16 * alpha as u16 + 127) / 255) as u8;
                }
            }
            self.cache.insert(color, (image, alpha));
        }
        &self.cache[&color].0
    }
}

#[cfg(windows)]
struct Context {
    window: HWND,
    dc: HDC,
    gl: HGLRC,
}
#[cfg(windows)]
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(null_mut(), null_mut());
            if !self.gl.is_null() {
                wglDeleteContext(self.gl);
            }
            ReleaseDC(self.window, self.dc);
            DestroyWindow(self.window);
        }
    }
}
#[cfg(windows)]
impl Context {
    unsafe fn open() -> Option<Self> {
        let name: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            name.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if window.is_null() {
            return None;
        }
        let dc = GetDC(window);
        let mut ctx = Self {
            window,
            dc,
            gl: null_mut(),
        };
        let spec = PIXELFORMATDESCRIPTOR {
            nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16,
            nVersion: 1,
            dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL,
            iPixelType: PFD_TYPE_RGBA,
            cColorBits: 32,
            cAlphaBits: 8,
            ..Default::default()
        };
        let pf = ChoosePixelFormat(dc, &spec);
        if pf == 0 || SetPixelFormat(dc, pf, &spec) == 0 {
            return None;
        }
        ctx.gl = wglCreateContext(dc);
        if ctx.gl.is_null() || wglMakeCurrent(dc, ctx.gl) == 0 {
            return None;
        }
        Some(ctx)
    }
}
macro_rules! gl {
    ($name:literal,$ty:ty) => {{
        let f = wglGetProcAddress(concat!($name, "\0").as_ptr())?;
        if (f as usize) <= 3 || f as usize == usize::MAX {
            return None;
        }
        std::mem::transmute::<_, $ty>(f)
    }};
}
unsafe fn shade(w: u32, h: u32, r: f32, color: u32, scale: f32) -> Option<Surface> {
    if w > 16384 || h > 16384 || w as u64 * h as u64 > 8_388_608 {
        return None;
    }

    let create = gl!("glCreateShader", unsafe extern "system" fn(u32) -> u32);
    let source = gl!(
        "glShaderSource",
        unsafe extern "system" fn(u32, i32, *const *const i8, *const i32)
    );
    let compile = gl!("glCompileShader", unsafe extern "system" fn(u32));
    let attach = gl!("glAttachShader", unsafe extern "system" fn(u32, u32));
    let shader_status = gl!(
        "glGetShaderiv",
        unsafe extern "system" fn(u32, u32, *mut i32)
    );
    let program = gl!("glCreateProgram", unsafe extern "system" fn() -> u32)();
    let mut status = 0;
    let hover = color == (HOVER & 0xffffff);
    let knob = color == 0xfbfcff || hover;
    let fragment = if knob {
        include_str!("../glass/control.frag")
    } else {
        include_str!("../glass/card.frag")
    };
    let vertex="#version 330 core\nout vec2 vUv;void main(){vUv=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(vUv*2.-1.,0.,1.);}";
    for (kind, src) in [(0x8b31, vertex), (0x8b30, fragment)] {
        let shader = create(kind);
        let src = CString::new(src).ok()?;
        source(shader, 1, &src.as_ptr(), null());
        compile(shader);
        shader_status(shader, 0x8b81, &mut status);
        if status != 1 {
            return None;
        }
        attach(program, shader);
    }
    gl!("glLinkProgram", unsafe extern "system" fn(u32))(program);
    gl!(
        "glGetProgramiv",
        unsafe extern "system" fn(u32, u32, *mut i32)
    )(program, 0x8b82, &mut status);
    if status != 1 {
        return None;
    }
    gl!("glUseProgram", unsafe extern "system" fn(u32))(program);
    let mut framebuffer = 0;
    let mut renderbuffer = 0;
    let mut vao = 0;
    gl!(
        "glGenVertexArrays",
        unsafe extern "system" fn(i32, *mut u32)
    )(1, &mut vao);
    gl!("glBindVertexArray", unsafe extern "system" fn(u32))(vao);
    gl!(
        "glGenFramebuffers",
        unsafe extern "system" fn(i32, *mut u32)
    )(1, &mut framebuffer);
    gl!("glBindFramebuffer", unsafe extern "system" fn(u32, u32))(0x8d40, framebuffer);
    gl!(
        "glGenRenderbuffers",
        unsafe extern "system" fn(i32, *mut u32)
    )(1, &mut renderbuffer);
    gl!("glBindRenderbuffer", unsafe extern "system" fn(u32, u32))(0x8d41, renderbuffer);
    gl!(
        "glRenderbufferStorage",
        unsafe extern "system" fn(u32, u32, i32, i32)
    )(0x8d41, 0x8058, w as i32, h as i32);
    gl!(
        "glFramebufferRenderbuffer",
        unsafe extern "system" fn(u32, u32, u32, u32)
    )(0x8d40, 0x8ce0, 0x8d41, renderbuffer);
    if gl!(
        "glCheckFramebufferStatus",
        unsafe extern "system" fn(u32) -> u32
    )(0x8d40)
        != 0x8cd5
    {
        return None;
    }
    let location = gl!(
        "glGetUniformLocation",
        unsafe extern "system" fn(u32, *const i8) -> i32
    );
    let loc = |name: &str| location(program, CString::new(format!("u{name}")).unwrap().as_ptr());
    let one = gl!("glUniform1f", unsafe extern "system" fn(i32, f32));
    let two = gl!("glUniform2f", unsafe extern "system" fn(i32, f32, f32));
    let three = gl!("glUniform3f", unsafe extern "system" fn(i32, f32, f32, f32));
    let four = gl!(
        "glUniform4f",
        unsafe extern "system" fn(i32, f32, f32, f32, f32)
    );
    let unit = h as f32 / 120.;
    let radius = (r.min(w.min(h) as f32 * 0.5 - 0.5) / unit).max(0.);
    let rgb = |shift: u32| ((color >> shift) & 255) as f32 / 255.;
    for (name, v) in [
        ("Unit", unit),
        ("DevicePx", 1. / unit),
        ("CssPx", scale / unit),
        ("Radius", radius),
        ("FieldRadius", radius),
        ("Bevel", (radius * 1.2).clamp(2., 50.4)),
        ("Band", 12.348),
        ("EdgeClear", 0.42),
        ("EdgeBand", 0.245),
        ("BendCurve", 12.),
        ("FrostEdge", 1.),
        ("Saturation", 1.5),
        ("Rim", 0.68),
        ("Inner", 0.19),
        ("TopRefl", 0.15),
        ("TopBase", 0.012),
        ("Caustic", 0.17),
        ("RimWidth", 1.34),
        ("Fresnel", 0.23),
        ("ShadowSoft", 20.),
        ("Fall", 1.),
        ("LightMix", 0.94),
        ("BezelShine", 0.8),
    ] {
        if !(knob && name == "FrostEdge") {
            one(loc(name), v)
        }
    }
    two(loc("Size"), w as f32, h as f32);
    for name in ["Center", "Half"] {
        two(loc(name), w as f32 / (2. * unit), 60.)
    }
    two(loc("LightDir"), -0.7, -0.7);
    two(loc("Under"), 0., 1.);
    three(loc("Surface"), 1., 1., 1.);
    three(loc("Color"), rgb(16), rgb(8), rgb(0));
    if knob {
        let mut texture = 0;
        glGenTextures(1, &mut texture);
        glBindTexture(0x0de1, texture);
        glTexParameteri(0x0de1, 0x2801, 0x2601);
        let clear = 0u32;
        glTexImage2D(
            0x0de1,
            0,
            0x8058,
            1,
            1,
            0,
            0x1908,
            0x1401,
            (&clear as *const u32).cast(),
        );
        two(loc("Stretch"), 1., 1.);
        three(loc("FrostCenter"), 0.99, 0.995, 1.);
        three(loc("FrostEdge"), 0.69, 0.81, 0.96);
        for (name, v) in [
            ("LensOn", 1.),
            ("Frost", 1.),
            ("Rim", 0.55),
            ("Inner", 0.1),
            ("TopRefl", 0.3),
            ("Caustic", 0.08),
            ("ShSoft", 10.),
            ("FgHide", 1.),
        ] {
            one(loc(name), v)
        }
    }
    for name in ["Corners", "FieldCorners"] {
        four(loc(name), radius, radius, radius, radius)
    }
    four(loc("Mirror"), 0., 0., 10., 0.);
    four(loc("BlobLook"), rgb(16), rgb(8), rgb(0), 1.);
    four(loc("BlobMat"), 0., 0., 1.6, 0.35);
    four(loc("AroundBox"), 0., 0., 1., 1.);
    four(loc("Bezel"), 0., 0., 1., 0.);
    if hover {
        three(loc("FrostCenter"), 0.42, 0.62, 0.87);
        three(loc("FrostEdge"), 0.75, 0.91, 1.);
        one(loc("Rim"), 0.96);
        one(loc("Inner"), 0.22);
        one(loc("Caustic"), 0.24);
        four(loc("Light"), -16., -45., 46., 0.94);
    } else {
        four(loc("Light"), 0., 0., 1., 0.);
    }
    glViewport(0, 0, w as i32, h as i32);
    glDrawArrays(4, 0, 3);
    let mut data = vec![0u8; (w * h * 4) as usize];
    glReadPixels(
        0,
        0,
        w as i32,
        h as i32,
        0x80e1,
        0x1401,
        data.as_mut_ptr().cast(),
    );
    if glGetError() != 0 || data[((h / 2 * w + w / 2) * 4 + 3) as usize] < 240 {
        return None;
    }
    let stride = w as usize * 4;
    for row in 0..h as usize / 2 {
        let (top, bottom) = data.split_at_mut((h as usize - 1 - row) * stride);
        top[row * stride..(row + 1) * stride].swap_with_slice(&mut bottom[..stride]);
    }
    let renderer = glGetString(0x1f01);
    if !renderer.is_null() {
        let gpu = CStr::from_ptr(renderer.cast()).to_string_lossy();
        if let Some(dir) = std::env::var_os("LUMA_BENCH_DIR") {
            let _ = fs::write(PathBuf::from(dir).join("renderer.txt"), gpu.as_bytes());
        }
    }
    Some(Surface { w, h, data })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn main_body(shader: &str) -> String {
        shader
            .split_once("void main()")
            .unwrap()
            .1
            .split('`')
            .next()
            .unwrap()
            .split_whitespace()
            .collect()
    }
    #[test]
    fn optical_equations_match_upstream() {
        for (source, port) in [
            (
                include_str!("../../frontend/src/components/liquid-glass/engine.ts"),
                include_str!("../glass/card.frag"),
            ),
            (
                include_str!(
                    "../../frontend/src/components/liquid-glass/controls/glass/runtime.ts"
                ),
                include_str!("../glass/control.frag"),
            ),
        ] {
            let fragment = source.split_once("const FRAGMENT = ").unwrap().1;
            assert_eq!(main_body(fragment), main_body(port));
        }
    }
    #[test]
    fn fallback_surfaces_have_transparent_edges_and_a_solid_center() {
        for (key, _, _, _) in CARDS {
            let image = Surface::baked(key);
            assert!(image.data[3] < 50);
            assert!(image.data[((image.h / 2 * image.w + image.w / 2) * 4 + 3) as usize] > 240);
        }
    }
}
