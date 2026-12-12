// Keep DWM blur strictly inside the slab. The transparent margin of the main
// layered window is needed for the magnification and bounce animations.
use super::*;
use windows_sys::Win32::System::LibraryLoader::GetProcAddress;

#[repr(C)]
struct Attribute {
    id: i32,
    data: *const i32,
    len: usize,
}
type Apply = unsafe extern "system" fn(HWND, *const Attribute) -> i32;

pub(super) struct Frost {
    window: HWND,
    bounds: [i32; 5],
}
impl Drop for Frost {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}
impl Frost {
    pub(super) unsafe fn create() -> Option<Self> {
        let address = GetProcAddress(
            GetModuleHandleW(wide("user32.dll").as_ptr()),
            c"SetWindowCompositionAttribute".as_ptr().cast(),
        )?;
        let apply: Apply = std::mem::transmute(address);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP | 0x0d,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return None;
        }
        let layer = Self {
            window,
            bounds: [0; 5],
        };
        // WCA_ACCENT_POLICY / ACCENT_ENABLE_BLURBEHIND. No acrylic noise or fade timer.
        let policy = [3i32, 0, 0, 0];
        let attr = Attribute {
            id: 19,
            data: policy.as_ptr(),
            len: size_of::<[i32; 4]>(),
        };
        if SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA) == 0 || apply(window, &attr) == 0 {
            return None;
        }
        Some(layer)
    }
    pub(super) unsafe fn place(&mut self, front: HWND, s: &Scene, r: Rect, radius: f32) {
        let bounds = [
            (s.area.x + r.x).round() as i32,
            (s.area.y + r.y).round() as i32,
            r.w.round() as i32,
            r.h.round() as i32,
            (radius * 2.).round() as i32,
        ];
        if self.bounds == bounds {
            return;
        }
        let [x, y, w, h, d] = bounds;
        let clip = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
        if clip.is_null() {
            return;
        }
        if SetWindowRgn(self.window, clip, 0) == 0 {
            DeleteObject(clip);
            return;
        }
        if SetWindowPos(
            self.window,
            front,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
        ) != 0
        {
            self.bounds = bounds
        }
    }
}
