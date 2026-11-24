//! What has been drawn on one monitor, with undo and redo. Independent of
//! GTK widgets so it can be tested; rendering is plain cairo, so the same
//! code draws on screen and into the copied or saved image.

use gtk::cairo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Highlighter,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl Color {
    /// `#RRGGBB`.
    pub fn parse(hex: &str) -> Option<Self> {
        let hex = hex.strip_prefix('#')?;
        if hex.len() != 6 {
            return None;
        }
        let channel = |i: usize| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .ok()
                .map(|v| f64::from(v) / 255.0)
        };
        Some(Self {
            r: channel(0)?,
            g: channel(2)?,
            b: channel(4)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    /// Stylus pressure 0–1; `None` for a mouse or touchpad.
    pub pressure: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Pen or Highlighter.
    pub tool: Tool,
    pub color: Color,
    /// Line width in logical pixels at full pressure.
    pub width: f64,
    pub points: Vec<Point>,
}

/// Highlighters are wider than the pen at the same size, and translucent.
const HIGHLIGHTER_WIDTH: f64 = 3.5;
const HIGHLIGHTER_ALPHA: f64 = 0.38;

impl Stroke {
    fn line_width(&self) -> f64 {
        match self.tool {
            Tool::Highlighter => self.width * HIGHLIGHTER_WIDTH,
            _ => self.width,
        }
    }

    /// Whether any part of the stroke is within `radius` of (x, y).
    fn hit(&self, x: f64, y: f64, radius: f64) -> bool {
        let reach = radius + self.line_width() / 2.0;
        match self.points.as_slice() {
            [] => false,
            [p] => (p.x - x).hypot(p.y - y) <= reach,
            points => points
                .windows(2)
                .any(|w| segment_distance(w[0], w[1], x, y) <= reach),
        }
    }

    fn draw(&self, cr: &cairo::Context) {
        let Color { r, g, b } = self.color;
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        let pressured = self.tool == Tool::Pen && self.points.iter().any(|p| p.pressure.is_some());
        if pressured {
            // Width follows pressure, so draw segment by segment.
            cr.set_source_rgb(r, g, b);
            let points = &self.points;
            for (i, p) in points.iter().enumerate() {
                let q = points.get(i + 1).unwrap_or(p);
                let pressure = (p.pressure.unwrap_or(0.5) + q.pressure.unwrap_or(0.5)) / 2.0;
                cr.set_line_width(self.width * (0.25 + 1.25 * pressure.clamp(0.0, 1.0)));
                cr.move_to(p.x, p.y);
                cr.line_to(q.x, q.y);
                let _ = cr.stroke();
            }
            return;
        }
        // One path, so a translucent highlighter doesn't darken where its
        // segments overlap.
        let alpha = if self.tool == Tool::Highlighter {
            HIGHLIGHTER_ALPHA
        } else {
            1.0
        };
        cr.set_source_rgba(r, g, b, alpha);
        cr.set_line_width(self.line_width());
        smooth_path(cr, &self.points);
        let _ = cr.stroke();
    }
}

/// A change that can be undone.
#[derive(Debug, Clone)]
enum Change {
    Added(Stroke),
    /// Strokes the eraser took, with the index each had when it was removed,
    /// in the order they were removed.
    Erased(Vec<(usize, Stroke)>),
    Cleared(Vec<Stroke>),
}

#[derive(Debug, Default)]
pub struct Canvas {
    strokes: Vec<Stroke>,
    /// The stroke being drawn.
    current: Option<Stroke>,
    /// What the eraser has taken during the current drag.
    erasing: Vec<(usize, Stroke)>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

impl Canvas {
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.current.is_none()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn begin(&mut self, tool: Tool, color: Color, width: f64, at: Point) {
        self.current = Some(Stroke {
            tool,
            color,
            width,
            points: vec![at],
        });
    }

    pub fn extend(&mut self, at: Point) {
        if let Some(stroke) = &mut self.current {
            // Skip sub-pixel moves; they only add points.
            let last = stroke.points.last().copied();
            if last.is_none_or(|l| (l.x - at.x).hypot(l.y - at.y) >= 0.75) {
                stroke.points.push(at);
            }
        }
    }

    pub fn end(&mut self) {
        if let Some(stroke) = self.current.take() {
            self.strokes.push(stroke.clone());
            self.record(Change::Added(stroke));
        }
    }

    /// Removes every stroke within `radius` of (x, y). Part of an eraser drag
    /// that [`end_erase`](Self::end_erase) closes; returns whether anything
    /// went.
    pub fn erase_at(&mut self, x: f64, y: f64, radius: f64) -> bool {
        let mut erased = false;
        while let Some(index) = self.strokes.iter().rposition(|s| s.hit(x, y, radius)) {
            let stroke = self.strokes.remove(index);
            self.erasing.push((index, stroke));
            erased = true;
        }
        erased
    }

    pub fn end_erase(&mut self) {
        if !self.erasing.is_empty() {
            let erased = std::mem::take(&mut self.erasing);
            self.record(Change::Erased(erased));
        }
    }

    /// Closes a stroke or eraser drag still in progress as its own change, so
    /// undo, redo and clear (pressed mid-drag) act on a consistent history.
    fn settle(&mut self) {
        self.end();
        self.end_erase();
    }

    pub fn clear(&mut self) {
        self.settle();
        if !self.strokes.is_empty() {
            let all = std::mem::take(&mut self.strokes);
            self.record(Change::Cleared(all));
        }
    }

    pub fn undo(&mut self) -> bool {
        self.settle();
        let Some(change) = self.undo.pop() else {
            return false;
        };
        match &change {
            Change::Added(_) => {
                self.strokes.pop();
            }
            Change::Erased(erased) => {
                for (index, stroke) in erased.iter().rev() {
                    self.strokes.insert(*index, stroke.clone());
                }
            }
            Change::Cleared(all) => self.strokes = all.clone(),
        }
        self.redo.push(change);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.settle();
        let Some(change) = self.redo.pop() else {
            return false;
        };
        match &change {
            Change::Added(stroke) => self.strokes.push(stroke.clone()),
            Change::Erased(erased) => {
                for (index, _) in erased {
                    self.strokes.remove(*index);
                }
            }
            Change::Cleared(_) => self.strokes.clear(),
        }
        self.undo.push(change);
        true
    }

    /// Draws every stroke, in logical coordinates (scale `cr` first).
    pub fn draw(&self, cr: &cairo::Context) {
        for stroke in self.strokes.iter().chain(&self.current) {
            stroke.draw(cr);
        }
    }

    fn record(&mut self, change: Change) {
        self.undo.push(change);
        self.redo.clear();
    }
}

/// A path through `points`, rounded by turning each corner into a curve
/// through the midpoints. A single point becomes a dot.
fn smooth_path(cr: &cairo::Context, points: &[Point]) {
    let Some(first) = points.first() else { return };
    cr.move_to(first.x, first.y);
    if points.len() < 3 {
        let last = points.last().unwrap_or(first);
        cr.line_to(last.x, last.y);
        return;
    }
    let mut from = (first.x, first.y);
    for w in points[1..].windows(2) {
        let (c, next) = (w[0], w[1]);
        let mid = ((c.x + next.x) / 2.0, (c.y + next.y) / 2.0);
        // Quadratic curve from `from` via c to mid, as the cubic cairo wants.
        let c1 = (
            from.0 + 2.0 / 3.0 * (c.x - from.0),
            from.1 + 2.0 / 3.0 * (c.y - from.1),
        );
        let c2 = (
            mid.0 + 2.0 / 3.0 * (c.x - mid.0),
            mid.1 + 2.0 / 3.0 * (c.y - mid.1),
        );
        cr.curve_to(c1.0, c1.1, c2.0, c2.1, mid.0, mid.1);
        from = mid;
    }
    let last = points[points.len() - 1];
    cr.line_to(last.x, last.y);
}

fn segment_distance(a: Point, b: Point, x: f64, y: f64) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((x - a.x) * dx + (y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    (a.x + t * dx - x).hypot(a.y + t * dy - y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
    };

    fn p(x: f64, y: f64) -> Point {
        Point {
            x,
            y,
            pressure: None,
        }
    }

    fn line(canvas: &mut Canvas, y: f64) {
        canvas.begin(Tool::Pen, RED, 4.0, p(0.0, y));
        canvas.extend(p(50.0, y));
        canvas.extend(p(100.0, y));
        canvas.end();
    }

    #[test]
    fn undo_and_redo_strokes() {
        let mut canvas = Canvas::default();
        line(&mut canvas, 10.0);
        line(&mut canvas, 50.0);
        assert_eq!(canvas.strokes.len(), 2);
        assert!(canvas.undo());
        assert_eq!(canvas.strokes.len(), 1);
        assert!(canvas.redo());
        assert_eq!(canvas.strokes.len(), 2);
        // A new stroke after undo drops the redo history.
        canvas.undo();
        line(&mut canvas, 90.0);
        assert!(!canvas.can_redo());
        assert_eq!(canvas.strokes[1].points[0].y, 90.0);
    }

    #[test]
    fn eraser_removes_whole_strokes_and_undo_restores_order() {
        let mut canvas = Canvas::default();
        line(&mut canvas, 10.0);
        line(&mut canvas, 50.0);
        line(&mut canvas, 90.0);
        // One drag across the first and last lines.
        assert!(canvas.erase_at(40.0, 11.0, 5.0));
        assert!(!canvas.erase_at(40.0, 30.0, 5.0));
        assert!(canvas.erase_at(60.0, 88.0, 5.0));
        canvas.end_erase();
        let ys = |c: &Canvas| c.strokes.iter().map(|s| s.points[0].y).collect::<Vec<_>>();
        assert_eq!(ys(&canvas), [50.0]);
        canvas.undo();
        assert_eq!(ys(&canvas), [10.0, 50.0, 90.0]);
        canvas.redo();
        assert_eq!(ys(&canvas), [50.0]);
    }

    #[test]
    fn undo_or_clear_during_an_eraser_drag_keeps_history_consistent() {
        let ys = |c: &Canvas| c.strokes.iter().map(|s| s.points[0].y).collect::<Vec<_>>();
        let mut canvas = Canvas::default();
        for y in [10.0, 50.0, 90.0] {
            line(&mut canvas, y);
        }
        // Ctrl+Z while the eraser is still down over the last line.
        assert!(canvas.erase_at(40.0, 90.0, 5.0));
        assert!(canvas.undo());
        canvas.end_erase();
        assert_eq!(ys(&canvas), [10.0, 50.0, 90.0]);
        while canvas.undo() {}
        assert!(canvas.is_empty());
        while canvas.redo() {}
        assert_eq!(ys(&canvas), [10.0, 50.0]);

        // Delete mid-drag, then undo everything: no panic, all back.
        let mut canvas = Canvas::default();
        for y in [10.0, 50.0, 90.0] {
            line(&mut canvas, y);
        }
        assert!(canvas.erase_at(40.0, 90.0, 5.0));
        canvas.clear();
        canvas.end_erase();
        assert!(canvas.is_empty());
        canvas.undo();
        canvas.undo();
        assert_eq!(ys(&canvas), [10.0, 50.0, 90.0]);
    }

    #[test]
    fn clear_is_undoable() {
        let mut canvas = Canvas::default();
        line(&mut canvas, 10.0);
        canvas.clear();
        assert!(canvas.is_empty());
        canvas.undo();
        assert!(!canvas.is_empty());
    }

    #[test]
    fn parses_colors() {
        assert_eq!(Color::parse("#FF0000"), Some(RED));
        assert!(Color::parse("FF0000").is_none());
        assert!(Color::parse("#FF00").is_none());
    }

    #[test]
    fn renders_without_panicking() {
        let mut canvas = Canvas::default();
        canvas.begin(
            Tool::Pen,
            RED,
            4.0,
            Point {
                x: 5.0,
                y: 5.0,
                pressure: Some(0.3),
            },
        );
        canvas.extend(Point {
            x: 20.0,
            y: 8.0,
            pressure: Some(0.9),
        });
        canvas.end();
        canvas.begin(Tool::Highlighter, RED, 4.0, p(1.0, 1.0));
        canvas.end();
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 32, 32).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        canvas.draw(&cr);
    }
}
