use super::*;

impl App {
    pub fn icon_pixels(&self) -> u32 {
        let zoom = if self.cfg.on("motion") {
            self.cfg.num("zoom").max(1.)
        } else {
            1.
        };
        let pixels = (self.cfg.num("size") * self.monitor().scale * zoom * 1.1).ceil() as u32;
        pixels.clamp(64, 512).next_power_of_two()
    }

    // All layout calculations match the original renderer's CSS pixel coordinates.
    pub fn web_geometry(&self) -> Value {
        let m = self.monitor();
        let mut a = m.rect.scale(1. / m.scale);
        if self.cfg.on("top") {
            a.y += 39.;
            a.h -= 39.
        }
        let side = self.cfg.text("position") != "bottom";
        let length = if side { a.h } else { a.w };
        let n = self.items.len().max(1) as f32;
        let margin = (self.cfg.num("size") * (self.cfg.num("zoom") - 1.) * 0.8).ceil() + 14.;
        let step = (self.cfg.num("size") + self.cfg.num("gap"))
            .min(((length - 38. - 2. * margin) / n).floor());
        let size = self.cfg.num("size").min((step - 4.).max(12.));
        let span = n * step + 38.;
        let thick = size + 26.;
        let depth = thick + 208.;
        let length = length.min(span + 2. * margin);
        let (w, h) = if side {
            (depth, length)
        } else {
            (length, depth)
        };
        let x = if side {
            if self.cfg.text("position") == "left" {
                a.x
            } else {
                a.x + a.w - w
            }
        } else {
            a.x + ((a.w - w) / 2.).round()
        };
        let y = if side {
            a.y + ((a.h - h) / 2.).round()
        } else {
            a.y + a.h - h
        };
        let edge = if self.hidden { 3. } else { thick + 8. };
        json!({"x":x,"y":y,"w":w,"h":h,"step":step,"size":size,"span":span,"thick":thick,"edge":edge,"depth":depth,"side":side})
    }
    pub fn web_frames(&self) -> Vec<Scene> {
        let m = self.monitor();
        let a = m.rect.scale(1. / m.scale);
        let g = self.web_geometry();
        let n = |k: &str| g[k].as_f64().unwrap() as f32;
        let area = rect(n("x"), n("y"), n("w"), n("h"));
        let side = g["side"] == true;
        let mut dock = Scene::new(Kind::Dock, area, m.scale);
        let edge = if self.web_hover {
            n("depth")
        } else {
            n("edge")
        };
        let span = if self.web_hover {
            if side {
                area.h
            } else {
                area.w
            }
        } else {
            n("span") + 4.
        };
        dock.hit(
            if side {
                rect(
                    if self.cfg.text("position") == "left" {
                        0.
                    } else {
                        area.w - edge
                    },
                    (area.h - span) / 2.,
                    edge,
                    span,
                )
            } else {
                rect((area.w - span) / 2., area.h - edge, span, edge)
            },
            "shelf",
        );
        let mut frames = vec![dock];
        let top = if self.cfg.on("top") {
            let tuck = self.panel.is_empty()
                && (self.full || self.overlap && self.reveal.is_none_or(|t| t > Instant::now()));
            let mut bar = Scene::new(
                Kind::Bar,
                rect(a.x, if tuck { a.y - 37. } else { a.y }, a.w, 39.),
                m.scale,
            );
            bar.hit(
                rect(
                    0.,
                    if tuck { 37. } else { 0. },
                    a.w,
                    if tuck { 2. } else { 39. },
                ),
                "finder",
            );
            frames.push(bar);
            39.
        } else {
            0.
        };
        if self.panel.is_empty() {
            return frames;
        }
        let panel = if self.panel == "settings" {
            let width = 640f32.min(a.w);
            let height = 730f32.min(a.h - 50.);
            rect(
                a.x + (a.w - width) * 0.5,
                a.y + (a.h - height) * 0.5,
                width,
                height,
            )
        } else {
            let rows = self.cfg.folder_paths.len();
            let height = match self.panel.as_str() {
                "folders" if rows > 0 => 85. + rows.div_ceil(2).min(6) as f32 * 31.,
                "folders" => 94.,
                "controls" => {
                    if self.devices["error"].is_string()
                        || self.devices["hotspot"]["error"].is_string()
                    {
                        494.
                    } else {
                        464.
                    }
                }
                "calendar" => 484.,
                "wifi" | "bluetooth" => 524.,
                "volume" => 512.,
                "brightness" => {
                    let count = self.web_state("quick")["hardware"]["brightness"]["items"]
                        .as_array()
                        .map(Vec::len)
                        .filter(|&n| n > 0)
                        .unwrap_or(2);
                    (102. + count as f32 * 112.).clamp(208., 560.)
                }
                "media" if self.media["title"].is_string() => {
                    263. + if self.media["album"].as_str().is_some_and(|v| !v.is_empty()) {
                        23.
                    } else {
                        0.
                    } + if self.media["duration"].as_f64().unwrap_or_default() > 0. {
                        45.
                    } else {
                        0.
                    }
                }
                "media" => 132.,
                "battery" => {
                    let state = self.web_state("quick");
                    let b = &state["hardware"]["battery"];
                    454. + if b["ac"] != true && b["minutes"].as_i64().unwrap_or_default() > 0 {
                        40.
                    } else {
                        0.
                    } + if !b["profile"].is_string() || b["saver"] == true {
                        28.
                    } else {
                        0.
                    } + if b["error"].is_string() { 44. } else { 0. }
                }
                _ => 464.,
            };
            let h = height.min(a.h - top - 40.);
            let w = a.w.min(match self.panel.as_str() {
                "controls" => 396.,
                "folders" if rows > 1 => 368.,
                "folders" => 268.,
                _ => 372.,
            });
            let mut x = self.anchor - w / 2.;
            let mut y = a.y + if top > 0. { top } else { 8. };
            if self.calendar_from_dock {
                if side {
                    x = if self.cfg.text("position") == "left" {
                        a.x + n("thick") + 8.
                    } else {
                        a.x + a.w - n("thick") - w - 8.
                    };
                    y = area.y + (area.h - h) / 2.
                } else {
                    y = a.y + a.h - n("thick") - h - 8.
                }
            }
            rect(
                x.clamp(a.x, (a.x + a.w - w).max(a.x)).round(),
                y.clamp(a.y + top, (a.y + a.h - h).max(a.y + top)).round(),
                w,
                h,
            )
        };
        let mut scene = Scene::new(Kind::Panel, panel, m.scale);
        scene.hit(rect(0., 0., panel.w, panel.h), "panel");
        frames.push(scene);
        frames
    }
    pub fn web_enter(&mut self, kind: Kind, inside: bool) {
        match kind {
            Kind::Dock => {
                self.inside = inside;
                if !inside {
                    self.left_at = Instant::now();
                    self.web_hover = false
                }
            }
            Kind::Bar if self.overlap => {
                self.reveal = inside.then(|| Instant::now() + ms(400));
            }
            _ => return,
        }
        self.dirty = true
    }
    fn popup(&mut self, host: &mut platform::Host, item: Option<usize>) -> Result<()> {
        let mut actions = Vec::new();
        if let Some(i) = item {
            let (pin, wins) = &self.items[i];
            for w in wins {
                actions.push((
                    w.title.chars().take(65).collect(),
                    format!("window:{}", w.id),
                ));
            }
            actions.push((format!("打开 {}", pin.name), format!("launch:{i}")));
            if i < self.cfg.pins.len() {
                actions.push(("从 Dock 移除".into(), format!("remove:{i}")))
            } else {
                actions.push(("固定到 Dock".into(), format!("pin:{i}")))
            }
            actions.push(("添加应用…".into(), "add".into()));
            actions.push(("设置…".into(), "settings".into()));
        } else {
            actions.push(("Luma Dock 设置…".into(), "settings".into()));
            actions.push((
                self.version
                    .as_ref()
                    .map(|r| format!("更新至 v{}…", r.version))
                    .unwrap_or_else(|| "检查更新…".into()),
                "updates".into(),
            ));
            actions.push(("添加应用或快捷方式…".into(), "add".into()));
            for (name, key) in [("自动隐藏", "hide"), ("显示顶部栏", "top")] {
                actions.push((
                    format!("{}{}", if self.cfg.on(key) { "✓  " } else { "" }, name),
                    format!("flip:{key}"),
                ));
            }
            actions.push(("退出 Luma Dock".into(), "exit".into()));
        }
        host.web_menu(&actions)
    }
    pub fn web_command(&mut self, host: &mut platform::Host, cmd: &str) -> Result<()> {
        #[cfg(windows)]
        if matches!(cmd, "settings" | "updates") && self.panel == "settings" {
            host.focus_settings();
            if cmd == "updates" {
                self.check(true)
            }
            return Ok(());
        }
        match cmd {
            "menu" => self.popup(host, None)?,
            "settings" => {
                self.dismiss();
                self.panel = "settings".into()
            }
            "updates" => {
                self.dismiss();
                self.panel = "settings".into();
                self.check(true)
            }
            "folders" => self.web_quick(
                "folders",
                self.monitor().rect.w / self.monitor().scale / 2.,
                false,
                false,
            ),
            "add" => self
                .sender
                .work(|| Ok(Event::Picked(platform::pick_apps()?))),
            _ if cmd.starts_with("launch:") => {
                if let Some(p) = index(cmd, "launch:")
                    .and_then(|i| self.items.get(i))
                    .map(|it| it.0.clone())
                {
                    self.sender.work(move || {
                        platform::launch(&p)?;
                        Ok(Event::Activity)
                    })
                }
            }
            _ => self.command(cmd),
        }
        Ok(())
    }
    pub fn web_action(
        &mut self,
        host: &mut platform::Host,
        view: &str,
        seq: u64,
        cmd: &str,
        arg: Value,
    ) -> Result<Option<Value>> {
        let text = arg.as_str().unwrap_or_default();
        let i = self.items.iter().position(|p| p.0.path == text);
        let g = self.web_geometry();
        let n = |k: &str| g[k].as_f64().unwrap() as f32;
        let center = |i: usize| {
            (if g["side"] == true { n("h") } else { n("w") } - n("span")) / 2.
                + 19.
                + (i as f32 + 0.5) * n("step")
        };
        match cmd {
            "graphics" => {
                #[cfg(windows)]
                if matches!(view, "settings" | "quick") {
                    host.panel_loaded(view)?;
                    self.dirty = true;
                }

                audit::graphics_ready(view)?;
                let enabled = arg["webgl2"] == true;
                if !enabled {
                    self.notification = Some(
                        "WebGL 2 初始化失败，玻璃效果不可用。请检查显卡驱动及硬件加速。".into(),
                    )
                }
                if let Some(folder) = std::env::var_os("LUMA_RENDER_CHECK") {
                    if matches!(view, "dock" | "finder" | "quick" | "settings") {
                        fs::write(
                            PathBuf::from(folder).join(view),
                            if enabled { "WebGL2" } else { "CSS fallback" },
                        )?;
                    }
                }
            }
            "dock-started" => {}
            "hover" if view == "dock" => {
                self.web_hover = arg == true;
                self.dirty = true;
            }
            "preview" if view == "dock" && self.cfg.on("preview") => {
                if let Some(id) = arg["hwnd"]
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|id| self.windows.iter().any(|w| w.id == *id))
                {
                    let r = |i: usize| arg["rect"][i].as_f64().unwrap_or_default() as f32;
                    return Ok(Some(json!(host.web_preview(
                        Some(id),
                        rect(r(0), r(1), r(2), r(3)).scale(self.monitor().scale)
                    ))));
                }
                return Ok(Some(json!(false)));
            }
            "unpreview" if view == "dock" => {
                host.web_preview(None, Rect::default());
            }
            "open" if view == "dock" => {
                if let Some(i) = i {
                    let wins = &self.items[i].1;
                    if wins.len() > 1 {
                        self.popup(host, Some(i))?
                    } else if let Some(win) = wins.first() {
                        let id = win.id;
                        let minimize = self.cfg.on("minimize");
                        #[cfg(windows)]
                        {
                            let axis = center(i);
                            let (x, y) = if g["side"] == true {
                                (
                                    if self.cfg.text("position") == "left" {
                                        8. + n("thick") / 2.
                                    } else {
                                        n("w") - 8. - n("thick") / 2.
                                    },
                                    axis,
                                )
                            } else {
                                (axis, n("h") - 8. - n("thick") / 2.)
                            };
                            let scale = self.monitor().scale;
                            let tx = ((n("x") + x) * scale).round() as i32;
                            let ty = ((n("y") + y) * scale).round() as i32;
                            std::thread::spawn(move || {
                                if !minimize || !crate::motion::minimize(id, tx, ty) {
                                    platform::toggle(id, minimize)
                                }
                            });
                        }
                        #[cfg(not(windows))]
                        platform::toggle(id, minimize);
                    } else {
                        self.web_command(host, &format!("launch:{i}"))?
                    }
                }
            }
            "menu" if view == "dock" => self.popup(host, i)?,
            "add" if view == "settings" => self.web_command(host, "add")?,
            "drop" if view == "dock" => {
                if let Some(files) = arg.as_array() {
                    self.add_paths(
                        files
                            .iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect(),
                    )
                }
            }
            "toggle" if view == "dock" => {
                if let Ok(id) = text.parse::<u64>() {
                    if self.windows.iter().any(|w| w.id == id) {
                        platform::toggle(id, false)
                    }
                }
            }
            "settings-link" if view == "finder" => {
                if matches!(text, "menu" | "controls" | "folders" | "settings") {
                    self.web_command(host, "settings")?
                } else if matches!(
                    text,
                    "volume"
                        | "brightness"
                        | "wifi"
                        | "bluetooth"
                        | "battery"
                        | "calendar"
                        | "desktop"
                        | "media"
                ) {
                    self.device(&format!("system:{text}"))
                }
            }
            "system" if view == "finder" || view == "dock" => match text {
                "settings" | "menu" => self.web_command(host, text)?,
                "desktop" => self.device("desktop"),
                "calendar" => {
                    let x = if g["side"] == true {
                        n("x") + n("w") / 2.
                    } else {
                        n("x") + center(self.items.len().saturating_sub(2))
                    };
                    self.web_quick(
                        "calendar",
                        x - self.monitor().rect.x / self.monitor().scale,
                        false,
                        true,
                    )
                }
                _ => return Ok(Some(json!(false))),
            },
            _ => return self.web_call(view, seq, cmd, arg),
        }
        Ok(Some(json!(true)))
    }
}
