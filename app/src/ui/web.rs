//! The renderer speaks the v0.13.5 preload protocol. All external work stays off the UI thread.
use super::*;

const QUICK: &[&str] = &[
    "controls",
    "media",
    "folders",
    "calendar",
    "wifi",
    "bluetooth",
    "brightness",
    "volume",
    "battery",
];

fn rows<'a>(d: &'a Value, mode: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
    d.get(format!("{mode}List"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row[0].as_str()?, row[1].as_str()?)))
}

pub(super) fn hardware(d: &Value, mode: &str) -> Value {
    if d["hardware"][mode].is_object() {
        return d["hardware"][mode].clone();
    }
    if mode == "brightness" && d["displays"].is_array() {
        let mut list = d["displays"].clone();
        if let Some(items) = list.as_array_mut() {
            for item in items {
                if item["id"] == "primary" {
                    item["value"] = d["brightness"].clone()
                }
            }
        }
        return json!({"items":list});
    }
    let mut items: Vec<Value> = Vec::new();
    let mut plans = json!({});
    let mut profile = d["profile"].clone();
    let mut active = d["schemeId"].clone();
    for (label, cmd) in rows(d, mode) {
        if let Some(id) = cmd.strip_prefix("device:output:") {
            let playing = d["playingOutputs"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == id));
            items.push(
                json!({"id":id,"name":label,"active":d["activeOutput"]==id,"playing":playing}),
            );
        } else if let Some(rest) = cmd.strip_prefix("device:display:") {
            let Some((id, _)) = rest.split_once(':') else {
                continue;
            };
            if items.iter().any(|item| item["id"] == id) {
                continue;
            }
            let Some((name, value)) = label.split_once("   ") else {
                continue;
            };
            let Some(pc) = value
                .split('%')
                .next()
                .and_then(|s| s.trim().parse::<i32>().ok())
            else {
                continue;
            };
            let internal = id == "internal";
            items.push(json!({"id":id,"name":name,"value":pc,"internal":internal,"primary":items.is_empty(),
                "writable":true,"method":if internal{"WMI"}else{"DDC/CI"}}));
        } else if let Some(id) = cmd.strip_prefix("device:scheme:") {
            plans[id] = json!(label.trim_start_matches("✓  "));
            if label.starts_with('✓') {
                active = json!(id)
            }
        } else if mode == "battery" && cmd == "system:battery" {
            profile = json!(if label == "power-saver" {
                "efficiency"
            } else {
                label
            });
        }
    }
    if mode == "battery" {
        let title = match profile.as_str() {
            Some("efficiency") => "最佳能效",
            Some("balanced") => "平衡",
            Some("performance") => "最佳性能",
            _ => "",
        };
        return json!({"plans":plans,"schemeId":active,"profile":profile,"mode":title,"threshold":d["threshold"],
            "percent":d["battery"],"ac":d["ac"],"saver":d["saver"],"minutes":d["minutes"]});
    }
    if mode == "brightness" && items.is_empty() && d["brightness"].is_number() {
        items.push(json!({"id":"primary","name":"主显示器","value":d["brightness"],"primary":true,"writable":true}));
    }
    json!({"items":items})
}

#[cfg(windows)]
fn probe() -> Result<Value> {
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
    use windows::{
        Devices::Radios::{Radio, RadioKind, RadioState},
        Networking::{
            Connectivity::NetworkInformation,
            NetworkOperators::{NetworkOperatorTetheringManager, TetheringOperationalState},
        },
    };
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let mut state = json!({"hotspot":{"available":false,"error":"暂不可用"}});
    if let Ok(radios) = Radio::GetRadiosAsync().and_then(|op| op.join()) {
        for radio in radios {
            let key = match radio.Kind()? {
                RadioKind::WiFi => "wifi",
                RadioKind::Bluetooth => "bluetooth",
                _ => continue,
            };
            state[key] = json!(radio.State()? == RadioState::On);
        }
    }
    if let Ok(manager) = NetworkInformation::GetInternetConnectionProfile()
        .and_then(|profile| NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile))
    {
        if let Ok(status) = manager.TetheringOperationalState() {
            state["hotspot"] = json!({"enabled":status==TetheringOperationalState::On,"available":true,
                "clients":manager.ClientCount().unwrap_or(0)});
        }
    }
    Ok(state)
}

#[cfg(not(windows))]
fn probe() -> Result<Value> {
    fn read(name: &str, args: &[&str]) -> Option<String> {
        let data = std::process::Command::new(name)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .ok()?;
        data.status
            .success()
            .then(|| String::from_utf8_lossy(&data.stdout).trim().to_owned())
    }
    let wifi = read("nmcli", &["radio", "wifi"]).map(|s| s == "enabled");
    let bluetooth = read("bluetoothctl", &["show"]).map(|s| s.contains("Powered: yes"));
    let hot = read("nmcli", &["-t", "-f", "NAME", "con", "show", "--active"])
        .map(|s| s.lines().any(|n| n == "Hotspot"));
    Ok(
        json!({"wifi":wifi,"bluetooth":bluetooth,"hotspot":{"enabled":hot,"available":hot.is_some()}}),
    )
}

fn reading(daily: &Value, day: &str) -> Value {
    let Some(i) = daily["time"]
        .as_array()
        .and_then(|days| days.iter().position(|v| v == day))
    else {
        return Value::Null;
    };
    if !daily["temperature_2m_min"][i].is_number() || !daily["temperature_2m_max"][i].is_number() {
        return Value::Null;
    }
    json!({"min":daily["temperature_2m_min"][i],"max":daily["temperature_2m_max"][i],
        "code":daily["weather_code"][i],"rain":daily["precipitation_sum"][i],
        "probability":daily["precipitation_probability_max"][i]})
}

fn weather(city: Value, date: Option<NaiveDate>) -> Result<Value> {
    let Event::Weather(data) =
        service::forecast(city, date.unwrap_or_else(|| Local::now().date_naive()))?
    else {
        return Ok(Value::Null);
    };
    let today = data["today"]
        .as_str()
        .ok_or("缺少日期")?
        .parse::<NaiveDate>()?;
    if let Some(date) = date {
        let mut item = reading(&data["daily"], &date.to_string());
        if item.is_null() {
            return Ok(json!({"message":"所选日期暂无天气资料。"}));
        }
        item["kind"] = json!(match (date - today).num_days() {
            ..=-8 => "历史天气",
            -7..=-1 => "近期天气",
            _ => "天气预报",
        });
        return Ok(item);
    }
    Ok(Value::Array(
        (0..7)
            .map(|offset| {
                let day = (today + chrono::Days::new(offset)).to_string();
                json!({"date":day,"weather":reading(&data["daily"],&day)})
            })
            .collect(),
    ))
}

fn valid_layout(layout: &Value) -> bool {
    let (Some(left), Some(right), Some(hidden)) = (
        layout["left"].as_array(),
        layout["right"].as_array(),
        layout["hidden"].as_array(),
    ) else {
        return false;
    };
    let defaults: Value = serde_json::from_str(include_str!("../../../bar-layout.json")).unwrap();
    let keys: Vec<_> = ["left", "right"]
        .iter()
        .flat_map(|k| defaults[*k].as_array().unwrap())
        .collect();
    left.len() + right.len() == keys.len()
        && keys.iter().all(|v| left.contains(v) || right.contains(v))
        && hidden.iter().all(|v| keys.contains(&v))
        && layout.get("positions").is_none_or(|v| {
            v.as_object().is_some_and(|m| {
                m.iter().all(|(k, v)| {
                    keys.iter().any(|n| n.as_str() == Some(k.as_str()))
                        && v.as_f64().is_some_and(|x| (0.0..=1.0).contains(&x))
                })
            })
        })
}

fn fields(source: &Value, keys: &[&str]) -> Value {
    let mut data = json!({});
    for key in keys {
        if let Some(value) = source.get(*key) {
            data[*key] = value.clone();
        }
    }
    data
}

impl App {
    // The Dock consumes no active-window, device, update or panel state. Keep the
    // icon bytes out of this comparison, even when a window title changes.
    fn dock_state(&self) -> Value {
        let prefs = fields(
            &self.cfg.prefs,
            &[
                "devicePack",
                "dockPack",
                "theme",
                "dockOpacity",
                "position",
                "zoom",
                "motion",
                "clickMotion",
                "calendar",
                "preview",
                "bounce",
            ],
        );
        let count = self
            .items
            .len()
            .saturating_sub(1 + usize::from(self.cfg.on("calendar")));
        let items = self.items.iter().take(count).enumerate().map(|(i,(pin,wins))|{
            let windows=wins.iter().map(|w|json!({"hwnd":w.id.to_string(),"title":w.title})).collect::<Vec<_>>();
            json!({"path":pin.path,"name":pin.name,"pinned":i<self.cfg.pins.len(),"wins":windows})
        }).collect::<Vec<_>>();
        json!({"prefs":prefs,"items":items,"hidden":self.hidden,"geo":self.web_geometry()})
    }

    fn player_state(&self, details: bool) -> Value {
        if !self.media.is_object() {
            return json!({});
        }
        let mut media = fields(
            &self.media,
            &[
                "source", "title", "artist", "playing", "error", "busy", "previous", "play",
                "pause", "next",
            ],
        );
        if !media["title"].is_string() {
            return media;
        }
        if !media["source"].is_string() {
            media["source"] = json!("系统媒体")
        }
        for key in ["previous", "play", "pause", "next"] {
            if media[key].is_null() {
                media[key] = json!(true)
            }
        }
        if details {
            for key in [
                "album",
                "duration",
                "position",
                "rate",
                "updatedAt",
                "status",
                "seek",
                "seekMin",
                "seekMax",
            ] {
                if let Some(v) = self.media.get(key) {
                    media[key] = v.clone()
                }
            }
            if !media["updatedAt"].is_number() {
                media["updatedAt"] = json!(
                    Local::now().timestamp_millis() - self.media_time.elapsed().as_millis() as i64
                );
            }
            if !media["status"].is_string() {
                media["status"] = json!(if media["playing"] == true {
                    "Playing"
                } else {
                    "Paused"
                })
            }
            let end = media["duration"].as_f64().unwrap_or_default();
            if !media["seek"].is_boolean() {
                media["seek"] = json!(end > 0.)
            }
            if !media["seekMin"].is_number() {
                media["seekMin"] = json!(0)
            }
            if !media["seekMax"].is_number() {
                media["seekMax"] = json!(end)
            }
        }
        media
    }

    pub fn web_state(&self, view: &str) -> Value {
        if view == "dock" {
            return self.dock_state();
        }
        let open = QUICK.contains(&self.panel.as_str());
        let mode = if open { self.panel.as_str() } else { "" };
        let shortcut = self.cfg.text("folderShortcut");
        if view == "finder" {
            let prefs = fields(
                &self.cfg.prefs,
                &[
                    "devicePack",
                    "theme",
                    "barLayout",
                    "barOpacity",
                    "barDragSnap",
                    "barGap",
                    "barIconSize",
                    "brightnessPercent",
                    "volumePercent",
                    "batteryPercent",
                    "centerClock",
                    "clickMotion",
                    "showWeekday",
                    "showSeconds",
                    "dateFormat",
                    "timeFormat",
                    "volumeFeedback",
                ],
            );
            let active = self
                .windows
                .iter()
                .find(|w| w.active)
                .map(|w| {
                    let pin = Pin::from(w.path.clone());
                    self.cfg
                        .pins
                        .iter()
                        .find(|p| p.key() == pin.key())
                        .map(|p| p.name.clone())
                        .unwrap_or(pin.name)
                })
                .unwrap_or_else(|| "桌面".into());
            let devices = fields(
                &self.devices,
                &[
                    "brightness",
                    "volume",
                    "muted",
                    "wifi",
                    "bluetooth",
                    "error",
                ],
            );
            let mut state = json!({"prefs":prefs,"active":active,"devices":devices,"quickOpen":open,"quickMode":mode});
            if !prefs["barLayout"]["hidden"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == "media"))
            {
                state["media"] = self.player_state(false);
            }
            return state;
        }
        if view == "quick" {
            let mut state = json!({"prefs":{"devicePack":self.cfg.prefs["devicePack"]},"devices":{},
                "quickOpen":open,"quickMode":mode,"fromCenter":open && self.from_center});
            match mode {
                "controls" => {
                    let mut devices = fields(
                        &self.devices,
                        &[
                            "volume",
                            "muted",
                            "brightness",
                            "wifi",
                            "bluetooth",
                            "awake",
                            "error",
                        ],
                    );
                    devices["brightnessWritable"] = self
                        .devices
                        .get("brightnessWritable")
                        .cloned()
                        .unwrap_or_else(|| json!(devices["brightness"].is_number()));
                    state["devices"] = devices;
                    if self.devices["hotspot"].is_object() {
                        state["hotspot"] = self.devices["hotspot"].clone();
                    }
                }
                "volume" | "brightness" | "battery" => {
                    if mode == "volume" {
                        state["devices"] = fields(&self.devices, &["volume", "muted"])
                    }
                    if mode == "battery" {
                        state["devices"] = fields(&self.devices, &["awake"])
                    }
                    let mut value = hardware(&self.devices, mode);
                    if !self.status.is_empty() {
                        value["error"] = json!(self.status)
                    }
                    state["hardware"] = json!({(mode):value});
                }
                "wifi" | "bluetooth" => state["devices"] = fields(&self.devices, &[mode]),
                "media" => {
                    state["prefs"]["clickMotion"] = json!(self.cfg.on("clickMotion"));
                    state["media"] = self.player_state(true)
                }
                "folders" => {
                    state["folderPaths"] = json!(self.cfg.folder_paths);
                    state["activeFolderShortcut"] = json!((shortcut != "off").then_some(shortcut));
                }
                "calendar" => state["prefs"]["weatherCity"] = self.cfg.prefs["weatherCity"].clone(),
                _ => {}
            }
            return state;
        }
        let progress = self.cancel.as_ref().map(|_| {
            let pc = self
                .status
                .split_whitespace()
                .last()
                .and_then(|v| v.strip_suffix('%'))
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            json!({"label":"正在下载","percent":pc})
        });
        json!({"prefs":self.cfg.prefs,"devices":fields(&self.devices,&["volume","muted","brightness"]),
            "activeFolderShortcut":(shortcut!="off").then_some(shortcut),
            "displays":self.monitors.iter().enumerate().map(|(i,m)|json!({"id":m.id,"name":format!("显示器 {}",i+1)})).collect::<Vec<_>>(),
            "loginRevision":self.cfg.on("autoStart"),
            "updateInfo":{"current":VERSION,"checking":self.checking,"progress":progress,
                "available":self.version.as_ref().map(|r|json!({"version":r.version}))}})
    }

    pub fn web_quick(&mut self, mode: &str, x: f32, from_center: bool, from_dock: bool) {
        if !QUICK.contains(&mode) || !x.is_finite() {
            return;
        }
        let mon = self.monitor();
        self.anchor = mon.rect.x / mon.scale + x;
        let same = self.panel == mode && self.calendar_from_dock == from_dock;
        self.dismiss();
        if same {
            return;
        }
        match mode {
            // These renderers request their own lists after mounting.
            "wifi" | "bluetooth" | "calendar" | "folders" => self.panel = mode.into(),
            _ => self.show(mode),
        }
        self.from_center = from_center;
        self.calendar_from_dock = from_dock;
        if mode == "controls" {
            self.sender.work(|| Ok(Event::Probe(probe()?)))
        }
    }

    fn web_pref(&mut self, changes: &Value) -> Result<()> {
        let changes = changes.as_object().ok_or("无效的偏好设置")?;
        for (key, v) in changes {
            let allowed = match key.as_str() {
                "barLayout" => valid_layout(v),
                "barIconSize" => v.as_i64().is_some_and(|n| (12..=26).contains(&n)),
                "barGap" => v.as_i64().is_some_and(|n| (4..=32).contains(&n)),
                "barOpacity" | "dockOpacity" => {
                    v.as_f64().is_some_and(|n| (0.0..=100.0).contains(&n))
                }
                "size" => v.as_f64().is_some_and(|n| (36.0..=72.0).contains(&n)),
                "gap" => v.as_f64().is_some_and(|n| (6.0..=18.0).contains(&n)),
                "zoom" => v.as_f64().is_some_and(|n| (1.0..=2.0).contains(&n)),
                "dateFormat" => matches!(
                    v.as_str(),
                    Some("short" | "long" | "iso" | "slash" | "md" | "none")
                ),
                "timeFormat" => matches!(v.as_str(), Some("12" | "24")),
                "theme" => matches!(v.as_str(), Some("pearl" | "ink" | "ocean")),
                "position" => matches!(v.as_str(), Some("left" | "right" | "bottom")),
                "display" => v == "primary" || self.monitors.iter().any(|m| v == &m.id),
                "devicePack" => matches!(
                    v.as_str(),
                    Some("original" | "tabler" | "solid" | "duotone" | "fluent")
                ),
                "dockPack" => matches!(
                    v.as_str(),
                    Some("original" | "aurora" | "porcelain" | "night" | "mono")
                ),
                "folderShortcut" => matches!(
                    v.as_str(),
                    Some("Ctrl+Alt+E" | "Ctrl+Alt+F" | "Ctrl+Shift+F12" | "off")
                ),
                _ => self.cfg.prefs[key].is_boolean() && v.is_boolean(),
            };
            if !allowed {
                return Err("偏好设置值超出范围".into());
            }
        }
        if let Some(on) = changes.get("autoStart").and_then(Value::as_bool) {
            platform::startup(on)?
        }
        if let Some(on) = changes.get("autoUpdates").and_then(Value::as_bool) {
            self.check = on.then(|| Instant::now() + ms(1000));
        }
        for (key, v) in changes {
            self.cfg.prefs[key] = v.clone()
        }
        if QUICK.contains(&self.panel.as_str())
            && (changes.contains_key("barLayout") || !self.cfg.on("top"))
        {
            self.dismiss();
        }
        if changes.contains_key("showSeconds") {
            self.next_clock = Instant::now()
        }
        if changes.contains_key("calendar") || changes.contains_key("showRunning") {
            self.rebuild()
        }
        self.save_after = Some(Instant::now() + ms(160));
        self.dirty = true;
        Ok(())
    }

    fn web_device(&mut self, arg: &Value) -> Result<()> {
        let key = arg["key"].as_str().ok_or("缺少设备类型")?;
        match key {
            "brightness" if arg["delta"].is_number() => {
                let n = arg["delta"]
                    .as_i64()
                    .filter(|n| (-100..=100).contains(n))
                    .ok_or("无效的亮度增量")?;
                self.device(&format!("brightness:{n}"))
            }
            "brightness" | "volume" => {
                let value = arg["value"]
                    .as_f64()
                    .ok_or("缺少数值")?
                    .round()
                    .clamp(0., 100.);
                self.device(&format!("set:{key}:{value}"))
            }
            "wifi" | "bluetooth" | "awake" | "muted" => {
                let on = arg["value"].as_bool().ok_or("无效的开关值")?;
                if self.devices[key] == on {
                    return Ok(());
                }
                match key {
                    "wifi" | "bluetooth" => self.web_radio(if key == "wifi" {
                        "radio-wifi"
                    } else {
                        "radio-bt"
                    }),
                    "muted" => self.device("mute"),
                    _ => {
                        self.command("device:awake");
                        #[cfg(not(windows))]
                        {
                            self.devices["awake"] = json!(on);
                        }
                    }
                }
            }
            _ => return Err("未知设备".into()),
        }
        Ok(())
    }
    fn web_radio(&self, cmd: &'static str) {
        self.sender.work(move || {
            platform::device(cmd)?;
            Ok(Event::Probe(probe()?))
        })
    }

    pub(super) fn web_hardware(&mut self, arg: &Value) -> Result<()> {
        let mode = self.panel.as_str();
        let action = arg["action"].as_str().unwrap_or("list");
        if arg["mode"] != mode || !matches!(mode, "volume" | "brightness" | "battery") {
            return Err("请重新打开设备面板".into());
        }
        let id = arg["id"].as_str().unwrap_or_default();
        let current = hardware(&self.devices, mode);
        let target = current["items"]
            .as_array()
            .and_then(|a| a.iter().find(|i| i["id"] == id));
        let cmd = match (mode, action) {
            (_, "list") => mode.to_owned(),
            ("volume", "select") if target.is_some() => format!("output:{id}"),
            ("brightness", "set") => {
                let item = target.ok_or("未找到显示器")?;
                let value = arg["value"]
                    .as_f64()
                    .ok_or("无效亮度")?
                    .round()
                    .clamp(0., 100.) as i64;
                if item["writable"] == false {
                    return Err("设备不可调节".into());
                }
                if cfg!(windows) {
                    format!("set:display:{id}:{value}")
                } else if id == "primary" {
                    format!("set:brightness:{value}")
                } else if let Some(external) = id.strip_prefix("ddc-") {
                    format!("screen-value:{external}:{value}")
                } else {
                    let now = item["value"].as_i64().ok_or("无法读取亮度")?;
                    format!("display:{id}:{}", value - now)
                }
            }
            ("battery", "mode") if matches!(id, "efficiency" | "balanced" | "performance") => {
                format!(
                    "power:{}",
                    if id == "efficiency" {
                        "power-saver"
                    } else {
                        id
                    }
                )
            }
            ("battery", "scheme") if current["plans"].get(id).is_some() => format!("scheme:{id}"),
            ("battery", "threshold") => {
                let scheme = current["schemeId"].as_str().ok_or("未读取当前电源方案")?;
                let level = id.parse::<u8>()?.min(100);
                format!("threshold:{scheme}:{level}")
            }
            _ => return Err("当前设备不支持此操作".into()),
        };
        self.status.clear();
        self.device(&cmd);
        Ok(())
    }

    pub fn web_call(
        &mut self,
        view: &str,
        seq: u64,
        cmd: &str,
        arg: Value,
    ) -> Result<Option<Value>> {
        let quick = view == "quick" && QUICK.contains(&self.panel.as_str());
        let settings = view.starts_with("settings");
        let text = arg.as_str().unwrap_or_default();
        let mut value = json!(true);
        match cmd {
            "ready" => {
                if view == "finder" {
                    self.sender.work(|| Ok(Event::Probe(probe()?)))
                }
                self.dirty = true;
            }
            "pref" if settings || view == "finder" => self.web_pref(&arg)?,
            "move" if view == "dock" => {
                let src = self.cfg.pins.iter().position(|p| arg[0] == p.path);
                let dst = self.cfg.pins.iter().position(|p| arg[1] == p.path);
                if let (Some(from), Some(to)) = (src, dst) {
                    let item = self.cfg.pins.remove(from);
                    self.cfg.pins.insert(to, item);
                    self.save();
                }
            }
            "quick" if matches!(view, "finder" | "dock") => {
                let mode = arg["mode"].as_str().ok_or("缺少面板类型")?;
                let x = arg["x"].as_f64().ok_or("缺少面板坐标")?;
                self.web_quick(mode, x as f32, false, view == "dock" && mode == "calendar");
            }
            "center-page" if quick => {
                let mon = self.monitor();
                let x = self.anchor - mon.rect.x / mon.scale;
                if text == "controls" && self.from_center {
                    self.web_quick("controls", x, false, false)
                } else if self.panel == "controls"
                    && matches!(
                        text,
                        "wifi" | "bluetooth" | "brightness" | "volume" | "battery"
                    )
                {
                    self.web_quick(text, x, true, false)
                } else {
                    return Ok(Some(json!(false)));
                }
            }
            "center-action" if quick && self.panel == "controls" => {
                self.dismiss();
                match text {
                    "settings" => self.show("settings"),
                    "calculator" | "desktop" | "screenshot" => self.device(text),
                    "hotspot-settings" => {
                        #[cfg(windows)]
                        self.sender.work(|| {
                            platform::launch(&Pin::from(
                                "ms-settings:network-mobilehotspot".into(),
                            ))?;
                            Ok(Event::Activity)
                        });
                        #[cfg(not(windows))]
                        self.device("system:wifi");
                    }
                    _ => return Ok(Some(json!(false))),
                }
            }
            "folder-shortcut" if quick && self.panel == "folders" => {
                let i = self.cfg.folder_paths.iter().position(|p| arg["path"] == *p);
                match (arg["action"].as_str(), i) {
                    (Some("open"), Some(i)) => self.command(&format!("folder:{i}")),
                    (Some("remove"), Some(i)) => self.command(&format!("unfolder:{i}")),
                    (Some("add"), _) if !self.web_picker => {
                        self.web_picker = true;
                        self.command("addfolder")
                    }
                    _ => return Ok(Some(json!({"message":"未找到该文件夹"}))),
                }
                value = json!({});
            }
            "weather-city" if quick && self.panel == "calendar" => {
                if !arg["name"].is_string() || !arg["lat"].is_number() || !arg["lon"].is_number() {
                    return Ok(Some(json!(false)));
                }
                self.cfg.prefs["weatherCity"] = arg;
                self.save();
            }
            "weather-source" if quick && self.panel == "calendar" => {
                #[cfg(windows)]
                self.sender.work(|| {
                    platform::launch(&Pin::from("https://open-meteo.com/".into()))?;
                    Ok(Event::Activity)
                });
                #[cfg(not(windows))]
                self.sender.work(|| {
                    std::process::Command::new("xdg-open")
                        .arg("https://open-meteo.com/")
                        .status()?;
                    Ok(Event::Activity)
                });
            }
            "weather-search" | "weather-day" | "weather-week"
                if quick && self.panel == "calendar" =>
            {
                let city = self.cfg.prefs["weatherCity"].clone();
                let request = cmd.to_owned();
                let text = text.to_owned();
                let tx = self.sender.clone();
                std::thread::spawn(move || {
                    let result = match request.as_str() {
                        "weather-search" => service::cities(&text).map(|v| {
                            if let Event::Cities(a) = v {
                                Value::Array(a)
                            } else {
                                Value::Null
                            }
                        }),
                        "weather-day" => text
                            .parse::<NaiveDate>()
                            .ok()
                            .map(|date| weather(city, Some(date)))
                            .unwrap_or(Ok(Value::Null)),
                        _ => weather(city, None),
                    };
                    tx.send(Event::WebReply(seq, result.unwrap_or(Value::Null)));
                });
                return Ok(None);
            }
            "device" if quick || view == "finder" => self.web_device(&arg)?,
            "hardware" if quick => self.web_hardware(&arg)?,
            "hotspot" if quick && self.panel == "controls" && arg.is_boolean() => {
                if self.devices["hotspot"]["enabled"] != arg {
                    self.web_radio("hotspot")
                }
            }
            "connections"
                if quick
                    && matches!(self.panel.as_str(), "wifi" | "bluetooth")
                    && arg["mode"] == self.panel =>
            {
                let tx = self.sender.clone();
                std::thread::spawn(move || {
                    let data = connections(&arg)
                        .unwrap_or_else(|e| json!({"error":e.to_string(),"items":[]}));
                    tx.send(Event::WebReply(seq, data));
                });
                return Ok(None);
            }
            "media-cover" if quick && self.panel == "media" => {
                if ["title", "artist", "album", "source"]
                    .iter()
                    .any(|key| self.media[*key].is_string() && arg[*key] != self.media[*key])
                {
                    return Ok(Some(Value::Null));
                }
                value = self
                    .artwork
                    .as_deref()
                    .map(|bytes| json!(crate::webview::png_url(bytes, 64)))
                    .unwrap_or(Value::Null);
            }
            "media" if view == "finder" || (quick && self.panel == "media") => {
                let action = arg["action"].as_str().unwrap_or_default();
                if self.media["source"].is_string() && arg["source"] != self.media["source"] {
                    return Ok(Some(json!(false)));
                }
                match action {
                    "play" | "pause" => {
                        if self.media["playing"] != (action == "play") {
                            self.device("play")
                        }
                    }
                    "previous" | "next" => self.device(action),
                    "seek" if quick && arg["title"] == self.media["title"] => {
                        let duration = self.media["duration"]
                            .as_f64()
                            .filter(|v| *v > 0.)
                            .ok_or("无法跳转")?;
                        let percent =
                            arg["seconds"].as_f64().ok_or("缺少跳转位置")? * 100. / duration;
                        self.device(&format!("set:media:{}", percent.clamp(0., 100.)));
                    }
                    _ => value = json!(false),
                }
            }
            "review-update" if settings => {
                if self.version.is_some() {
                    self.command("download")
                } else {
                    self.command("check")
                }
            }
            "cancel-update" if settings => self.command("cancel"),
            "refresh" => self.refresh(),
            "dismiss" if quick => self.dismiss(),
            _ => value = json!(false),
        }
        Ok(Some(value))
    }
}

fn connections(arg: &Value) -> Result<Value> {
    let mode = arg["mode"].as_str().ok_or("未知设备")?;
    let action = arg["action"].as_str().unwrap_or("list");
    let id = arg["id"].as_str().unwrap_or_default();
    if mode == "wifi" {
        if action == "connect" {
            if id.is_empty() || id.contains('\n') {
                return Err("无效网络名称".into());
            }
            let password = arg["password"].as_str().unwrap_or_default();
            platform::device(&format!("connect:{id}\n{password}"))?;
        }
        return wifi_list(action, id);
    }
    #[cfg(not(windows))]
    if mode == "bluetooth" {
        return platform::web_bluetooth(action, id);
    }
    let mut data = platform::device("bluetooth")?;
    if !matches!(action, "list" | "scan") {
        let cmd = match action {
            "pair" => format!("device:pair:{id}"),
            "connect" => format!("device:bt-on:{id}"),
            "disconnect" => format!("device:bt-off:{id}"),
            _ => return Err("蓝牙操作无效".into()),
        };
        if !rows(&data, "bluetooth").any(|(_, c)| c == cmd) {
            return Err("设备列表已变化，请刷新".into());
        }
        platform::device(&cmd[7..])?;
        data = platform::device("bluetooth")?;
    }
    let mut items = vec![];
    for (label, cmd) in rows(&data, "bluetooth") {
        let (name, _) = label.rsplit_once("    ").unwrap_or((label, ""));
        let id = cmd.splitn(3, ':').nth(2).unwrap_or(label);
        let can_pair = cmd.starts_with("device:pair:");
        let connected = cmd.starts_with("device:bt-off:");
        let audio = connected || cmd.starts_with("device:bt-on:");
        items.push(
            json!({"id":id,"name":name,"connected":connected,"paired":!can_pair,
            "canPair":can_pair,"kind":if audio{"audio"}else{"other"},
            "canConnect":cmd.starts_with("device:bt-on:")||cmd.starts_with("device:bt:"),
            "canDisconnect":connected}),
        );
    }
    Ok(json!({"items":items}))
}

#[cfg(windows)]
fn wifi_list(action: &str, id: &str) -> Result<Value> {
    use windows::{
        Devices::WiFi::{WiFiAccessStatus, WiFiAdapter},
        Networking::Connectivity::NetworkInformation,
        Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
    };
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    if WiFiAdapter::RequestAccessAsync()?.join()? != WiFiAccessStatus::Allowed {
        return Err("请在系统设置中允许 Wi-Fi 和位置访问".into());
    }
    let mut known = Vec::new();
    for profile in NetworkInformation::GetConnectionProfiles()? {
        if profile.IsWlanConnectionProfile().unwrap_or(false) {
            if let Ok(ssid) = profile
                .WlanConnectionProfileDetails()
                .and_then(|d| d.GetConnectedSsid())
            {
                known.push(ssid.to_string());
            }
        }
    }
    let mut items = Vec::new();
    for adapter in WiFiAdapter::FindAllAdaptersAsync()?.join()? {
        let mut current = adapter
            .NetworkAdapter()?
            .GetConnectedProfileAsync()?
            .join()
            .ok()
            .and_then(|p| p.WlanConnectionProfileDetails().ok())
            .and_then(|w| w.GetConnectedSsid().ok())
            .map(|s| s.to_string());
        if action == "disconnect" && current.as_deref() == Some(id) {
            adapter.Disconnect()?;
            current = None
        }
        if action == "scan" {
            adapter.ScanAsync()?.join()?;
        }
        for network in adapter.NetworkReport()?.AvailableNetworks()? {
            let ssid = network.Ssid()?.to_string();
            if ssid.is_empty() || items.iter().any(|item: &Value| item["id"] == ssid) {
                continue;
            }
            let connected = current.as_deref() == Some(ssid.as_str());
            let saved = connected || known.contains(&ssid);
            let secure = network.SecuritySettings()?.NetworkEncryptionType()?.0 != 0;
            items.push(
                json!({"id":ssid,"name":ssid,"signal":network.SignalBars()? as u32*20,
                "connected":connected,"secure":secure,"saved":saved}),
            );
        }
    }
    Ok(json!({"items":items}))
}

#[cfg(not(windows))]
fn wifi_list(action: &str, id: &str) -> Result<Value> {
    fn nm(args: &[&str]) -> Result<String> {
        let out = std::process::Command::new("nmcli")
            .args(args)
            .env("LC_ALL", "C")
            .output()?;
        if !out.status.success() {
            return Err("无法读取无线网络".into());
        }
        Ok(String::from_utf8(out.stdout)?)
    }
    if action == "disconnect" {
        platform::device(&format!("wifi-disconnect:{id}"))?;
    }
    let saved = nm(&["-t", "-e", "no", "-f", "TYPE,NAME", "connection", "show"])?;
    let saved: Vec<_> = saved
        .lines()
        .filter_map(|r| r.strip_prefix("802-11-wireless:"))
        .collect();
    let list = nm(&[
        "-t",
        "-e",
        "no",
        "-f",
        "IN-USE,SIGNAL,SECURITY,SSID",
        "device",
        "wifi",
        "list",
        "--rescan",
        if action == "scan" { "yes" } else { "no" },
    ])?;
    let mut items: Vec<Value> = Vec::new();
    for line in list.lines() {
        let mut fields = line.splitn(4, ':');
        let connected = fields.next() == Some("*");
        let signal = fields.next().and_then(|s| s.parse::<u8>().ok());
        let secure = !matches!(fields.next(), Some("" | "--"));
        let Some(name) = fields.next() else { continue };
        if name.is_empty() || items.iter().any(|v| v["id"] == name) {
            continue;
        }
        items.push(json!({"name":name,"id":name,"connected":connected,"saved":connected||saved.contains(&name),"secure":secure,"signal":signal}));
    }
    Ok(json!({"items":items}))
}

#[cfg(test)]
mod view_tests {
    use super::*;

    fn views() -> App {
        let (tx, _) = mpsc::channel();
        let cfg = Config {
            pins: vec![Pin::from("demo.exe".into())],
            ..Config::default()
        };
        let mut app = App::new(
            cfg,
            PathBuf::new(),
            Sender {
                tx,
                wake: Arc::new(|| {}),
            },
            vec![Monitor {
                id: "main".into(),
                scale: 1.,
                rect: rect(0., 0., 1920., 1080.),
            }],
        );
        app.rebuild();
        app
    }

    #[test]
    fn dock_ignores_audio_panel_and_hover_events() {
        let mut app = views();
        let state = app.web_state("dock");
        assert_eq!(state["items"].as_array().unwrap().len(), 1);
        assert!(state["items"][0].get("icon").is_none());
        assert!(state.get("devices").is_none());
        app.devices = json!({"volume":41,"brightness":80,"volumeList":[["sink","id"]]});
        app.panel = "volume".into();
        app.web_hover = true;
        app.media = json!({"title":"track","playing":true});
        assert_eq!(state, app.web_state("dock"));
        app.cfg.prefs["dockOpacity"] = json!(57);
        assert_ne!(state, app.web_state("dock"));
    }

    #[test]
    fn hidden_quick_and_active_views_receive_only_their_fields() {
        let mut app = views();
        let closed = app.web_state("quick");
        assert_eq!(closed["quickOpen"], false);
        assert!(closed["prefs"]["devicePack"].is_string());
        assert!(closed["devices"].is_object());
        app.cfg.prefs["barLayout"]["hidden"] = json!([]);
        app.media = json!({"title":"track","position":1,"duration":20,"updatedAt":55});
        let finder = app.web_state("finder");
        let settings = app.web_state("settings");
        app.media["position"] = json!(2);
        assert_eq!(finder, app.web_state("finder"));
        app.panel = "media".into();
        assert_eq!(settings, app.web_state("settings"));
        assert_eq!(app.web_state("quick")["media"]["position"], 2);
        app.panel = "wifi".into();
        let wifi = app.web_state("quick");
        app.devices["volume"] = json!(18);
        assert_eq!(wifi, app.web_state("quick"));
        assert_eq!(app.web_state("finder")["devices"]["volume"], 18);
        app.dismiss();
        assert_eq!(closed, app.web_state("quick"));
    }
    #[test]
    fn right_group_routes_stay_on_the_selected_screen() {
        let mut app = views();
        app.cfg.prefs["position"] = json!("left");
        app.cfg.prefs["barIconSize"] = json!(13);
        app.cfg.prefs["barDragSnap"] = json!(true);
        app.monitors[0].rect = rect(-1920., 0., 1920., 1080.);
        app.monitors[0].scale = 1.5;
        // Keep device reads queued. Routing must not wait for hardware replies.
        app.busy = true;
        for mode in [
            "volume",
            "brightness",
            "wifi",
            "bluetooth",
            "battery",
            "controls",
            "calendar",
        ] {
            let result = app
                .web_call("finder", 1, "quick", json!({"mode":mode,"x":1270.}))
                .unwrap();
            assert_eq!(result, Some(json!(true)));
            let state = app.web_state("quick");
            assert_eq!(state["quickOpen"], true);
            assert_eq!(state["quickMode"], mode);
            assert_eq!(app.web_state("finder")["quickMode"], mode);
            let popup = app
                .web_frames()
                .into_iter()
                .find(|f| f.kind == Kind::Panel)
                .unwrap();
            assert!(popup.area.x >= -1920. && popup.area.x + popup.area.w <= 1.);
            assert!(popup.area.y >= 58. && popup.area.y + popup.area.h <= 1080.);
        }
        app.web_call("finder", 2, "quick", json!({"mode":"calendar","x":1270.}))
            .unwrap();
        assert_eq!(app.web_state("quick")["quickOpen"], false);
        assert!(!app.web_frames().iter().any(|s| s.kind == Kind::Panel));
    }

    #[test]
    fn delayed_probe_does_not_complete_an_unrelated_device_command() {
        let mut app = views();
        app.busy = true;
        app.device("set:volume:21");
        app.device("set:volume:45");
        app.device("brightness:2");
        app.accept(Event::Probe(json!({"wifi":true})));
        assert!(app.busy);
        assert_eq!(app.pending.len(), 2);
        assert_eq!(app.pending[0], "set:volume:45");
        assert_eq!(app.pending[1], "brightness:2");
    }

    #[test]
    fn preference_drag_updates_preview_before_saving_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = views();
        app.dir = dir.path().into();
        for pc in [20, 35, 61] {
            app.web_pref(&json!({"dockOpacity":pc})).unwrap();
            assert_eq!(app.web_state("dock")["prefs"]["dockOpacity"], pc);
        }
        assert!(!app.dir.join("dock.json").exists());
        app.tick(app.save_after.unwrap() + ms(1));
        let data: Value =
            serde_json::from_slice(&std::fs::read(app.dir.join("dock.json")).unwrap()).unwrap();
        assert_eq!(data["prefs"]["dockOpacity"], 61);
        assert!(app.save_after.is_none());
    }
}
