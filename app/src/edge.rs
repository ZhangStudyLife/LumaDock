//! WebView2 visual hosting for the original transparent Dock, bar and popovers.
use super::*;
use std::rc::Rc;
use webview2_com::{
    take_pwstr, CreateCoreWebView2CompositionControllerCompletedHandler as CompositionCreated,
    CreateCoreWebView2EnvironmentCompletedHandler as EnvironmentCreated,
    Microsoft::Web::WebView2::Win32::*, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, WebMessageReceivedEventHandler,
};
use windows::{
    core::{w, Interface, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{HWND as Handle, POINT as Point, RECT as Bounds},
        Graphics::DirectComposition::*,
    },
};

const SITE: &str = "https://lumadock.local/index.html";
#[derive(Clone)]
pub(super) struct Engine {
    env: ICoreWebView2Environment3,
    compositor: IDCompositionDevice,
}
impl Engine {
    pub(super) fn new() -> Result<Self> {
        // All surfaces share one environment and one renderer profile.
        let profile = data_path().join("WebView2");
        let location = HSTRING::from(profile.as_os_str());
        let (tx, rx) = mpsc::channel();
        EnvironmentCreated::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &location, None, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error, env| {
                error?;
                let _ = tx.send(env);
                Ok(())
            }),
        )?;
        let env = rx.recv()?.ok_or("WebView2 环境创建失败")?.cast()?;
        let compositor = unsafe { DCompositionCreateDevice2(None)? };
        Ok(Self { env, compositor })
    }
    pub(super) unsafe fn create(&self, hwnd: HWND, name: &'static str) -> Result<Rc<View>> {
        let env = self.env.clone();
        let parent = Handle(hwnd);
        let (tx, rx) = mpsc::channel();
        CompositionCreated::wait_for_async_operation(
            Box::new(move |handler| {
                env.CreateCoreWebView2CompositionController(parent, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error, controller| {
                error?;
                let _ = tx.send(controller);
                Ok(())
            }),
        )?;
        let composition = rx.recv()?.ok_or("无法建立透明合成视图")?;
        self.attach(hwnd, name, composition)
    }
    // Create the two interactive panels on the STA without running a nested wait loop.
    pub(super) unsafe fn prepare(
        &self,
        hwnd: HWND,
        name: &'static str,
        slot: std::rc::Weak<RefCell<Option<Rc<View>>>>,
    ) -> Result<()> {
        let engine = self.clone();
        let callback = CompositionCreated::create(Box::new(move |hr, controller| {
            let Some(slot) = slot.upgrade() else {
                return Ok(());
            };
            let finish = || -> Result<Rc<View>> {
                hr?;
                let controller = controller.ok_or("WebView2 面板创建失败")?;
                engine.attach(hwnd, name, controller)
            };
            match finish() {
                Ok(view) => {
                    slot.replace(Some(view));
                    send(Input::PanelReady);
                }
                Err(e) => send(Input::WebWarning(format!("{name} 初始化失败  {e}"))),
            }
            PostMessageW(hwnd, WAKE, 0, 0);
            Ok(())
        }));
        self.env
            .CreateCoreWebView2CompositionController(Handle(hwnd), &callback)?;
        Ok(())
    }
    unsafe fn attach(
        &self,
        hwnd: HWND,
        name: &'static str,
        composition: ICoreWebView2CompositionController,
    ) -> Result<Rc<View>> {
        let parent = Handle(hwnd);
        let controller: ICoreWebView2Controller = composition.cast()?;
        let target = self.compositor.CreateTargetForHwnd(parent, true)?;
        let root = self.compositor.CreateVisual()?;
        target.SetRoot(&root)?;
        composition.SetRootVisualTarget(&root)?;
        self.compositor.Commit()?;
        let color = if name == "settings" {
            COREWEBVIEW2_COLOR {
                A: 255,
                R: 243,
                G: 246,
                B: 250,
            }
        } else {
            COREWEBVIEW2_COLOR::default()
        };
        controller
            .cast::<ICoreWebView2Controller2>()?
            .SetDefaultBackgroundColor(color)?;
        let browser = controller.CoreWebView2()?;
        let settings = browser.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsWebMessageEnabled(true)?;
        let dir = HSTRING::from(crate::webview::assets_dir()?.as_os_str());
        browser
            .cast::<ICoreWebView2_3>()?
            .SetVirtualHostNameToFolderMapping(
                w!("lumadock.local"),
                &dir,
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
            )?;
        let mut token = 0;
        let address = format!("{SITE}#{name}");
        let allowed = address.clone();
        browser.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    if uri != allowed && uri != SITE {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        browser.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        let origin = address.clone();
        browser.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut raw = PWSTR::null();
                    args.Source(&mut raw)?;
                    let source = take_pwstr(raw);
                    if source != origin && source != SITE {
                        return Ok(());
                    }
                    args.TryGetWebMessageAsString(&mut raw)?;
                    let mut text = take_pwstr(raw);
                    if name == "dock" {
                        if let Ok(mut data) = serde_json::from_str::<Value>(&text) {
                            if data["cmd"] == "drop" {
                                let mut paths = Vec::new();
                                if let Ok(objects) = args
                                    .cast::<ICoreWebView2WebMessageReceivedEventArgs2>()
                                    .and_then(|a| a.AdditionalObjects())
                                {
                                    let mut count = 0;
                                    objects.Count(&mut count)?;
                                    for i in 0..count.min(24) {
                                        if let Ok(file) =
                                            objects.GetValueAtIndex(i)?.cast::<ICoreWebView2File>()
                                        {
                                            let mut path = PWSTR::null();
                                            file.Path(&mut path)?;
                                            paths.push(take_pwstr(path));
                                        }
                                    }
                                }
                                data["arg"] = json!(paths);
                                text = data.to_string()
                            }
                        }
                    }
                    send(Input::Web(name.into(), text));
                    PostMessageW(hwnd, WAKE, 0, 0);
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = Rc::new(View {
            hwnd,
            name,
            controller,
            composition,
            browser,
            _target: target,
            _root: root,
            inside: std::cell::Cell::new(false),
            active: std::cell::Cell::new(0),
            drop_registered: std::cell::Cell::new(false),
        });
        view.resize()?;
        view.controller.SetIsVisible(true)?;
        view.browser.Navigate(&HSTRING::from(address))?;
        VIEWS.with(|map| map.borrow_mut().insert(hwnd as usize, Rc::downgrade(&view)));
        if name == "dock" {
            if view.register_drop().is_ok() {
                view.drop_registered.set(true)
            } else {
                send(Input::WebWarning(
                    "当前 WebView2 无法接收拖入文件，可在设置中添加快捷方式。".into(),
                ))
            }
        }
        Ok(view)
    }
}

pub(super) struct View {
    hwnd: HWND,
    pub name: &'static str,
    controller: ICoreWebView2Controller,
    composition: ICoreWebView2CompositionController,
    browser: ICoreWebView2,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual,
    inside: std::cell::Cell<bool>,
    pub(super) active: std::cell::Cell<u64>,
    drop_registered: std::cell::Cell<bool>,
}
thread_local! {static VIEWS:RefCell<HashMap<usize,std::rc::Weak<View>>>=RefCell::new(HashMap::new());}
impl View {
    pub(super) unsafe fn resize(&self) -> Result<()> {
        let mut r = RECT::default();
        GetClientRect(self.hwnd, &mut r);
        if r.right > 0 && r.bottom > 0 {
            self.controller.SetBounds(Bounds {
                left: 0,
                top: 0,
                right: r.right,
                bottom: r.bottom,
            })?;
        }
        Ok(())
    }
    pub(super) fn deliver(&self, payload: &str) {
        unsafe {
            let _ = self.browser.PostWebMessageAsJson(&HSTRING::from(payload));
        }
    }
    pub(super) unsafe fn set_panel_visible(&self, epoch: u64) -> Result<()> {
        self.active.set(epoch);
        self.controller.SetIsVisible(epoch != 0)?;
        if epoch == 0 {
            self.inside.set(false);
        }
        Ok(())
    }
    unsafe fn mouse(&self, kind: Kind, msg: u32, wp: usize, lp: isize) {
        let mut pt = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        let mut data = 0;
        match msg {
            WM_MOUSEMOVE => {
                if !self.inside.replace(true) {
                    send(Input::Enter(kind, true));
                    let mut info = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut info);
                }
            }
            0x02a3 => {
                self.inside.set(false);
                send(Input::Enter(kind, false));
                pt = POINT::default()
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                ScreenToClient(self.hwnd, &mut pt);
                data = ((wp >> 16) as i16 as i32) as u32
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(self.hwnd);
                if kind == Kind::Panel {
                    let _ = self
                        .controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            _ => {}
        }
        let _ = self.composition.SendMouseInput(
            COREWEBVIEW2_MOUSE_EVENT_KIND(msg as i32),
            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS((wp & 0xffff) as i32),
            data,
            Point { x: pt.x, y: pt.y },
        );
        if matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) && GetCapture() == self.hwnd {
            ReleaseCapture();
        }
    }
}
pub(super) unsafe fn route(hwnd: HWND, kind: Kind, m: u32, p: WPARAM, l: LPARAM) -> Option<isize> {
    let view = VIEWS.with(|map| map.borrow().get(&(hwnd as usize)).and_then(|v| v.upgrade()))?;
    match m {
        WM_SIZE => {
            let _ = view.resize();
        }
        WM_MOVE => {
            let _ = view.controller.NotifyParentWindowPositionChanged();
        }
        WM_ACTIVATE if view.name == "quick" && p & 0xffff == 0 => {
            let epoch = view.active.get();
            if epoch != 0 && IsChild(hwnd, l as HWND) == 0 {
                send(Input::QuickBlur(epoch))
            }
        }
        WM_KILLFOCUS => return None,
        WM_SETFOCUS if kind == Kind::Panel => {
            let _ = view
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        WM_SETCURSOR if l & 0xffff == HTCLIENT as isize => {
            let mut cursor = windows::Win32::UI::WindowsAndMessaging::HCURSOR::default();
            if view.composition.Cursor(&mut cursor).is_ok() {
                SetCursor(cursor.0);
                return Some(1);
            }
        }
        WM_MOUSEACTIVATE if kind != Kind::Panel => return Some(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | 0x02a3 | WM_LBUTTONDOWN | WM_LBUTTONUP
        | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP => {
            view.mouse(kind, m, p, l);
            return Some(0);
        }
        _ => {}
    }
    None
}
impl Drop for View {
    fn drop(&mut self) {
        VIEWS.with(|m| m.borrow_mut().remove(&(self.hwnd as usize)));
        unsafe {
            if self.drop_registered.get() {
                let _ = windows::Win32::System::Ole::RevokeDragDrop(Handle(self.hwnd));
            }
            let _ = self.controller.Close();
        }
    }
}
use windows::Win32::{
    Foundation::POINTL,
    System::{
        Com::IDataObject,
        Ole::{IDropTarget, IDropTarget_Impl, RegisterDragDrop, DROPEFFECT},
        SystemServices::MODIFIERKEYS_FLAGS,
    },
};

#[windows::core::implement(IDropTarget)]
struct DropProxy {
    hwnd: Handle,
    controller: ICoreWebView2CompositionController3,
}
impl DropProxy {
    fn local(&self, p: &POINTL) -> Point {
        let mut pt = POINT { x: p.x, y: p.y };
        unsafe {
            ScreenToClient(self.hwnd.0, &mut pt);
        }
        Point { x: pt.x, y: pt.y }
    }
}
impl IDropTarget_Impl for DropProxy_Impl {
    fn DragEnter(
        &self,
        d: windows_core::Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        unsafe {
            self.controller
                .DragEnter(d.ok()?, keys.0, self.local(pt), effect.cast())
        }
    }
    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        unsafe {
            self.controller
                .DragOver(keys.0, self.local(pt), effect.cast())
        }
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        unsafe { self.controller.DragLeave() }
    }
    fn Drop(
        &self,
        d: windows_core::Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        unsafe {
            self.controller
                .Drop(d.ok()?, keys.0, self.local(pt), effect.cast())
        }
    }
}
impl View {
    unsafe fn register_drop(&self) -> Result<()> {
        let handler: IDropTarget = DropProxy {
            hwnd: Handle(self.hwnd),
            controller: self.composition.cast()?,
        }
        .into();
        RegisterDragDrop(Handle(self.hwnd), &handler)?;
        Ok(())
    }
}
