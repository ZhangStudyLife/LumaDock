use crate::*;
use crate::{Arc, Window};
use paint::{rect, Icons, Op};
use std::{
    io::{Read, Write},
    os::unix::{io::AsRawFd, net::UnixStream},
    process::{Command, Stdio},
};
use x11rb::{
    connection::Connection,
    protocol::{composite, damage, randr, render, shape, xproto::*, Event as XEvent},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};
#[path = "linux_devices.rs"]
mod devices;
#[path = "webkit.rs"]
mod webkit;
pub use devices::*;
type X = RustConnection;
x11rb::atom_manager! {
 pub Atoms: AtomCookies{
 _NET_CLIENT_LIST,_NET_ACTIVE_WINDOW,_NET_WM_NAME,UTF8_STRING,_NET_WM_PID,
 _NET_WM_WINDOW_TYPE,_NET_WM_WINDOW_TYPE_DOCK,_NET_WM_WINDOW_TYPE_DESKTOP,_NET_WM_WINDOW_TYPE_DIALOG,
 _NET_WM_STATE,_NET_WM_STATE_ABOVE,_NET_WM_STATE_STICKY,_NET_WM_STATE_SKIP_TASKBAR,_NET_WM_STATE_FULLSCREEN,
 _NET_WM_STRUT_PARTIAL,_NET_WM_ICON,WM_CHANGE_STATE,WM_PROTOCOLS,WM_DELETE_WINDOW,
 _LUMA_DOCK,_LUMA_ACTIVATE,_NET_SYSTEM_TRAY_S0,_NET_SYSTEM_TRAY_OPCODE,_XEMBED_INFO,
 XdndAware,XdndEnter,XdndPosition,XdndStatus,XdndDrop,XdndSelection,XdndFinished,XdndActionCopy,XdndLeave,XdndTypeList,
 _LUMA_DROP,CLIPBOARD,_LUMA_PASTE,
 }
}
fn prop(c: &X, w: u32, a: u32) -> Vec<u32> {
    c.get_property(false, w, a, AtomEnum::ANY, 0, 65536)
        .ok()
        .and_then(|r| r.reply().ok())
        .and_then(|v| v.value32().map(|it| it.collect()))
        .unwrap_or_default()
}
fn send(c: &X, root: u32, w: u32, a: u32, d: [u32; 5]) -> Result<()> {
    let e = ClientMessageEvent::new(32, w, a, d);
    c.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        e,
    )?;
    c.flush()?;
    Ok(())
}
pub fn activate() -> Result<()> {
    let (c, i) = x11rb::connect(None)?;
    let a = Atoms::new(&c)?.reply()?;
    let owner = c.get_selection_owner(a._LUMA_DOCK)?.reply()?.owner;
    if owner != 0 {
        c.send_event(
            false,
            owner,
            EventMask::NO_EVENT,
            ClientMessageEvent::new(32, owner, a._LUMA_ACTIVATE, [0u32; 5]),
        )?;
        c.flush()?
    }
    let _ = i;
    Ok(())
}
pub fn toggle(w: u64, minimize: bool) {
    let Ok((c, i)) = x11rb::connect(None) else {
        return;
    };
    let Ok(cookie) = Atoms::new(&c) else { return };
    let Ok(a) = cookie.reply() else { return };
    let root = c.setup().roots[i].root;
    if minimize && prop(&c, root, a._NET_ACTIVE_WINDOW).first() == Some(&(w as u32)) {
        let _ = send(&c, root, w as u32, a.WM_CHANGE_STATE, [3, 0, 0, 0, 0]);
    } else {
        let _ = send(&c, root, w as u32, a._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
    }
}
pub fn icon(path: &str, size: u32) -> Option<Vec<u8>> {
    if let Some(data) = devices::themed(path, size) {
        return Some(data);
    }
    let (c, i) = x11rb::connect(None).ok()?;
    let a = Atoms::new(&c).ok()?.reply().ok()?;
    for w in prop(&c, c.setup().roots[i].root, a._NET_CLIENT_LIST) {
        let Some(pid) = prop(&c, w, a._NET_WM_PID).first().copied() else {
            continue;
        };
        if fs::read_link(format!("/proc/{pid}/exe")).ok().as_deref() != Some(Path::new(path)) {
            continue;
        }
        let values = prop(&c, w, a._NET_WM_ICON);
        let mut data = &values[..];
        while data.len() >= 2 {
            let (width, height) = (data[0], data[1]);
            let n = (width as usize).checked_mul(height as usize)?;
            if n == 0 || n > data.len() - 2 {
                break;
            }
            if width >= size || n + 2 == data.len() {
                let mut buf = Vec::new();
                for y in 0..size {
                    for x in 0..size {
                        let px = data[(y * height / size * width + x * width / size) as usize + 2]
                            .to_le_bytes();
                        for v in &px[..3] {
                            buf.push((*v as u16 * px[3] as u16 / 255) as u8)
                        }
                        buf.push(px[3]);
                    }
                }
                return Some(buf);
            }
            data = &data[n + 2..];
        }
    }
    None
}
pub struct Host {
    c: X,
    a: Atoms,
    root: u32,
    screen: usize,
    visual: u32,
    colormap: u32,
    depth: u8,
    windows: HashMap<Kind, u32>,
    views: HashMap<Kind, webkit::View>,
    pump: Option<webkit::Pump>,
    preview: Option<(u32, u16, u16)>,
    gc: u32,
    icons: Icons,
    #[cfg(feature = "native-gpu")]
    lenses: crate::glass::Textures,
    reader: UnixStream,
    writer: Arc<UnixStream>,
    trays: u32,
    key: u8,
    shortcut: String,
    thumb: Option<(u32, u32, u32)>,
    drop_source: Option<u32>,
    uri_list: u32,
    clients: HashMap<u32, Window>,
    order: Vec<u32>,
    changed: std::collections::HashSet<u32>,
    rescan: bool,
    expose: bool,
}
fn display_scale() -> f32 {
    #[cfg(not(feature = "native-gpu"))]
    {
        webkit::scale()
    }
    #[cfg(feature = "native-gpu")]
    {
        std::env::var("GDK_SCALE")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 8) as f32
    }
}
impl Host {
    pub fn new() -> Result<Self> {
        #[cfg(not(feature = "native-gpu"))]
        webkit::init()?;
        let (c, screen) = x11rb::connect(None)?;
        let a = Atoms::new(&c)?.reply()?;
        let uri_list = c.intern_atom(false, b"text/uri-list")?.reply()?.atom;
        let sc = &c.setup().roots[screen];
        let root = sc.root;
        let visual = sc
            .allowed_depths
            .iter()
            .find(|v| v.depth == 32)
            .and_then(|v| {
                v.visuals
                    .iter()
                    .find(|v| v.class == VisualClass::TRUE_COLOR)
            })
            .ok_or("X11 缺少 ARGB 视觉格式")?
            .visual_id;
        let colormap = c.generate_id()?;
        c.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?;
        c.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        randr::select_input(
            &c,
            root,
            randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::OUTPUT_CHANGE,
        )?;
        let trays = c.generate_id()?;
        c.create_window(
            0,
            trays,
            root,
            0,
            0,
            22,
            22,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0x2375ed)
                .event_mask(EventMask::BUTTON_PRESS),
        )?;
        c.set_selection_owner(trays, a._LUMA_DOCK, 0u32)?;
        let manager = c.get_selection_owner(a._NET_SYSTEM_TRAY_S0)?.reply()?.owner;
        if manager != 0 {
            c.change_property32(
                PropMode::REPLACE,
                trays,
                a._XEMBED_INFO,
                a._XEMBED_INFO,
                &[0, 1],
            )?;
            c.send_event(
                false,
                manager,
                EventMask::NO_EVENT,
                ClientMessageEvent::new(
                    32,
                    manager,
                    a._NET_SYSTEM_TRAY_OPCODE,
                    [0, 0, trays, 0, 0],
                ),
            )?;
        }
        let (reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        writer.set_nonblocking(true)?;
        Ok(Self {
            c,
            a,
            root,
            screen,
            visual,
            colormap,
            depth: 32,
            windows: HashMap::new(),
            views: HashMap::new(),
            pump: None,
            preview: None,
            gc: 0,
            icons: Icons::default(),
            #[cfg(feature = "native-gpu")]
            lenses: Default::default(),
            reader,
            writer: Arc::new(writer),
            trays,
            key: 0,
            shortcut: String::new(),
            thumb: None,
            drop_source: None,
            uri_list,
            clients: HashMap::new(),
            order: vec![],
            changed: Default::default(),
            rescan: true,
            expose: false,
        })
    }
    pub fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let w = self.writer.clone();
        Arc::new(move || {
            let _ = (&*w).write(&[1]);
        })
    }
    pub fn monitors(&self) -> Vec<Monitor> {
        let scale = display_scale();
        let sc = &self.c.setup().roots[self.screen];
        let mut out = vec![];
        if let Some(reply) = randr::get_monitors(&self.c, self.root, true)
            .ok()
            .and_then(|r| r.reply().ok())
        {
            for m in reply.monitors {
                let mon = Monitor {
                    id: m.name.to_string(),
                    rect: rect(m.x as f32, m.y as f32, m.width as f32, m.height as f32),
                    scale,
                };
                if m.primary {
                    out.insert(0, mon)
                } else {
                    out.push(mon)
                }
            }
        }
        if out.is_empty() {
            out.push(Monitor {
                id: "primary".into(),
                rect: rect(
                    0.,
                    0.,
                    sc.width_in_pixels as f32,
                    sc.height_in_pixels as f32,
                ),
                scale,
            })
        }
        out
    }
    pub fn windows(&mut self) -> Vec<Window> {
        if self.rescan {
            let ids = prop(&self.c, self.root, self.a._NET_CLIENT_LIST);
            self.clients.retain(|id, _| ids.contains(id));
            self.changed
                .extend(ids.iter().filter(|id| !self.order.contains(id)).copied());
            self.order = ids;
            self.rescan = false;
        }
        let active = prop(&self.c, self.root, self.a._NET_ACTIVE_WINDOW)
            .first()
            .copied()
            .unwrap_or_default();
        if self.clients.get(&active).is_none_or(|v| !v.active) && active != 0 {
            self.changed.insert(active);
        }
        for v in self.clients.values_mut() {
            v.active = v.id == active as u64;
        }
        for w in std::mem::take(&mut self.changed) {
            if let Some(v) = self.read_window(w, active) {
                self.clients.insert(w, v);
            } else {
                self.clients.remove(&w);
            }
        }
        self.order
            .iter()
            .filter_map(|w| self.clients.get(w).cloned())
            .collect()
    }
    fn read_window(&self, w: u32, active: u32) -> Option<Window> {
        let c = &self.c;
        let a = &self.a;
        if self.windows.values().any(|v| *v == w) || w == self.trays {
            return None;
        }
        let states = prop(c, w, a._NET_WM_STATE);
        let types = prop(c, w, a._NET_WM_WINDOW_TYPE);
        if states.contains(&a._NET_WM_STATE_SKIP_TASKBAR)
            || types.contains(&a._NET_WM_WINDOW_TYPE_DESKTOP)
            || types.contains(&a._NET_WM_WINDOW_TYPE_DOCK)
        {
            return None;
        }
        let title = String::from_utf8_lossy(
            &c.get_property(false, w, a._NET_WM_NAME, AtomEnum::ANY, 0, 1024)
                .ok()?
                .reply()
                .ok()?
                .value,
        )
        .into_owned();
        let pid = *prop(c, w, a._NET_WM_PID).first()?;
        if pid == std::process::id() {
            return None;
        }
        let path = fs::read_link(format!("/proc/{pid}/exe"))
            .ok()?
            .to_string_lossy()
            .into_owned();
        let overlap = w == active
            && c.translate_coordinates(w, self.root, 0, 0)
                .ok()?
                .reply()
                .ok()?
                .dst_y
                < (39. * display_scale()) as i16;
        let _ = c.change_window_attributes(
            w,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
        );
        Some(Window {
            id: w as u64,
            title,
            path,
            active: w == active,
            full: states.contains(&a._NET_WM_STATE_FULLSCREEN),
            overlap,
        })
    }
    fn create(&mut self, s: &Scene) -> Result<u32> {
        let c = &self.c;
        let a = &self.a;
        let w = c.generate_id()?;
        let r = s.area;
        let events = EventMask::EXPOSURE
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::LEAVE_WINDOW
            | EventMask::KEY_PRESS
            | EventMask::FOCUS_CHANGE;
        c.create_window(
            self.depth,
            w,
            self.root,
            r.x as i16,
            r.y as i16,
            r.w as u16,
            r.h as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            self.visual,
            &CreateWindowAux::new()
                .background_pixel(0)
                .border_pixel(0)
                .override_redirect(u32::from(s.kind != Kind::Bar))
                .event_mask(events)
                .colormap(self.colormap),
        )?
        .check()?;
        if s.kind == Kind::Dock {
            c.change_property32(PropMode::REPLACE, w, a.XdndAware, AtomEnum::ATOM, &[5])?;
        }
        c.change_property8(
            PropMode::REPLACE,
            w,
            a._NET_WM_NAME,
            a.UTF8_STRING,
            b"Luma Dock",
        )?;
        c.change_property32(
            PropMode::REPLACE,
            w,
            a._NET_WM_PID,
            AtomEnum::CARDINAL,
            &[std::process::id()],
        )?;
        c.change_property32(
            PropMode::REPLACE,
            w,
            a._NET_WM_WINDOW_TYPE,
            AtomEnum::ATOM,
            &[if s.kind == Kind::Panel {
                a._NET_WM_WINDOW_TYPE_DIALOG
            } else {
                a._NET_WM_WINDOW_TYPE_DOCK
            }],
        )?;
        c.change_property32(
            PropMode::REPLACE,
            w,
            a._NET_WM_STATE,
            AtomEnum::ATOM,
            &[
                a._NET_WM_STATE_ABOVE,
                a._NET_WM_STATE_STICKY,
                a._NET_WM_STATE_SKIP_TASKBAR,
            ],
        )?;
        if self.gc == 0 {
            self.gc = c.generate_id()?;
            c.create_gc(self.gc, w, &CreateGCAux::new())?;
        }
        self.windows.insert(s.kind, w);
        Ok(w)
    }
    fn render(&mut self, w: u32, s: &Scene) -> Result<()> {
        use cairo::{Context, Format, ImageSurface};
        let (wd, h) = (s.area.w as i32, s.area.h as i32);
        let mut surf = ImageSurface::create(Format::ARgb32, wd, h)?;
        let ctx = Context::new(&surf)?;
        let layout = pangocairo::functions::create_layout(&ctx);
        let mut font = pangocairo::pango::FontDescription::from_string("Sans");
        layout.set_alignment(pangocairo::pango::Alignment::Center);
        layout.set_ellipsize(pangocairo::pango::EllipsizeMode::End);
        let color = |c: u32| {
            ctx.set_source_rgba(
                ((c >> 16) & 255) as f64 / 255.,
                ((c >> 8) & 255) as f64 / 255.,
                (c & 255) as f64 / 255.,
                (c >> 24) as f64 / 255.,
            )
        };
        for op in &s.ops {
            match op {
                #[cfg(feature = "native-gpu")]
                Op::Glass(r, radius, c) => {
                    let surface = self.lenses.get(*c);
                    let (width, height) = (surface.w as i32, surface.h as i32);
                    let img = ImageSurface::create_for_data(
                        surface.data.clone(),
                        Format::ARgb32,
                        width,
                        height,
                        width * 4,
                    )?;
                    for (src, dst) in surface.slices(*r, *radius) {
                        ctx.save()?;
                        ctx.rectangle(dst.x as f64, dst.y as f64, dst.w as f64, dst.h as f64);
                        ctx.clip();
                        ctx.translate(dst.x as f64, dst.y as f64);
                        ctx.scale((dst.w / src.w) as f64, (dst.h / src.h) as f64);
                        ctx.set_source_surface(&img, -src.x as f64, -src.y as f64)?;
                        ctx.paint()?;
                        ctx.restore()?;
                    }
                }
                Op::Box(r, radius, c) => {
                    let radius = radius.min(r.h / 2.).min(r.w / 2.).max(0.);
                    color(*c);
                    ctx.new_path();
                    for (i, (x, y)) in [
                        (r.x + r.w - radius, r.y + radius),
                        (r.x + r.w - radius, r.y + r.h - radius),
                        (r.x + radius, r.y + r.h - radius),
                        (r.x + radius, r.y + radius),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let a = std::f64::consts::FRAC_PI_2;
                        ctx.arc(
                            *x as f64,
                            *y as f64,
                            radius as f64,
                            (i as f64 - 1.) * a,
                            i as f64 * a,
                        )
                    }
                    ctx.close_path();
                    ctx.fill()?;
                }
                Op::Text(r, text, size, c) => {
                    color(*c);
                    font.set_absolute_size(*size as f64 * 1024.);
                    layout.set_font_description(Some(&font));
                    layout.set_width((r.w * 1024.) as i32);
                    layout.set_height(-1);
                    layout.set_text(text);
                    ctx.move_to(
                        r.x as f64,
                        (r.y + (r.h - layout.pixel_size().1 as f32) / 2.) as f64,
                    );
                    pangocairo::functions::show_layout(&ctx, &layout);
                }
                Op::Image(r, name, c) => {
                    let n = Icons::size(name, r.w) as i32;
                    let p = if name == "cover" {
                        s.artwork.as_deref().map(Vec::as_slice)
                    } else {
                        self.icons.pixels(name, n as u32, *c)
                    };
                    if let Some(p) = p {
                        let img =
                            ImageSurface::create_for_data(p.to_vec(), Format::ARgb32, n, n, n * 4)?;
                        ctx.save()?;
                        ctx.translate(r.x as f64, r.y as f64);
                        ctx.scale(r.w as f64 / n as f64, r.h as f64 / n as f64);
                        ctx.set_source_surface(&img, 0., 0.)?;
                        ctx.paint()?;
                        ctx.restore()?;
                    }
                }
            }
        }
        drop(layout);
        drop(ctx);
        let stride = wd as usize * 4;
        let rows = (220000 / stride).max(1);
        for (i, chunk) in surf.data()?.chunks(stride * rows).enumerate() {
            self.c.put_image(
                ImageFormat::Z_PIXMAP,
                w,
                self.gc,
                wd as u16,
                (chunk.len() / stride) as u16,
                0,
                (i * rows) as i16,
                0,
                self.depth,
                chunk,
            )?;
        }
        Ok(())
    }
    fn page(scene: &Scene, app: &App) -> Option<&'static str> {
        if NATIVE || !scene.ops.is_empty() {
            return None;
        }
        match scene.kind {
            Kind::Dock => Some("dock"),
            Kind::Bar => Some("finder"),
            Kind::Panel => Some(if app.panel == "settings" {
                "settings"
            } else {
                "quick"
            }),
            Kind::Preview => None,
        }
    }

    #[cfg(not(feature = "native-gpu"))]
    fn create_view(&mut self, scene: &Scene, name: &'static str) -> Result<u32> {
        if self.pump.is_none() {
            self.pump = Some(webkit::Pump::new(
                self.c.stream().as_raw_fd(),
                self.reader.as_raw_fd(),
            )?);
        }
        let view = webkit::View::new(name, scene.area)?;
        let w = view.xid();
        // GTK keeps mouse, keyboard, IME and drag events. The shell only needs
        // pointer boundary crossings for auto-hide and focus changes for popups.
        self.c
            .change_window_attributes(
                w,
                &ChangeWindowAttributesAux::new().event_mask(
                    EventMask::ENTER_WINDOW | EventMask::LEAVE_WINDOW | EventMask::FOCUS_CHANGE,
                ),
            )?
            .check()?;
        self.views.insert(scene.kind, view);
        self.windows.insert(scene.kind, w);
        Ok(w)
    }

    pub fn web_send(&self, view: &str, json: &str) {
        if NATIVE {
            return;
        }
        if let Some(page) = self.views.values().find(|v| v.name == view) {
            page.send(json);
        }
    }

    pub fn web_menu(&mut self, items: &[(String, String)]) -> Result<()> {
        if let Some(view) = self.views.get(&Kind::Dock) {
            view.menu(items)?;
        }
        Ok(())
    }

    fn remove_preview(&mut self) {
        if let Some((_, _, damage)) = self.thumb.take() {
            let _ = damage::destroy(&self.c, damage);
        }
        if let Some((window, _, _)) = self.preview.take() {
            let _ = self.c.destroy_window(window);
        }
        let _ = self.c.flush();
    }

    pub fn web_preview(&mut self, hwnd: Option<u64>, r: Rect) -> bool {
        self.remove_preview();
        let Some(src) = hwnd else { return true };
        let Some(&dock) = self.windows.get(&Kind::Dock) else {
            return false;
        };
        if !self.clients.contains_key(&(src as u32)) || r.w < 1. || r.h < 1. {
            return false;
        }
        if self.map_preview(dock, src as u32, r).is_err() {
            self.remove_preview();
            return false;
        }
        true
    }

    fn map_preview(&mut self, dock: u32, src: u32, r: Rect) -> Result<()> {
        let w = self.c.generate_id()?;
        let width = r.w.round() as u16;
        let height = r.h.round() as u16;
        self.c
            .create_window(
                self.depth,
                w,
                dock,
                r.x.round() as i16,
                r.y.round() as i16,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                self.visual,
                &CreateWindowAux::new()
                    .background_pixel(0)
                    .border_pixel(0)
                    .colormap(self.colormap)
                    .event_mask(EventMask::EXPOSURE),
            )?
            .check()?;
        self.preview = Some((w, width, height));
        // An input-transparent child keeps the live image above the WebKit surface
        // while clicks still reach the React preview button.
        shape::rectangles(
            &self.c,
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            w,
            0,
            0,
            &[],
        )?;
        self.c.map_window(w)?;
        self.thumbnail(src, w)?;
        self.c.flush()?;
        Ok(())
    }

    fn thumbnail(&mut self, src: u32, dst: u32) -> Result<()> {
        let c = &self.c;
        let geom = c.get_geometry(src)?.reply()?;
        let pix = c.generate_id()?;
        composite::query_version(c, 0, 4)?.reply()?;
        composite::name_window_pixmap(c, src, pix)?.check()?;
        let formats = render::query_pict_formats(c)?.reply()?;
        let pict = |depth| {
            formats
                .formats
                .iter()
                .find(|f| f.depth == depth && f.type_ == render::PictType::DIRECT)
                .map(|f| f.id)
                .ok_or("缺少 XRender 格式")
        };
        let from = c.generate_id()?;
        let to = c.generate_id()?;
        render::create_picture(c, from, pix, pict(geom.depth)?, &Default::default())?;
        render::create_picture(c, to, dst, pict(32)?, &Default::default())?;
        let (width, height, top) = match self.preview {
            Some((_, w, h)) => (w, h, 0),
            None => (228, 134, 32),
        };
        let ratio = (geom.width as f32 / width as f32).max(geom.height as f32 / height as f32);
        let (w, h) = (
            (geom.width as f32 / ratio) as u16,
            (geom.height as f32 / ratio) as u16,
        );
        let scale = (ratio * 65536.) as i32;
        render::set_picture_transform(
            c,
            from,
            render::Transform {
                matrix11: scale,
                matrix22: scale,
                matrix33: 65536,
                ..Default::default()
            },
        )?;
        render::set_picture_filter(c, from, b"bilinear", &[])?;
        render::composite(
            c,
            render::PictOp::SRC,
            from,
            0u32,
            to,
            0,
            0,
            0,
            0,
            (width.saturating_sub(w) / 2) as i16 + if self.preview.is_some() { 0 } else { 8 },
            top + (height.saturating_sub(h) / 2) as i16,
            w,
            h,
        )?;
        render::free_picture(c, from)?;
        render::free_picture(c, to)?;
        c.free_pixmap(pix)?;
        if self.thumb.is_none() {
            damage::query_version(c, 1, 1)?.reply()?;
            let id = c.generate_id()?;
            damage::create(c, id, src, damage::ReportLevel::NON_EMPTY)?;
            self.thumb = Some((src, dst, id))
        }
        Ok(())
    }
    pub fn present(
        &mut self,
        frames: &[Scene],
        saved: &mut HashMap<Kind, Scene>,
        app: &App,
    ) -> Result<()> {
        let shortcut = app.cfg.text("folderShortcut");
        if self.shortcut != shortcut {
            self.c.ungrab_key(0, self.root, ModMask::ANY)?;
            self.shortcut = shortcut.into();
            if shortcut != "off" {
                let sym = match shortcut {
                    "Ctrl+Alt+F" => 0x66,
                    "Ctrl+Shift+F12" => 0xffc9,
                    _ => 0x65,
                };
                let m = self.c.setup().min_keycode;
                let map = self
                    .c
                    .get_keyboard_mapping(m, self.c.setup().max_keycode - m + 1)?
                    .reply()?;
                if let Some(i) = map
                    .keysyms
                    .chunks(map.keysyms_per_keycode as usize)
                    .position(|s| s[0] == sym)
                {
                    self.key = m + i as u8;
                    let mask = ModMask::CONTROL
                        | if sym == 0xffc9 {
                            ModMask::SHIFT
                        } else {
                            ModMask::M1
                        };
                    for extra in [0u16, 2, 16, 18] {
                        self.c.grab_key(
                            false,
                            self.root,
                            ModMask::from(u16::from(mask) | extra),
                            self.key,
                            GrabMode::ASYNC,
                            GrabMode::ASYNC,
                        )?;
                    }
                }
            }
        }
        let obsolete: Vec<_> = self
            .windows
            .keys()
            .copied()
            .filter(|kind| {
                frames
                    .iter()
                    .find(|s| s.kind == *kind)
                    .is_none_or(|s| Self::page(s, app) != self.views.get(kind).map(|v| v.name))
            })
            .collect();
        if obsolete.contains(&Kind::Dock) && self.preview.is_some() {
            self.remove_preview()
        }
        if let Some((src, _, _)) = self.thumb {
            if self.preview.is_none() && !frames.iter().any(|s| s.thumb == Some(src as u64)) {
                self.remove_preview()
            }
        }
        for kind in obsolete {
            let id = self.windows.remove(&kind).unwrap();
            if self.views.remove(&kind).is_none() {
                self.c.destroy_window(id)?;
            }
            saved.remove(&kind);
        }
        for s in frames {
            let fresh = !self.windows.contains_key(&s.kind);
            let w = if !fresh {
                self.windows[&s.kind]
            } else if let Some(name) = Self::page(s, app) {
                #[cfg(not(feature = "native-gpu"))]
                {
                    self.create_view(s, name)?
                }
                #[cfg(feature = "native-gpu")]
                unreachable!("native surface {name}")
            } else {
                self.create(s)?
            };
            if saved.get(&s.kind) == Some(s) && !self.expose {
                continue;
            }
            let r = s.area;
            if saved.get(&s.kind).is_none_or(|last| last.area != r) {
                if let Some(view) = self.views.get(&s.kind) {
                    if !fresh {
                        view.position(r);
                    }
                } else {
                    self.c.configure_window(
                        w,
                        &ConfigureWindowAux::new()
                            .x(r.x as i32)
                            .y(r.y as i32)
                            .width(r.w as u32)
                            .height(r.h as u32)
                            .stack_mode(StackMode::ABOVE),
                    )?;
                }
                if s.kind == Kind::Bar {
                    self.c.change_property32(
                        PropMode::REPLACE,
                        w,
                        self.a._NET_WM_STRUT_PARTIAL,
                        AtomEnum::CARDINAL,
                        &[
                            0,
                            0,
                            (app.monitor().rect.y + 39. * s.scale) as u32,
                            0,
                            0,
                            0,
                            0,
                            0,
                            r.x as u32,
                            (r.x + r.w - 1.) as u32,
                            0,
                            0,
                        ],
                    )?;
                }
            }
            if s.kind == Kind::Dock || (s.kind == Kind::Bar && self.views.contains_key(&Kind::Bar))
            {
                let rects: Vec<_> = s
                    .hits
                    .iter()
                    .map(|(r, _)| Rectangle {
                        x: r.x as i16,
                        y: r.y as i16,
                        width: r.w as u16,
                        height: r.h as u16,
                    })
                    .collect();
                shape::rectangles(
                    &self.c,
                    shape::SO::SET,
                    shape::SK::INPUT,
                    ClipOrdering::UNSORTED,
                    w,
                    0,
                    0,
                    &rects,
                )?;
            }
            if let Some(view) = self.views.get(&s.kind) {
                if fresh {
                    self.c.flush()?;
                    view.show();
                    if view.name == "quick" {
                        self.c.set_input_focus(InputFocus::PARENT, w, 0u32)?;
                    }
                }
            } else {
                if fresh {
                    self.c.map_window(w)?;
                    if s.kind == Kind::Panel {
                        self.c.set_input_focus(InputFocus::PARENT, w, 0u32)?;
                    }
                }
                self.render(w, s)?;
                if let Some(src) = s.thumb {
                    let _ = self.thumbnail(src as u32, w);
                }
            }
            saved.insert(s.kind, s.clone());
        }
        self.expose = false;
        self.c.flush()?;
        Ok(())
    }
    pub fn notify(&self, msg: &str) {
        let _ = devices::spawn("notify-send", &["Luma Dock", msg]);
    }
    pub fn close(&mut self) {
        self.remove_preview();
        for (kind, w) in self.windows.drain() {
            if self.views.remove(&kind).is_none() {
                let _ = self.c.destroy_window(w);
            }
        }
        self.pump = None;
        let _ = self.c.flush();
    }
    pub fn wait(&mut self, delay: Duration) -> Result<Input> {
        let end = Instant::now() + delay;
        loop {
            if let Some(input) = webkit::next_event() {
                return Ok(input);
            }
            if let Some(e) = self.c.poll_for_event()? {
                let kind = |w| {
                    self.windows
                        .iter()
                        .find_map(|(k, v)| if *v == w { Some(*k) } else { None })
                        .unwrap_or(Kind::Panel)
                };
                match e {
                    XEvent::Expose(e) if self.preview.is_some_and(|(w, _, _)| w == e.window) => {
                        if let Some((src, dst, _)) = self.thumb {
                            let _ = self.thumbnail(src, dst);
                            self.c.flush()?;
                        }
                    }
                    XEvent::Expose(e) if e.count == 0 && e.window != self.trays => {
                        self.expose = true;
                        return Ok(Input::Windows);
                    }
                    XEvent::ButtonPress(e) if e.event == self.trays => {
                        return Ok(Input::Action(
                            if e.detail == 3 { "menu" } else { "settings" }.into(),
                        ))
                    }
                    XEvent::ButtonPress(e) => {
                        return Ok(Input::Point(
                            kind(e.event),
                            e.event_x as f32,
                            e.event_y as f32,
                            e.detail as i32,
                        ))
                    }
                    XEvent::ButtonRelease(e) if e.detail == 1 => {
                        return Ok(Input::Point(
                            kind(e.event),
                            e.event_x as f32,
                            e.event_y as f32,
                            2,
                        ))
                    }
                    XEvent::MotionNotify(e) => {
                        return Ok(Input::Point(
                            kind(e.event),
                            e.event_x as f32,
                            e.event_y as f32,
                            0,
                        ))
                    }
                    XEvent::EnterNotify(e) if self.views.contains_key(&kind(e.event)) => {
                        if e.detail != NotifyDetail::INFERIOR {
                            return Ok(Input::Enter(kind(e.event), true));
                        }
                    }
                    XEvent::LeaveNotify(e) if self.views.contains_key(&kind(e.event)) => {
                        if e.detail != NotifyDetail::INFERIOR {
                            return Ok(Input::Enter(kind(e.event), false));
                        }
                    }
                    XEvent::LeaveNotify(e) => return Ok(Input::Point(kind(e.event), -1., -1., -2)),
                    XEvent::KeyPress(e) if e.detail == self.key && e.event == self.root => {
                        return Ok(Input::Action("folders".into()))
                    }
                    XEvent::KeyPress(e) => {
                        let reply = self.c.get_keyboard_mapping(e.detail, 1)?.reply()?;
                        let k = reply
                            .keysyms
                            .get(usize::from(e.state.contains(KeyButMask::SHIFT)))
                            .copied()
                            .unwrap_or_default();
                        if k == 0x76 && e.state.contains(KeyButMask::CONTROL) {
                            self.c.convert_selection(
                                e.event,
                                self.a.CLIPBOARD,
                                self.a.UTF8_STRING,
                                self.a._LUMA_PASTE,
                                e.time,
                            )?;
                            self.c.flush()?;
                            continue;
                        }
                        let key = match k {
                            0xff1b => "Escape".into(),
                            0xff08 => "BackSpace".into(),
                            0xff0d => "Return".into(),
                            0xff51 => "Left".into(),
                            0xff53 => "Right".into(),
                            32..=126 => (k as u8 as char).to_string(),
                            _ => continue,
                        };
                        return Ok(Input::Key(key));
                    }
                    XEvent::ClientMessage(e)
                        if e.type_ == self.a.XdndEnter && kind(e.window) == Kind::Dock =>
                    {
                        let d = e.data.as_data32();
                        let types = if d[1] & 1 == 1 {
                            prop(&self.c, d[0], self.a.XdndTypeList)
                        } else {
                            d[2..].to_vec()
                        };
                        self.drop_source = types.contains(&self.uri_list).then_some(d[0]);
                    }
                    XEvent::ClientMessage(e) if e.type_ == self.a.XdndLeave => {
                        self.drop_source = None
                    }
                    XEvent::ClientMessage(e) if e.type_ == self.a.XdndPosition => {
                        let source = e.data.as_data32()[0];
                        let yes = self.drop_source == Some(source);
                        let response = ClientMessageEvent::new(
                            32,
                            source,
                            self.a.XdndStatus,
                            [
                                e.window,
                                if yes { 3 } else { 2 },
                                0,
                                0,
                                if yes { self.a.XdndActionCopy } else { 0 },
                            ],
                        );
                        self.c
                            .send_event(false, source, EventMask::NO_EVENT, response)?;
                        self.c.flush()?;
                    }
                    XEvent::ClientMessage(e)
                        if e.type_ == self.a.XdndDrop
                            && self.drop_source == Some(e.data.as_data32()[0]) =>
                    {
                        self.c.convert_selection(
                            e.window,
                            self.a.XdndSelection,
                            self.uri_list,
                            self.a._LUMA_DROP,
                            e.data.as_data32()[2],
                        )?;
                        self.c.flush()?;
                    }
                    XEvent::SelectionNotify(e) if e.selection == self.a.XdndSelection => {
                        let Some(source) = self.drop_source.take() else {
                            continue;
                        };
                        let mut paths = vec![];
                        if e.property == self.a._LUMA_DROP {
                            let data = self
                                .c
                                .get_property(
                                    true,
                                    e.requestor,
                                    e.property,
                                    self.uri_list,
                                    0,
                                    65536,
                                )?
                                .reply()?;
                            for line in String::from_utf8_lossy(&data.value).lines() {
                                if let Ok((file, None)) = pangocairo::glib::filename_from_uri(line)
                                {
                                    if file.is_absolute() && file.exists() {
                                        paths.push(file.to_string_lossy().into_owned())
                                    }
                                }
                            }
                        }
                        let response = ClientMessageEvent::new(
                            32,
                            source,
                            self.a.XdndFinished,
                            [
                                e.requestor,
                                u32::from(!paths.is_empty()),
                                self.a.XdndActionCopy,
                                0,
                                0,
                            ],
                        );
                        self.c
                            .send_event(false, source, EventMask::NO_EVENT, response)?;
                        self.c.flush()?;
                        return Ok(Input::Drop(paths));
                    }
                    XEvent::SelectionNotify(e) if e.property == self.a._LUMA_PASTE => {
                        let data = self
                            .c
                            .get_property(
                                true,
                                e.requestor,
                                e.property,
                                self.a.UTF8_STRING,
                                0,
                                4096,
                            )?
                            .reply()?;
                        return Ok(Input::Paste(
                            String::from_utf8_lossy(&data.value).to_string(),
                        ));
                    }
                    XEvent::ClientMessage(e) if e.type_ == self.a._LUMA_ACTIVATE => {
                        return Ok(Input::Action("settings".into()))
                    }
                    XEvent::ClientMessage(e)
                        if e.data.as_data32()[0] == self.a.WM_DELETE_WINDOW =>
                    {
                        return Ok(Input::Stop)
                    }
                    XEvent::FocusOut(e)
                        if self.windows.get(&Kind::Panel) == Some(&e.event)
                            && self
                                .views
                                .get(&Kind::Panel)
                                .is_none_or(|v| v.name == "quick")
                            && e.detail != NotifyDetail::INFERIOR
                            && e.mode == NotifyMode::NORMAL =>
                    {
                        return Ok(Input::Blur)
                    }
                    XEvent::PropertyNotify(e)
                        if [
                            self.a._NET_CLIENT_LIST,
                            self.a._NET_ACTIVE_WINDOW,
                            self.a._NET_WM_STATE,
                            self.a._NET_WM_NAME,
                        ]
                        .contains(&e.atom) =>
                    {
                        if e.atom == self.a._NET_CLIENT_LIST {
                            self.rescan = true
                        } else if e.window != self.root {
                            self.changed.insert(e.window);
                        }
                        return Ok(Input::Windows);
                    }
                    XEvent::ConfigureNotify(e)
                        if self.clients.get(&e.window).is_some_and(|w| w.active) =>
                    {
                        self.changed.insert(e.window);
                        return Ok(Input::Windows);
                    }
                    XEvent::RandrScreenChangeNotify(_) => return Ok(Input::Displays),
                    XEvent::DamageNotify(e)
                        if self.thumb.is_some_and(|(_, _, id)| id == e.damage) =>
                    {
                        damage::subtract(&self.c, e.damage, 0u32, 0u32)?;
                        if let Some((src, dst, _)) = self.thumb {
                            let _ = self.thumbnail(src, dst);
                        }
                        self.c.flush()?;
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(pump) = &self.pump {
                pump.wait(end.saturating_duration_since(Instant::now()));
                if self.reader.read(&mut [0u8; 256]).is_ok() || Instant::now() >= end {
                    return Ok(Input::Wake);
                }
                continue;
            }
            let mut fds =
                [self.c.stream().as_raw_fd(), self.reader.as_raw_fd()].map(|fd| libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            if unsafe {
                libc::poll(
                    fds.as_mut_ptr(),
                    2,
                    end.saturating_duration_since(Instant::now()).as_millis() as i32,
                )
            } <= 0
            {
                return Ok(Input::Wake);
            }
            if fds[1].revents != 0 {
                let _ = self.reader.read(&mut [0u8; 256]);
                return Ok(Input::Wake);
            }
        }
    }
}
