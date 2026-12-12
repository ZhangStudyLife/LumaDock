use crate::*;
use base64::Engine;
#[cfg(not(windows))]
use std::cell::RefCell;
use std::sync::OnceLock;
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

#[cfg(not(windows))]
thread_local! {
 static ICONS:RefCell<HashMap<String,String>>=RefCell::new(HashMap::new());
}
#[cfg(not(windows))]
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
// Compare only metadata on normal updates. Icons are delivered once per path
// and refreshed when the asynchronous Windows loader publishes a batch.
#[derive(Default)]
struct DockIcons {
    stamp: (u32, u64),
    sent: HashMap<String, String>,
}
impl DockIcons {
    fn updates(
        &mut self,
        items: &Value,
        stamp: (u32, u64),
        load: impl Fn(&str, u32) -> String,
    ) -> HashMap<String, String> {
        let mut updates = HashMap::new();
        let refresh = self.stamp != stamp;
        self.stamp = stamp;
        let paths = items
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["path"].as_str())
            .collect::<std::collections::HashSet<_>>();
        self.sent.retain(|path, _| paths.contains(path.as_str()));
        for path in paths {
            if !refresh && self.sent.contains_key(path) {
                continue;
            }
            let icon = load(path, stamp.0);
            if let Some(previous) = self.sent.get(path) {
                if icon.is_empty() || *previous == icon {
                    continue;
                }
            }
            self.sent.insert(path.to_owned(), icon.clone());
            if !icon.is_empty() {
                updates.insert(path.to_owned(), icon);
            }
        }
        updates
    }
}

#[derive(Serialize)]
struct StateMessage<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    data: &'a Value,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    icons: HashMap<String, String>,
}

#[derive(Default)]
pub struct Bridge {
    serial: u64,
    icons: DockIcons,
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
        let req: Request = serde_json::from_str(message)?;
        if audit::path().is_some()
            && !matches!(
                req.cmd.as_str(),
                "ready" | "graphics" | "dock-started" | "refresh"
            )
        {
            return Ok(false);
        }
        let active = self.active.contains(&view.as_str());
        // Hidden WebView2 controllers can finish their first navigation before
        // the user clicks a button. Only allow their startup handshake.
        if !active
            && !(matches!(view.as_str(), "quick" | "settings")
                && matches!(req.cmd.as_str(), "ready" | "graphics"))
        {
            return Ok(false);
        }
        let started = view == "dock" && req.cmd == "dock-started";
        if req.cmd == "ready" {
            self.last.remove(&view);
            if view == "dock" {
                self.icons = DockIcons::default()
            }
            if !active {
                self.send_state(host, &view, app);
            }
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
    fn send_state(&mut self, host: &platform::Host, name: &str, app: &App) {
        let state = app.web_state(name);
        let changed = self.last.get(name) != Some(&state);
        let icons = if name == "dock" {
            #[cfg(windows)]
            let stamp = (app.icon_pixels(), crate::icon_cache::generation());
            #[cfg(not(windows))]
            let stamp = (96, 0);
            if !changed && self.icons.stamp == stamp {
                return;
            }
            self.icons.updates(&state["items"], stamp, |path, _size| {
                #[cfg(windows)]
                {
                    crate::icon_cache::url(path, _size)
                }
                #[cfg(not(windows))]
                {
                    icon_url(path)
                }
            })
        } else {
            HashMap::new()
        };
        if changed || !icons.is_empty() {
            let msg = StateMessage {
                kind: "state",
                data: &state,
                icons,
            };
            host.web_send(name, &serde_json::to_string(&msg).unwrap());
            self.last.insert(name.to_owned(), state);
        }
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
            self.send_state(host, name, app);
        }
        if self.active.contains(&"quick") && !active.contains(&"quick") {
            self.send_state(host, "quick", app);
        }
        self.last.retain(|name, _| active.contains(&name.as_str()));
        self.pending.retain(|_, (name, seq)| {
            if active.contains(&name.as_str()) {
                return true;
            }
            if name == "quick" {
                host.web_send(
                    name,
                    &json!({"type":"reply","seq":seq,"data":null}).to_string(),
                );
            }
            false
        });
        self.active = active
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(not(feature = "native-gpu"))]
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
    #[test]
    fn sends_only_new_or_changed_icons() {
        let mut cache = DockIcons::default();
        let items = json!([{"path":"a"},{"path":"b"}]);
        let icons = cache.updates(&items, (96, 0), |path, _| {
            if path == "a" {
                "a-96".into()
            } else {
                String::new()
            }
        });
        assert_eq!(icons.len(), 1);
        assert_eq!(icons["a"], "a-96");
        let reordered = json!([{"path":"b"},{"path":"a","wins":[{"title":"new"}]}]);
        assert!(cache
            .updates(&reordered, (96, 0), |_, _| panic!(
                "cached icons must not be loaded"
            ))
            .is_empty());
        let batch = cache.updates(&reordered, (96, 1), |path, size| format!("{path}-{size}"));
        assert_eq!(batch.len(), 1);
        assert_eq!(batch["b"], "b-96");
        assert_eq!(
            cache
                .updates(&items, (128, 1), |path, size| format!("{path}-{size}"))
                .len(),
            2
        );
        cache.updates(&json!([]), (128, 1), |_, _| unreachable!());
        assert!(cache.sent.is_empty());
    }
}
