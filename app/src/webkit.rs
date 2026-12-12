// GTK owns these windows and dispatches input directly to the upstream React views.
// The X11 connection separately owns the tray, window list, input shapes and thumbnails.
use super::*;
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::{c_char, c_int, c_ulong, c_void, CStr, CString},
    ptr::{null, null_mut},
    sync::OnceLock,
};

type Ptr = *mut c_void;
type Str = *const c_char;
type Callback = *const c_void;

#[link(name = "gtk-3")]
extern "C" {
    fn gtk_init_check(argc: Ptr, argv: Ptr) -> c_int;
    fn gtk_window_new(kind: c_int) -> Ptr;
    fn gtk_window_set_title(window: Ptr, title: Str);
    fn gtk_window_set_accept_focus(window: Ptr, accept: c_int);
    fn gtk_window_set_decorated(window: Ptr, decorated: c_int);
    fn gtk_window_set_type_hint(window: Ptr, hint: c_int);
    fn gtk_window_set_keep_above(window: Ptr, above: c_int);
    fn gtk_window_set_skip_taskbar_hint(window: Ptr, skip: c_int);
    fn gtk_window_move(window: Ptr, x: c_int, y: c_int);
    fn gtk_window_resize(window: Ptr, w: c_int, h: c_int);
    fn gtk_widget_get_screen(widget: Ptr) -> Ptr;
    fn gtk_widget_set_visual(widget: Ptr, visual: Ptr);
    fn gtk_widget_set_app_paintable(widget: Ptr, paintable: c_int);
    fn gtk_widget_set_size_request(widget: Ptr, w: c_int, h: c_int);
    fn gtk_widget_get_window(widget: Ptr) -> Ptr;
    fn gtk_widget_get_scale_factor(widget: Ptr) -> c_int;
    fn gtk_widget_realize(widget: Ptr);
    fn gtk_widget_show_all(widget: Ptr);
    fn gtk_widget_grab_focus(widget: Ptr);
    fn gtk_widget_destroy(widget: Ptr);
    fn gtk_container_add(container: Ptr, widget: Ptr);
    fn gtk_selection_data_get_uris(data: Ptr) -> *mut Str;
    fn gtk_menu_new() -> Ptr;
    fn gtk_menu_item_new_with_label(label: Str) -> Ptr;
    fn gtk_menu_shell_append(menu: Ptr, item: Ptr);
    fn gtk_menu_attach_to_widget(menu: Ptr, widget: Ptr, detach: Ptr);
    fn gtk_menu_popup(
        menu: Ptr,
        parent: Ptr,
        item: Ptr,
        position: Ptr,
        data: Ptr,
        button: u32,
        time: u32,
    );
}

#[link(name = "gdk-3")]
extern "C" {
    fn gdk_set_allowed_backends(backends: Str);
    fn gdk_screen_get_rgba_visual(screen: Ptr) -> Ptr;
    fn gdk_x11_window_get_xid(window: Ptr) -> c_ulong;
    fn gdk_display_get_default() -> Ptr;
    fn gdk_display_get_primary_monitor(display: Ptr) -> Ptr;
    fn gdk_monitor_get_scale_factor(monitor: Ptr) -> c_int;
    fn gdk_display_sync(display: Ptr);
}

#[cfg_attr(not(feature = "native-gpu"), link(name = "webkit2gtk-4.1"))]
extern "C" {
    fn webkit_web_context_get_default() -> Ptr;
    fn webkit_web_context_get_security_manager(context: Ptr) -> Ptr;
    fn webkit_security_manager_register_uri_scheme_as_secure(manager: Ptr, scheme: Str);
    fn webkit_security_manager_register_uri_scheme_as_cors_enabled(manager: Ptr, scheme: Str);
    fn webkit_web_context_register_uri_scheme(
        context: Ptr,
        scheme: Str,
        callback: Callback,
        user: Ptr,
        destroy: Ptr,
    );
    fn webkit_uri_scheme_request_get_uri(req: Ptr) -> Str;
    fn webkit_uri_scheme_request_finish(req: Ptr, stream: Ptr, len: i64, mime: Str);
    fn webkit_web_view_new() -> Ptr;
    fn webkit_web_view_get_settings(view: Ptr) -> Ptr;
    fn webkit_settings_set_enable_webgl(settings: Ptr, on: c_int);
    fn webkit_web_view_set_background_color(view: Ptr, color: *const f64);
    fn webkit_web_view_get_user_content_manager(view: Ptr) -> Ptr;
    fn webkit_user_content_manager_register_script_message_handler(
        manager: Ptr,
        name: Str,
    ) -> c_int;
    fn webkit_javascript_result_get_js_value(result: Ptr) -> Ptr;
    fn webkit_web_view_load_uri(view: Ptr, uri: Str);
    fn webkit_web_view_run_javascript(
        view: Ptr,
        script: Str,
        cancel: Ptr,
        callback: Ptr,
        user: Ptr,
    );
    fn webkit_navigation_policy_decision_get_request(decision: Ptr) -> Ptr;
    fn webkit_uri_request_get_uri(req: Ptr) -> Str;
    fn webkit_policy_decision_ignore(decision: Ptr);
}

#[cfg_attr(not(feature = "native-gpu"), link(name = "javascriptcoregtk-4.1"))]
extern "C" {
    fn jsc_value_to_string(value: Ptr) -> *mut c_char;
}

#[link(name = "gobject-2.0")]
extern "C" {
    fn g_object_unref(object: Ptr);
    fn g_signal_connect_data(
        object: Ptr,
        name: Str,
        callback: Callback,
        user: Ptr,
        destroy: Option<unsafe extern "C" fn(Ptr, Ptr)>,
        flags: u32,
    ) -> c_ulong;
}
#[link(name = "gio-2.0")]
extern "C" {
    fn g_memory_input_stream_new_from_bytes(bytes: Ptr) -> Ptr;
}
#[link(name = "glib-2.0")]
extern "C" {
    fn g_bytes_new(data: *const u8, size: usize) -> Ptr;
    fn g_bytes_unref(bytes: Ptr);
    fn g_free(value: Ptr);
    fn g_strfreev(strings: *mut Str);
    fn g_main_context_iteration(context: Ptr, wait: c_int) -> c_int;
    fn g_unix_fd_add(fd: c_int, condition: c_int, callback: Callback, user: Ptr) -> u32;
    fn g_timeout_add(ms: u32, callback: Callback, user: Ptr) -> u32;
    fn g_source_remove(id: u32) -> c_int;
}

static ROOT: OnceLock<PathBuf> = OnceLock::new();
thread_local! {
    static EVENTS: RefCell<VecDeque<Input>> = const { RefCell::new(VecDeque::new()) };
}

fn emit(input: Input) {
    EVENTS.with(|events| events.borrow_mut().push_back(input));
}

pub(super) fn next_event() -> Option<Input> {
    EVENTS.with(|events| events.borrow_mut().pop_front())
}

fn asset(uri: &str) -> Option<(Vec<u8>, &'static CStr)> {
    let base = ROOT.get()?;
    let requested = uri.strip_prefix("luma://app/")?.split(['?', '#']).next()?;
    let path = base.join(requested).canonicalize().ok()?;
    if !path.starts_with(base) {
        return None;
    }
    let mime = match path.extension()?.to_str()? {
        "html" => c"text/html",
        "js" | "mjs" => c"text/javascript",
        "css" => c"text/css",
        "svg" => c"image/svg+xml",
        "png" => c"image/png",
        "woff2" => c"font/woff2",
        _ => return None,
    };
    Some((fs::read(path).ok()?, mime))
}

// A private scheme lets ES modules resolve each other without allowing file:// access.
unsafe extern "C" fn serve(req: Ptr, _: Ptr) {
    let uri = CStr::from_ptr(webkit_uri_scheme_request_get_uri(req));
    let (data, mime) = uri
        .to_str()
        .ok()
        .and_then(asset)
        .unwrap_or_else(|| (Vec::new(), c"text/plain"));
    let bytes = g_bytes_new(data.as_ptr(), data.len());
    let stream = g_memory_input_stream_new_from_bytes(bytes);
    webkit_uri_scheme_request_finish(req, stream, data.len() as i64, mime.as_ptr());
    g_object_unref(stream);
    g_bytes_unref(bytes);
}

unsafe extern "C" fn decide(_: Ptr, decision: Ptr, kind: c_int, _: Ptr) -> c_int {
    // WebKitPolicyDecisionType: navigation=0, new window=1, resource response=2.
    if kind == 2 {
        return 0;
    }
    if kind == 0 {
        let req = webkit_navigation_policy_decision_get_request(decision);
        let url = CStr::from_ptr(webkit_uri_request_get_uri(req));
        if url.to_bytes().split(|&b| b == b'#').next() == Some(b"luma://app/index.html".as_slice())
        {
            return 0;
        }
    }
    webkit_policy_decision_ignore(decision);
    1
}

unsafe extern "C" fn free_string(data: Ptr, _: Ptr) {
    drop(Box::from_raw(data as *mut String));
}

unsafe fn on(object: Ptr, signal: &CStr, handler: Callback, arg: &str) {
    let data = Box::into_raw(Box::new(arg.to_owned())).cast();
    g_signal_connect_data(object, signal.as_ptr(), handler, data, Some(free_string), 0);
}

unsafe extern "C" fn message(_: Ptr, result: Ptr, data: Ptr) {
    let value = webkit_javascript_result_get_js_value(result);
    if value.is_null() {
        return;
    }
    let raw = jsc_value_to_string(value);
    if raw.is_null() {
        return;
    }
    if let Ok(message) = CStr::from_ptr(raw).to_str() {
        emit(Input::Web(
            (*(data as *const String)).clone(),
            message.to_owned(),
        ));
    }
    g_free(raw.cast());
}

unsafe extern "C" fn suppress_browser_menu(_: Ptr, _: Ptr, _: Ptr, _: Ptr, _: Ptr) -> c_int {
    1
}

unsafe extern "C" fn panel_closed(_: Ptr, _: Ptr, _: Ptr) -> c_int {
    emit(Input::Blur);
    1
}

unsafe extern "C" fn dropped(
    _: Ptr,
    _: Ptr,
    _: c_int,
    _: c_int,
    selection: Ptr,
    _: u32,
    _: u32,
    _: Ptr,
) {
    let files = gtk_selection_data_get_uris(selection);
    if files.is_null() {
        return;
    }
    let mut paths = vec![];
    let mut path = files;
    while !(*path).is_null() {
        if let Ok(uri) = CStr::from_ptr(*path).to_str() {
            if let Ok((file, None)) = pangocairo::glib::filename_from_uri(uri) {
                if file.is_absolute() && file.exists() {
                    paths.push(file.to_string_lossy().into_owned());
                }
            }
        }
        path = path.add(1);
    }
    g_strfreev(files);
    if !paths.is_empty() {
        emit(Input::Drop(paths));
    }
}

unsafe extern "C" fn chosen(_: Ptr, data: Ptr) {
    emit(Input::Action((*(data as *const String)).clone()));
}

unsafe extern "C" fn menu_closed(menu: Ptr, _: Ptr) {
    gtk_widget_destroy(menu);
}

unsafe extern "C" fn fd_ready(_: c_int, _: c_int, _: Ptr) -> c_int {
    1
}
unsafe extern "C" fn timeout(_: Ptr) -> c_int {
    1
}

// GLib polls the X11 and worker sockets alongside WebKit's descriptors. The
// one-shot deadline is the application's next timer, not a periodic GTK tick.
pub(super) struct Pump([u32; 2]);

pub(super) fn init() -> Result<()> {
    unsafe {
        gdk_set_allowed_backends(c"x11".as_ptr());
        if gtk_init_check(null_mut(), null_mut()) == 0 {
            return Err("无法初始化 GTK X11 窗口".into());
        }
    }
    Ok(())
}

// GTK3 on X11 uses one integer scale for the whole display, including its
// WebKit CSS pixel coordinates. RandR and X Shape use physical pixels.
pub(super) fn scale() -> f32 {
    unsafe {
        let monitor = gdk_display_get_primary_monitor(gdk_display_get_default());
        if monitor.is_null() {
            1.
        } else {
            gdk_monitor_get_scale_factor(monitor).max(1) as f32
        }
    }
}

impl Pump {
    pub fn new(x: c_int, wake: c_int) -> Result<Self> {
        let root = crate::webview::assets_dir()?.canonicalize()?;
        unsafe {
            if ROOT.set(root).is_ok() {
                let context = webkit_web_context_get_default();
                let security = webkit_web_context_get_security_manager(context);
                webkit_security_manager_register_uri_scheme_as_secure(security, c"luma".as_ptr());
                webkit_security_manager_register_uri_scheme_as_cors_enabled(
                    security,
                    c"luma".as_ptr(),
                );
                webkit_web_context_register_uri_scheme(
                    context,
                    c"luma".as_ptr(),
                    serve as Callback,
                    null_mut(),
                    null_mut(),
                );
            }
            Ok(Self([
                g_unix_fd_add(x, 1, fd_ready as Callback, null_mut()),
                g_unix_fd_add(wake, 1, fd_ready as Callback, null_mut()),
            ]))
        }
    }

    pub fn wait(&self, delay: Duration) {
        unsafe {
            let ms = delay.as_millis().min(u32::MAX as u128) as u32;
            if ms == 0 {
                g_main_context_iteration(null_mut(), 0);
                return;
            }
            let timer = g_timeout_add(ms, timeout as Callback, null_mut());
            g_main_context_iteration(null_mut(), 1);
            g_source_remove(timer);
        }
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        for id in self.0 {
            unsafe {
                g_source_remove(id);
            }
        }
    }
}

pub(super) struct View {
    pub name: &'static str,
    window: Ptr,
    page: Ptr,
}

impl View {
    pub fn new(name: &'static str, area: Rect) -> Result<Self> {
        let settings = name == "settings";
        let popup = name == "dock" || name == "quick";
        let url = CString::new(format!("luma://app/index.html#{name}"))?;
        unsafe {
            let window = gtk_window_new(popup as c_int);
            let page = webkit_web_view_new();
            let view = Self { name, window, page };
            let visual = gdk_screen_get_rgba_visual(gtk_widget_get_screen(window));
            if visual.is_null() {
                return Err("X11 缺少透明窗口视觉格式".into());
            }
            gtk_widget_set_visual(window, visual);
            gtk_widget_set_app_paintable(window, 1);
            gtk_window_set_decorated(window, settings as c_int);
            gtk_window_set_title(
                window,
                (if settings {
                    c"Luma Dock · 设置"
                } else {
                    c"Luma Dock"
                })
                .as_ptr(),
            );
            if !settings {
                gtk_window_set_skip_taskbar_hint(window, 1);
                gtk_window_set_keep_above(window, 1);
                if name != "quick" {
                    gtk_window_set_type_hint(window, 6);
                    gtk_window_set_accept_focus(window, 0);
                }
            } else {
                gtk_widget_set_size_request(window, 560, 480);
                on(window, c"delete-event", panel_closed as Callback, "");
            }
            if name == "dock" {
                on(page, c"drag-data-received", dropped as Callback, "");
            }
            let mgr = webkit_web_view_get_user_content_manager(page);
            on(
                mgr,
                c"script-message-received::luma",
                message as Callback,
                name,
            );
            if webkit_user_content_manager_register_script_message_handler(mgr, c"luma".as_ptr())
                == 0
            {
                return Err("无法注册 WebKit 前端消息".into());
            }
            on(page, c"decide-policy", decide as Callback, "");
            on(page, c"context-menu", suppress_browser_menu as Callback, "");
            webkit_settings_set_enable_webgl(webkit_web_view_get_settings(page), 1);
            webkit_web_view_set_background_color(page, [0.0; 4].as_ptr());
            gtk_container_add(window, page);
            view.position(area);
            gtk_widget_realize(window);
            gdk_display_sync(gdk_display_get_default());
            webkit_web_view_load_uri(page, url.as_ptr());
            Ok(view)
        }
    }

    pub fn xid(&self) -> u32 {
        unsafe { gdk_x11_window_get_xid(gtk_widget_get_window(self.window)) as u32 }
    }

    pub fn position(&self, r: Rect) {
        unsafe {
            let scale = gtk_widget_get_scale_factor(self.window).max(1) as f32;
            gtk_window_move(
                self.window,
                (r.x / scale).round() as i32,
                (r.y / scale).round() as i32,
            );
            gtk_window_resize(
                self.window,
                (r.w / scale).round().max(1.) as i32,
                (r.h / scale).round().max(1.) as i32,
            );
        }
    }

    pub fn show(&self) {
        unsafe {
            gtk_widget_show_all(self.window);
            if matches!(self.name, "settings" | "quick") {
                gtk_widget_grab_focus(self.page);
            }
            gdk_display_sync(gdk_display_get_default());
        }
    }

    pub fn send(&self, json: &str) {
        if let Ok(js) = CString::new(format!("if(window.lumaReceive)window.lumaReceive({json})")) {
            unsafe {
                webkit_web_view_run_javascript(
                    self.page,
                    js.as_ptr(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
            }
        }
    }

    pub fn menu(&self, items: &[(String, String)]) -> Result<()> {
        let labels = items
            .iter()
            .map(|(name, _)| CString::new(name.as_str()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        unsafe {
            let menu = gtk_menu_new();
            gtk_menu_attach_to_widget(menu, self.window, null_mut());
            for (label, (_, cmd)) in labels.iter().zip(items) {
                let item = gtk_menu_item_new_with_label(label.as_ptr());
                on(item, c"activate", chosen as Callback, cmd);
                gtk_menu_shell_append(menu, item);
            }
            on(menu, c"selection-done", menu_closed as Callback, "");
            gtk_widget_show_all(menu);
            gtk_menu_popup(menu, null_mut(), null_mut(), null_mut(), null_mut(), 0, 0);
        }
        Ok(())
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            gtk_widget_destroy(self.window);
        }
    }
}
