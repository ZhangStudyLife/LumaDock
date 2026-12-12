use crate::*;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn inset(self, n: f32) -> Self {
        rect(self.x + n, self.y + n, self.w - 2. * n, self.h - 2. * n)
    }
    pub fn scale(self, s: f32) -> Self {
        rect(self.x * s, self.y * s, self.w * s, self.h * s)
    }
}
#[derive(PartialEq, Clone)]
pub enum Op {
    #[cfg(feature = "native-gpu")]
    Glass(Rect, f32, u32),
    Box(Rect, f32, u32),
    Text(Rect, String, f32, u32),
    Image(Rect, String, u32),
}
#[derive(PartialEq, Clone)]
pub struct Scene {
    pub kind: Kind,
    pub area: Rect,
    pub scale: f32,
    pub ops: Vec<Op>,
    pub hits: Vec<(Rect, String)>,
    pub thumb: Option<u64>,
    pub artwork: Option<Arc<Vec<u8>>>,
}
pub const WHITE: u32 = 0xfff7fbff;
pub const INK: u32 = 0xff142438;
pub const BLUE: u32 = 0xff2375ed;
impl Scene {
    pub fn new(kind: Kind, r: Rect, scale: f32) -> Self {
        Self {
            kind,
            area: r.scale(scale),
            scale,
            ops: vec![],
            hits: vec![],
            thumb: None,
            artwork: None,
        }
    }
    pub fn block(&mut self, r: Rect, radius: f32, color: u32) {
        self.ops
            .push(Op::Box(r.scale(self.scale), radius * self.scale, color))
    }
    pub fn text(&mut self, r: Rect, value: impl Into<String>, size: f32, color: u32) {
        self.ops.push(Op::Text(
            r.scale(self.scale),
            value.into(),
            size * self.scale,
            color,
        ))
    }
    pub fn icon(&mut self, r: Rect, name: String, color: u32) {
        self.ops.push(Op::Image(r.scale(self.scale), name, color))
    }
    pub fn hit(&mut self, r: Rect, action: impl Into<String>) {
        self.hits.push((r.scale(self.scale), action.into()))
    }
    pub fn glass(&mut self, r: Rect, rad: f32, color: u32) {
        if color >> 24 == 0 {
            return;
        }
        #[cfg(feature = "native-gpu")]
        if matches!(self.kind, Kind::Panel | Kind::Bar)
            || (self.kind == Kind::Dock && self.ops.is_empty() && r.w.max(r.h) > 100.)
        {
            self.ops
                .push(Op::Glass(r.scale(self.scale), rad * self.scale, color));
            if self.kind != Kind::Dock {
                return;
            }
        } else {
            self.block(r, rad, color);
        }
        #[cfg(not(feature = "native-gpu"))]
        self.block(r, rad, color);
        let h = (r.h * 0.45).min(32.);
        for i in 0..h as usize {
            let y = i as f32;
            let dy = (rad - y - 0.5).max(0.);
            let dx = rad - (rad * rad - dy * dy).max(0.).sqrt();
            let a = if i == 0 {
                110
            } else {
                (33. * (1. - y / h).powi(2)) as u32
            };
            self.block(
                rect(r.x + dx, r.y + y, r.w - 2. * dx, 1.),
                0.,
                (a << 24) | 0xffffff,
            )
        }
        self.block(
            rect(r.x + rad, r.y + r.h - 1., r.w - 2. * rad, 1.),
            0.,
            0x45ffffff,
        )
    }
    pub fn button(&mut self, r: Rect, label: impl Into<String>, key: impl Into<String>, on: bool) {
        let label = label.into();
        let key = key.into();
        #[cfg(feature = "native-gpu")]
        {
            if key.starts_with("flip:") && r.w >= 114. {
                self.block(r, 12., 0x96ffffff);
                let x = r.x + r.w - 45.;
                let y = r.y + (r.h - 20.) / 2.;
                self.block(
                    rect(x, y, 36., 20.),
                    10.,
                    if on { BLUE } else { 0xffb5c2d3 },
                );
                self.glass(
                    rect(x + if on { 17. } else { 1. }, y + 1., 18., 18.),
                    9.,
                    0xfffbfcff,
                );
                self.text(rect(r.x + 2., r.y, r.w - 50., r.h), label, 13., INK);
                self.hit(r, key);
                return;
            }
            let rad = (r.h * 0.42).min(14.);
            self.block(rect(r.x, r.y + 1.5, r.w, r.h), rad, 0x19304d82);
            self.block(r, rad, if on { 0xff2c7ce5 } else { 0xcfffffff });
            self.block(
                r.inset(1.),
                rad - 1.,
                if on { 0xff2c7ce5 } else { 0x8ceaf3ff },
            );
            self.block(
                rect(r.x + rad, r.y, r.w - 2. * rad, 1.),
                0.,
                if on { 0x56ffffff } else { 0xecffffff },
            );
            let glyph = match label.as_str() {
                "×" => "X",
                "‹" => "ChevronLeft",
                "›" => "ChevronRight",
                "⚙" => "Settings2",
                _ => "",
            };
            if !glyph.is_empty() {
                let size = r.h.min(r.w) * 0.56;
                self.icon(
                    rect(
                        r.x + (r.w - size) * 0.5,
                        r.y + (r.h - size) * 0.5,
                        size,
                        size,
                    ),
                    format!("original/{glyph}"),
                    if on { WHITE } else { INK },
                );
                self.hit(r, key);
                return;
            }
        }
        #[cfg(not(feature = "native-gpu"))]
        self.block(r, 10., if on { BLUE } else { 0xbaffffff });
        self.text(r.inset(3.), label, 13., if on { WHITE } else { INK });
        self.hit(r, key)
    }
}
#[derive(Default)]
pub struct Icons {
    map: HashMap<(String, u32, u32), Vec<u8>>,
    vectors: HashMap<String, String>,
}
impl Icons {
    pub fn size(key: &str, width: f32) -> u32 {
        // Keep a single texture across adjacent animation frames.
        if key == "cover" {
            return 64;
        }
        if key.starts_with("file:") || key.starts_with("brand:") {
            return match width as u32 {
                0..=64 => 64,
                65..=128 => 128,
                _ => 256,
            };
        }
        (width.round() as u32).clamp(1, 256)
    }
    fn vector(&self, key: &str, size: u32, color: u32) -> Option<Vec<u8>> {
        let name = key.split_once(':').map_or(key, |(_, v)| v);
        let file = Path::new(name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .replace([' ', '-', '_'], "");
        let alias = self
            .vectors
            .get(&format!("alias/{file}"))
            .map(|n| format!("brand/{n}"));
        let glyph = self
            .vectors
            .get(alias.as_deref().unwrap_or(key))
            .or_else(|| self.vectors.get("original/Monitor"))?;
        let view = if key.starts_with("solid/") || key.starts_with("duotone/") {
            256.
        } else {
            24.
        };
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{view}" height="{view}" viewBox="0 0 {view} {view}" color="#{:06x}">{glyph}</svg>"##,
            color & 0xffffff
        );
        let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).ok()?;
        let mut img = resvg::tiny_skia::Pixmap::new(size, size)?;
        let scale = size as f32 / view;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut img.as_mut(),
        );
        let mut bgra = img.take();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2)
        }
        Some(bgra)
    }
    pub fn pixels(&mut self, key: &str, size: u32, color: u32) -> Option<&[u8]> {
        let id = (key.to_owned(), size, color);
        if !self.map.contains_key(&id) {
            if self.vectors.is_empty() {
                self.vectors = serde_json::from_str(include_str!("../icons.json")).ok()?;
            }
            let data = key
                .strip_prefix("file:")
                .and_then(|path| platform::icon(path, size))
                .or_else(|| self.vector(key, size, color))?;
            if self.map.len() >= 96
                || self.map.values().map(Vec::len).sum::<usize>() + data.len() > 6 * 1024 * 1024
            {
                self.map.clear()
            }
            self.map.insert(id.clone(), data);
        }
        self.map.get(&id).map(Vec::as_slice)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rasterizes_all_packs() {
        let mut icons = Icons::default();
        for key in [
            "original/Volume2",
            "tabler/Sun",
            "solid/Bluetooth",
            "duotone/Wifi",
            "fluent/Battery",
            "brand:firefox.exe",
        ] {
            let data = icons.pixels(key, 32, WHITE).unwrap();
            assert_eq!(data.len(), 4096);
            assert!(data.iter().any(|v| *v != 0), "{key}");
        }
        assert_eq!(
            Icons::size("file:example.exe", 68.),
            Icons::size("file:example.exe", 98.)
        );
    }
}
