use crate::*;
use std::fs;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Pin {
    pub path: String,
    pub name: String,
    pub args: Vec<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
impl Pin {
    pub fn from(path: String) -> Self {
        let name = Path::new(&path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        Self {
            path,
            name,
            ..Default::default()
        }
    }
    pub fn key(&self) -> String {
        let p = self
            .extra
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or(&self.path);
        if cfg!(windows) {
            p.to_lowercase()
                .replace("dingtalklauncher.exe", "dingtalk.exe")
        } else {
            p.to_owned()
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub prefs: Value,
    pub pins: Vec<Pin>,
    pub folder_paths: Vec<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
fn defaults() -> Value {
    let mut d = json!({"folderShortcut":"Ctrl+Alt+E","devicePack":"original","dockPack":"original",
 "size":52,"zoom":1.7,"gap":10,"position":"bottom","hide":false,"top":true,"bounce":true,
 "clickMotion":true,"preview":true,"volumeFeedback":true,"autoUpdates":true,"showRunning":true,
 "calendar":true,"autoStart":false,"display":"primary","theme":"ocean","motion":true,"minimize":true,
 "barOpacity":28,"dockOpacity":48});
    let style: Value = serde_json::from_str(include_str!("../../bar-style.json")).unwrap();
    d.as_object_mut()
        .unwrap()
        .extend(style.as_object().unwrap().clone());
    d["barLayout"] = serde_json::from_str(include_str!("../../bar-layout.json")).unwrap();
    d
}
impl Default for Config {
    fn default() -> Self {
        Self {
            prefs: defaults(),
            pins: platform::defaults(),
            folder_paths: vec![],
            extra: Default::default(),
        }
    }
}
impl Config {
    pub fn on(&self, key: &str) -> bool {
        self.prefs[key].as_bool().unwrap_or(false)
    }
    pub fn num(&self, key: &str) -> f32 {
        self.prefs[key].as_f64().unwrap_or_default() as f32
    }
    pub fn text(&self, key: &str) -> &str {
        self.prefs[key].as_str().unwrap_or_default()
    }
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("dock.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = fs::read(&path)?;
        let mut c: Self = serde_json::from_slice(&bytes)?;
        let mut def = defaults();
        if let Some(p) = c.prefs.as_object() {
            for (k, v) in p {
                if def.get(k).is_none()
                    || std::mem::discriminant(&def[k]) == std::mem::discriminant(v)
                {
                    def[k] = v.clone();
                }
            }
        }
        let bar = &mut def["barLayout"];
        let template = defaults();
        let keys = |b: &Value| {
            ["left", "right"]
                .iter()
                .flat_map(|k| b[k].as_array().cloned().unwrap_or_default())
                .collect::<Vec<_>>()
        };
        let expected = keys(&template["barLayout"]);
        for (key, side) in [("folders", "left"), ("media", "right")] {
            if !keys(bar).contains(&json!(key)) {
                if let Some(a) = bar[side].as_array_mut() {
                    a.push(json!(key));
                }
                if key == "media" {
                    if let Some(a) = bar["hidden"].as_array_mut() {
                        a.push(json!(key));
                    }
                }
            }
        }
        let stored = keys(bar);
        if !bar["hidden"].is_array()
            || !bar["left"].is_array()
            || !bar["right"].is_array()
            || stored.len() != expected.len()
            || !expected.iter().all(|k| stored.contains(k))
        {
            *bar = template["barLayout"].clone();
        }
        c.prefs = def;
        let backup = dir.join("dock.pre-native.json");
        if !backup.exists() {
            fs::write(backup, bytes)?;
        }
        Ok(c)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut f, self)?;
        f.as_file().sync_all()?;
        f.persist(dir.join("dock.json"))?;
        Ok(())
    }
    pub fn clock(&self, now: chrono::NaiveDateTime) -> String {
        let fmt = match self.text("dateFormat") {
            "none" => "",
            "long" => "%Y年%-m月%-d日 ",
            "iso" => "%Y-%m-%d ",
            "slash" => "%Y/%m/%d ",
            "md" => "%m/%d ",
            _ => "%-m月%-d日 ",
        };
        let day = if self.on("showWeekday") {
            [
                "周一 ", "周二 ", "周三 ", "周四 ", "周五 ", "周六 ", "周日 ",
            ][now.weekday().num_days_from_monday() as usize]
        } else {
            ""
        };
        let mut t = if self.text("timeFormat") == "12" {
            format!(
                "{}{}",
                if now.hour() < 12 {
                    "上午 "
                } else {
                    "下午 "
                },
                now.format("%-I:%M")
            )
        } else {
            now.format("%H:%M").to_string()
        };
        if self.on("showSeconds") {
            t.push_str(&now.format(":%S").to_string())
        }
        format!("{}{day}{t}", now.format(fmt))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration() {
        let d = tempfile::tempdir().unwrap();
        let raw = r#"{"prefs":{"size":64,"timeFormat":"12","dateFormat":"none","showWeekday":false,"future":true},"pins":[{"path":"Z","target":"abc","custom":"ok"}],"folderPaths":["foo"]}"#;
        fs::write(d.path().join("dock.json"), raw).unwrap();
        let c = Config::load(d.path()).unwrap();
        assert_eq!(
            c.clock(
                NaiveDate::from_ymd_opt(2026, 12, 12)
                    .unwrap()
                    .and_hms_opt(0, 2, 3)
                    .unwrap()
            ),
            "上午 12:02"
        );
        c.save(d.path()).unwrap();
        let new = Config::load(d.path()).unwrap();
        assert_eq!(new.pins[0].extra["custom"], "ok");
        assert!(new.on("future") && new.on("top"));
        assert_eq!(
            fs::read_to_string(d.path().join("dock.pre-native.json")).unwrap(),
            raw
        );
    }
}
