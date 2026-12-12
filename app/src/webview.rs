use crate::*;
use base64::Engine;
use std::{cell::RefCell, sync::OnceLock};
include!(concat!(env!("OUT_DIR"), "/renderer.rs"));
static ASSET_ROOT: OnceLock<PathBuf> = OnceLock::new();

pub fn mount() -> Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new().prefix("luma-ui-").tempdir()?;
    for (path, bytes) in ASSETS {
        let dest = dir.path().join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::write(dest, bytes)?;
    }
    ASSET_ROOT
        .set(dir.path().to_owned())
        .map_err(|_| "重复加载前端资源")?;
    Ok(dir)
}
pub fn assets_dir() -> Result<PathBuf> {
    ASSET_ROOT
        .get()
        .cloned()
        .ok_or_else(|| "前端未初始化".into())
}

pub fn png_url(bgra: &[u8], size: u32) -> String {
    if bgra.len() != 4 * size as usize * size as usize {
        return String::new();
    }
    let mut data = Vec::with_capacity(bgra.len());
    for px in bgra.chunks_exact(4) {
        let a = px[3] as u32;
        for i in [2, 1, 0] {
            data.push(if a == 0 {
                0
            } else {
                ((px[i] as u32 * 255 + a / 2) / a).min(255) as u8
            });
        }
        data.push(px[3])
    }
    let mut png = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if enc
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&data))
            .is_err()
        {
            return String::new();
        }
    }
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

thread_local! {
 static ICONS:RefCell<HashMap<String,String>>=RefCell::new(HashMap::new());
}
pub fn icon_url(path: &str) -> String {
    ICONS.with(|set| {
        let mut icons = set.borrow_mut();
        if let Some(v) = icons.get(path) {
            return v.clone();
        }
        if icons.len() >= 96 {
            icons.clear()
        }
        let url = platform::icon(path, 96)
            .map(|b| png_url(&b, 96))
            .unwrap_or_default();
        icons.insert(path.into(), url.clone());
        url
    })
}

#[derive(Deserialize)]
struct Request {
    seq: u64,
    cmd: String,
    #[serde(default)]
    arg: Value,
}
#[derive(Default)]
pub struct Bridge {
    serial: u64,
    pending: HashMap<u64, (String, u64)>,
    last: HashMap<String, Value>,
    active: Vec<&'static str>,
}
impl Bridge {
    pub fn respond(&mut self, host: &platform::Host, serial: u64, data: Value) {
        if let Some((view, seq)) = self.pending.remove(&serial) {
            host.web_send(
                &view,
                &json!({"type":"reply","seq":seq,"data":data}).to_string(),
            );
        }
    }
    pub fn dispatch(
        &mut self,
        app: &mut App,
        host: &mut platform::Host,
        view: String,
        message: &str,
    ) -> Result<bool> {
        if !self.active.contains(&view.as_str()) {
            return Ok(false);
        }
        let req: Request = serde_json::from_str(message)?;
        let started = view == "dock" && req.cmd == "dock-started";
        if req.cmd == "ready" {
            self.last.remove(&view);
        }
        self.serial += 1;
        let key = self.serial;
        self.pending.insert(key, (view.clone(), req.seq));
        match app.web_action(host, &view, key, &req.cmd, req.arg) {
            Ok(Some(value)) => self.respond(host, key, value),
            Ok(None) => {}
            Err(e) => {
                self.respond(host, key, json!(false));
                app.notification = Some(e.to_string());
            }
        }
        Ok(started)
    }
    pub fn publish(&mut self, app: &App, host: &platform::Host, scenes: &[Scene]) {
        let mut active = vec![];
        for s in scenes {
            let name = match s.kind {
                Kind::Dock => "dock",
                Kind::Bar => "finder",
                Kind::Panel if app.panel == "settings" => "settings",
                Kind::Panel => "quick",
                Kind::Preview => continue,
            };
            active.push(name);
            let mut state = app.web_state(name);
            if name == "dock" {
                state["geo"] = app.web_geometry();
            }
            if self.last.get(name) != Some(&state) {
                host.web_send(name, &json!({"type":"state","data":state}).to_string());
                self.last.insert(name.to_owned(), state);
            }
        }
        self.last.retain(|name, _| active.contains(&name.as_str()));
        self.pending
            .retain(|_, (name, _)| active.contains(&name.as_str()));
        self.active = active
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ships_webgl_engine_and_css() {
        let index = ASSETS.iter().find(|(k, _)| *k == "index.html").unwrap().1;
        let html = std::str::from_utf8(index).unwrap();
        for key in ["script-src 'self'", "./assets/", "stylesheet"] {
            assert!(html.contains(key))
        }
        let entries = ASSETS
            .iter()
            .filter(|(name, _)| name.ends_with(".js") || name.ends_with(".css"))
            .map(|(_, b)| std::str::from_utf8(b).unwrap())
            .collect::<String>();
        for term in [
            "webgl2",
            "lumaReceive",
            "reflection",
            "click-ring",
            "hidden-dock",
            "volume-feedback",
            "dock-started",
        ] {
            assert!(entries.contains(term), "missing {term}")
        }
    }
    #[test]
    fn icon_alpha_preserved() {
        let url = png_url(&[0, 0, 128, 128], 1);
        let input = base64::engine::general_purpose::STANDARD
            .decode(url.split_once(',').unwrap().1)
            .unwrap();
        let mut reader = png::Decoder::new(input.as_slice()).read_info().unwrap();
        let mut pixel = [0; 4];
        reader.next_frame(&mut pixel).unwrap();
        assert_eq!(pixel, [255, 0, 0, 128]);
    }
}
