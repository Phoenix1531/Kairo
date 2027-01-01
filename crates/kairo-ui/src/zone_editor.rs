//! Window Zones' layout editor: a small picture of the screen. Click a zone
//! to split it (Shift for top and bottom halves), drag a line to move it,
//! drag from one zone to another to merge them. From the keyboard: arrows
//! choose a zone, S and Shift+S split it, Delete merges it with the next.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{cairo, gdk, glib};
use kairo_config::zones::{self, Divider, UNIT, Zone};

use crate::color_picker::rounded_rect;

/// Splits and lines land on whole percents.
const STEP: u32 = UNIT / 100;
/// How near a line the pointer grabs it, in pixels.
const GRAB: f64 = 7.0;
/// Space between drawn zones, in pixels.
const GAP: f64 = 6.0;

pub struct Editor {
    pub area: gtk::DrawingArea,
    zones: RefCell<Vec<Zone>>,
    /// Earlier layouts, for Undo.
    past: RefCell<Vec<Vec<Zone>>>,
    hover: Cell<Option<(f64, f64)>>,
    shift: Cell<bool>,
    /// The zone the keyboard acts on.
    chosen: Cell<usize>,
    drag: RefCell<Option<Drag>>,
    /// Called with the zones after every edit.
    changed: Box<dyn Fn(&[Zone])>,
}

enum Drag {
    /// A line being moved, with the layout from before.
    Line(Divider, Vec<Zone>),
    /// Zones being merged: where the drag began and where it is.
    Merge((f64, f64), (f64, f64)),
}

impl Editor {
    /// `ratio` is the screen's width over its height.
    pub fn new(ratio: f64, zones: Vec<Zone>, changed: impl Fn(&[Zone]) + 'static) -> Rc<Self> {
        let area = gtk::DrawingArea::builder()
            .focusable(true)
            .halign(gtk::Align::Center)
            .css_classes(["zone-editor"])
            .build();
        area.update_property(&[
            gtk::accessible::Property::Label("Zone layout"),
            gtk::accessible::Property::Description(
                "Arrow keys choose a zone. S splits it side by side, Shift+S top and bottom. Delete merges it with the next zone.",
            ),
        ]);
        let editor = Rc::new(Self {
            area: area.clone(),
            zones: RefCell::new(zones),
            past: RefCell::default(),
            hover: Cell::default(),
            shift: Cell::default(),
            chosen: Cell::default(),
            drag: RefCell::default(),
            changed: Box::new(changed),
        });
        editor.set_ratio(ratio);
        let weak = Rc::downgrade(&editor);
        area.set_draw_func(move |area, cr, w, h| {
            if let Some(e) = weak.upgrade() {
                e.draw(cr, f64::from(w), f64::from(h), area.has_visible_focus()).ok();
            }
        });
        area.connect_has_focus_notify(|area| area.queue_draw());
        editor.listen();
        editor
    }

    /// Shapes the picture like the monitor it stands for.
    pub fn set_ratio(&self, ratio: f64) {
        let width = (300.0 * ratio).min(520.0);
        self.area.set_content_width(width as i32);
        self.area.set_content_height((width / ratio) as i32);
    }

    /// Shows another layout; Undo starts over.
    pub fn show(&self, zones: Vec<Zone>) {
        *self.zones.borrow_mut() = zones;
        self.past.borrow_mut().clear();
        self.chosen.set(0);
        self.area.queue_draw();
    }

    pub fn undo(&self) {
        let Some(zones) = self.past.borrow_mut().pop() else { return };
        *self.zones.borrow_mut() = zones;
        self.chosen.set(0);
        self.area.queue_draw();
        (self.changed)(&self.zones.borrow());
    }

    /// Applies an edit that returns whether it did anything.
    fn edit(&self, change: impl FnOnce(&mut Vec<Zone>) -> bool) {
        let before = self.zones.borrow().clone();
        if change(&mut self.zones.borrow_mut()) {
            self.edited(before);
        }
    }

    fn edited(&self, before: Vec<Zone>) {
        self.past.borrow_mut().push(before);
        self.chosen.set(self.chosen.get().min(self.zones.borrow().len() - 1));
        self.area.queue_draw();
        (self.changed)(&self.zones.borrow());
    }

    /// A point in the picture, in zone units.
    fn units(&self, (x, y): (f64, f64)) -> (u32, u32) {
        let to = |v: f64, size: i32| {
            (v / f64::from(size.max(1)) * f64::from(UNIT)).clamp(0.0, f64::from(UNIT - 1)) as u32
        };
        (to(x, self.area.width()), to(y, self.area.height()))
    }

    fn zone_at(&self, at: (f64, f64)) -> Option<usize> {
        let (x, y) = self.units(at);
        self.zones.borrow().iter().position(|z| x >= z[0] && x < z[0] + z[2] && y >= z[1] && y < z[1] + z[3])
    }

    fn line_at(&self, at: (f64, f64)) -> Option<Divider> {
        let (x, y) = self.units(at);
        let (reach_x, _) = self.units((GRAB, 0.0));
        let (_, reach_y) = self.units((0.0, GRAB));
        zones::divider_at(&self.zones.borrow(), x, y, [reach_x, reach_y])
    }

    /// The zones a merge drag takes in.
    fn merging(&self, from: (f64, f64), to: (f64, f64)) -> Vec<usize> {
        let picked: Vec<usize> = [from, to].into_iter().filter_map(|at| self.zone_at(at)).collect();
        zones::merge_reach(&self.zones.borrow(), &picked).map(|(reach, _)| reach).unwrap_or_default()
    }

    fn listen(self: &Rc<Self>) {
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(self);
        motion.connect_motion(move |motion, x, y| {
            let Some(e) = weak.upgrade() else { return };
            e.hover.set(Some((x, y)));
            e.shift.set(motion.current_event_state().contains(gdk::ModifierType::SHIFT_MASK));
            if e.drag.borrow().is_none() {
                e.area.set_cursor_from_name(Some(match e.line_at((x, y)) {
                    Some(line) if line.vertical => "col-resize",
                    Some(_) => "row-resize",
                    None => "default",
                }));
            }
            e.area.queue_draw();
        });
        let weak = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            if let Some(e) = weak.upgrade() {
                e.hover.set(None);
                e.area.queue_draw();
            }
        });
        self.area.add_controller(motion);

        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, y| {
            let Some(e) = weak.upgrade() else { return };
            e.area.grab_focus();
            let drag = match e.line_at((x, y)) {
                Some(line) => Drag::Line(line, e.zones.borrow().clone()),
                None => Drag::Merge((x, y), (x, y)),
            };
            *e.drag.borrow_mut() = Some(drag);
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_update(move |gesture, dx, dy| {
            let (Some(e), Some((x, y))) = (weak.upgrade(), gesture.start_point()) else { return };
            let at = (x + dx, y + dy);
            let (ux, uy) = e.units(at);
            match e.drag.borrow_mut().as_mut() {
                Some(Drag::Line(line, _)) => {
                    let to = if line.vertical { ux } else { uy };
                    zones::move_divider(&mut e.zones.borrow_mut(), line, snap(to));
                }
                Some(Drag::Merge(_, to)) => *to = at,
                None => {}
            }
            e.area.queue_draw();
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(move |gesture, _, _| {
            let Some(e) = weak.upgrade() else { return };
            let shift = gesture.current_event_state().contains(gdk::ModifierType::SHIFT_MASK);
            match e.drag.take() {
                Some(Drag::Line(_, before)) if *e.zones.borrow() != before => e.edited(before),
                Some(Drag::Merge(from, to)) => {
                    let picked = e.merging(from, to);
                    if picked.len() > 1 {
                        e.edit(|z| zones::merge(z, &picked).is_some());
                    } else if let Some(i) = e.zone_at(from) {
                        let (x, y) = e.units(from);
                        e.edit(|z| zones::split(z, i, snap(if shift { y } else { x }), !shift));
                    }
                }
                _ => {}
            }
            e.area.queue_draw();
        });
        self.area.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(e) = weak.upgrade() else { return glib::Propagation::Proceed };
            e.key(key, state.contains(gdk::ModifierType::SHIFT_MASK))
        });
        // Shift turns the split line around while the pointer rests.
        let weak = Rc::downgrade(self);
        keys.connect_modifiers(move |_, state| {
            if let Some(e) = weak.upgrade() {
                e.shift.set(state.contains(gdk::ModifierType::SHIFT_MASK));
                e.area.queue_draw();
            }
            glib::Propagation::Proceed
        });
        self.area.add_controller(keys);
    }

    fn key(&self, key: gdk::Key, shift: bool) -> glib::Propagation {
        let (i, n) = (self.chosen.get(), self.zones.borrow().len());
        match key {
            gdk::Key::Right | gdk::Key::Down => self.chosen.set((i + 1) % n),
            gdk::Key::Left | gdk::Key::Up => self.chosen.set((i + n - 1) % n),
            gdk::Key::s | gdk::Key::S => self.edit(|z| {
                let axis = usize::from(shift);
                let middle = z[i][axis] + z[i][axis + 2] / 2;
                zones::split(z, i, snap(middle), !shift)
            }),
            gdk::Key::Delete | gdk::Key::BackSpace if n > 1 => {
                self.edit(|z| zones::merge(z, &[i, (i + 1) % n]).map(|at| self.chosen.set(at)).is_some());
            }
            _ => return glib::Propagation::Proceed,
        }
        self.area.queue_draw();
        glib::Propagation::Stop
    }

    fn draw(&self, cr: &cairo::Context, w: f64, h: f64, focused: bool) -> Result<(), cairo::Error> {
        let drag = self.drag.borrow();
        let merging = match &*drag {
            Some(Drag::Merge(from, to)) => self.merging(*from, *to),
            _ => Vec::new(),
        };
        let split = self.hover.get().filter(|_| drag.is_none()).filter(|at| self.line_at(*at).is_none());
        let under = split.and_then(|at| self.zone_at(at));
        let scale = |v: u32, size: f64| f64::from(v) / f64::from(UNIT) * size;
        cr.select_font_face("sans-serif", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(20.0);
        for (i, &[x, y, zw, zh]) in self.zones.borrow().iter().enumerate() {
            let (left, top) = (scale(x, w) + GAP / 2.0, scale(y, h) + GAP / 2.0);
            let (width, height) = (scale(zw, w) - GAP, scale(zh, h) - GAP);
            let lit = merging.len() > 1 && merging.contains(&i);
            rounded_rect(cr, left, top, width, height, 8f64.min(width / 2.0).min(height / 2.0));
            // Iris, over the page's Graphite.
            cr.set_source_rgba(0.655, 0.545, 0.98, if lit { 0.5 } else if under == Some(i) { 0.24 } else { 0.14 });
            cr.fill_preserve()?;
            let chosen = focused && i == self.chosen.get();
            cr.set_source_rgba(0.655, 0.545, 0.98, if chosen { 1.0 } else { 0.7 });
            cr.set_line_width(if chosen { 3.5 } else { 1.5 });
            cr.stroke()?;
            let number = (i + 1).to_string();
            let extents = cr.text_extents(&number)?;
            cr.set_source_rgba(0.85, 0.87, 0.91, 0.85);
            cr.move_to(left + (width - extents.width()) / 2.0 - extents.x_bearing(), top + (height - extents.height()) / 2.0 - extents.y_bearing());
            cr.show_text(&number)?;
            // Where a click would cut it.
            if let (Some((px, py)), true) = (split, under == Some(i)) {
                let (ux, uy) = self.units((px, py));
                let (from, to) = if self.shift.get() {
                    let at = scale(snap(uy), h);
                    ((left, at), (left + width, at))
                } else {
                    let at = scale(snap(ux), w);
                    ((at, top), (at, top + height))
                };
                cr.set_source_rgba(0.259, 0.78, 0.718, 1.0);
                cr.set_line_width(2.0);
                cr.set_dash(&[6.0, 4.0], 0.0);
                cr.move_to(from.0, from.1);
                cr.line_to(to.0, to.1);
                cr.stroke()?;
                cr.set_dash(&[], 0.0);
            }
        }
        Ok(())
    }
}

fn snap(units: u32) -> u32 {
    (units + STEP / 2) / STEP * STEP
}
