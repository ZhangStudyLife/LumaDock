// Off-screen OpenGL 3.3 context for the Linux material worker.
use std::{ffi::c_void, ptr::null_mut};
type Ptr = *mut c_void;
#[link(name = "EGL")]
extern "C" {
    fn eglGetDisplay(display: Ptr) -> Ptr;
    fn eglInitialize(display: Ptr, major: *mut i32, minor: *mut i32) -> u32;
    fn eglBindAPI(api: u32) -> u32;
    fn eglChooseConfig(
        display: Ptr,
        attrs: *const i32,
        result: *mut Ptr,
        max: i32,
        count: *mut i32,
    ) -> u32;
    fn eglCreatePbufferSurface(d: Ptr, cfg: Ptr, attrs: *const i32) -> Ptr;
    fn eglCreateContext(d: Ptr, cfg: Ptr, share: Ptr, attrs: *const i32) -> Ptr;
    fn eglMakeCurrent(d: Ptr, a: Ptr, b: Ptr, c: Ptr) -> u32;
    fn eglTerminate(d: Ptr) -> u32;
    #[link_name = "eglGetProcAddress"]
    pub fn wglGetProcAddress(name: *const u8) -> Option<unsafe extern "system" fn() -> isize>;
}
#[link(name = "GL")]
extern "C" {
    pub fn glBindTexture(target: u32, tex: u32);
    pub fn glGenTextures(n: i32, tex: *mut u32);
    pub fn glTexParameteri(target: u32, key: u32, value: i32);
    pub fn glTexImage2D(
        target: u32,
        level: i32,
        internal: i32,
        w: i32,
        h: i32,
        border: i32,
        format: u32,
        kind: u32,
        data: *const c_void,
    );
    pub fn glViewport(x: i32, y: i32, w: i32, h: i32);
    pub fn glDrawArrays(mode: u32, first: i32, count: i32);
    pub fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, data: *mut c_void);
    pub fn glGetError() -> u32;
    pub fn glGetString(name: u32) -> *const u8;
}
pub struct Context(Ptr);
impl Context {
    pub unsafe fn open() -> Option<Self> {
        let d = eglGetDisplay(null_mut());
        if d.is_null() || eglInitialize(d, null_mut(), null_mut()) == 0 {
            return None;
        }
        let display = Self(d);
        if eglBindAPI(0x30a2) == 0 {
            return None;
        }
        let mut cfg = null_mut();
        let mut count = 0;
        let attrs = [0x3033, 1, 0x3040, 8, 0x3021, 8, 0x3038];
        if eglChooseConfig(d, attrs.as_ptr(), &mut cfg, 1, &mut count) == 0 || count == 0 {
            return None;
        }
        let p = eglCreatePbufferSurface(d, cfg, [0x3057, 1, 0x3056, 1, 0x3038].as_ptr());
        let c = eglCreateContext(d, cfg, null_mut(), [0x3098, 3, 0x30fb, 3, 0x3038].as_ptr());
        if p.is_null() || c.is_null() || eglMakeCurrent(d, p, p, c) == 0 {
            return None;
        }
        Some(display)
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            eglMakeCurrent(self.0, null_mut(), null_mut(), null_mut());
            eglTerminate(self.0);
        }
    }
}
