// The original UI has a reusable quick view and a separate settings document.
// Keep the controllers alive but stop presenting hidden windows.
use super::*;
use std::rc::Rc;
struct Panel {
    hwnd: HWND,
    slot: Rc<RefCell<Option<Rc<edge::View>>>>,
    loaded: bool,
    visible: bool,
    last: Option<Rect>,
}
impl Panel {
    unsafe fn prepare(
        engine: &edge::Engine,
        name: &'static str,
        area: Rect,
        scale: f32,
    ) -> Result<Self> {
        let hwnd = create_surface(Kind::Panel, name, area, scale)?;
        let slot = Rc::new(RefCell::new(None));
        if let Err(e) = engine.prepare(hwnd, name, Rc::downgrade(&slot)) {
            KINDS.with(|m| m.borrow_mut().remove(&(hwnd as usize)));
            DestroyWindow(hwnd);
            return Err(e);
        }
        Ok(Self {
            hwnd,
            slot,
            loaded: false,
            visible: false,
            last: None,
        })
    }
    fn view(&self) -> Option<Rc<edge::View>> {
        self.slot.borrow().clone()
    }
    unsafe fn hide(&mut self) -> Result<()> {
        if self.visible {
            self.visible = false;
            if let Some(view) = self.view() {
                view.set_panel_visible(0)?;
            }
            ShowWindow(self.hwnd, SW_HIDE);
        }
        Ok(())
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        KINDS.with(|m| m.borrow_mut().remove(&(self.hwnd as usize)));
        self.slot.borrow_mut().take();
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Default)]
pub(super) struct Panels {
    surfaces: HashMap<&'static str, Panel>,
    epoch: u64,
    mode: String,
}
impl Panels {
    pub(super) fn deliver(&self, name: &str, payload: &str) {
        if let Some(view) = self.surfaces.get(name).and_then(Panel::view) {
            view.deliver(payload)
        }
    }
    pub(super) fn close(&mut self) {
        self.surfaces.clear()
    }
    pub(super) fn loaded(&mut self, name: &str) -> Result<()> {
        if let Some(panel) = self.surfaces.get_mut(name) {
            panel.loaded = true;
            if !panel.visible {
                if let Some(view) = panel.view() {
                    unsafe {
                        view.set_panel_visible(0)?;
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn focus_settings(&self) {
        if let Some(panel) = self.surfaces.get("settings").filter(|p| p.visible) {
            unsafe {
                if IsIconic(panel.hwnd) != 0 {
                    ShowWindow(panel.hwnd, SW_RESTORE);
                }
                SetForegroundWindow(panel.hwnd);
            }
        }
    }
    pub(super) fn blurred(&self, epoch: u64) -> bool {
        let Some(p) = self.surfaces.get("quick") else {
            return false;
        };
        if !p.visible || self.epoch != epoch {
            return false;
        }
        unsafe {
            let foreground = GetForegroundWindow();
            foreground != p.hwnd && GetAncestor(foreground, GA_ROOTOWNER) != p.hwnd
        }
    }
    pub(super) unsafe fn present(
        &mut self,
        scene: Option<&Scene>,
        app: &App,
        engine: &edge::Engine,
    ) -> Result<()> {
        let m = app.monitor();
        if self.surfaces.is_empty() {
            for (name, w, h) in [("quick", 396., 464.), ("settings", 640., 730.)] {
                let width = (w * m.scale).min(m.rect.w);
                let height = (h * m.scale).min(m.rect.h - 50. * m.scale);
                let area = rect(
                    m.rect.x + (m.rect.w - width) / 2.,
                    m.rect.y + (m.rect.h - height) / 2.,
                    width,
                    height,
                );
                self.surfaces
                    .insert(name, Panel::prepare(engine, name, area, m.scale)?);
            }
        }
        let desired = scene.map(|_| {
            if app.panel == "settings" {
                "settings"
            } else {
                "quick"
            }
        });
        for (&name, panel) in self.surfaces.iter_mut() {
            if Some(name) != desired {
                panel.hide()?
            }
        }
        let (Some(name), Some(frame)) = (desired, scene) else {
            self.mode.clear();
            return Ok(());
        };
        let p = self.surfaces.get_mut(name).unwrap();
        // Navigation can finish after the user has already switched to another panel.
        // Only present the current selection after its first state has been consumed.
        if !p.loaded {
            return Ok(());
        }
        let Some(view) = p.view() else { return Ok(()) };
        let r = frame.area;
        if name == "quick" && p.last != Some(r) {
            SetWindowPos(
                p.hwnd,
                HWND_TOPMOST,
                r.x.round() as i32,
                r.y.round() as i32,
                r.w.round() as i32,
                r.h.round() as i32,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        } else if name == "settings"
            && p.last.is_some_and(|prev| prev != r)
            && IsZoomed(p.hwnd) == 0
        {
            SetWindowPos(
                p.hwnd,
                null_mut(),
                r.x.round() as i32,
                r.y.round() as i32,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        p.last = Some(r);
        if !p.visible || self.mode != app.panel {
            self.epoch += 1;
            self.mode.clone_from(&app.panel);
            // Clear the previous activation before a hide can enqueue WA_INACTIVE.
            view.set_panel_visible(self.epoch)?;
            if !p.visible {
                p.visible = true;
                ShowWindow(
                    p.hwnd,
                    if IsIconic(p.hwnd) != 0 {
                        SW_RESTORE
                    } else {
                        SW_SHOW
                    },
                );
                SetForegroundWindow(p.hwnd);
            }
        }
        Ok(())
    }
}
