use super::*;
use dbus::{blocking::Connection as Bus, message::MatchRule};
use std::{os::unix::fs::PermissionsExt, sync::Mutex};
pub(super) fn spawn(cmd: &str, args: &[&str]) -> Result<()> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
fn output(cmd: &str, args: &[&str]) -> Result<String> {
    let o = Command::new(cmd).args(args).env("LC_ALL", "C").output()?;
    if !o.status.success() {
        return Err(format!("{cmd}  {}", String::from_utf8_lossy(&o.stderr).trim()).into());
    }
    Ok(String::from_utf8(o.stdout)?.trim().to_string())
}
pub fn launch(pin: &Pin) -> Result<()> {
    let path = Path::new(&pin.path);
    if path.extension().is_some_and(|e| e == "desktop") {
        return spawn("gio", &["launch", &pin.path]);
    }
    if path.is_dir() || path.metadata()?.permissions().mode() & 0o111 == 0 {
        return spawn("xdg-open", &[&pin.path]);
    }
    spawn(
        &pin.path,
        &pin.args.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}
pub fn defaults() -> Vec<Pin> {
    [
        "nautilus",
        "gnome-calculator",
        "gnome-terminal",
        "gedit",
        "firefox",
        "gnome-control-center",
    ]
    .iter()
    .map(|n| format!("/usr/bin/{n}"))
    .filter(|p| Path::new(p).is_file())
    .map(Pin::from)
    .collect()
}
pub fn pin(path: String) -> Pin {
    let mut p = Pin::from(path);
    if p.path.ends_with(".desktop") {
        if let Ok(text) = fs::read_to_string(&p.path) {
            let get = |key: &str| text.lines().find_map(|s| s.strip_prefix(key));
            if let Some(n) = get("Name[zh_CN]=").or_else(|| get("Name=")) {
                p.name = n.into()
            }
            if let Some(exe) = get("Exec=").and_then(|s| s.split_whitespace().next()) {
                let t = if exe.starts_with('/') {
                    exe.to_owned()
                } else {
                    format!("/usr/bin/{exe}")
                };
                if let Ok(t) = fs::canonicalize(t) {
                    p.extra.insert("target".into(), json!(t));
                }
            }
            if let Some(n) = get("Icon=") {
                p.extra.insert("icon".into(), json!(n));
            }
        }
    }
    p
}
pub fn catalog() -> Result<Vec<Pin>> {
    let mut out = vec![];
    let home = std::env::var("HOME")?;
    for dir in [
        format!("{home}/.local/share/applications"),
        "/usr/share/applications".into(),
        "/var/lib/snapd/desktop/applications".into(),
    ] {
        for f in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            if path.extension().is_some_and(|e| e == "desktop")
                && !fs::read_to_string(&path)
                    .unwrap_or_default()
                    .lines()
                    .any(|l| matches!(l, "NoDisplay=true" | "Hidden=true"))
            {
                out.push(pin(path.to_string_lossy().to_string()))
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    Ok(out)
}
pub fn folders() -> Result<Vec<String>> {
    Ok(output(
        "zenity",
        &[
            "--file-selection",
            "--directory",
            "--multiple",
            "--separator=\n",
        ],
    )?
    .lines()
    .map(String::from)
    .collect())
}
pub fn startup_enabled() -> Result<bool> {
    let path = data_path()
        .parent()
        .unwrap()
        .join("autostart/lumadock.desktop");
    Ok(fs::read_to_string(path).is_ok_and(|data| {
        !data
            .lines()
            .any(|v| matches!(v, "Hidden=true" | "X-GNOME-Autostart-enabled=false"))
    }))
}
pub fn startup(on: bool) -> Result<()> {
    let dir = data_path().parent().unwrap().join("autostart");
    let file = dir.join("lumadock.desktop");
    if on {
        fs::create_dir_all(dir)?;
        fs::copy("/usr/share/applications/lumadock.desktop", file)?;
    } else if file.exists() {
        fs::remove_file(file)?
    }
    Ok(())
}
pub fn subscribe(sender: Sender) {
    for system in [false, true] {
        let tx = sender.clone();
        std::thread::spawn(move || -> Option<()> {
            let bus = if system {
                Bus::new_system()
            } else {
                Bus::new_session()
            }
            .ok()?;
            let mut rule =
                MatchRule::new_signal("org.freedesktop.DBus.Properties", "PropertiesChanged");
            rule.eavesdrop = false;
            bus.add_match::<(String, dbus::arg::PropMap, Vec<String>), _>(
                rule,
                move |(interface, _, _), _, _| {
                    if interface.starts_with("org.mpris.MediaPlayer2") {
                        if let Ok(v) = media() {
                            tx.send(Event::Media(v))
                        }
                    } else if [
                        "org.bluez",
                        "org.freedesktop.NetworkManager",
                        "org.freedesktop.UPower",
                        "net.hadess.PowerProfiles",
                    ]
                    .iter()
                    .any(|s| interface.starts_with(s))
                    {
                        tx.send(Event::Activity)
                    }
                    true
                },
            )
            .ok()?;
            while bus.process(Duration::from_secs(3600)).is_ok() {}
            None
        });
    }
    let _ = std::thread::Builder::new()
        .name("audio-events".into())
        .spawn(move || {
            use libpulse_binding::{
                context::{subscribe::InterestMaskSet, Context, FlagSet},
                mainloop::standard::Mainloop,
            };
            let Some(mut main) = Mainloop::new() else {
                return;
            };
            let Some(mut c) = Context::new(&main, "Luma Dock") else {
                return;
            };
            if c.connect(None, FlagSet::NOAUTOSPAWN, None).is_err() {
                return;
            }
            while c.get_state() != libpulse_binding::context::State::Ready {
                if !c.get_state().is_good() {
                    return;
                }
                main.iterate(true);
            }
            c.set_subscribe_callback(Some(Box::new(move |_, _, _| sender.send(Event::Activity))));
            c.subscribe(InterestMaskSet::SINK | InterestMaskSet::SERVER, |_| {});
            while c.get_state().is_good() {
                main.iterate(true);
            }
        });
}
fn media() -> Result<Value> {
    let data = output(
        "playerctl",
        &[
            "metadata",
            "--format",
            "{{title}}\n{{artist}}\n{{mpris:length}}\n{{position}}\n{{mpris:artUrl}}\n{{status}}\n{{album}}\n{{playerName}}",
        ],
    )?;
    let mut lines = data.lines();
    let title = lines.next();
    let artist = lines.next();
    let number = |s: Option<&str>| s.unwrap_or("0").parse::<f64>().unwrap_or(0.) / 1e6;
    let duration = number(lines.next());
    let pos = number(lines.next());
    let cover = lines.next();
    let status = lines.next();
    let album = lines.next();
    let source = lines.next().filter(|s| !s.is_empty()).unwrap_or("MPRIS");
    Ok(
        json!({"source":source,"title":title,"artist":artist,"duration":duration,"position":pos,
       "cover":cover,"playing":status==Some("Playing"),"album":album,"status":status}),
    )
}
static INHIBIT: Mutex<Option<dbus::arg::OwnedFd>> = Mutex::new(None);
fn brightness() -> Option<(PathBuf, i64, i64)> {
    let dir = fs::read_dir("/sys/class/backlight")
        .ok()?
        .next()?
        .ok()?
        .path();
    let val = |name: &str| {
        fs::read_to_string(dir.join(name))
            .ok()?
            .trim()
            .parse::<i64>()
            .ok()
    };
    Some((
        dir.clone(),
        val("brightness")?,
        val("max_brightness")?.max(1),
    ))
}
fn volume() -> Option<i64> {
    output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])
        .ok()?
        .split_whitespace()
        .find_map(|t| t.strip_suffix('%')?.parse().ok())
}
pub fn device(cmd: &str) -> Result<Value> {
    let mut out = json!({});
    let (op, arg) = cmd.split_once(':').unwrap_or((cmd, ""));
    let delta = arg.parse::<i64>().unwrap_or(0);
    match op {
        "status" | "controls" => {}
        "volume" if arg.is_empty() => {
            let items = output("pactl", &["list", "short", "sinks"])?;
            let mut list = Vec::new();
            let mut playing = Vec::new();
            for row in items.lines() {
                let columns: Vec<_> = row.split('\t').collect();
                if let Some(&id) = columns.get(1) {
                    if row.ends_with("RUNNING") {
                        playing.push(id)
                    }
                    list.push(json!([id, format!("device:output:{id}")]));
                }
            }
            out["playingOutputs"] = json!(playing);
            out["volumeList"] = Value::Array(list);
        }
        "output" => {
            output("pactl", &["set-default-sink", arg])?;
        }
        "volume" => {
            output(
                "pactl",
                &[
                    "set-sink-volume",
                    "@DEFAULT_SINK@",
                    &format!("{}%", (volume().ok_or("无音频设备")? + delta).clamp(0, 100)),
                ],
            )?;
        }
        "mute" => {
            output("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"])?;
        }
        "brightness" if arg.is_empty() => {
            let mut list = vec![];
            let mut displays = vec![];
            if let Some((_, v, max)) = brightness() {
                displays.push(json!({"id":"primary","name":"内置显示器","primary":true,"internal":true,"writable":true,
                    "method":"backlight","value":v*100/max}));
                list.push(json!([
                    format!("内屏   {}%", v * 100 / max),
                    "system:brightness"
                ]))
            }
            if let Ok(v) = output("ddcutil", &["detect", "--brief"]) {
                for id in v
                    .lines()
                    .filter_map(|l| l.strip_prefix("Display "))
                    .filter_map(|s| s.parse::<u32>().ok())
                {
                    let reading = output(
                        "ddcutil",
                        &["--display", &id.to_string(), "getvcp", "10", "--terse"],
                    )
                    .ok();
                    let values = reading.as_deref().and_then(|line| {
                        let mut entries = line.split_whitespace().rev();
                        let max = entries.next()?.parse::<i64>().ok()?.max(1);
                        Some(entries.next()?.parse::<i64>().ok()? * 100 / max)
                    });
                    displays.push(json!({"id":format!("ddc-{id}"),"name":format!("显示器 {id}"),"value":values,
                        "internal":false,"method":"DDC/CI","primary":displays.is_empty(),"writable":values.is_some()}));
                    for change in ["-", "+"] {
                        list.push(json!([
                            format!("DDC/CI 显示器 {id}  {change} 2%"),
                            format!("device:ddc:{id}:{change}")
                        ]))
                    }
                }
            }
            if list.is_empty() {
                return Err("未找到支持亮度控制的显示器".into());
            }
            out["brightnessList"] = json!(list);
            out["displays"] = json!(displays);
        }
        "screen-value" => {
            let (id, value) = arg.split_once(':').ok_or("显示器参数错误")?;
            let id = id.parse::<u32>()?.to_string();
            let value = value.parse::<u8>()?.min(100).to_string();
            output("ddcutil", &["--display", &id, "setvcp", "10", &value])?;
            return device("brightness");
        }
        "ddc" => {
            let (id, step) = arg.split_once(':').ok_or("显示器错误")?;
            output("ddcutil", &["--display", id, "setvcp", "10", step, "2"])?;
        }
        "brightness" => {
            output(
                "brightnessctl",
                &[
                    "set",
                    &format!(
                        "{}%{}",
                        delta.unsigned_abs(),
                        if delta < 0 { "-" } else { "+" }
                    ),
                ],
            )?;
        }
        "set" => {
            let (dev, value) = arg.split_once(':').ok_or("无效参数")?;
            match dev {
                "volume" => {
                    output(
                        "pactl",
                        &["set-sink-volume", "@DEFAULT_SINK@", &format!("{value}%")],
                    )?;
                }
                "brightness" => {
                    output("brightnessctl", &["set", &format!("{value}%")])?;
                }
                "media" => {
                    let d = media()?["duration"].as_f64().ok_or("无媒体")?;
                    output(
                        "playerctl",
                        &["position", &format!("{}", d * value.parse::<f64>()? / 100.)],
                    )?;
                }
                _ => {}
            }
        }
        "media" => out["media"] = media()?,
        "play" | "previous" | "next" | "forward" | "rewind" => {
            match op {
                "forward" | "rewind" => {
                    output(
                        "playerctl",
                        &["position", if op == "forward" { "5+" } else { "5-" }],
                    )?;
                }
                _ => {
                    output("playerctl", &[if op == "play" { "play-pause" } else { op }])?;
                }
            }
            out["media"] = media().unwrap_or_default();
        }
        "power" => {
            output("powerprofilesctl", &["set", arg])?;
            return device("battery");
        }
        "battery" => {
            out["batteryList"] = json!([[output("powerprofilesctl", &["get"])?, "system:battery"]])
        }
        "radio-wifi" => {
            let state = output("nmcli", &["radio", "wifi"])?;
            output(
                "nmcli",
                &[
                    "radio",
                    "wifi",
                    if state == "enabled" { "off" } else { "on" },
                ],
            )?;
        }
        "wifi-disconnect" => {
            let links = output(
                "nmcli",
                &[
                    "-t",
                    "-e",
                    "no",
                    "-f",
                    "IN-USE,DEVICE,SSID",
                    "device",
                    "wifi",
                    "list",
                    "--rescan",
                    "no",
                ],
            )?;
            let device = links
                .lines()
                .find_map(|line| {
                    let (device, ssid) = line.strip_prefix("*:")?.split_once(':')?;
                    (ssid == arg).then_some(device)
                })
                .ok_or("网络连接已变更")?;
            output("nmcli", &["device", "disconnect", device])?;
        }
        "wifi" => {
            let nets = output(
                "nmcli",
                &[
                    "-t", "-e", "no", "-f", "SSID", "dev", "wifi", "list", "--rescan", "yes",
                ],
            )?;
            let mut list = vec![];
            for ssid in nets.lines().filter(|s| !s.is_empty()) {
                let v = json!([ssid, format!("network:{ssid}")]);
                if !list.contains(&v) {
                    list.push(v)
                }
            }
            out["wifiList"] = json!(list)
        }
        "connect" => {
            let (ssid, password) = arg.split_once('\n').ok_or("Wi-Fi 参数错误")?;
            if password.is_empty() {
                output("nmcli", &["device", "wifi", "connect", ssid])?;
            } else {
                let mut child = Command::new("nmcli")
                    .args(["--ask", "device", "wifi", "connect", ssid])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
                writeln!(child.stdin.take().unwrap(), "{password}")?;
                if !child.wait()?.success() {
                    return Err("Wi-Fi 连接失败".into());
                }
            }
        }
        "radio-bt" => {
            let v = output("bluetoothctl", &["show"])?;
            output(
                "bluetoothctl",
                &[
                    "power",
                    if v.contains("Powered: yes") {
                        "off"
                    } else {
                        "on"
                    },
                ],
            )?;
        }
        "bluetooth" => {
            let _ = output("bluetoothctl", &["--timeout", "4", "scan", "on"]);
            let data = output("bluetoothctl", &["devices"])?;
            out["bluetoothList"] = Value::Array(
                data.lines()
                    .filter_map(|l| l.strip_prefix("Device ")?.split_once(' '))
                    .map(|(addr, name)| json!([name, format!("device:bt:{addr}")]))
                    .collect(),
            )
        }
        "bt" => {
            let meta = output("bluetoothctl", &["info", arg])?;
            if !meta.contains("Paired: yes") {
                output("bluetoothctl", &["pair", arg])?;
            }
            output(
                "bluetoothctl",
                &[
                    if meta.contains("Connected: yes") {
                        "disconnect"
                    } else {
                        "connect"
                    },
                    arg,
                ],
            )?;
        }
        "hotspot" => {
            let active = output("nmcli", &["-t", "-f", "NAME", "con", "show", "--active"])?;
            output(
                "nmcli",
                &[
                    "connection",
                    if active.lines().any(|s| s == "Hotspot") {
                        "down"
                    } else {
                        "up"
                    },
                    "Hotspot",
                ],
            )?;
        }
        "awake" => {
            let mut guard = INHIBIT.lock().unwrap();
            if guard.take().is_none() {
                let bus = Bus::new_system()?;
                let proxy = bus.with_proxy(
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1",
                    Duration::from_secs(4),
                );
                let (fd,): (dbus::arg::OwnedFd,) = proxy.method_call(
                    "org.freedesktop.login1.Manager",
                    "Inhibit",
                    ("idle", "Luma Dock", "屏幕常亮", "block"),
                )?;
                *guard = Some(fd);
            }
        }
        "system" => spawn(
            "gnome-control-center",
            &[match arg {
                "brightness" => "display",
                "battery" => "power",
                "volume" | "media" => "sound",
                "calendar" => "datetime",
                "desktop" => "background",
                s => s,
            }],
        )?,
        "desktop" => {
            output("wmctrl", &["-k", "on"])?;
        }
        "calculator" => spawn("gnome-calculator", &[])?,
        "screenshot" => spawn("gnome-screenshot", &["-i"])?,
        _ => return Err("设备不支持此操作".into()),
    }
    if matches!(op, "volume" | "output" | "status") {
        out["activeOutput"] = json!(output("pactl", &["get-default-sink"]).ok());
    }
    out["volume"] = json!(volume());
    out["muted"] = json!(
        output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"]).is_ok_and(|s| s.ends_with("yes"))
    );
    out["brightness"] = json!(brightness().map(|(_, v, max)| v * 100 / max));
    out["awake"] = json!(INHIBIT.lock().unwrap().is_some());
    out["ac"] = json!(fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|f| {
            if fs::read_to_string(f.path().join("type")).ok()?.trim() != "Mains" {
                return None;
            }
            Some(fs::read_to_string(f.path().join("online")).ok()?.trim() == "1")
        }));
    out["battery"] = json!(fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|f| fs::read_to_string(f.path().join("capacity"))
            .ok()?
            .trim()
            .parse::<i64>()
            .ok()));
    if op == "status" {
        out["media"] = media().unwrap_or_default()
    }
    Ok(out)
}

// Decode local theme assets and MPRIS file artwork using the system image loaders.
#[link(name = "gdk_pixbuf-2.0")]
extern "C" {
    fn gdk_pixbuf_new_from_file_at_scale(
        path: *const libc::c_char,
        w: i32,
        h: i32,
        keep: i32,
        error: *mut *mut libc::c_void,
    ) -> *mut libc::c_void;
    fn gdk_pixbuf_get_rowstride(p: *mut libc::c_void) -> i32;
    fn gdk_pixbuf_get_n_channels(p: *mut libc::c_void) -> i32;
    fn gdk_pixbuf_get_pixels(p: *mut libc::c_void) -> *const u8;
    fn g_object_unref(p: *mut libc::c_void);
}
pub(super) fn raster(path: &Path, size: u32) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    unsafe {
        let raw = gdk_pixbuf_new_from_file_at_scale(
            path.as_ptr(),
            size as i32,
            size as i32,
            0,
            std::ptr::null_mut(),
        );
        if raw.is_null() {
            return None;
        }
        let mut data = Vec::with_capacity(size as usize * size as usize * 4);
        let stride = gdk_pixbuf_get_rowstride(raw) as usize;
        let channels = gdk_pixbuf_get_n_channels(raw) as usize;
        let src = gdk_pixbuf_get_pixels(raw);
        for y in 0..size as usize {
            let row = std::slice::from_raw_parts(src.add(y * stride), channels * size as usize);
            for v in row.chunks_exact(channels) {
                let a = v.get(3).copied().unwrap_or(255);
                for b in [v[2], v[1], v[0]] {
                    data.push((b as u16 * a as u16 / 255) as u8)
                }
                data.push(a)
            }
        }
        g_object_unref(raw);
        Some(data)
    }
}
pub fn cover(uri: &str) -> Result<Vec<u8>> {
    let (path, host) = pangocairo::glib::filename_from_uri(uri)?;
    if host.is_some() {
        return Err("仅支持本机媒体封面".into());
    }
    raster(&path, 64).ok_or("无法解码封面".into())
}
pub(super) fn themed(path: &str, size: u32) -> Option<Vec<u8>> {
    let file = Path::new(path);
    let name = file.file_stem()?.to_str()?;
    let name = if file.is_dir() { "folder" } else { name };
    let dir = if file.is_dir() { "places" } else { "apps" };
    if file
        .extension()
        .is_some_and(|e| matches!(e.to_str(), Some("svg" | "png" | "xpm")))
        && file.is_absolute()
    {
        return raster(file, size);
    }
    let app = if file.extension().is_some_and(|e| e == "desktop") {
        file.to_owned()
    } else {
        PathBuf::from(format!("/usr/share/applications/{name}.desktop"))
    };
    let desktop = fs::read_to_string(&app).unwrap_or_default();
    let id = desktop
        .lines()
        .find_map(|l| l.strip_prefix("Icon="))
        .unwrap_or(name);
    if id.starts_with('/') {
        return raster(Path::new(id), size);
    }
    for theme in ["Yaru", "Adwaita", "hicolor"] {
        for dimension in [
            "scalable", "64x64", "96x96", "128x128", "48x48", "256x256", "32x32",
        ] {
            let ext = if dimension == "scalable" {
                "svg"
            } else {
                "png"
            };
            let p = PathBuf::from(format!(
                "/usr/share/icons/{theme}/{dimension}/{dir}/{id}.{ext}"
            ));
            if p.is_file() {
                return raster(&p, size);
            }
        }
    }
    let p = PathBuf::from(format!("/usr/share/pixmaps/{id}.png"));
    if p.is_file() {
        return raster(&p, size);
    }
    None
}

pub fn feedback() {
    let path = "/usr/share/sounds/freedesktop/stereo/audio-volume-change.oga";
    if Path::new(path).exists() {
        let _ = spawn("paplay", &[path]);
    }
}

/// Query the BlueZ device objects once for a coherent paired/connected list.
pub fn web_bluetooth(action: &str, id: &str) -> Result<Value> {
    use dbus::arg::PropMap;
    type Managed = HashMap<dbus::Path<'static>, HashMap<String, PropMap>>;
    let bus = Bus::new_system()?;
    let manager = bus.with_proxy("org.bluez", "/", Duration::from_secs(5));
    if action == "scan" {
        let _ = output("bluetoothctl", &["--timeout", "4", "scan", "on"]);
    }
    let devices = || -> Result<Managed> {
        let (all,): (Managed,) = manager.method_call(
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            (),
        )?;
        Ok(all)
    };
    let mut all = devices()?;
    if !matches!(action, "list" | "scan") {
        let target = all
            .iter()
            .find(|(p, ifaces)| p.to_string() == id && ifaces.contains_key("org.bluez.Device1"))
            .map(|(p, _)| p.clone())
            .ok_or("蓝牙设备已离线")?;
        let method = match action {
            "pair" => "Pair",
            "connect" => "Connect",
            "disconnect" => "Disconnect",
            _ => return Err("蓝牙操作无效".into()),
        };
        let proxy = bus.with_proxy("org.bluez", target, Duration::from_secs(60));
        let (): () = proxy.method_call("org.bluez.Device1", method, ())?;
        all = devices()?;
    }
    let mut items = vec![];
    for (path, interfaces) in all {
        let Some(props) = interfaces.get("org.bluez.Device1") else {
            continue;
        };
        let string = |key: &str| props.get(key).and_then(|v| v.0.as_str());
        let flag = |key: &str| {
            props
                .get(key)
                .and_then(|v| v.0.as_i64())
                .is_some_and(|v| v != 0)
        };
        let paired = flag("Paired");
        let connected = flag("Connected");
        let kind = match string("Icon") {
            Some("audio-card" | "audio-headset" | "audio-headphones") => "audio",
            Some("input-keyboard") => "keyboard",
            Some("input-mouse") => "mouse",
            Some("phone") => "phone",
            _ => "other",
        };
        items.push(
            json!({"id":path.to_string(),"name":string("Alias").or_else(||string("Name")),
             "kind":kind,"connected":connected,"paired":paired,"canConnect":paired && !connected,
             "canDisconnect":connected,"canPair":!paired && !connected}),
        );
    }
    Ok(json!({"items":items}))
}

pub fn pick_apps() -> Result<Vec<String>> {
    Ok(output(
        "zenity",
        &["--file-selection", "--multiple", "--separator=\n"],
    )?
    .lines()
    .map(String::from)
    .collect())
}
