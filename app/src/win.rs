use crate::*;
use paint::rect;
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::AtomicUsize,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{
        Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*,
    },
};
#[path = "win_devices.rs"]
mod devices;
#[path = "edge.rs"]
mod edge;
pub use devices::*;
const WAKE: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const BAR: u32 = WM_APP + 4;
const FINISH_DOCK_TRANSITION: usize = 0x4c44;
static ROOT: AtomicUsize = AtomicUsize::new(0);
thread_local! {
 static NEXT_CLIP:std::cell::Cell<Option<RECT>>=const{std::cell::Cell::new(None)};
    static CHANGED:RefCell<std::collections::HashSet<usize>>=RefCell::new(Default::default());
 static EVENTS:RefCell<VecDeque<Input>>=const{RefCell::new(VecDeque::new())};
 static KINDS:RefCell<HashMap<usize,Kind>>=RefCell::new(HashMap::new());
}
fn send(e: Input) {
    EVENTS.with(|v| v.borrow_mut().push_back(e))
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn class() -> Vec<u16> {
    wide("LumaDock.Native.v1")
}
pub fn activate() -> Result<()> {
    unsafe {
        let w = FindWindowW(class().as_ptr(), wide("LumaDock.Main").as_ptr());
        if !w.is_null() {
            PostMessageW(w, SHOW, 0, 0);
        }
    }
    Ok(())
}
unsafe fn clip(hwnd: HWND, r: RECT) {
    let region = CreateRectRgn(r.left, r.top, r.right, r.bottom);
    if SetWindowRgn(hwnd, region, 1) == 0 {
        DeleteObject(region);
    }
}
unsafe extern "system" fn proc(w: HWND, m: u32, p: WPARAM, l: LPARAM) -> LRESULT {
    let kind = KINDS.with(|v| v.borrow().get(&(w as usize)).copied());
    if let Some(k) = kind {
        if let Some(ret) = edge::route(w, k, m, p, l) {
            return ret;
        }
        if m == WM_KILLFOCUS {
            return DefWindowProcW(w, m, p, l);
        }
    }
    match m {
        WM_TIMER if p == FINISH_DOCK_TRANSITION && kind == Some(Kind::Dock) => {
            KillTimer(w, p);
            if let Some(r) = NEXT_CLIP.with(|next| next.take()) {
                clip(w, r)
            }
        }
        WAKE => {}
        SHOW => send(Input::Action("settings".into())),
        WM_CLOSE => {
            if kind == Some(Kind::Panel) {
                send(Input::Blur)
            } else {
                send(Input::Stop)
            }
        }
        WM_HOTKEY => send(Input::Action("folders".into())),
        TRAY => match l as u32 {
            WM_LBUTTONUP => send(Input::Action("settings".into())),
            WM_RBUTTONUP => send(Input::Action("menu".into())),
            NIN_BALLOONUSERCLICK => send(Input::Action("updates".into())),
            _ => {}
        },
        BAR if p as u32 == ABN_POSCHANGED => send(Input::Displays),
        WM_DISPLAYCHANGE | WM_DPICHANGED => send(Input::Displays),
        WM_POWERBROADCAST | WM_DEVICECHANGE => send(Input::Devices),
        WM_KILLFOCUS if kind == Some(Kind::Panel) => send(Input::Blur),
        WM_KEYDOWN => {
            let k = match p as u16 {
                VK_ESCAPE => "Escape",
                VK_LEFT => "Left",
                VK_RIGHT => "Right",
                VK_BACK => "BackSpace",
                VK_RETURN => "Return",
                _ => "",
            };
            if !k.is_empty() {
                send(Input::Key(k.into()))
            }
        }
        WM_CHAR if p == 22 => {
            use windows_sys::Win32::System::{DataExchange::*, Memory::*};
            if OpenClipboard(w) != 0 {
                let handle = GetClipboardData(13);
                if !handle.is_null() {
                    let ptr = GlobalLock(handle) as *const u16;
                    if !ptr.is_null() {
                        let data =
                            std::slice::from_raw_parts(ptr, (GlobalSize(handle) / 2).min(4096));
                        let n = data.iter().position(|v| *v == 0).unwrap_or(data.len());
                        send(Input::Paste(String::from_utf16_lossy(&data[..n])));
                        GlobalUnlock(handle);
                    }
                }
                CloseClipboard();
            }
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(p as u32).filter(|c| !c.is_control()) {
                send(Input::Key(c.to_string()))
            }
        }
        0x02a3 => {
            if let Some(k) = kind {
                send(Input::Point(k, -1., -1., -2))
            }
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL => {
            if let Some(k) = kind {
                let mut pt = POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                };
                let code = match m {
                    WM_LBUTTONDOWN => {
                        SetCapture(w);
                        1
                    }
                    WM_LBUTTONUP => {
                        ReleaseCapture();
                        2
                    }
                    WM_RBUTTONUP => 3,
                    WM_MOUSEWHEEL => {
                        ScreenToClient(w, &mut pt);
                        if (p >> 16) as i16 > 0 {
                            4
                        } else {
                            5
                        }
                    }
                    _ => {
                        let mut info = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: w,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut info);
                        0
                    }
                };
                send(Input::Point(k, pt.x as f32, pt.y as f32, code))
            }
        }
        WM_DROPFILES => {
            let h = p as HDROP;
            let mut paths = vec![];
            for i in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0) {
                let mut path = vec![0; DragQueryFileW(h, i, null_mut(), 0) as usize + 1];
                let n = DragQueryFileW(h, i, path.as_mut_ptr(), path.len() as u32);
                paths.push(String::from_utf16_lossy(&path[..n as usize]));
            }
            DragFinish(h);
            send(Input::Drop(paths))
        }
        _ => return DefWindowProcW(w, m, p, l),
    }
    0
}
unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    what: u32,
    w: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if w.is_null()
        || (what >= EVENT_OBJECT_CREATE
            && (object != 0 || (what != EVENT_OBJECT_DESTROY && GetAncestor(w, GA_ROOT) != w)))
    {
        return;
    }
    if what == EVENT_OBJECT_LOCATIONCHANGE && w != GetForegroundWindow() {
        return;
    }
    CHANGED.with(|v| v.borrow_mut().insert(w as usize));
    EVENTS.with(|v| {
        let mut a = v.borrow_mut();
        if !matches!(a.back(), Some(Input::Windows)) {
            a.push_back(Input::Windows)
        }
    });
}
unsafe extern "system" fn enumerate(w: HWND, p: LPARAM) -> i32 {
    if IsWindowVisible(w) == 0
        || GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        || !GetWindow(w, GW_OWNER).is_null()
    {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    if pid == GetCurrentProcessId() {
        return 1;
    }
    let mut cloaked = 0i32;
    DwmGetWindowAttribute(
        w,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut i32).cast(),
        4,
    );
    if cloaked != 0 {
        return 1;
    }
    let mut title = [0u16; 512];
    let n = GetWindowTextW(w, title.as_mut_ptr(), 512);
    if n <= 0 {
        return 1;
    }
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return 1;
    }
    let mut path = [0u16; 4096];
    let mut count = 4096;
    let ok = QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut count);
    CloseHandle(h);
    if ok == 0 {
        return 1;
    }
    let mut rc = RECT::default();
    GetWindowRect(w, &mut rc);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut info);
    let m = info.rcMonitor;
    let full = IsIconic(w) == 0
        && rc.left <= m.left
        && rc.right >= m.right
        && rc.top <= m.top
        && rc.bottom >= m.bottom
        && GetWindowLongW(w, GWL_STYLE) as u32 & WS_CAPTION == 0;
    (*(p as *mut Vec<Window>)).push(Window {
        id: w as usize as u64,
        title: String::from_utf16_lossy(&title[..n as usize]),
        path: String::from_utf16_lossy(&path[..count as usize]),
        active: GetForegroundWindow() == w,
        full,
        overlap: rc.top < m.top + 39 && IsZoomed(w) == 0,
    });
    1
}
pub fn toggle(id: u64, minimize: bool) {
    unsafe {
        let w = id as usize as HWND;
        if IsWindow(w) == 0 {
            return;
        }
        if GetForegroundWindow() == w && minimize {
            ShowWindowAsync(w, SW_MINIMIZE);
        } else {
            if IsIconic(w) != 0 {
                ShowWindowAsync(w, SW_RESTORE);
            }
            SetForegroundWindow(w);
        }
    }
}
unsafe extern "system" fn monitor(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> i32 {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(m, &mut info.monitorInfo) == 0 {
        return 1;
    }
    let mut dx = 96;
    let mut dy = 96;
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let r = info.monitorInfo.rcMonitor;
    let work = info.monitorInfo.rcWork;
    let id = String::from_utf16_lossy(&info.szDevice)
        .trim_end_matches('\0')
        .to_string();
    let out = &mut *(p as *mut Vec<Monitor>);
    let v = Monitor {
        id,
        scale: dx as f32 / 96.,
        rect: rect(
            work.left as f32,
            r.top as f32,
            (work.right - work.left) as f32,
            (work.bottom - r.top) as f32,
        ),
    };
    if info.monitorInfo.dwFlags & 1 != 0 {
        out.insert(0, v)
    } else {
        out.push(v)
    }
    1
}
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    data: *mut u8,
}
impl Bitmap {
    unsafe fn new(w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(null_mut());
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        let old = SelectObject(dc, bitmap);
        Self {
            dc,
            bitmap,
            old,
            data: ptr.cast(),
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
pub fn icon(path: &str, size: u32) -> Option<Vec<u8>> {
    unsafe {
        let mut info = SHFILEINFOW::default();
        if SHGetFileInfoW(
            wide(path).as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        ) == 0
        {
            return None;
        }
        let b = Bitmap::new(size as i32, size as i32);
        let ok = DrawIconEx(
            b.dc,
            0,
            0,
            info.hIcon,
            size as i32,
            size as i32,
            0,
            null_mut(),
            DI_NORMAL,
        );
        DestroyIcon(info.hIcon);
        if ok == 0 || b.data.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(b.data, (size * size * 4) as usize).to_vec())
    }
}
pub struct Host {
    main: HWND,
    engine: edge::Engine,
    views: HashMap<Kind, std::rc::Rc<edge::View>>,
    windows: HashMap<Kind, HWND>,
    hooks: Vec<HWINEVENTHOOK>,
    clients: Option<Vec<Window>>,
    thumb: Option<isize>,
    bar: bool,
    shortcut: String,
}
unsafe fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        ..Default::default()
    };
    let mut tip = [0; 128];
    tip[..10].copy_from_slice(&wide("Luma Dock"));
    d.szTip = tip;
    d
}
impl Host {
    pub fn new() -> Result<Self> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED,
            )?;
            windows::Win32::System::Ole::OleInitialize(None)?;
            let name = class();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: name.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let main = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                name.as_ptr(),
                wide("LumaDock.Main").as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            if main.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            ROOT.store(main as usize, Ordering::Relaxed);
            Shell_NotifyIconW(NIM_ADD, &data(main));
            let mut hooks = vec![];
            for (from, to) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE),
            ] {
                let hook = SetWinEventHook(
                    from,
                    to,
                    null_mut(),
                    Some(event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if !hook.is_null() {
                    hooks.push(hook)
                }
            }
            Ok(Self {
                main,
                engine: edge::Engine::new()?,
                views: HashMap::new(),
                windows: HashMap::new(),
                hooks,
                clients: None,
                thumb: None,
                bar: false,
                shortcut: String::new(),
            })
        }
    }
    pub fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| unsafe {
            PostMessageW(ROOT.load(Ordering::Relaxed) as HWND, WAKE, 0, 0);
        })
    }
    pub fn monitors(&self) -> Vec<Monitor> {
        let mut out = vec![];
        unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(monitor),
                &mut out as *mut Vec<Monitor> as isize,
            );
        }
        out
    }
    pub fn windows(&mut self) -> Vec<Window> {
        let all = self.clients.get_or_insert_with(|| {
            let mut initial = vec![];
            unsafe {
                EnumWindows(Some(enumerate), &mut initial as *mut Vec<Window> as isize);
            }
            initial
        });
        let active = unsafe { GetForegroundWindow() } as usize;
        CHANGED.with(|changed| {
            let mut next = Vec::<Window>::with_capacity(1);
            for id in changed.borrow_mut().drain() {
                unsafe {
                    enumerate(id as HWND, &mut next as *mut Vec<Window> as isize);
                }
                let old = all.iter().position(|w| w.id == id as u64);
                match (old, next.pop()) {
                    (Some(i), Some(win)) => all[i] = win,
                    (Some(i), None) => {
                        all.remove(i);
                    }
                    (None, Some(win)) => all.push(win),
                    _ => {}
                }
            }
        });
        for w in all.iter_mut() {
            w.active = w.id == active as u64
        }
        all.clone()
    }
    unsafe fn appbar(&mut self, r: Option<Rect>) {
        let mut d = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.main,
            uCallbackMessage: BAR,
            uEdge: ABE_TOP,
            ..Default::default()
        };
        if let Some(r) = r {
            if !self.bar {
                self.bar = SHAppBarMessage(ABM_NEW, &mut d) != 0;
            }
            let make = |top: i32| RECT {
                left: r.x as i32,
                right: (r.x + r.w) as i32,
                top,
                bottom: top + r.h as i32,
            };
            d.rc = make(r.y as i32);
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            d.rc = make(d.rc.top);
            SHAppBarMessage(ABM_SETPOS, &mut d);
        } else if self.bar {
            SHAppBarMessage(ABM_REMOVE, &mut d);
            self.bar = false
        }
    }
    pub fn present(
        &mut self,
        frames: &[Scene],
        saved: &mut HashMap<Kind, Scene>,
        app: &App,
    ) -> Result<()> {
        unsafe {
            let short = app.cfg.text("folderShortcut");
            if self.shortcut != short {
                UnregisterHotKey(self.main, 1);
                if short != "off" {
                    let (mods, key) = match short {
                        "Ctrl+Shift+F12" => (MOD_CONTROL | MOD_SHIFT, VK_F12),
                        "Ctrl+Alt+F" => (MOD_CONTROL | MOD_ALT, VK_F),
                        _ => (MOD_CONTROL | MOD_ALT, VK_E),
                    };
                    RegisterHotKey(self.main, 1, mods | MOD_NOREPEAT, key as u32);
                }
                self.shortcut = short.into();
            }
            if app.cfg.on("top") {
                let mon = app.monitor();
                let rc = mon.rect;
                if saved
                    .get(&Kind::Bar)
                    .is_none_or(|s| s.area.x != rc.x || s.area.w != rc.w)
                {
                    self.appbar(Some(rect(rc.x, rc.y, rc.w, 39. * mon.scale)))
                }
            } else {
                self.appbar(None)
            }
            self.windows.retain(|kind, hwnd| {
                let retain = frames.iter().any(|s| s.kind == *kind)
                    && (*kind != Kind::Panel
                        || self
                            .views
                            .get(kind)
                            .is_some_and(|v| (v.name == "settings") == (app.panel == "settings")));
                if !retain {
                    KINDS.with(|m| m.borrow_mut().remove(&(*hwnd as usize)));
                    self.views.remove(kind);
                    DestroyWindow(*hwnd);
                    saved.remove(kind);
                }
                retain
            });
            for frame in frames {
                if saved.get(&frame.kind) == Some(frame) {
                    continue;
                }
                let r = frame.area;
                let name = match frame.kind {
                    Kind::Dock => "dock",
                    Kind::Bar => "finder",
                    Kind::Panel if app.panel == "settings" => "settings",
                    Kind::Panel => "quick",
                    Kind::Preview => continue,
                };
                let settings = name == "settings";
                let popup = frame.kind == Kind::Panel;
                let fresh = !self.windows.contains_key(&frame.kind);
                let hwnd = if fresh {
                    let ex = WS_EX_NOREDIRECTIONBITMAP
                        | if settings {
                            WS_EX_APPWINDOW
                        } else {
                            WS_EX_TOOLWINDOW
                                | WS_EX_TOPMOST
                                | if popup { 0 } else { WS_EX_NOACTIVATE }
                        };
                    let style = if settings {
                        WS_OVERLAPPEDWINDOW
                    } else {
                        WS_POPUP
                    };
                    let mut bounds = RECT {
                        left: r.x.round() as i32,
                        top: r.y.round() as i32,
                        right: (r.x + r.w).round() as i32,
                        bottom: (r.y + r.h).round() as i32,
                    };
                    if settings {
                        AdjustWindowRectExForDpi(
                            &mut bounds,
                            style,
                            0,
                            ex,
                            (frame.scale * 96.).round() as u32,
                        );
                    }
                    let title = if settings {
                        "Luma Dock · 设置"
                    } else {
                        "Luma Dock"
                    };
                    let hwnd = CreateWindowExW(
                        ex,
                        class().as_ptr(),
                        wide(title).as_ptr(),
                        style,
                        bounds.left,
                        bounds.top,
                        bounds.right - bounds.left,
                        bounds.bottom - bounds.top,
                        null_mut(),
                        null_mut(),
                        GetModuleHandleW(null()),
                        null(),
                    );
                    if hwnd.is_null() {
                        return Err(std::io::Error::last_os_error().into());
                    }
                    KINDS.with(|m| m.borrow_mut().insert(hwnd as usize, frame.kind));
                    self.windows.insert(frame.kind, hwnd);
                    self.views
                        .insert(frame.kind, self.engine.create(hwnd, name)?);
                    hwnd
                } else {
                    self.windows[&frame.kind]
                };
                if !settings {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        r.x.round() as i32,
                        r.y.round() as i32,
                        r.w.round() as i32,
                        r.h.round() as i32,
                        SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                    if matches!(frame.kind, Kind::Dock | Kind::Bar) {
                        let hit = frame.hits[0].0;
                        // Clip the unused preview area so underlying desktop windows receive input.
                        let grow =
                            if frame.kind == Kind::Dock && hit.h.min(hit.w) > 3. * frame.scale {
                                (8. * frame.scale) as i32
                            } else {
                                0
                            };
                        let bounds = RECT {
                            left: hit.x.floor() as i32 - grow,
                            top: hit.y.floor() as i32 - grow,
                            right: (hit.x + hit.w).ceil() as i32 + grow,
                            bottom: (hit.y + hit.h).ceil() as i32 + grow,
                        };
                        if frame.kind == Kind::Dock {
                            // A Win32 region clips composition as well as input. Wait for the
                            // 110 ms hover grace + 210 ms shrink, or the 240 ms slide to finish.
                            KillTimer(hwnd, FINISH_DOCK_TRANSITION);
                            NEXT_CLIP.with(|next| next.set(None));
                            let shrinking = saved.get(&Kind::Dock).is_some_and(|last| {
                                let old = last.hits[0].0;
                                last.area == frame.area && (old.w > hit.w || old.h > hit.h)
                            });
                            if shrinking && SetTimer(hwnd, FINISH_DOCK_TRANSITION, 350, None) != 0 {
                                NEXT_CLIP.with(|next| next.set(Some(bounds)));
                            } else {
                                clip(hwnd, bounds)
                            }
                        } else {
                            clip(hwnd, bounds)
                        }
                    }
                }
                if fresh {
                    ShowWindow(hwnd, if popup { SW_SHOW } else { SW_SHOWNOACTIVATE });
                    if popup {
                        SetForegroundWindow(hwnd);
                    }
                }
                saved.insert(frame.kind, frame.clone());
            }
            Ok(())
        }
    }
    pub fn web_send(&self, view: &str, json: &str) {
        if let Some(edge) = self.views.values().find(|v| v.name == view) {
            edge.deliver(json)
        }
    }
    pub fn web_menu(&mut self, items: &[(String, String)]) -> Result<()> {
        unsafe {
            let h = CreatePopupMenu();
            if h.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            for (i, (label, _)) in items.iter().enumerate() {
                AppendMenuW(
                    h,
                    MF_STRING,
                    i + 1,
                    wide(&label.replace('&', "&&")).as_ptr(),
                );
            }
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.main);
            let index = TrackPopupMenu(
                h,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.main,
                null(),
            );
            DestroyMenu(h);
            PostMessageW(self.main, WM_NULL, 0, 0);
            if index > 0 {
                if let Some((_, cmd)) = items.get(index as usize - 1) {
                    send(Input::Action(cmd.clone()))
                }
            }
        }
        Ok(())
    }
    pub fn web_preview(&mut self, source: Option<u64>, rect: Rect) -> bool {
        unsafe {
            if let Some(t) = self.thumb.take() {
                DwmUnregisterThumbnail(t);
            }
            let Some(src) = source else { return true };
            let Some(&w) = self.windows.get(&Kind::Dock) else {
                return false;
            };
            let mut t = 0;
            if DwmRegisterThumbnail(w, src as usize as HWND, &mut t) < 0 {
                return false;
            }
            let mut sz = SIZE::default();
            if DwmQueryThumbnailSourceSize(t, &mut sz) < 0 || sz.cx <= 0 || sz.cy <= 0 {
                DwmUnregisterThumbnail(t);
                return false;
            }
            let k = (rect.w / sz.cx as f32).min(rect.h / sz.cy as f32);
            let width = (sz.cx as f32 * k).round() as i32;
            let height = (sz.cy as f32 * k).round() as i32;
            let left = (rect.x + (rect.w - width as f32) * 0.5).round() as i32;
            let top = (rect.y + (rect.h - height as f32) * 0.5).round() as i32;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                },
                opacity: 255,
                fVisible: 1,
                ..Default::default()
            };
            if DwmUpdateThumbnailProperties(t, &props) < 0 {
                DwmUnregisterThumbnail(t);
                return false;
            }
            self.thumb = Some(t);
            true
        }
    }
    pub fn wait(&mut self, delay: Duration) -> Result<Input> {
        unsafe {
            if let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
                return Ok(e);
            }
            let mut msg = MSG::default();
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                delay.as_millis().min(60000) as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(Input::Stop);
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
                    return Ok(e);
                }
            }
            Ok(Input::Wake)
        }
    }
    pub fn notify(&self, msg: &str) {
        unsafe {
            let mut d = data(self.main);
            d.uFlags = NIF_INFO;
            let mut info = [0; 256];
            for (i, u) in msg.encode_utf16().take(255).enumerate() {
                info[i] = u
            }
            d.szInfo = info;
            Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
    pub fn close(&mut self) {
        unsafe {
            self.appbar(None);
            self.views.clear();
            if let Some(t) = self.thumb.take() {
                DwmUnregisterThumbnail(t);
            }
            for h in self.hooks.drain(..) {
                UnhookWinEvent(h);
            }
            UnregisterHotKey(self.main, 1);
            Shell_NotifyIconW(NIM_DELETE, &data(self.main));
            DestroyWindow(self.main);
        }
    }
}
