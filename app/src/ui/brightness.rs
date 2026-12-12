use super::*;

impl App {
    pub(super) fn brightness_panel(&self, desktop: Rect, scale: f32) -> Scene {
        let data = web::hardware(&self.devices, "brightness");
        let displays = data["items"].as_array().map_or(&[][..], Vec::as_slice);
        let capacity = (((desktop.h - 176.) / 112.).floor() as usize).clamp(1, 4);
        let count = displays.len().max(1).min(capacity);
        let start = self.scroll.min(displays.len().saturating_sub(count));
        let height = 124. + 112. * count as f32;
        let width = 376.;
        let x = (self.anchor - width / 2.).clamp(
            desktop.x + 6.,
            (desktop.x + desktop.w - width - 6.).max(desktop.x + 6.),
        );
        let mut s = Scene::new(Kind::Panel, rect(x, desktop.y + 45., width, height), scale);
        s.glass(rect(0., 0., width, height), 25., 0xcbedf4ff);
        s.button(rect(16., 14., 32., 32.), "‹", "controls", false);
        s.text(rect(68., 12., 240., 36.), "显示器亮度", 17., INK);
        s.button(rect(328., 14., 32., 32.), "×", "close", false);
        let glyph = |k: &str| format!("{}/{k}", self.cfg.text("devicePack"));
        if displays.is_empty() {
            s.icon(rect(174., 78., 28., 28.), glyph("Monitor"), 0xff58708c);
            s.text(
                rect(22., 111., 332., 44.),
                if self.busy {
                    "正在读取显示器…"
                } else if self.status.is_empty() {
                    "未找到可调节亮度的显示器"
                } else {
                    &self.status
                },
                13.,
                INK,
            );
        }
        for (i, item) in displays.iter().skip(start).take(count).enumerate() {
            let y = 60. + i as f32 * 112.;
            let id = item["id"].as_str().unwrap_or_default();
            let slider = format!("display-slider:{id}");
            let active = self.drag.as_ref().is_some_and(|(key, _, _)| key == &slider);
            let v = self
                .seek
                .filter(|_| active)
                .map(i64::from)
                .or_else(|| item["value"].as_i64());
            let writable = item["writable"] != false && v.is_some();
            let pc = v.unwrap_or(0).clamp(0, 100);
            s.block(rect(15., y + 2., 346., 101.), 20., 0x21354b8c);
            s.block(rect(15., y, 346., 101.), 20., 0xdeffffff);
            s.block(rect(16., y + 1., 344., 99.), 19., 0x91eff6ff);
            s.block(rect(29., y + 12., 38., 38.), 14., 0xffd9eaff);
            s.icon(
                rect(37., y + 20., 22., 22.),
                glyph(if item["internal"] == true {
                    "Laptop"
                } else {
                    "Monitor"
                }),
                0xff1468dc,
            );
            let title = item["name"].as_str().unwrap_or("显示器");
            let title_width = (title.chars().count() as f32 * 15. + 9.).min(176.);
            s.text(rect(76., y + 8., title_width, 26.), title, 15., INK);
            let method = item["method"].as_str().unwrap_or_default();
            s.text(
                rect(76., y + 31., (method.len() as f32 * 7. + 8.).min(176.), 19.),
                method,
                11.,
                0xff526881,
            );
            s.text(
                rect(262., y + 11., 86., 37.),
                if writable {
                    format!("{pc}%")
                } else {
                    "只读".into()
                },
                19.,
                0xff1761cc,
            );
            let track = rect(76., y + 68., 224., 10.);
            s.block(track, 5., 0xffd6e1f0);
            if writable {
                let x = track.x + track.w * pc as f32 / 100.;
                if pc > 0 {
                    s.block(rect(track.x, track.y, x - track.x, 10.), 5., BLUE);
                    s.block(rect(track.x, track.y + 1., x - track.x, 4.), 2., 0x493edfff);
                }
                let r = if active { 16. } else { 13. };
                s.block(rect(x - r, y + 75. - r, 2. * r, 2. * r), r, 0x36476695);
                s.glass(rect(x - r, y + 73. - r, 2. * r, 2. * r), r, 0xfffbfcff);
                s.hit(rect(track.x, y + 53., track.w, 40.), slider);
                for (left, delta, label) in [(28., -2, "−"), (316., 2, "+")] {
                    s.button(
                        rect(left, y + 58., 32., 30.),
                        label,
                        format!("light-step:{id}:{}", (pc + delta).clamp(0, 100)),
                        false,
                    );
                }
            }
        }
        let y = height - 53.;
        s.button(rect(16., y, 110., 36.), "刷新", "device:brightness", false);
        s.icon(rect(28., y + 10., 16., 16.), glyph("RefreshCw"), BLUE);
        s.button(
            rect(200., y, 160., 36.),
            "系统设置",
            "system:brightness",
            false,
        );
        s.icon(rect(216., y + 9., 18., 18.), glyph("Settings2"), BLUE);
        if displays.len() > count {
            s.text(
                rect(128., y, 70., 36.),
                format!("{}/{}", start + 1, displays.len()),
                12.,
                INK,
            );
        }
        if !displays.is_empty() && !self.status.is_empty() {
            s.text(
                rect(14., height - 74., 348., 20.),
                &self.status,
                11.,
                0xff993d2a,
            );
        }
        s
    }
}
