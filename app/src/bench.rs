// Self-contained native rendering exercise. Only the program's own unshown windows
// are used. No AppBar, tray, system hotkeys, OS input injection or external apps.
use crate::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
struct TestWindow(HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl TestWindow {
    fn new() -> Result<Self> {
        unsafe {
            let name: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let w = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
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
            if w.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(Self(w))
        }
    }
}
fn render(
    app: &mut App,
    painter: &mut platform::painter::Painter,
    targets: &mut HashMap<Kind, TestWindow>,
    saved: &mut HashMap<Kind, Scene>,
) -> Result<usize> {
    let scenes = app.frames();
    let mut count = 0;
    saved.retain(|k, _| scenes.iter().any(|s| s.kind == *k));
    for s in scenes {
        if saved.get(&s.kind) == Some(&s) {
            continue;
        }
        let win = match targets.entry(s.kind) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(TestWindow::new()?),
        };
        unsafe {
            painter.draw(win.0, &s)?;
        }
        saved.insert(s.kind, s);
        count += 1;
    }
    Ok(count)
}
fn point(
    app: &mut App,
    saved: &HashMap<Kind, Scene>,
    kind: Kind,
    key: &str,
    click: bool,
) -> Result<()> {
    let scene = saved.get(&kind).ok_or("missing surface")?;
    let (r, _) = scene
        .hits
        .iter()
        .find(|(_, v)| v == key)
        .ok_or_else(|| format!("missing {key}"))?;
    let (x, y) = (r.x + r.w / 2., r.y + r.h / 2.);
    if click {
        app.pointer(kind, scene, x, y, 1);
        app.pointer(kind, scene, x, y, 2);
    } else {
        app.pointer(kind, scene, x, y, 0)
    }
    Ok(())
}
pub fn run() -> Result<()> {
    let dir =
        PathBuf::from(std::env::var_os("LUMA_BENCH_DIR").ok_or("missing isolated directory")?);
    let seconds = std::env::args()
        .nth(2)
        .unwrap_or("15".into())
        .parse::<u64>()?
        .clamp(5, 2400);
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED,
        )?;
    }
    let scale = unsafe { GetDpiForSystem() } as f32 / 96.;
    let screen = Monitor {
        id: "primary".into(),
        rect: paint::rect(
            0.,
            0.,
            unsafe { GetSystemMetrics(SM_CXSCREEN) } as f32,
            unsafe { GetSystemMetrics(SM_CYSCREEN) } as f32,
        ),
        scale,
    };
    let cfg = Config::load(&dir)?;
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        tx,
        wake: Arc::new(|| {}),
    };
    let mut app = App::new(cfg, dir.clone(), sender.clone(), vec![screen.clone()]);
    app.rebuild();
    platform::subscribe(sender.clone());
    app.refresh();
    let mut targets = HashMap::new();
    let mut saved = HashMap::new();
    let mut painter = unsafe { platform::painter::Painter::new()? };
    let mut draws = render(&mut app, &mut painter, &mut targets, &mut saved)?;
    let actions = [
        "bar:calendar",
        "bar:controls",
        "bar:volume",
        "bar:brightness",
        "bar:battery",
        "bar:settings",
        "style",
        "icons",
        "layout",
        "clock",
        "settings",
    ];
    let mut clicks = 0;
    let mut times = Vec::new();
    let mut seq = 0;
    for phase in ["warm", "idle", "mixed"] {
        painter.timings = Some([0; 6]);
        let start = Instant::now();
        fs::write(dir.join("phase"), phase)?;
        let duration = if phase == "warm" {
            if seconds >= 600 {
                120
            } else {
                seconds.min(15)
            }
        } else {
            seconds
        };
        let mut next = start;
        let mut hover = 0;
        while start.elapsed().as_secs() < duration {
            let now = Instant::now();
            if phase != "idle" && now >= next {
                let key = actions[seq % actions.len()];
                if key.starts_with("bar:") {
                    app.dismiss();
                    point(&mut app, &saved, Kind::Bar, key, true)?;
                } else {
                    point(&mut app, &saved, Kind::Panel, key, true)?;
                }
                clicks += 1;
                seq += 1;
                next = now
                    + Duration::from_millis(if phase == "warm" && seconds < 600 {
                        300
                    } else {
                        3000
                    });
                hover = 1;
            }
            if hover > 0 && hover < 6 {
                if hover == 5 {
                    app.pointer(Kind::Dock, &saved[&Kind::Dock], -1., -1., -2);
                } else {
                    let count = app.cfg.pins.len().max(1);
                    point(
                        &mut app,
                        &saved,
                        Kind::Dock,
                        &format!("item:{}", (hover - 1) % count),
                        false,
                    )?;
                }
                hover += 1;
            }
            while let Ok(e) = rx.try_recv() {
                app.accept(e)
            }
            app.tick(Instant::now());
            if app.dirty {
                app.dirty = false;
                let began = Instant::now();
                let n = render(&mut app, &mut painter, &mut targets, &mut saved)?;
                if n > 0 {
                    times.push(began.elapsed().as_micros());
                    draws += n;
                }
            }
            let mut delay = app.delay().min(Duration::from_millis(250));
            if phase != "idle" {
                delay = delay.min(next.saturating_duration_since(Instant::now()))
            }
            if let Ok(e) = rx.recv_timeout(delay) {
                app.accept(e)
            }
        }
        let [shapes, text, icons, hover, controls, cards] = painter.timings.take().unwrap();
        fs::write(dir.join(format!("{phase}-paint.json")),json!({"unit":"ns","shapes":shapes,"text":text,"icons":icons,"hover":hover,"controls":controls,"cards":cards}).to_string())?;
        app.dismiss();
        app.tick(Instant::now());
        draws += render(&mut app, &mut painter, &mut targets, &mut saved)?;
        seq = 0;
    }
    times.sort_unstable();
    fs::write(dir.join("result.json"),json!({"clicks":clicks,"draws":draws,"p95_draw_us":times.get(times.len()*95/100),"scale":scale,"width":screen.rect.w,"height":screen.rect.h}).to_string())?;
    Ok(())
}
