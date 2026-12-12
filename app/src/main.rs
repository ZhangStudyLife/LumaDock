#![cfg_attr(windows, windows_subsystem = "windows")]
use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
mod audit;
#[cfg(all(windows, feature = "native-gpu"))]
mod bench;
mod config;
#[cfg(feature = "native-gpu")]
mod glass;
const NATIVE: bool = cfg!(feature = "native-gpu");
#[cfg(windows)]
mod icon_cache;
#[cfg(windows)]
mod motion;
mod paint;
#[cfg(windows)]
#[path = "win.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod platform;
mod service;
mod ui;
mod update;
mod webview;
use config::{Config, Pin};
use paint::{Rect, Scene};
use ui::App;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const VERSION: &str = match option_env!("LUMA_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
#[derive(Clone, Default, Debug, PartialEq)]
struct Window {
    id: u64,
    title: String,
    path: String,
    active: bool,
    full: bool,
    overlap: bool,
}
#[derive(Clone, Default, Debug)]
struct Monitor {
    id: String,
    rect: Rect,
    scale: f32,
}
enum Event {
    #[cfg(windows)]
    Icons(Vec<(String, u32, String)>),
    Tone(Value),
    Picked(Vec<String>),
    WebReply(u64, Value),
    Probe(Value),
    Devices(Value),
    #[cfg(windows)]
    Sound(i32, bool),
    Notice(String),
    Version(Option<update::Release>),
    Progress(String),
    Ready(PathBuf),
    Failed(String),
    Weather(Value),
    Cities(Vec<Value>),
    Catalog(Vec<Pin>),
    Folders(Vec<String>),
    Activity,
    Media(Value),
    Cover(String, Vec<u8>),
}
#[derive(Clone)]
struct Sender {
    tx: mpsc::Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Sender {
    fn send(&self, event: Event) {
        if self.tx.send(event).is_ok() {
            (self.wake)()
        }
    }
    fn work(&self, job: impl FnOnce() -> Result<Event> + Send + 'static) {
        let sender = self.clone();
        std::thread::spawn(move || {
            sender.send(job().unwrap_or_else(|e| Event::Notice(e.to_string())))
        });
    }
}
fn data_path() -> PathBuf {
    if let Some(dir) = audit::path() {
        return dir.to_owned();
    }
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA")).join("Luma Dock")
    }
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".config")
            })
            .join("luma-dock")
    }
}
fn run() -> Result<()> {
    let args = std::env::args_os().collect::<Vec<_>>();
    if args.get(1).is_some_and(|v| v == "--version") {
        println!("Luma Dock {VERSION}");
        return Ok(());
    }
    if args.get(1).is_some_and(|v| v == "--apply-update") {
        return update::apply(&args[2..]);
    }
    #[cfg(all(windows, feature = "native-gpu"))]
    if args.get(1).is_some_and(|v| v == "--bench") {
        return bench::run();
    }
    if cfg!(windows) && !NATIVE && args.get(1).is_some_and(|v| v == "--audit-readonly") {
        audit::start()?;
    }
    let dir = data_path();
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("instance.lock"))?;
    if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
        return platform::activate();
    }
    let mut cfg = Config::load(&dir)?;
    cfg.prefs["autoStart"] = json!(platform::startup_enabled()?);
    let _assets = if NATIVE {
        None
    } else {
        Some(webview::mount()?)
    };
    let mut bridge = webview::Bridge::default();
    let mut host = platform::Host::new()?;
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        tx,
        wake: host.waker(),
    };
    let mut app = App::new(cfg, dir, sender.clone(), host.monitors());
    let mut windows = host.windows();
    app.sync(&mut windows);
    let mut surfaces = HashMap::new();
    #[cfg(windows)]
    if !NATIVE {
        icon_cache::start(sender.clone());
    }
    platform::subscribe(sender);
    app.refresh();
    if args.get(1).is_some_and(|v| v == "--rollback") {
        app.notification = Some("更新未完成，已恢复到上一版".into());
    }

    let began = Instant::now();
    let mut phase = "";
    let panel_only = audit::path().is_some() && args.iter().any(|a| a == "--audit-panel");
    let mut first = true;
    loop {
        while let Ok(e) = rx.try_recv() {
            match e {
                #[cfg(windows)]
                Event::Icons(images) => app.dirty |= icon_cache::install(images),
                Event::Tone(_) if NATIVE => platform::feedback(),
                Event::Tone(volume) => host.web_send(
                    "finder",
                    &json!({"type":"volume-feedback","data":volume}).to_string(),
                ),
                Event::WebReply(seq, value) => bridge.respond(&host, seq, value),
                Event::Picked(paths) => app.add_paths(paths),
                Event::Folders(_) | Event::Notice(_) => {
                    app.web_picker = false;
                    app.accept(e);
                }
                _ => app.accept(e),
            }
        }
        let now = Instant::now();
        audit::run(&mut app, began.elapsed().as_secs(), &mut phase)?;
        app.tick(now);
        if app.exit {
            break;
        }
        if app.dirty {
            app.dirty = false;
            let mut frames = if NATIVE {
                app.frames()
            } else {
                app.web_frames()
            };
            if audit::path().is_some() {
                if panel_only {
                    frames.retain(|s| s.kind == Kind::Panel);
                }
                let outside = app
                    .monitors
                    .iter()
                    .map(|m| m.rect.x + m.rect.w)
                    .fold(0f32, f32::max)
                    + 128.;
                for frame in &mut frames {
                    frame.area.x = outside;
                }
            }
            host.present(&frames, &mut surfaces, &app)?;
            if NATIVE {
                if first && args.get(1).is_some_and(|v| v == "--updated") {
                    if let Some(flag) = args.get(2) {
                        update::confirm(Path::new(flag))?;
                    }
                }
                first = false;
            } else {
                bridge.publish(&app, &host, &frames);
            }
        }
        if let Some(msg) = app.notification.take() {
            host.notify(&msg);
        }
        let wait = if audit::path().is_some() {
            app.delay().min(Duration::from_millis(250))
        } else {
            app.delay()
        };
        match host.wait(wait)? {
            Input::Wake => {}
            Input::Stop => break,
            Input::Displays => {
                app.monitors = host.monitors();
                app.dirty = true;
                app.refresh()
            }
            Input::Windows => {
                windows = host.windows();
                app.sync(&mut windows);
            }
            #[cfg(windows)]
            Input::Devices => app.refresh(),

            Input::Action(key) if NATIVE => app.command(&key),
            Input::Action(key) => app.web_command(&mut host, &key)?,
            #[cfg(windows)]
            Input::WebWarning(warning) => app.notification = Some(warning),
            #[cfg(windows)]
            Input::PanelReady => app.dirty = true,
            #[cfg(windows)]
            Input::QuickBlur(epoch) => {
                if !app.web_picker
                    && !app.panel.is_empty()
                    && app.panel != "settings"
                    && host.quick_blurred(epoch)
                {
                    app.dismiss()
                }
            }
            Input::Web(view, data) => match bridge.dispatch(&mut app, &mut host, view, &data) {
                Ok(true) if args.get(1).is_some_and(|v| v == "--updated") => {
                    if let Some(flag) = args.get(2) {
                        update::confirm(Path::new(flag))?;
                    }
                }
                Err(e) => app.notification = Some(e.to_string()),
                _ => {}
            },
            Input::Enter(kind, inside) => app.web_enter(kind, inside),
            Input::Blur => {
                if !app.web_picker {
                    app.dismiss()
                }
            }
            Input::Drop(paths) => app.add_paths(paths),
            Input::Key(key) if !NATIVE && key == "Escape" => {
                host.web_send("quick", r#"{"type":"escape"}"#)
            }
            Input::Key(key) => app.key(&key),
            Input::Paste(value) => app.paste(value),
            Input::Point(kind, x, y, button) => {
                if let Some(s) = surfaces.get(&kind) {
                    app.pointer(kind, s, x, y, button)
                }
            }
        }
    }
    app.flush_preferences();
    host.close();
    drop(lock);
    if let Some(work) = app.update_stage {
        update::handoff(&work)?;
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Dock,
    Bar,
    Panel,
    Preview,
}
enum Input {
    Web(String, String),
    #[cfg(windows)]
    WebWarning(String),
    #[cfg(windows)]
    PanelReady,
    #[cfg(windows)]
    QuickBlur(u64),
    Enter(Kind, bool),
    Wake,
    Stop,
    #[cfg(windows)]
    Devices,
    Displays,
    Windows,
    Action(String),
    Blur,
    Drop(Vec<String>),
    Key(String),
    Paste(String),
    Point(Kind, f32, f32, i32),
}
fn main() {
    #[cfg(feature = "native-gpu")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--glass-pass")
    {
        std::process::exit(if glass::generate().is_ok() { 0 } else { 1 })
    }
    if let Err(err) = run() {
        use std::io::Write;
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(data_path().join("errors.log"))
        {
            let _ = writeln!(f, "{} {err}", Local::now());
        }
        eprintln!("{err}");
        std::process::exit(1)
    }
}
