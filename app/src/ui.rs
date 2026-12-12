#[cfg(feature = "native-gpu")]
mod brightness;
mod desktop;
mod web;
use crate::*;
use paint::{rect, BLUE, INK, WHITE};
pub struct App {
    pub cfg: Config,
    dir: PathBuf,
    pub monitors: Vec<Monitor>,
    pub dirty: bool,
    pub exit: bool,
    pub notification: Option<String>,
    pub update_stage: Option<PathBuf>,
    sender: Sender,
    windows: Vec<Window>,
    items: Vec<(Pin, Vec<Window>)>,
    hover: Option<usize>,
    zoom: Vec<f32>,
    pointer_slot: f32,
    #[cfg(feature = "native-gpu")]
    light: Option<(Rect, f32, f32)>,
    motion_start: Instant,
    animating: bool,
    clicked: Option<(usize, Instant)>,
    inside: bool,
    left_at: Instant,
    full: bool,
    overlap: bool,
    reveal: Option<Instant>,
    preview: Option<Instant>,
    leave: Option<Instant>,
    page: usize,
    pub panel: String,
    pub from_center: bool,
    pub calendar_from_dock: bool,
    pub web_hover: bool,
    pub web_picker: bool,
    network: String,
    status: String,
    drag: Option<(String, f32, f32)>,
    scroll: usize,
    input: String,
    date: NaiveDate,
    weather: Value,
    cities: Vec<Value>,
    catalog: Vec<Pin>,
    devices: Value,
    media: Value,
    media_time: Instant,
    artwork: Option<Arc<Vec<u8>>>,
    seek: Option<i32>,
    next_clock: Instant,
    check: Option<Instant>,
    checking: bool,
    manual: bool,
    version: Option<update::Release>,
    cancel: Option<Arc<AtomicBool>>,
    busy: bool,
    pending: std::collections::VecDeque<String>,
    save_after: Option<Instant>,
    hidden: bool,
    anchor: f32,
}
const PAGES: &[(&str, &str)] = &[
    ("settings", "位置"),
    ("style", "外观"),
    ("layout", "顶部栏"),
    ("clock", "时钟"),
    ("icons", "图标"),
    ("updates", "更新"),
];
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
impl App {
    pub fn new(cfg: Config, dir: PathBuf, sender: Sender, monitors: Vec<Monitor>) -> Self {
        let now = Instant::now();
        let check = cfg.on("autoUpdates").then_some(now + ms(15000));
        Self {
            cfg,
            dir,
            sender,
            monitors,
            dirty: true,
            exit: false,
            notification: None,
            update_stage: None,
            windows: vec![],
            items: vec![],
            hover: None,
            zoom: vec![],
            pointer_slot: 0.,
            #[cfg(feature = "native-gpu")]
            light: None,
            motion_start: now,
            animating: false,
            clicked: None,
            inside: false,
            left_at: now,
            full: false,
            overlap: false,
            reveal: None,
            preview: None,
            leave: None,
            page: 0,
            panel: String::new(),
            from_center: false,
            calendar_from_dock: false,
            web_hover: false,
            web_picker: false,
            network: String::new(),
            status: String::new(),
            drag: None,
            scroll: 0,
            input: String::new(),
            date: Local::now().date_naive(),
            weather: Value::Null,
            cities: vec![],
            catalog: vec![],
            devices: json!({}),
            media: Value::Null,
            media_time: now,
            artwork: None,
            seek: None,
            next_clock: now,
            check,
            checking: false,
            manual: false,
            version: None,
            cancel: None,
            busy: false,
            pending: Default::default(),
            save_after: None,
            hidden: false,
            anchor: 0.,
        }
    }
    pub fn monitor(&self) -> &Monitor {
        self.monitors
            .iter()
            .find(|m| m.id == self.cfg.text("display"))
            .unwrap_or(&self.monitors[0])
    }
    pub fn sync(&mut self, windows: &mut [Window]) {
        #[cfg(windows)]
        if let Some((full, overlap)) = platform::foreground_coverage(self.monitor()) {
            if (full, overlap) != (self.full, self.overlap) {
                self.full = full;
                self.overlap = overlap;
                self.reveal = None;
                self.dirty = true;
            }
        }
        if !self.items.is_empty() && self.windows.as_slice() == windows {
            // X11 also uses this path for Expose, Windows only for client changes.
            #[cfg(not(windows))]
            {
                self.dirty = true;
            }
            return;
        }
        self.windows = windows.to_vec();
        #[cfg(not(windows))]
        {
            self.full = windows.iter().any(|w| w.active && w.full);
            self.overlap = windows.iter().any(|w| w.active && w.overlap);
        }
        self.rebuild()
    }
    pub(crate) fn rebuild(&mut self) {
        self.items = self.cfg.pins.iter().cloned().map(|p| (p, vec![])).collect();
        for w in &self.windows {
            let pin = Pin::from(w.path.clone());
            if let Some(item) = self.items.iter_mut().find(|p| p.0.key() == pin.key()) {
                item.1.push(w.clone())
            } else if self.cfg.on("showRunning")
                && self.items.len() < self.cfg.pins.len() + 10
                && !w.path.is_empty()
            {
                self.items.push((pin, vec![w.clone()]))
            }
        }
        if self.cfg.on("calendar") {
            self.items.push((Pin::from("日历".into()), vec![]))
        }
        self.items.push((Pin::from("设置".into()), vec![]));
        self.zoom.resize(self.items.len(), 0.);
        self.hover = self.hover.filter(|i| *i < self.items.len());
        self.dirty = true;
    }
    pub fn flush_preferences(&mut self) {
        if self.save_after.take().is_some() {
            if let Err(e) = self.cfg.save(&self.dir) {
                self.notification = Some(format!("保存失败  {e}"))
            }
        }
    }
    fn save(&mut self) {
        self.save_after = None;
        if let Err(e) = self.cfg.save(&self.dir) {
            self.status = format!("保存失败  {e}")
        }
        self.rebuild()
    }
    pub fn refresh(&mut self) {
        match self.panel.as_str() {
            "volume" => self.device("volume"),
            "brightness" => self.device("brightness"),
            _ => self.device("status"),
        }
    }
    fn device(&mut self, key: &str) {
        if self.busy {
            if key == "status" {
                return;
            }
            if let Some((target, _)) = key.strip_prefix("set:").and_then(|v| v.rsplit_once(':')) {
                if target.starts_with("display:") {
                    self.pending.retain(|old| {
                        old.strip_prefix("set:")
                            .and_then(|v| v.rsplit_once(':'))
                            .is_none_or(|(prior, _)| prior != target)
                    });
                }
            }
            if let Some(last) = self.pending.back_mut() {
                if key.starts_with("set:")
                    && last.rsplit_once(':').map(|v| v.0) == key.rsplit_once(':').map(|v| v.0)
                {
                    *last = key.to_owned();
                    return;
                }
                if key == last
                    && matches!(
                        key,
                        "controls" | "volume" | "brightness" | "battery" | "media"
                    )
                {
                    return;
                }
            }
            self.pending.push_back(key.into());
            return;
        }
        self.busy = true;
        let sender = self.sender.clone();
        let tone = self.cfg.on("volumeFeedback")
            && (key.starts_with("volume:") || key.starts_with("set:volume:"));
        let key = key.to_owned();
        std::thread::spawn(move || {
            let data = platform::device(&key).unwrap_or_else(|e| json!({"error":e.to_string()}));
            let feedback =
                tone && data["muted"] == false && data["volume"].as_i64().is_some_and(|v| v > 0);
            if feedback {
                sender.send(Event::Tone(data["volume"].clone()));
            }
            sender.send(Event::Devices(data));
        });
    }
    fn fetch(&self) {
        let city = self.cfg.prefs["weatherCity"].clone();
        let date = self.date;
        if city.is_object() {
            self.sender.work(move || service::forecast(city, date))
        }
    }
    fn check(&mut self, manual: bool) {
        if self.checking || self.cancel.is_some() {
            return;
        }
        self.checking = true;
        self.manual = manual;
        self.check = None;
        let tx = self.sender.clone();
        std::thread::spawn(move || {
            tx.send(match update::latest() {
                Ok(v) => Event::Version(v),
                Err(e) => Event::Failed(e.to_string()),
            })
        });
    }
    fn track(&self) -> String {
        format!(
            "{} / {} / {}",
            self.media["artist"], self.media["title"], self.media["album"]
        )
    }
    fn update_media(&mut self, v: Value) {
        let old = self.track();
        self.media = v;
        self.media_time = Instant::now();
        if self.panel == "media" && (old != self.track() || self.artwork.is_none()) {
            self.artwork = None;
            let tx = self.sender.clone();
            let name = self.track();
            let uri = self.media["cover"].as_str().unwrap_or_default().to_string();
            std::thread::spawn(move || {
                if let Ok(bytes) = platform::cover(&uri) {
                    if bytes.len() == 64 * 64 * 4 {
                        tx.send(Event::Cover(name, bytes))
                    }
                }
            });
        }
    }
    pub fn accept(&mut self, event: Event) {
        self.dirty = true;
        match event {
            #[cfg(windows)]
            Event::Icons(_) => unreachable!("handled by icon cache"),
            Event::Tone(_) | Event::WebReply(..) | Event::Picked(_) => {
                unreachable!("routed by desktop host")
            }
            Event::Activity => self.refresh(),
            #[cfg(windows)]
            Event::Sound(volume, muted) => {
                self.devices["volume"] = json!(volume);
                self.devices["muted"] = json!(muted);
            }
            Event::Probe(val) => {
                if let Some(map) = val.as_object() {
                    for (k, v) in map {
                        self.devices[k] = v.clone()
                    }
                }
            }
            Event::Devices(val) => {
                self.busy = false;
                if let Some(s) = val["error"].as_str() {
                    if self.panel.is_empty() {
                        self.notification = Some(s.to_string())
                    } else {
                        self.status = s.to_string()
                    }
                }
                for (k, v) in val.as_object().into_iter().flatten() {
                    if k == "hardware" {
                        for (mode, result) in v.as_object().into_iter().flatten() {
                            let mut data = result.clone();
                            if mode == "brightness" {
                                if let Some(items) = data["items"].as_array_mut() {
                                    for item in items {
                                        let Some(id) = item["id"].as_str() else {
                                            continue;
                                        };
                                        let prefix = format!("set:display:{id}:");
                                        if let Some(next) = self
                                            .pending
                                            .iter()
                                            .rev()
                                            .find_map(|key| key.strip_prefix(&prefix))
                                        {
                                            item["requested"] = json!(next.parse::<u8>().ok());
                                        }
                                    }
                                }
                            }
                            self.devices["hardware"][mode] = data;
                        }
                    } else if k == "media" {
                        self.update_media(v.clone())
                    } else if k != "error" {
                        self.devices[k] = v.clone()
                    }
                }
                if let Some(key) = self.pending.pop_front() {
                    self.device(&key)
                }
            }
            Event::Media(v) => self.update_media(v),
            Event::Cover(name, bytes) => {
                if self.panel == "media" && self.track() == name {
                    self.artwork = Some(Arc::new(bytes))
                }
            }
            Event::Notice(s) => self.status = s,
            Event::Weather(v) => {
                if (self.panel == "week" || v["date"] == self.date.to_string())
                    && v["city"] == self.cfg.prefs["weatherCity"]
                {
                    self.weather = v
                }
            }
            Event::Catalog(items) => self.catalog = items,
            Event::Cities(a) => {
                self.cities = a;
                if self.cities.is_empty() {
                    self.status = "未找到城市".into()
                }
            }
            Event::Folders(a) => {
                for p in a {
                    if !self.cfg.folder_paths.contains(&p) {
                        self.cfg.folder_paths.push(p)
                    }
                }
                self.save()
            }
            Event::Version(v) => {
                self.checking = false;
                self.check = self
                    .cfg
                    .on("autoUpdates")
                    .then(|| Instant::now() + ms(21_600_000));
                if !self.manual && !self.cfg.on("autoUpdates") {
                    return;
                }
                self.version = v;
                if let Some(v) = &self.version {
                    let marker = self.dir.join("notified-native.txt");
                    if fs::read_to_string(&marker).ok().as_ref() != Some(&v.version) {
                        self.notification =
                            Some(format!("发现新版本 v{}，在设置中下载更新", v.version));
                        let _ = fs::write(marker, &v.version);
                    }
                } else if self.manual {
                    self.status = "已是最新版本".into()
                }
            }
            Event::Failed(s) => {
                if self.checking {
                    self.checking = false;
                    self.check = self
                        .cfg
                        .on("autoUpdates")
                        .then(|| Instant::now() + ms(1800000));
                }
                self.cancel = None;
                if matches!(self.panel.as_str(), "settings" | "updates") {
                    self.status = s
                }
            }
            Event::Progress(msg) => self.status = msg,
            Event::Ready(stage) => {
                self.update_stage = Some(stage);
                self.exit = true
            }
        }
    }
    fn deadlines(&self) -> Vec<Instant> {
        let mut out = vec![self.next_clock];
        if let Some(t) = self.save_after {
            out.push(t)
        }
        if let Some(t) = self.check {
            out.push(t)
        }
        if let Some(t) = self.leave {
            out.push(t)
        }
        if let Some(t) = self.preview {
            out.push(t)
        }
        if let Some(t) = self.reveal {
            if t > Instant::now() {
                out.push(t)
            }
        }
        if !self.hidden
            && !self.inside
            && (self.cfg.on("hide") || self.full)
            && self.panel.is_empty()
        {
            out.push(self.left_at + ms(650))
        }
        out
    }
    pub fn delay(&self) -> Duration {
        let next = self
            .deadlines()
            .into_iter()
            .min()
            .unwrap()
            .saturating_duration_since(Instant::now());
        if self.animating || self.clicked.is_some() {
            next.min(ms(15))
        } else {
            next
        }
    }
    pub fn tick(&mut self, now: Instant) {
        if self.save_after.is_some_and(|v| now >= v) {
            self.flush_preferences()
        }
        if now >= self.next_clock {
            let step = if self.cfg.on("showSeconds") || self.panel == "media" {
                1000
            } else {
                60000
            };
            self.next_clock =
                now + ms((step - Local::now().timestamp_millis().rem_euclid(step)) as u64);
            self.dirty = true;
        }
        if self.check.is_some_and(|t| now >= t) {
            self.check(false)
        }
        if self.leave.is_some_and(|t| now >= t) {
            self.leave = None;
            self.hover = None;
            self.animating = true;
            self.preview = None;
        }
        if self.preview.is_some_and(|t| now >= t) {
            self.preview = None;
            self.dirty = true
        }
        if self.reveal.is_some_and(|t| now >= t && now - t < ms(100)) {
            self.dirty = true
        }
        let hide = (self.cfg.on("hide") || self.full)
            && !self.inside
            && self.panel.is_empty()
            && now - self.left_at >= ms(650);
        if hide != self.hidden {
            self.hidden = hide;
            self.dirty = true
        }
        if self.animating {
            let delta = (now
                .saturating_duration_since(self.motion_start)
                .as_secs_f32()
                * 32.)
                .min(1.);
            self.motion_start = now;
            self.animating = false;
            for (i, z) in self.zoom.iter_mut().enumerate() {
                let target = if self.hover.is_some() {
                    let d = (i as f32 - self.pointer_slot).abs();
                    let ease = |x: f32| {
                        let v = x.clamp(0., 1.);
                        v * v * (3. - 2. * v)
                    };
                    (1. - 0.64 * ease(d) - 0.36 * ease(d - 1.)).max(0.)
                } else {
                    0.
                };
                *z += delta * (target - *z);
                if (target - *z).abs() < 0.015 || !self.cfg.on("motion") {
                    *z = target
                } else {
                    self.animating = true
                }
            }
            self.dirty = true
        }
        if let Some((_, then)) = self.clicked {
            if now.saturating_duration_since(then) > ms(480) {
                self.clicked = None
            }
            self.dirty = true
        }
    }
    pub fn dismiss(&mut self) {
        #[cfg(feature = "native-gpu")]
        {
            self.light = None;
        }
        self.panel.clear();
        self.from_center = false;
        self.calendar_from_dock = false;
        self.status.clear();
        self.input.clear();
        self.scroll = 0;
        self.catalog.clear();
        self.artwork = None;
        self.seek = None;
        self.drag = None;
        self.dirty = true;
    }
    fn show(&mut self, key: &str) {
        let same = self.panel == key;
        let returning =
            matches!(self.panel.as_str(), "week" | "city" | "jump") && key == "calendar";
        self.dismiss();
        if same {
            return;
        }
        self.panel = key.into();
        match key {
            "catalog" => self
                .sender
                .work(|| Ok(Event::Catalog(platform::catalog()?))),
            "calendar" => {
                if !returning {
                    self.date = Local::now().date_naive();
                }
                self.fetch()
            }
            "week" => {
                let day = Local::now().date_naive();
                let city = self.cfg.prefs["weatherCity"].clone();
                if city.is_object() {
                    self.sender.work(move || service::forecast(city, day))
                }
            }
            "volume" | "brightness" | "wifi" | "bluetooth" | "controls" | "battery" | "media" => {
                self.device(key);
                self.next_clock = Instant::now()
            }
            _ => {}
        }
    }
    pub fn add_paths(&mut self, paths: Vec<String>) {
        for path in paths {
            let candidate = Path::new(&path);
            if !candidate.is_absolute() || !candidate.exists() {
                continue;
            }
            if cfg!(windows)
                && !candidate.is_dir()
                && !candidate
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            if self.cfg.pins.len() < 24 && !self.cfg.pins.iter().any(|p| p.path == path) {
                self.cfg.pins.push(platform::pin(path))
            }
        }
        self.save()
    }
    pub fn paste(&mut self, text: String) {
        if matches!(
            self.panel.as_str(),
            "password" | "path" | "city" | "catalog" | "jump"
        ) {
            self.input.push_str(text.lines().next().unwrap_or_default());
            self.scroll = 0;
            self.dirty = true;
        }
    }
    pub fn key(&mut self, key: &str) {
        match key {
            "Escape" if matches!(self.panel.as_str(), "week" | "city" | "jump") => {
                self.show("calendar")
            }
            "Escape" => self.dismiss(),
            "Left" | "Right" => {
                let delta = if key == "Left" { -1 } else { 1 };
                if self.panel == "calendar" {
                    self.month(delta)
                } else if self.panel == "media" {
                    self.command(if delta < 0 {
                        "device:rewind"
                    } else {
                        "device:forward"
                    })
                } else if let Some((_, w)) = self.hover.and_then(|i| self.items.get(i)) {
                    if !w.is_empty() {
                        self.page = (self.page as i32 + delta).rem_euclid(w.len() as i32) as usize
                    }
                }
            }
            "BackSpace" => {
                self.input.pop();
            }
            "Return" => self.command("submit"),
            _ if self.panel == "folders" => {
                if let Ok(i) = key.parse::<usize>() {
                    if i > 0 {
                        self.command(&format!("folder:{}", i - 1))
                    }
                }
            }
            _ if matches!(
                self.panel.as_str(),
                "city" | "path" | "password" | "catalog" | "jump"
            ) && key.chars().count() == 1 =>
            {
                self.input.push_str(key);
                self.scroll = 0
            }
            _ => {}
        }
        self.dirty = true
    }
    fn month(&mut self, n: i32) {
        let month = chrono::Months::new(n.unsigned_abs());
        self.date = if n < 0 {
            self.date.checked_sub_months(month)
        } else {
            self.date.checked_add_months(month)
        }
        .unwrap_or(self.date);
        self.fetch();
        self.dirty = true
    }
    pub fn pointer(&mut self, kind: Kind, s: &Scene, x: f32, y: f32, b: i32) {
        if b == -3 {
            self.drag = None;
            self.seek = None;
            self.dirty = true;
            return;
        }
        let hit = s.hits.iter().rev().find(|(r, _)| r.contains(x, y));
        let cmd = hit.map_or("", |h| h.1.as_str());
        #[cfg(feature = "native-gpu")]
        if kind == Kind::Panel {
            let next = hit
                .filter(|(r, key)| {
                    b != -2
                        && !key.is_empty()
                        && !key.starts_with("slider:")
                        && !key.starts_with("display-slider:")
                        && r.h >= 24. * s.scale
                })
                .map(|(r, _)| (*r, (x / 3.).round() * 3., (y / 3.).round() * 3.));
            if self.light != next {
                self.light = next;
                self.dirty = true;
            }
        }
        if kind == Kind::Dock || kind == Kind::Preview {
            self.inside = b != -2;
            if self.inside {
                self.leave = None
            }
            if !self.inside {
                self.left_at = Instant::now();
                self.leave = Some(self.left_at + ms(110));
            }
            if kind == Kind::Dock {
                if cmd.starts_with("item:") && b == 0 {
                    let side = self.cfg.text("position") != "bottom";
                    // Map against the actual compressed native slot, including DPI.
                    let (r, key) = hit.unwrap();
                    let center = index(key, "item:").unwrap_or(0) as f32;
                    let fraction = if side {
                        (y - r.y) / r.h
                    } else {
                        (x - r.x) / r.w
                    };
                    let slot = (center + fraction - 0.5)
                        .clamp(0., self.items.len().saturating_sub(1) as f32);
                    if (slot - self.pointer_slot).abs() > 0.01 {
                        self.pointer_slot = slot;
                        if !self.animating {
                            self.motion_start = Instant::now() - ms(9)
                        }
                        self.animating = true;
                        self.dirty = true;
                    }
                }
                let next = cmd.strip_prefix("item:").and_then(|n| n.parse().ok());
                if next != self.hover
                    && (b != -2 || self.preview.is_some() || !self.cfg.on("preview"))
                {
                    self.hover = next;
                    self.animating = true;
                    // Do not restart interpolation at zero on every crossed icon.
                    let now = Instant::now();
                    self.motion_start = self.motion_start.clamp(now - ms(16), now - ms(9));
                    self.page = 0;
                    self.preview = next.map(|_| Instant::now() + ms(460));
                    self.dirty = true
                }
            }
            if b == -2 && kind == Kind::Preview {
                self.hover = None;
                self.animating = true;
                self.dirty = true
            }
        }
        if kind == Kind::Bar && self.overlap {
            if b == -2 {
                self.reveal = None;
                self.dirty = true
            } else if self.reveal.is_none() {
                self.reveal = Some(Instant::now() + ms(400))
            }
        }
        if b == 4 || b == 5 {
            let n = if b == 4 { 2 } else { -2 };
            if matches!(cmd, "bar:volume" | "bar:brightness") {
                self.command(&format!("device:{}:{n}", &cmd[4..]))
            } else if kind == Kind::Panel {
                self.scroll = if n > 0 {
                    self.scroll.saturating_sub(1)
                } else {
                    self.scroll + 1
                };
                self.dirty = true
            }
            return;
        }
        if b == 3 {
            if let Some(i) = cmd.strip_prefix("item:") {
                self.show(&format!("context:{i}"))
            } else if let Some(k) = cmd.strip_prefix("bar:") {
                if matches!(k, "menu" | "settings" | "controls") {
                    self.show("settings")
                } else {
                    self.command(&format!("system:{k}"))
                }
            } else {
                self.show("menu")
            }
            return;
        }
        if b == 1 {
            if kind == Kind::Panel {
                self.dirty = true;
            }
            self.drag = Some((cmd.to_string(), x, y))
        }
        #[cfg(feature = "native-gpu")]
        if let Some((key, _, _)) = &self.drag {
            if let Some(id) = key.strip_prefix("display-slider:") {
                if let Some((r, _)) = s.hits.iter().find(|(_, k)| k == key) {
                    let level = (((x - r.x) / r.w).clamp(0., 1.) * 100.).round() as i32;
                    if b == 2 {
                        let arg = json!({"mode":"brightness","action":"set","id":id,"value":level});
                        self.drag = None;
                        self.seek = None;
                        if let Err(e) = self.web_hardware(&arg) {
                            self.status = e.to_string()
                        }
                    } else if b == 0 || b == 1 {
                        self.seek = Some(level);
                    }
                    self.dirty = true;
                    return;
                }
            }
        }
        if b == 0 || b == 1 {
            if let Some((r, key)) =
                hit.filter(|(_, key)| key.starts_with("slider:") && self.drag.is_some())
            {
                let v = (((x - r.x) / r.w).clamp(0., 1.) * 100.).round() as i32;
                if key == "slider:media" {
                    self.seek = Some(v);
                    self.dirty = true
                } else {
                    self.device(&format!("set:{}:{v}", &key[7..]))
                }
            }
        }
        if b != 2 {
            return;
        }
        if kind == Kind::Panel {
            self.dirty = true;
        }
        let Some((from, start, _)) = self.drag.take() else {
            return;
        };
        if from == "slider:media" {
            if let Some(v) = self.seek.take() {
                self.device(&format!("set:media:{v}"))
            }
            return;
        }
        if matches!(kind, Kind::Bar | Kind::Dock) {
            self.anchor = (s.area.x + x) / s.scale;
        }
        if let Some(src) = from.strip_prefix("bar:") {
            if (start - x).abs() > 5. && y >= 0. && y < s.area.h {
                self.move_bar(src, cmd.strip_prefix("bar:"), x / s.area.w);
                return;
            }
        }
        if from != cmd {
            if let (Some(a), Some(b)) = (index(&from, "item:"), index(cmd, "item:")) {
                if a < self.cfg.pins.len() && b < self.cfg.pins.len() {
                    let p = self.cfg.pins.remove(a);
                    self.cfg.pins.insert(b, p);
                    self.save()
                }
            }
            return;
        }
        self.command(cmd)
    }
    fn move_bar(&mut self, src: &str, dest: Option<&str>, x: f32) {
        let snap = self.cfg.on("barDragSnap");
        let layout = &mut self.cfg.prefs["barLayout"];
        for side in ["left", "right"] {
            layout[side].as_array_mut().unwrap().retain(|v| v != src)
        }
        let side = ["left", "right"]
            .into_iter()
            .find(|k| {
                layout[k]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| Some(v.as_str().unwrap_or("")) == dest)
            })
            .unwrap_or(if x < 0.5 { "left" } else { "right" });
        let a = layout[side].as_array_mut().unwrap();
        let i = a.iter().position(|v| v.as_str() == dest).unwrap_or(a.len());
        a.insert(i, json!(src));
        if !snap {
            layout["positions"][src] = json!(x.clamp(0., 1.))
        }
        if src == "calendar" {
            self.cfg.prefs["centerClock"] = json!(false)
        }
        self.save()
    }

    pub fn command(&mut self, key: &str) {
        self.dirty = true;
        let (action, arg) = key.split_once(':').unwrap_or((key, ""));
        let i = arg.parse::<usize>().unwrap_or(0);
        match action {
            #[cfg(feature = "native-gpu")]
            "light-step" => {
                if let Some((id, v)) = arg.rsplit_once(':') {
                    if let Ok(value) = v.parse::<u8>() {
                        let arg = json!({"mode":"brightness","action":"set","id":id,"value":value});
                        if let Err(e) = self.web_hardware(&arg) {
                            self.status = e.to_string()
                        }
                    }
                }
            }
            "exit" => self.exit = true,
            "close" => self.dismiss(),
            "bar" => match arg {
                "desktop" => self.command("device:desktop"),
                "active" => self.show("catalog"),
                s => self.show(s),
            },
            "system" => self.device(key),
            #[cfg(windows)]
            "device" if arg == "awake" => {
                let on = self.devices["awake"] != true;
                match platform::keep_awake(on) {
                    Ok(()) => {
                        self.devices["awake"] = json!(on);
                        self.status = if on {
                            "屏幕常亮已开启"
                        } else {
                            "屏幕常亮已关闭"
                        }
                        .into()
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            "device" => self.device(arg),
            "item" => {
                let Some((pin, w)) = self.items.get(i) else {
                    return;
                };
                if self.cfg.on("clickMotion") && self.cfg.on("motion") {
                    self.clicked = Some((i, Instant::now()))
                }
                if i + 1 == self.items.len() {
                    self.show("settings")
                } else if self.cfg.on("calendar") && i + 2 == self.items.len() {
                    self.show("calendar")
                } else if w.len() > 1 {
                    self.show(&format!("windows:{i}"))
                } else if let Some(win) = w.first() {
                    platform::toggle(win.id, self.cfg.on("minimize"));
                    self.dismiss()
                } else {
                    let p = pin.clone();
                    self.sender.work(move || {
                        platform::launch(&p)?;
                        Ok(Event::Activity)
                    });
                    self.dismiss()
                }
            }
            "window" => {
                if let Ok(id) = arg.parse() {
                    platform::toggle(id, false);
                    self.dismiss()
                }
            }
            "remove" => {
                if i < self.cfg.pins.len() {
                    self.cfg.pins.remove(i);
                    self.save();
                    self.dismiss()
                }
            }
            "pin" => {
                if let Some(item) = self.items.get(i) {
                    self.add_paths(vec![item.0.path.clone()]);
                    self.dismiss()
                }
            }
            "choose" => {
                if let Some(item) = self.catalog.get(i) {
                    if self.cfg.pins.len() < 24
                        && !self.cfg.pins.iter().any(|p| p.key() == item.key())
                    {
                        self.cfg.pins.push(item.clone());
                        self.save()
                    }
                    self.dismiss()
                }
            }
            "folder" => {
                if let Some(p) = self.cfg.folder_paths.get(i) {
                    let p = Pin::from(p.clone());
                    self.sender.work(move || {
                        platform::launch(&p)?;
                        Ok(Event::Activity)
                    });
                    self.dismiss()
                }
            }
            "unfolder" => {
                if i < self.cfg.folder_paths.len() {
                    self.cfg.folder_paths.remove(i);
                    self.save()
                }
            }
            "addfolder" => self
                .sender
                .work(|| Ok(Event::Folders(platform::folders()?))),
            "flip" => {
                let val = !self.cfg.on(arg);
                if arg == "autoStart" {
                    if let Err(e) = platform::startup(val) {
                        self.status = e.to_string();
                        return;
                    }
                }
                if arg == "autoUpdates" {
                    self.check = val.then(|| Instant::now() + ms(1000))
                }
                self.cfg.prefs[arg] = json!(val);
                self.next_clock = Instant::now();
                self.save();
            }
            "set" => {
                if let Some((k, v)) = arg.split_once(':') {
                    self.cfg.prefs[k] = json!(v);
                    self.save()
                }
            }
            "step" => {
                if let Some((k, params)) = arg.split_once(':') {
                    let n: Vec<f32> = params.split(':').filter_map(|v| v.parse().ok()).collect();
                    if n.len() == 3 {
                        let v = (self.cfg.num(k) + n[0]).clamp(n[1], n[2]);
                        self.cfg.prefs[k] = if k == "zoom" {
                            json!((v * 10.).round() / 10.)
                        } else {
                            json!(v as i32)
                        };
                        self.save()
                    }
                }
            }
            "visible" => {
                let a = self.cfg.prefs["barLayout"]["hidden"]
                    .as_array_mut()
                    .unwrap();
                if a.contains(&json!(arg)) {
                    a.retain(|v| v != arg)
                } else {
                    a.push(json!(arg))
                }
                self.save()
            }
            "resetlayout" => {
                self.cfg.prefs["barLayout"] =
                    serde_json::from_str(include_str!("../../bar-layout.json")).unwrap();
                for (key, v) in serde_json::from_str::<HashMap<String, Value>>(include_str!(
                    "../../bar-style.json"
                ))
                .unwrap()
                {
                    self.cfg.prefs[key] = v
                }
                self.save()
            }
            "reseticons" => {
                self.cfg.prefs["devicePack"] = json!("original");
                self.cfg.prefs["dockPack"] = json!("original");
                self.save()
            }
            "jump" => {
                self.show("jump");
                self.input = self.date.format("%Y-%m-%d").to_string()
            }
            "month" => self.month(arg.parse().unwrap_or(0)),
            "today" => {
                self.date = Local::now().date_naive();
                self.fetch()
            }
            "day" => {
                if let Some(date) = self.date.with_day(i as u32) {
                    self.date = date;
                    self.fetch()
                }
            }
            "selectcity" => {
                if let Some(city) = self.cities.get(i) {
                    self.cfg.prefs["weatherCity"] = city.clone();
                    self.save();
                    self.panel = "calendar".into();
                    self.fetch()
                }
            }
            "submit" => match self.panel.as_str() {
                "city" => {
                    let q = self.input.trim().to_owned();
                    if !q.is_empty() {
                        self.sender.work(move || service::cities(&q))
                    }
                }
                "path" => {
                    if Path::new(&self.input).exists() {
                        self.add_paths(vec![self.input.clone()]);
                        self.dismiss()
                    }
                }
                "password" => {
                    let secret = std::mem::take(&mut self.input);
                    self.device(&format!("connect:{}\n{secret}", self.network));
                    self.dismiss()
                }
                "jump" => {
                    self.panel = "calendar".into();
                    if let Ok(d) = NaiveDate::parse_from_str(&self.input, "%Y-%m-%d") {
                        self.date = d;
                        self.fetch()
                    }
                }
                _ => {}
            },
            "network" => {
                self.network = arg.to_string();
                self.show("password")
            }
            "check" => self.check(true),
            "download" => {
                if let Some(v) = self.version.clone() {
                    if self.cancel.is_none() {
                        let cancel = Arc::new(AtomicBool::new(false));
                        self.cancel = Some(cancel.clone());
                        let tx = self.sender.clone();
                        std::thread::spawn(move || {
                            tx.send(match update::prepare(&v, &tx, &cancel) {
                                Ok(stage) => Event::Ready(stage),
                                Err(e) => Event::Failed(e.to_string()),
                            })
                        });
                    }
                }
            }
            "cancel" => {
                if let Some(c) = &self.cancel {
                    c.store(true, Ordering::Relaxed)
                }
            }
            "next" => self.key("Right"),
            "prev" => self.key("Left"),
            "menu" | "controls" | "settings" | "layout" | "icons" | "clock" | "style"
            | "updates" | "battery" | "brightness" | "volume" | "wifi" | "bluetooth"
            | "calendar" | "media" | "folders" | "city" | "week" | "path" | "catalog" => {
                self.show(action)
            }
            _ => {}
        }
    }
    pub fn frames(&self) -> Vec<Scene> {
        let m = self.monitor();
        let a = m.rect.scale(1. / m.scale);
        let mut frames = vec![];
        let p = &self.cfg;
        let light = p.text("theme") == "pearl";
        let ink = if light { INK } else { WHITE };
        let bg = |key: &str| {
            ((p.num(key) * 2.55).round() as u32) << 24
                | match p.text("theme") {
                    "pearl" => 0xedf5ff,
                    "ink" => 0x181921,
                    _ => 0x243e5b,
                }
        };
        let side = p.text("position") != "bottom";
        let n = self.items.len() as f32;
        let margin = p.num("size") * (p.num("zoom") - 1.) + 16.;
        let len = if side { a.h - 42. } else { a.w };
        let step = (p.num("size") + p.num("gap")).min(((len - margin * 2. - 38.) / n).max(14.));
        let size = p.num("size").min(
            step - if NATIVE {
                (step * 0.17).clamp(4., 10.)
            } else {
                3.
            },
        );
        let span = n * step + 38.;
        let thick = size + 26.;
        let width = span + margin * 2.;
        let depth = if self.hidden {
            3.
        } else {
            thick + margin * 1.5 + 8.
        };
        let left = p.text("position") == "left";
        let area = if side {
            rect(
                if left { a.x } else { a.x + a.w - depth },
                a.y + (a.h - width) / 2.,
                depth,
                width,
            )
        } else {
            rect(a.x + (a.w - width) / 2., a.y + a.h - depth, width, depth)
        };
        let mut dock = Scene::new(Kind::Dock, area, m.scale);
        let edge = if left { 8. } else { depth - thick - 8. };
        let pos = |along: f32, across: f32, w: f32, h: f32| {
            if side {
                rect(across, along, h, w)
            } else {
                rect(along, across, w, h)
            }
        };
        if self.hidden {
            dock.block(rect(0., 0., area.w, area.h), 0., 0x01000000);
            dock.hit(rect(0., 0., area.w, area.h), "edge")
        } else {
            let slab = pos(margin, edge, span, thick);
            dock.glass(slab, 26., bg("dockOpacity"));
            dock.hit(slab, "");
            let total_zoom: f32 = self.zoom.iter().sum();
            let mut expanded = 0.;
            for (i, (pin, wins)) in self.items.iter().enumerate() {
                let anchor = margin + 19. + (i as f32 + 0.5) * step;
                // Integrate the animated widths so neighbours part and settle together.
                let extra = size * (p.num("zoom") - 1.);
                let spread = extra * (expanded + 0.5 * self.zoom[i] - total_zoom * 0.5);
                expanded += self.zoom[i];
                let axis = anchor + spread;
                let z = size + self.zoom[i] * extra;
                let mut shift = (z - size) * 0.5;
                if let Some((j, t)) = self.clicked {
                    if j == i && p.on("bounce") {
                        let phase = (t.elapsed().as_secs_f32() / 0.395).min(1.);
                        let points = [
                            (0., 0.),
                            (0.31, 0.32),
                            (0.57, 0.),
                            (0.72, 0.09),
                            (0.87, 0.),
                            (0.93, 0.02),
                            (1., 0.),
                        ];
                        if let Some(pair) = points.windows(2).find(|v| v[1].0 >= phase) {
                            let x = (phase - pair[0].0) / (pair[1].0 - pair[0].0);
                            shift += size * (pair[0].1 + (pair[1].1 - pair[0].1) * x * (2. - x));
                        }
                    }
                }
                let mid = edge + thick / 2. + if left { shift } else { -shift };
                let r = pos(axis - z / 2., mid - z / 2., z, z);
                #[cfg(feature = "native-gpu")]
                if self.zoom[i] > 0.14 {
                    let t = self.zoom[i];
                    let diameter = z * (1. + 0.19 * t);
                    let lens = pos(
                        axis - diameter / 2.,
                        mid - diameter / 2.,
                        diameter,
                        diameter,
                    );
                    dock.block(
                        rect(lens.x, lens.y + 2., lens.w, lens.h),
                        diameter / 2.,
                        0x243f577b,
                    );
                    dock.ops.push(paint::Op::Glass(
                        lens.scale(m.scale),
                        diameter * 0.5 * m.scale,
                        crate::glass::HOVER,
                    ));
                    let gleam = diameter * 0.18;
                    dock.block(
                        rect(
                            lens.x + diameter * (0.27 + 0.12 * t),
                            lens.y + diameter * 0.048,
                            gleam,
                            1.8,
                        ),
                        1.,
                        0xafffffff,
                    );
                }
                let special =
                    i + 1 == self.items.len() || (p.on("calendar") && i + 2 == self.items.len());
                let pack = p.text("dockPack");
                let calendar_tile =
                    NATIVE && pack == "original" && special && i + 1 != self.items.len();
                if (special || pack != "original") && !calendar_tile {
                    dock.glass(
                        r,
                        z * 0.25,
                        match pack {
                            "mono" => 0xff373f46,
                            "night" => 0xff141e30,
                            "porcelain" => WHITE,
                            _ if i + 1 == self.items.len() => BLUE,
                            _ if special => 0xffe1485d,
                            _ => 0xff3b87dc,
                        },
                    )
                }
                let color = if pack == "porcelain" { BLUE } else { WHITE };
                if i + 1 == self.items.len() {
                    dock.icon(r.inset(z * 0.15), "original/Settings2".into(), color)
                } else if special {
                    if calendar_tile {
                        dock.block(r.inset(0.6), z * 0.24, WHITE);
                        dock.block(rect(r.x, r.y, r.w, z * 0.32), z * 0.14, 0xfffa5262);
                        dock.block(rect(r.x, r.y + z * 0.16, r.w, z * 0.16), 0., 0xfffa5262);
                        dock.text(
                            rect(r.x, r.y + z * 0.29, z, z * 0.68),
                            Local::now().format("%d").to_string(),
                            z * 0.48,
                            INK,
                        );
                    } else {
                        dock.text(r, Local::now().format("%d").to_string(), z * 0.47, color)
                    }
                } else {
                    dock.icon(
                        r.inset(if pack == "original" { 0. } else { z * 0.12 }),
                        format!(
                            "{}:{}",
                            if pack == "original" { "file" } else { "brand" },
                            pin.path
                        ),
                        color,
                    )
                }
                if !wins.is_empty() {
                    dock.block(
                        pos(
                            axis - 2.5,
                            if left { edge + 3. } else { edge + thick - 8. },
                            5.,
                            5.,
                        ),
                        2.5,
                        ink,
                    )
                }
                let slot_width = step + z - size;
                let reach = (shift + (z - size) * 0.5).max(0.);
                dock.hit(
                    pos(
                        axis - slot_width / 2.,
                        if left { edge } else { edge - reach },
                        slot_width,
                        thick + reach,
                    ),
                    format!("item:{i}"),
                );
                if self.hover == Some(i) && self.panel.is_empty() {
                    let thumb = p.on("preview") && !wins.is_empty() && self.preview.is_none();
                    let (pw, ph) = if thumb {
                        (244., 174.)
                    } else {
                        (
                            (pin.name.chars().count() as f32 * 14. + 30.).clamp(68., 220.),
                            32.,
                        )
                    };
                    let r = if side {
                        rect(
                            if left {
                                area.x + mid + z / 2. + 4.
                            } else {
                                area.x + mid - z / 2. - pw - 4.
                            },
                            (area.y + axis - ph / 2.).clamp(a.y, a.y + a.h - ph),
                            pw,
                            ph,
                        )
                    } else {
                        rect(
                            (area.x + axis - pw / 2.).clamp(a.x, a.x + a.w - pw),
                            area.y + mid - z / 2. - ph - 4.,
                            pw,
                            ph,
                        )
                    };
                    let mut tip = Scene::new(Kind::Preview, r, m.scale);
                    tip.glass(rect(0., 0., pw, ph), 12., 0xf027374c);
                    if thumb {
                        let win = &wins[self.page % wins.len()];
                        tip.thumb = Some(win.id);
                        tip.text(rect(32., 0., pw - 64., 32.), &win.title, 13., WHITE);
                        tip.hit(rect(0., 32., pw, ph - 32.), format!("window:{}", win.id));
                        if wins.len() > 1 {
                            tip.button(rect(4., 3., 26., 26.), "‹", "prev", false);
                            tip.button(rect(pw - 30., 3., 26., 26.), "›", "next", false)
                        }
                    } else {
                        tip.text(rect(4., 0., pw - 8., ph), &pin.name, 13., WHITE)
                    }
                    frames.push(tip)
                }
            }
        }
        frames.push(dock);
        if p.on("top") {
            let tuck = self.panel.is_empty()
                && (self.full || self.overlap && self.reveal.is_none_or(|t| t > Instant::now()));
            let h = if tuck { 2. } else { 39. };
            let mut bar = Scene::new(Kind::Bar, rect(a.x, a.y, a.w, h), m.scale);
            if tuck {
                bar.block(rect(0., 0., a.w, h), 0., 0x01000000)
            } else {
                let tint = match p.text("theme") {
                    "pearl" => 0xf4f8ff,
                    "ink" => 0x10121b,
                    _ => 0x19324c,
                };
                bar.glass(
                    rect(0., 0., a.w, 34.),
                    12.,
                    (bg("barOpacity") & 0xff000000) | tint,
                );
            }
            bar.hit(rect(0., 0., a.w, h), "");
            if !tuck {
                self.bar(&mut bar, a.w, ink)
            }
            frames.push(bar)
        }
        if !self.panel.is_empty() {
            let panel = self.panel_scene(a, m.scale);
            #[cfg(feature = "native-gpu")]
            let panel = {
                let mut scene = panel;
                if let Some((r, x, y)) = self
                    .light
                    .filter(|(r, _, _)| scene.hits.iter().any(|(v, _)| v == r))
                {
                    let t = scene.scale;
                    let inset = r.inset(1.5 * t);
                    scene.ops.push(paint::Op::Box(
                        inset,
                        12. * t,
                        if self.drag.is_some() {
                            0x263e7de8
                        } else {
                            0x26ffffff
                        },
                    ));
                    let w = (r.w * 0.38).min(52. * t);
                    let dx = (x - w / 2.).clamp(r.x + w / 2., r.x + r.w - w * 1.5);
                    let edge = if y < r.y + r.h / 2. {
                        r.y
                    } else {
                        r.y + r.h - 2. * t
                    };
                    scene
                        .ops
                        .push(paint::Op::Box(rect(dx, edge, w, 2. * t), t, 0xe6ffffff));
                }
                scene
            };
            frames.push(panel)
        }
        frames
    }

    fn bar(&self, s: &mut Scene, width: f32, color: u32) {
        let p = &self.cfg;
        let layout = &p.prefs["barLayout"];
        let size = p.num("barIconSize");
        let gap = p.num("barGap");
        let mut taken: Vec<(f32, f32)> = vec![];
        for side in ["right", "left"] {
            let mut keys = layout[side].as_array().unwrap().clone();
            let right = side == "right";
            if right {
                keys.reverse()
            }
            let mut edge = if right { width - 16. } else { 16. };
            for v in keys {
                if layout["hidden"].as_array().unwrap().contains(&v) {
                    continue;
                }
                let Some(key) = v.as_str() else { continue };
                let icon = match key {
                    "menu" => "Orbit",
                    "desktop" => "Monitor",
                    "folders" => "Laptop",
                    "settings" => "Settings2",
                    "brightness" => "Sun",
                    "volume" => {
                        if self.devices["muted"] == true {
                            "VolumeX"
                        } else {
                            "Volume2"
                        }
                    }
                    "bluetooth" => "Bluetooth",
                    "wifi" => "Wifi",
                    "battery" => "Battery",
                    "controls" => "SlidersHorizontal",
                    "media" => "AudioLines",
                    _ => "",
                };
                let label = match key {
                    "active" => self
                        .windows
                        .iter()
                        .find(|w| w.active)
                        .map(|w| Pin::from(w.path.clone()).name)
                        .unwrap_or("桌面".into()),
                    "calendar" => p.clock(Local::now().naive_local()),
                    "media" => self.media["title"].as_str().unwrap_or("暂无播放").into(),
                    "volume" | "brightness" | "battery" if p.on(&format!("{key}Percent")) => self
                        .devices[key]
                        .as_i64()
                        .map(|v| format!("{v}%"))
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let iw = if icon.is_empty() { 0. } else { size };
                let tw = if label.is_empty() {
                    0.
                } else {
                    (label
                        .chars()
                        .map(|c| if c.is_ascii() { 8. } else { 14. })
                        .sum::<f32>()
                        + 9.)
                        .min(200.)
                };
                let extra = if key == "media" { 84. } else { 0. };
                let w = iw + tw + extra;
                let centered = key == "calendar" && p.on("centerClock");
                let mut x = if centered {
                    (width - w) / 2.
                } else if right {
                    edge - w
                } else {
                    edge
                };
                if !centered && !p.on("barDragSnap") {
                    if let Some(n) = layout["positions"][key].as_f64() {
                        x = (n as f32 * width - w / 2.).clamp(0., (width - w).max(0.))
                    }
                }
                for _ in 0..taken.len() {
                    if let Some((a, b)) = taken.iter().find(|(a, b)| x + w > *a && x < *b) {
                        x = if right { a - w - gap } else { b + gap }
                    } else {
                        break;
                    }
                }
                if x < 0. || x + w > width {
                    continue;
                }
                taken.push((x, x + w));
                if !centered {
                    edge = if right { x - gap } else { x + w + gap }
                }
                if iw > 0. {
                    s.icon(
                        rect(x, (39. - size) / 2., size, size),
                        format!("{}/{icon}", p.text("devicePack")),
                        color,
                    )
                }
                if tw > 0. {
                    s.text(rect(x + iw, 0., tw, 39.), label, 13., color)
                }
                s.hit(rect(x - gap / 2., 0., w + gap, 39.), format!("bar:{key}"));
                if key == "media" {
                    for (i, (label, op)) in [
                        ("◀", "previous"),
                        (
                            if self.media["playing"] == true {
                                "Ⅱ"
                            } else {
                                "▶"
                            },
                            "play",
                        ),
                        ("▶|", "next"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let r = rect(x + iw + tw + i as f32 * 28., 0., 28., 39.);
                        s.text(r, label, 12., color);
                        s.hit(r, format!("device:{op}"));
                    }
                }
            }
        }
    }
    #[cfg(feature = "native-gpu")]
    fn native_controls(&self, s: &mut Scene) {
        let icon = |k: &str| format!("{}/{k}", self.cfg.text("devicePack"));
        s.text(rect(17., 12., 105., 34.), "控制中心", 19., INK);
        s.button(rect(201., 13., 94., 32.), "电池与电源", "battery", false);
        s.button(rect(306., 13., 34., 32.), "⚙", "settings", false);
        s.button(rect(350., 13., 34., 32.), "×", "close", false);
        for (i, (name, id, action, detail, symbol)) in [
            ("Wi-Fi", "wifi", "device:radio-wifi", "wifi", "Wifi"),
            (
                "蓝牙",
                "bluetooth",
                "device:radio-bt",
                "bluetooth",
                "Bluetooth",
            ),
            (
                "移动热点",
                "hotspot",
                "device:hotspot",
                "system:hotspot",
                "Wifi",
            ),
            ("屏幕常亮", "awake", "device:awake", "", "Sun"),
        ]
        .iter()
        .enumerate()
        {
            let x = 17. + (i % 2) as f32 * 189.;
            let y = 58. + (i / 2) as f32 * 79.;
            let state = if *id == "hotspot" {
                self.devices[*id]["enabled"].as_bool()
            } else {
                self.devices[*id].as_bool()
            };
            let on = state == Some(true);
            let bg = rect(x, y, 179., 69.);
            s.block(bg, 19., if on { 0xffdeedff } else { 0xd6ffffff });
            s.hit(bg, *action);
            s.block(
                rect(x + 10., y + 16., 37., 37.),
                18.5,
                if on { BLUE } else { 0xffe7edf5 },
            );
            s.icon(
                rect(x + 18., y + 24., 21., 21.),
                icon(symbol),
                if on { WHITE } else { 0xff48627e },
            );
            s.text(rect(x + 48., y + 12., 91., 23.), *name, 14., INK);
            s.text(
                rect(x + 48., y + 35., 91., 20.),
                match state {
                    Some(true) => "已开启",
                    Some(false) => "已关闭",
                    None => "查看状态",
                },
                12.,
                0xff5e7086,
            );
            if !detail.is_empty() {
                s.button(rect(x + 143., y + 19., 28., 31.), "›", *detail, false)
            }
        }
        for (i, (name, id, symbol)) in [
            ("显示器亮度", "brightness", "Sun"),
            ("声音输出", "volume", "Volume2"),
        ]
        .iter()
        .enumerate()
        {
            let y = 219. + i as f32 * 87.;
            s.block(rect(17., y, 368., 78.), 18., 0xcaffffff);
            s.icon(rect(31., y + 9., 19., 19.), icon(symbol), INK);
            s.text(rect(53., y + 6., 94., 26.), *name, 14., INK);
            let value = self.devices[*id].as_f64().unwrap_or(0.).clamp(0., 100.) as f32;
            s.text(
                rect(286., y + 7., 75., 25.),
                format!("{}%  ›", value as u32),
                13.,
                INK,
            );
            s.hit(rect(17., y, 368., 35.), *id);
            let r = rect(39., y + 44., 320., 12.);
            s.block(r, 6., 0xffc4d3e8);
            let x = r.x + r.w * value / 100.;
            s.block(rect(r.x, r.y, x - r.x, r.h), 6., BLUE);
            let knob = rect(x - 14., y + 36., 28., 28.);
            s.block(rect(knob.x, knob.y + 2., 28., 28.), 14., 0x27394c6a);
            s.ops.push(paint::Op::Glass(
                knob.scale(s.scale),
                14. * s.scale,
                0xfffbfcff,
            ));
            s.hit(rect(r.x, r.y - 10., r.w, 32.), format!("slider:{id}"))
        }
        for (i, (label, cmd)) in [
            ("静音", "mute"),
            ("截图", "screenshot"),
            ("计算器", "calculator"),
            ("桌面", "desktop"),
        ]
        .iter()
        .enumerate()
        {
            s.button(
                rect(17. + i as f32 * 94., 401., 86., 42.),
                *label,
                format!("device:{cmd}"),
                false,
            )
        }
        s.text(rect(10., 446., 382., 28.), &self.status, 12., INK)
    }
    fn panel_scene(&self, a: Rect, scale: f32) -> Scene {
        let p = &self.cfg;
        let key = self.panel.as_str();
        #[cfg(feature = "native-gpu")]
        if key == "brightness" {
            return self.brightness_panel(a, scale);
        }
        let settings = PAGES.iter().any(|(k, _)| *k == key);
        let width = if settings { 570. } else { 402. };
        let height: f32 = if settings {
            if NATIVE {
                match key {
                    "settings" => 518.,
                    "style" | "clock" => 287.,
                    "icons" => 330.,
                    "layout" => 518.,
                    "updates" => 252.,
                    _ => 568.,
                }
            } else {
                568.
            }
        } else {
            match key {
                "menu" if NATIVE => 237.,
                "menu" => 244.,
                "media" => 260.,
                v if v.starts_with("context:") => 146.,
                _ => 490.,
            }
        };
        let x = if settings {
            a.x + (a.w - width) / 2.
        } else {
            (self.anchor - width / 2.).clamp(a.x + 6., (a.x + a.w - width - 6.).max(a.x + 6.))
        };
        let y = if settings {
            a.y + (a.h - height) / 2.
        } else if key.contains(':') {
            a.y + a.h - height - 120.
        } else {
            a.y + 45.
        };
        let mut s = Scene::new(Kind::Panel, rect(x, y, width, height), scale);
        s.glass(
            rect(0., 0., width, height),
            24.,
            if NATIVE { 0xd4edf4ff } else { 0xf5e1ebf7 },
        );
        let title = match key {
            "controls" => "控制中心",
            "battery" => "电源管理",
            "volume" => "音频输出",
            "brightness" => "显示器亮度",
            "wifi" => "Wi-Fi",
            "bluetooth" => "蓝牙",
            "calendar" => "日历与天气",
            "jump" => "日期   YYYY-MM-DD",
            "folders" => "常用文件夹",
            "catalog" => "固定应用",
            "media" => "正在播放",
            "city" => "选择城市",
            "week" => "未来 7 天",
            "password" => "输入网络密码",
            "path" => "输入应用或文件夹路径",
            _ if settings => "Luma Dock    ·    偏好设置",
            _ => "Luma Dock",
        };
        #[cfg(feature = "native-gpu")]
        if key == "controls" {
            self.native_controls(&mut s);
            return s;
        }
        if NATIVE && settings {
            s.icon(rect(21., 15., 20., 20.), "original/Settings2".into(), BLUE);
            s.text(rect(46., 9., 188., 32.), "Luma Dock  ·  偏好设置", 15., INK);
            s.block(rect(13., 47., width - 26., 38.), 17., 0x2491a5c6);
        } else {
            s.text(rect(36., 8., width - 72., 32.), title, 16., INK);
        }
        s.button(rect(width - 40., 10., 26., 26.), "×", "close", false);
        if !settings && key != "menu" {
            s.button(
                rect(14., 10., 26., 26.),
                "‹",
                if matches!(key, "city" | "week") {
                    "calendar"
                } else {
                    "controls"
                },
                false,
            )
        }
        let mut y = 50.;
        if settings {
            for (i, (k, t)) in PAGES.iter().enumerate() {
                s.button(rect(15. + i as f32 * 91., y, 85., 32.), *t, *k, *k == key)
            }
            y += 44.;
        }
        let mut row = |s: &mut Scene, entries: Vec<(String, String, bool)>| {
            #[cfg(feature = "native-gpu")]
            if settings && entries.len() == 3 && entries[0].1.starts_with("step:") {
                s.block(rect(16., y, 538., 33.), 12., 0x90ffffff);
                s.text(rect(25., y, 156., 33.), &entries[1].0, 13., INK);
                for (index, x) in [(0, 459.), (2, 505.)] {
                    s.button(
                        rect(x, y + 2., 40., 28.),
                        &entries[index].0,
                        &entries[index].1,
                        false,
                    );
                }
                y += 39.;
                return;
            }
            let w = (width - 26.) / entries.len() as f32;
            for (i, (label, action, selected)) in entries.into_iter().enumerate() {
                s.button(
                    rect(16. + i as f32 * w, y, w - 6., 32.),
                    label,
                    action,
                    selected,
                )
            }
            y += 39.;
        };
        macro_rules! buttons{($(($title:expr,$key:expr)),+)=>{row(&mut s,vec![$((String::from($title),String::from($key),false)),+])}}
        macro_rules! switches{($(($title:expr,$key:expr)),+)=>{row(&mut s,vec![$((String::from($title),format!("flip:{}",$key),p.on($key))),+])}}
        macro_rules! choice {
            ($k:expr,$list:expr) => {
                row(
                    &mut s,
                    $list
                        .iter()
                        .map(|(v, t)| {
                            (
                                String::from(*t),
                                format!("set:{}:{}", $k, v),
                                *v == p.text($k),
                            )
                        })
                        .collect(),
                )
            };
        }
        macro_rules! step {
            ($t:expr,$k:expr,$d:expr,$l:expr,$h:expr) => {
                buttons!(
                    ("−", format!("step:{}:-{}:{}:{}", $k, $d, $l, $h)),
                    (format!("{}  {:.1}", $t, p.num($k)), ""),
                    ("+", format!("step:{}:{}:{}:{}", $k, $d, $l, $h))
                )
            };
        }
        match key {
            "menu" => {
                buttons!(("偏好设置", "settings"), ("控制中心", "controls"));
                buttons!(("常用文件夹", "folders"), ("添加快捷方式", "catalog"));
                buttons!(("版本更新", "updates"));
                buttons!(("退出 Luma Dock", "exit"));
            }
            "settings" => {
                choice!(
                    "position",
                    [("left", "左侧"), ("bottom", "底部"), ("right", "右侧")]
                );
                switches!(
                    ("自动隐藏", "hide"),
                    ("显示顶部栏", "top"),
                    ("开机启动", "autoStart")
                );
                switches!(
                    ("显示运行应用", "showRunning"),
                    ("窗口预览", "preview"),
                    ("显示日历", "calendar")
                );
                switches!(("最小化窗口", "minimize"), ("音量提示音", "volumeFeedback"));
                step!("图标大小", "size", 2, 28, 92);
                step!("悬停放大", "zoom", 0.1, 1, 2.5);
                step!("图标间距", "gap", 2, 2, 32);
                choice!(
                    "folderShortcut",
                    [
                        ("Ctrl+Alt+E", "Ctrl+Alt+E"),
                        ("Ctrl+Alt+F", "Ctrl+Alt+F"),
                        ("Ctrl+Shift+F12", "Ctrl+Shift+F12"),
                        ("off", "关闭快捷键")
                    ]
                );
                row(
                    &mut s,
                    std::iter::once((
                        "主显示器".into(),
                        "set:display:primary".into(),
                        p.text("display") == "primary",
                    ))
                    .chain(self.monitors.iter().enumerate().map(|(i, m)| {
                        (
                            format!("显示器 {}", i + 1),
                            format!("set:display:{}", m.id),
                            p.text("display") == m.id,
                        )
                    }))
                    .collect(),
                );
                buttons!(("添加快捷方式", "catalog"), ("常用文件夹", "folders"));
            }
            "style" => {
                choice!(
                    "theme",
                    [("ocean", "海洋"), ("pearl", "珍珠"), ("ink", "墨色")]
                );
                step!("Dock 不透明度", "dockOpacity", 2, 0, 100);
                step!("顶部栏不透明度", "barOpacity", 2, 0, 100);
                switches!(
                    ("开启动画", "motion"),
                    ("启动回弹", "bounce"),
                    ("点击回弹", "clickMotion")
                );
            }
            "layout" => {
                switches!(("拖动吸附", "barDragSnap"), ("时间居中", "centerClock"));
                step!("图标大小", "barIconSize", 1, 12, 26);
                step!("间距", "barGap", 1, 4, 32);
                switches!(
                    ("音量百分比", "volumePercent"),
                    ("亮度百分比", "brightnessPercent"),
                    ("电量百分比", "batteryPercent")
                );
                for keys in [
                    ("menu", "菜单"),
                    ("active", "当前应用"),
                    ("desktop", "桌面"),
                    ("folders", "文件夹"),
                    ("settings", "偏好设置"),
                    ("volume", "音量"),
                    ("brightness", "亮度"),
                    ("battery", "电池"),
                    ("wifi", "Wi-Fi"),
                    ("bluetooth", "蓝牙"),
                    ("controls", "控制中心"),
                    ("media", "简易播放器"),
                    ("calendar", "日期时间"),
                ]
                .chunks(3)
                {
                    row(
                        &mut s,
                        keys.iter()
                            .map(|(k, t)| {
                                (
                                    t.to_string(),
                                    format!("visible:{k}"),
                                    !p.prefs["barLayout"]["hidden"]
                                        .as_array()
                                        .unwrap()
                                        .contains(&json!(k)),
                                )
                            })
                            .collect(),
                    )
                }
                buttons!(("恢复默认布局", "resetlayout"));
            }
            "clock" => {
                choice!(
                    "dateFormat",
                    [
                        ("short", "短日期"),
                        ("long", "长日期"),
                        ("iso", "ISO"),
                        ("slash", "年月日"),
                        ("md", "月日"),
                        ("none", "关闭")
                    ]
                );
                choice!("timeFormat", [("12", "12 小时制"), ("24", "24 小时制")]);
                switches!(
                    ("显示星期", "showWeekday"),
                    ("显示秒", "showSeconds"),
                    ("时间居中", "centerClock")
                );
                buttons!((p.clock(Local::now().naive_local()), ""));
            }
            "icons" => {
                choice!(
                    "devicePack",
                    [
                        ("original", "经典线条"),
                        ("tabler", "Tabler"),
                        ("solid", "实心"),
                        ("duotone", "双色"),
                        ("fluent", "Fluent")
                    ]
                );
                choice!(
                    "dockPack",
                    [
                        ("original", "应用原图"),
                        ("aurora", "流光渐变"),
                        ("porcelain", "白瓷彩印"),
                        ("night", "暗夜霓虹"),
                        ("mono", "墨色圆章")
                    ]
                );
                buttons!(("恢复原图标", "reseticons"));
                for (i, k) in ["Sun", "Volume2", "Wifi", "Bluetooth", "Battery"]
                    .iter()
                    .enumerate()
                {
                    s.icon(
                        rect(75. + i as f32 * 94., 244., 42., 42.),
                        format!("{}/{k}", p.text("devicePack")),
                        BLUE,
                    )
                }
            }
            "updates" => {
                switches!(("自动检查正式版本", "autoUpdates"));
                buttons!(
                    (format!("当前版本  v{VERSION}"), ""),
                    (
                        if self.checking {
                            "正在检查…"
                        } else {
                            "检查更新"
                        },
                        "check"
                    )
                );
                if let Some(v) = &self.version {
                    if self.cancel.is_some() {
                        buttons!(("取消下载", "cancel"))
                    } else {
                        buttons!((format!("下载并更新到 v{}", v.version), "download"))
                    }
                }
            }
            "calendar" => {
                use chinese_lunisolar_calendar::{LunisolarDate, SolarDate};
                let date = self.date;
                buttons!(
                    ("‹", "month:-1"),
                    (date.format("%Y 年 %m 月").to_string(), "jump"),
                    ("›", "month:1")
                );
                let start = date.with_day(1).unwrap().weekday().num_days_from_monday();
                for (i, v) in ["一", "二", "三", "四", "五", "六", "日"]
                    .iter()
                    .enumerate()
                {
                    s.text(rect(18. + 52. * i as f32, 90., 49., 25.), *v, 12., INK)
                }
                for d in 1..=31 {
                    if let Some(day) = date.with_day(d) {
                        let pos = start + d - 1;
                        s.button(
                            rect(
                                18. + 52. * (pos % 7) as f32,
                                118. + 31. * (pos / 7) as f32,
                                49.,
                                28.,
                            ),
                            d.to_string(),
                            format!("day:{d}"),
                            day == date,
                        )
                    }
                }
                s.button(rect(328., 309., 55., 28.), "今天", "today", false);
                let lunar =
                    SolarDate::from_ymd(date.year() as _, date.month() as _, date.day() as _)
                        .ok()
                        .and_then(|d| LunisolarDate::from_solar_date(d).ok())
                        .map(|v| format!("{v:#}"))
                        .unwrap_or_default();
                s.text(
                    rect(12., 310., 308., 31.),
                    format!("农历  {lunar}"),
                    13.,
                    INK,
                );
                s.button(
                    rect(16., 350., 180., 34.),
                    p.prefs["weatherCity"]["name"]
                        .as_str()
                        .unwrap_or("选择城市"),
                    "city",
                    true,
                );
                s.button(rect(204., 350., 180., 34.), "未来 7 天", "week", false);
                s.text(
                    rect(8., 395., 385., 34.),
                    service::reading(&self.weather, &date.to_string()),
                    14.,
                    INK,
                );
            }
            "week" => {
                if let Some(day) = self.weather["today"]
                    .as_str()
                    .and_then(|d| d.parse::<NaiveDate>().ok())
                {
                    for i in 0..7 {
                        let d = (day + chrono::Days::new(i)).to_string();
                        buttons!((
                            format!("{d}    {}", service::reading(&self.weather, &d)),
                            ""
                        ))
                    }
                }
            }
            "city" | "path" | "password" | "catalog" | "jump" => {
                let value = if key == "password" {
                    "•".repeat(self.input.chars().count())
                } else if self.input.is_empty() {
                    "输入文字…".into()
                } else {
                    self.input.clone()
                };
                buttons!(
                    (value, ""),
                    (
                        if key == "catalog" {
                            "按路径添加"
                        } else {
                            "确认"
                        },
                        if key == "catalog" { "path" } else { "submit" }
                    )
                );
                if key == "catalog" {
                    for (i, pin) in self
                        .catalog
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v.name.to_lowercase().contains(&self.input.to_lowercase()))
                        .skip(self.scroll)
                        .take(9)
                    {
                        buttons!((&pin.name, format!("choose:{i}")))
                    }
                } else if key == "city" {
                    for (i, city) in self.cities.iter().enumerate() {
                        buttons!((
                            format!(
                                "{}  {}",
                                city["name"].as_str().unwrap_or(""),
                                city["region"].as_str().unwrap_or("")
                            ),
                            format!("selectcity:{i}")
                        ))
                    }
                }
            }
            "folders" => {
                buttons!(("＋ 添加文件夹", "addfolder"));
                for (i, v) in self
                    .cfg
                    .folder_paths
                    .iter()
                    .enumerate()
                    .skip(self.scroll)
                    .take(9)
                {
                    buttons!(
                        (format!("{}   {}", i + 1, v), format!("folder:{i}")),
                        ("移除", format!("unfolder:{i}"))
                    )
                }
            }
            "controls" => {
                buttons!(("Wi-Fi", "wifi"), ("蓝牙", "bluetooth"));
                buttons!(
                    ("切换 Wi-Fi", "device:radio-wifi"),
                    ("切换蓝牙", "device:radio-bt")
                );
                buttons!(("移动热点", "device:hotspot"), ("屏幕常亮", "device:awake"));
                buttons!(("显示器亮度", "brightness"), ("音频设备", "volume"));
                buttons!(("电源模式", "battery"), ("媒体", "media"));
                buttons!(
                    ("静音", "device:mute"),
                    ("截图", "device:screenshot"),
                    ("计算器", "device:calculator"),
                    ("桌面", "device:desktop")
                );
                for (i, (k, title)) in [("volume", "音量"), ("brightness", "亮度")]
                    .iter()
                    .enumerate()
                {
                    let y = 310. + i as f32 * 66.;
                    let v = self.devices[k].as_u64().unwrap_or_default();
                    s.text(rect(14., y, 370., 23.), format!("{title}   {v}%"), 13., INK);
                    let r = rect(24., y + 25., 354., 19.);
                    s.block(r, 9., WHITE);
                    s.block(rect(r.x, r.y, r.w * v as f32 / 100., r.h), 9., BLUE);
                    s.hit(r, format!("slider:{k}"))
                }
            }
            "media" => {
                if self.artwork.is_some() {
                    s.artwork = self.artwork.clone();
                    s.icon(rect(18., 50., 64., 64.), "cover".to_owned(), WHITE)
                }
                s.text(
                    rect(86., 48., 300., 29.),
                    self.media["title"].as_str().unwrap_or("暂无播放"),
                    15.,
                    INK,
                );
                s.text(
                    rect(86., 77., 300., 29.),
                    format!(
                        "{}   {}",
                        self.media["artist"].as_str().unwrap_or(""),
                        self.media["album"].as_str().unwrap_or("")
                    ),
                    12.,
                    INK,
                );

                for (i, (label, op)) in [
                    ("上一首", "previous"),
                    ("播放 / 暂停", "play"),
                    ("下一首", "next"),
                ]
                .into_iter()
                .enumerate()
                {
                    s.button(
                        rect(16. + i as f32 * 125., 124., 117., 32.),
                        label,
                        format!("device:{op}"),
                        false,
                    )
                }
                if let Some(duration) = self.media["duration"].as_f64().filter(|v| *v > 0.) {
                    let elapsed = if self.media["playing"] == true {
                        self.media_time.elapsed().as_secs_f64()
                    } else {
                        0.
                    };
                    let pos = self
                        .seek
                        .map(|pc| duration * pc as f64 / 100.)
                        .unwrap_or(self.media["position"].as_f64().unwrap_or(0.) + elapsed);
                    s.text(
                        rect(16., 196., 370., 25.),
                        format!(
                            "{:02}:{:02}  /  {:02}:{:02}",
                            pos as u64 / 60,
                            pos as u64 % 60,
                            duration as u64 / 60,
                            duration as u64 % 60
                        ),
                        12.,
                        INK,
                    );
                    let r = rect(20., 177., 360., 18.);
                    s.block(r, 8., WHITE);
                    s.block(
                        rect(r.x, r.y, (pos / duration).clamp(0., 1.) as f32 * r.w, r.h),
                        8.,
                        BLUE,
                    );
                    s.hit(r, "slider:media")
                }
            }
            "wifi" | "bluetooth" | "brightness" | "volume" | "battery" => {
                buttons!(
                    ("刷新", format!("device:{key}")),
                    ("系统设置", format!("system:{key}"))
                );
                if key == "battery" {
                    buttons!(
                        ("节能", "device:power:power-saver"),
                        ("平衡", "device:power:balanced"),
                        ("性能", "device:power:performance")
                    )
                }
                if key == "battery" {
                    if let (Some(n), Some(id)) = (
                        self.devices["threshold"].as_u64(),
                        self.devices["schemeId"].as_str(),
                    ) {
                        buttons!(
                            (
                                "−",
                                format!("device:threshold:{id}:{}", n.saturating_sub(1))
                            ),
                            (format!("节电阈值 {n}%"), ""),
                            ("+", format!("device:threshold:{id}:{}", (n + 1).min(100)))
                        );
                    }
                }
                if key == "volume" {
                    buttons!(
                        ("静音", "device:mute"),
                        ("−", "device:volume:-2"),
                        ("+", "device:volume:2")
                    )
                }
                if key == "brightness" {
                    buttons!(("−", "device:brightness:-2"), ("+", "device:brightness:2"))
                }
                if let Some(items) = self.devices[format!("{key}List")].as_array() {
                    for item in items.iter().skip(self.scroll).take(8) {
                        buttons!((
                            item[0].as_str().unwrap_or(""),
                            item[1].as_str().unwrap_or("")
                        ))
                    }
                }
            }
            _ => {
                if let Some(i) = index(key, "context:") {
                    if i < self.cfg.pins.len() {
                        buttons!(("取消固定", format!("remove:{i}")))
                    } else {
                        buttons!(("固定应用", format!("pin:{i}")))
                    }
                } else if let Some((_, ws)) = index(key, "windows:").and_then(|i| self.items.get(i))
                {
                    for w in ws.iter().skip(self.scroll).take(10) {
                        buttons!((&w.title, format!("window:{}", w.id)))
                    }
                }
            }
        }
        s.text(
            rect(12., height - 35., width - 24., 28.),
            &self.status,
            12.,
            INK,
        );
        s
    }
}
fn index(key: &str, prefix: &str) -> Option<usize> {
    key.strip_prefix(prefix)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> App {
        let mut c = Config::default();
        c.pins = vec![Pin::from("example".into())];
        c.prefs["autoUpdates"] = json!(false);
        let (tx, _) = mpsc::channel();
        let mut a = App::new(
            c,
            PathBuf::new(),
            Sender {
                tx,
                wake: Arc::new(|| {}),
            },
            vec![Monitor {
                id: "primary".into(),
                rect: rect(-1920., 0., 1920., 1080.),
                scale: 1.5,
            }],
        );
        a.sync(&mut []);
        a
    }
    #[test]
    fn panel_click_preserves_monitor_anchor() {
        let mut app = state();
        app.anchor = -512.;
        let mut panel = Scene::new(Kind::Panel, rect(-900., 60., 372., 438.), 1.5);
        panel.hit(rect(10., 10., 30., 30.), "");
        for button in [1, 2] {
            app.pointer(Kind::Panel, &panel, 30., 30., button);
        }
        assert_eq!(app.anchor, -512.);
    }
    #[test]
    fn dock_fits_on_scaled_display() {
        let mut a = state();
        for side in ["left", "right", "bottom"] {
            a.cfg.prefs["position"] = json!(side);
            for scene in a.frames() {
                assert!(
                    scene.area.x >= -1920.
                        && scene.area.x + scene.area.w <= 0.1
                        && scene.area.y >= 0.
                        && scene.area.y + scene.area.h <= 1080.1
                );
                if scene.kind == Kind::Dock {
                    assert_eq!(
                        scene
                            .hits
                            .iter()
                            .filter(|(_, cmd)| cmd.starts_with("item:"))
                            .count(),
                        3
                    );
                }
            }
        }
    }
    #[test]
    fn hiding_and_hover_expiry() {
        let mut a = state();
        a.cfg.prefs["hide"] = json!(true);
        let t = Instant::now();
        a.left_at = t;
        a.hover = Some(0);
        a.leave = Some(t + ms(110));
        a.tick(t + ms(120));
        assert!(a.hover.is_none());
        assert!(!a.hidden);
        a.tick(t + ms(651));
        assert!(a.hidden);
        a.inside = true;
        a.tick(t + ms(660));
        assert!(!a.hidden);
    }
    #[cfg(feature = "native-gpu")]
    #[test]
    fn expanded_icon_stays_clickable_above_the_slab() {
        let mut app = state();
        for side in ["left", "bottom", "right"] {
            app.cfg.prefs["position"] = json!(side);
            let base = app
                .frames()
                .into_iter()
                .find(|s| s.kind == Kind::Dock)
                .unwrap();
            let r = base.hits.iter().find(|(_, k)| k == "item:0").unwrap().0;
            app.pointer(Kind::Dock, &base, r.x + r.w * 0.5, r.y + r.h * 0.5, 0);
            app.tick(Instant::now());
            assert!(app.frames().iter().any(|s| s.kind == Kind::Dock
                && s.ops
                    .iter()
                    .any(|op| matches!(op, paint::Op::Glass(_, _, crate::glass::HOVER)))));
            app.zoom[0] = 1.;
            let dock = app
                .frames()
                .into_iter()
                .find(|s| s.kind == Kind::Dock)
                .unwrap();
            let icon = dock
                .ops
                .iter()
                .find_map(|op| match op {
                    paint::Op::Image(r, key, _) if key.starts_with("file:") => Some(r),
                    _ => None,
                })
                .unwrap();
            let slot = dock.hits.iter().find(|(_, key)| key == "item:0").unwrap().0;
            assert!(slot.contains(icon.x + 1., icon.y + 1.));
            assert!(slot.contains(icon.x + icon.w - 1., icon.y + icon.h - 1.));
        }
    }
    #[cfg(feature = "native-gpu")]
    #[test]
    fn display_cards_follow_monitor_count_and_drag_without_writing() {
        let mut app = state();
        app.panel = "brightness".into();
        app.devices = json!({"brightnessList":[["显示器 1   80%     − 2%","device:display:0-0:-2"],["显示器 1   80%     ＋ 2%","device:display:0-0:2"]]});
        let desktop = rect(0., 0., 1920., 1080.);
        let panel = app.panel_scene(desktop, 1.5);
        assert_eq!(panel.area.h, 236. * 1.5);
        let (r, _) = panel
            .hits
            .iter()
            .find(|(_, key)| key == "display-slider:0-0")
            .unwrap();
        app.pointer(Kind::Panel, &panel, r.x + r.w * 0.25, r.y + 1., 1);
        assert_eq!(app.seek, Some(25));
        assert!(!app.busy);
        app.dismiss();
        app.panel = "brightness".into();
        app.devices["brightnessList"]
            .as_array_mut()
            .unwrap()
            .push(json!(["显示器 2   30%     − 2%", "device:display:1-0:-2"]));
        let two = app.panel_scene(desktop, 1.);
        assert_eq!(two.area.h, 348.);
        assert!(two.hits.iter().any(|(_, k)| k == "light-step:1-0:32"));
    }
    #[test]
    fn grouping_and_panel_geometry() {
        let mut a = state();
        let mut windows = [
            Window {
                id: 1,
                path: "example".into(),
                ..Default::default()
            },
            Window {
                id: 2,
                path: "example".into(),
                ..Default::default()
            },
        ];
        a.sync(&mut windows);
        assert_eq!(a.items[0].1.len(), 2);
        for key in [
            "settings",
            "clock",
            "layout",
            "style",
            "icons",
            "updates",
            "calendar",
            "controls",
            "volume",
            "brightness",
            "media",
            "wifi",
            "bluetooth",
            "week",
            "folders",
            "menu",
        ] {
            a.panel = key.into();
            let s = a.panel_scene(rect(0., 0., 1920., 1080.), 1.);
            for (r, cmd) in s.hits {
                assert!(
                    r.x >= 0. && r.y >= 0. && r.x + r.w <= s.area.w && r.y + r.h <= s.area.h,
                    "{key} {cmd} {r:?}"
                );
            }
        }
    }
}
