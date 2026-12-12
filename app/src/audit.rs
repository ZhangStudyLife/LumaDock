// Native host dispatch only. All windows are non-activating and outside the desktop.
use crate::*;
static PROFILE: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();

pub(crate) fn start() -> Result<()> {
    let dir = tempfile::Builder::new().prefix("luma-audit-").tempdir()?;
    fs::write(dir.path().join("pid"), std::process::id().to_string())?;
    std::env::set_var("LUMA_RENDER_CHECK", dir.path());
    PROFILE.set(dir).unwrap();
    Ok(())
}
pub(crate) fn path() -> Option<&'static Path> {
    PROFILE.get().map(|v| v.path())
}

static OPENED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
pub(crate) fn graphics_ready(view: &str) -> Result<()> {
    if let Some(dir) = path() {
        if matches!(view, "settings" | "quick") {
            if let Some(start) = OPENED.lock().unwrap().take() {
                let file = dir.join("latency.json");
                let mut records: Vec<Value> = if file.exists() {
                    serde_json::from_slice(&fs::read(&file)?)?
                } else {
                    vec![]
                };
                records.push(
                    json!({"view":view,"openToGraphicsMs":start.elapsed().as_secs_f64()*1000.}),
                );
                fs::write(file, serde_json::to_vec(&records)?)?;
            }
        }
    }
    Ok(())
}
pub(crate) fn run(app: &mut App, elapsed: u64, last: &mut &'static str) -> Result<()> {
    let Some(dir) = path() else { return Ok(()) };
    let phase = match elapsed {
        0..=5 => "warm",
        6..=21 => "idle",
        22..=28 => "brightness",
        29..=35 => "volume",
        36..=42 => "controls",
        43..=49 => "settings",
        50..=59 => "recovery",
        _ => "done",
    };
    if phase == *last {
        return Ok(());
    }
    if matches!(*last, "volume" | "brightness") {
        let data = app.web_state("quick");
        fs::write(
            dir.join(format!("{last}.json")),
            serde_json::to_vec(&data["hardware"][*last])?,
        )?;
    }
    app.dismiss();
    if matches!(phase, "brightness" | "settings") {
        *OPENED.lock().unwrap() = Some(Instant::now());
    }
    match phase {
        "brightness" | "volume" | "controls" => app.web_quick(phase, 250., false, false),
        "settings" => app.command("settings"),
        "done" => {
            fs::write(dir.join("result.json"), r#"{"renderer":"WebView2"}"#)?;
            app.exit = true;
        }
        _ => {}
    }
    fs::write(dir.join("phase"), phase)?;
    *last = phase;
    Ok(())
}
