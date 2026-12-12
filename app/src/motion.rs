//! A click-triggered DWM transition. The caller dispatches minimize on a short-lived
//! thread, so the popup is created, pumped and destroyed by the same thread.
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

const DURATION: Duration = Duration::from_millis(220);

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

struct Popup {
    hwnd: HWND,
    thumbnail: isize,
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if self.thumbnail != 0 {
                DwmUnregisterThumbnail(self.thumbnail);
            }
            DestroyWindow(self.hwnd);
        }
    }
}

impl Popup {
    unsafe fn new(source: HWND, r: RECT) -> Option<Self> {
        static CLASS: OnceLock<u16> = OnceLock::new();
        let instance = GetModuleHandleW(null());
        let atom = *CLASS.get_or_init(|| {
            let name: Vec<_> = "LumaDock.ThumbnailTransition"
                .encode_utf16()
                .chain([0])
                .collect();
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(popup_proc),
                lpszClassName: name.as_ptr(),
                hbrBackground: GetStockObject(BLACK_BRUSH),
                ..Default::default()
            };
            RegisterClassW(&class)
        });
        if atom == 0 {
            return None;
        }
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            atom as usize as *const u16,
            null(),
            WS_POPUP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let mut popup = Self { hwnd, thumbnail: 0 };
        if DwmRegisterThumbnail(hwnd, source, &mut popup.thumbnail) < 0
            || !popup.render(r.left, r.top, r.right - r.left, r.bottom - r.top)
        {
            return None;
        }
        Some(popup)
    }

    unsafe fn render(&self, x: i32, y: i32, width: i32, height: i32) -> bool {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            opacity: 255,
            fVisible: 1,
            ..Default::default()
        };
        if DwmUpdateThumbnailProperties(self.thumbnail, &props) < 0
            || SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
        {
            return false;
        }
        UpdateWindow(self.hwnd);
        true
    }
}

unsafe fn eligible(source: HWND) -> Option<u32> {
    if source.is_null()
        || source != GetForegroundWindow()
        || source == GetShellWindow()
        || IsWindowVisible(source) == 0
        || IsIconic(source) != 0
        || GetAncestor(source, GA_ROOT) != source
        || GetWindowTextLengthW(source) == 0
    {
        return None;
    }
    let style = GetWindowLongW(source, GWL_EXSTYLE) as u32;
    if style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
        || (style & WS_EX_APPWINDOW == 0 && !GetWindow(source, GW_OWNER).is_null())
    {
        return None;
    }
    let mut pid = 0;
    if GetWindowThreadProcessId(source, &mut pid) == 0 || pid == GetCurrentProcessId() {
        return None;
    }
    let mut cloaked = 0u32;
    let mut affinity = 0u32;
    if DwmGetWindowAttribute(
        source,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    ) < 0
        || cloaked != 0
        || (GetWindowDisplayAffinity(source, &mut affinity) != 0 && affinity != 0)
    {
        return None;
    }
    let mut name = [0u16; 256];
    let n = GetClassNameW(source, name.as_mut_ptr(), name.len() as i32);
    if n <= 0 {
        return None;
    }
    match String::from_utf16_lossy(&name[..n as usize]).as_str() {
        "Shell_TrayWnd"
        | "Shell_SecondaryTrayWnd"
        | "WorkerW"
        | "Progman"
        | "Windows.UI.Core.CoreWindow"
        | "TaskListThumbnailWnd"
        | "MultitaskingViewFrame"
        | "NotifyIconOverflowWindow"
        | "#32768" => None,
        _ => Some(pid),
    }
}

// v0.13.5 WindowHost.Animate uses smoothstep and a maximum final dimension of 20 physical pixels.
fn frame(r: RECT, x: i32, y: i32, t: f64) -> (i32, i32, i32, i32) {
    let width = f64::from(r.right - r.left);
    let height = f64::from(r.bottom - r.top);
    let end = (20.0 / width.max(height)).min(1.0);
    let progress = t * t * (3.0 - 2.0 * t);
    let scale = 1.0 - progress * (1.0 - end);
    let position = |start: i32, target: i32, size: f64| {
        (f64::from(start) * (1.0 - progress) + (f64::from(target) - size * end * 0.5) * progress)
            .round_ties_even() as i32
    };
    (
        position(r.left, x, width),
        position(r.top, y, height),
        (width * scale).round_ties_even().max(1.0) as i32,
        (height * scale).round_ties_even().max(1.0) as i32,
    )
}

pub fn minimize(hwnd: u64, target_x: i32, target_y: i32) -> bool {
    let Ok(raw) = usize::try_from(hwnd) else {
        return false;
    };
    let source = raw as HWND;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Some(pid) = eligible(source) else {
            return false;
        };
        let mut enabled = 0i32;
        let mut animation = ANIMATIONINFO {
            cbSize: size_of::<ANIMATIONINFO>() as u32,
            iMinAnimate: 0,
        };
        if DwmIsCompositionEnabled(&mut enabled) < 0
            || enabled == 0
            || SystemParametersInfoW(
                SPI_GETANIMATION,
                animation.cbSize,
                (&mut animation as *mut ANIMATIONINFO).cast(),
                0,
            ) == 0
            || animation.iMinAnimate == 0
        {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        CloseHandle(process);

        let mut r = RECT::default();
        if GetWindowRect(source, &mut r) == 0 || r.right <= r.left || r.bottom <= r.top {
            return false;
        }
        let Some(popup) = Popup::new(source, r) else {
            return false;
        };
        if eligible(source) != Some(pid) || ShowWindowAsync(source, SW_MINIMIZE) == 0 {
            return false;
        }

        // Once the minimize request is posted, never toggle a second time on an interrupted animation.
        let start = Instant::now();
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return true;
                }
                DispatchMessageW(&msg);
            }
            let t = start.elapsed().as_secs_f64() / DURATION.as_secs_f64();
            if t >= 1.0 {
                break;
            }
            let (x, y, w, h) = frame(r, target_x, target_y, t);
            if !popup.render(x, y, w, h) {
                break;
            }
            MsgWaitForMultipleObjectsEx(0, null(), 8, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_to_icon_on_a_negative_coordinate_monitor() {
        let r = RECT {
            left: -1920,
            top: 0,
            right: -920,
            bottom: 500,
        };
        assert_eq!(frame(r, -40, 1000, 0.0), (-1920, 0, 1000, 500));
        assert_eq!(frame(r, -40, 1000, 0.5), (-985, 498, 510, 255));
        assert_eq!(frame(r, -40, 1000, 1.0), (-50, 995, 20, 10));
        let tiny = RECT {
            left: 0,
            top: 0,
            right: 8,
            bottom: 4,
        };
        assert_eq!(frame(tiny, 10, -10, 1.0), (6, -12, 8, 4));
    }
}
