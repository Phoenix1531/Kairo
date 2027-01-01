//! Window Zones' layouts: the ready-made ones, and splitting, merging and
//! resizing zones for the editor. A zone is `[x, y, width, height]` in
//! [`UNIT`]ths of the screen, so a layout fits any monitor; the GNOME Shell
//! extension turns zones into pixels and adds the gap.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub type Zone = [u32; 4];

/// A whole screen's width or height.
pub const UNIT: u32 = 10_000;
/// The smallest a zone can be made, so none vanishes.
pub const MIN: u32 = UNIT / 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowZonesConfig {
    /// Space around and between zones, in pixels.
    pub gap: u32,
    /// Super+Ctrl+arrows move the window in use from zone to zone.
    pub keyboard: bool,
    /// Each monitor's layout by its connector (`eDP-1`); the rest use the
    /// default one.
    // shortcut: two screens plugged into the same port share a layout, key by
    // make and model if that bothers anyone.
    pub monitors: BTreeMap<String, ZoneLayout>,
}

impl WindowZonesConfig {
    pub const GAPS: std::ops::RangeInclusive<u32> = 0..=64;

    pub fn layout(&self, connector: &str) -> ZoneLayout {
        self.monitors.get(connector).cloned().unwrap_or_default()
    }
}

impl Default for WindowZonesConfig {
    fn default() -> Self {
        Self { gap: 12, keyboard: true, monitors: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneLayout {
    /// One of `ZoneLayout::KINDS`' ids.
    pub kind: String,
    /// How many zones a ready-made layout has.
    pub count: u32,
    /// The zones of the `custom` kind, kept while another is in use.
    pub custom: Vec<Zone>,
}

impl Default for ZoneLayout {
    fn default() -> Self {
        Self { kind: "priority".to_owned(), count: 3, custom: Vec::new() }
    }
}

impl ZoneLayout {
    /// Every layout: its id and its name in the hub.
    pub const KINDS: [(&'static str, &'static str); 5] = [
        ("priority", "Priority grid"),
        ("columns", "Columns"),
        ("rows", "Rows"),
        ("grid", "Grid"),
        ("custom", "Custom"),
    ];
    pub const COUNTS: std::ops::RangeInclusive<u32> = 1..=12;

    /// The layout's zones. Anything unusable in the config file (an unknown
    /// kind, a zone off the screen) falls back to the priority grid.
    pub fn zones(&self) -> Vec<Zone> {
        let n = self.count.clamp(*Self::COUNTS.start(), *Self::COUNTS.end());
        match self.kind.as_str() {
            "custom" if !self.custom.is_empty() && self.custom.iter().all(on_screen) => self.custom.clone(),
            "columns" => stack(n, [0, 0, UNIT, UNIT], true),
            "rows" => stack(n, [0, 0, UNIT, UNIT], false),
            "grid" => grid(n),
            _ => priority(n),
        }
    }
}

fn on_screen(&[x, y, w, h]: &Zone) -> bool {
    let fits = |at: u32, size: u32| size > 0 && at.checked_add(size).is_some_and(|end| end <= UNIT);
    fits(x, w) && fits(y, h)
}

/// `area` cut into `n` equal parts, side by side or on top of each other.
fn stack(n: u32, [x, y, w, h]: Zone, side_by_side: bool) -> Vec<Zone> {
    // From shared edges, so rounding leaves neither gaps nor overlaps.
    let cut = |size: u32, i: u32| size * i / n;
    (0..n)
        .map(|i| {
            if side_by_side {
                [x + cut(w, i), y, cut(w, i + 1) - cut(w, i), h]
            } else {
                [x, y + cut(h, i), w, cut(h, i + 1) - cut(h, i)]
            }
        })
        .collect()
}

/// Rows of columns, as square as `n` allows; the last rows hold the extra.
fn grid(n: u32) -> Vec<Zone> {
    let rows = n.isqrt();
    let (each, extra) = (n / rows, n % rows);
    stack(rows, [0, 0, UNIT, UNIT], false)
        .into_iter()
        .zip(0..)
        .flat_map(|(row, i)| stack(each + u32::from(i >= rows - extra), row, true))
        .collect()
}

/// A wide zone for the main window, with the rest stacked at its sides.
fn priority(n: u32) -> Vec<Zone> {
    match n {
        1 => vec![[0, 0, UNIT, UNIT]],
        2 => {
            let main = UNIT * 2 / 3;
            vec![[0, 0, main, UNIT], [main, 0, UNIT - main, UNIT]]
        }
        _ => {
            let side = UNIT / 4;
            let left = (n - 1) / 2;
            let mut zones = stack(left, [0, 0, side, UNIT], false);
            zones.push([side, 0, UNIT - 2 * side, UNIT]);
            zones.extend(stack(n - 1 - left, [UNIT - side, 0, side, UNIT], false));
            zones
        }
    }
}

/// Cuts zone `i` in two at `at` (along x for side-by-side halves, else y).
/// False if either half would be too small.
pub fn split(zones: &mut Vec<Zone>, i: usize, at: u32, side_by_side: bool) -> bool {
    let Some(&zone) = zones.get(i) else { return false };
    let axis = usize::from(!side_by_side);
    let end = zone[axis] + zone[axis + 2];
    if at < zone[axis] + MIN || at + MIN > end {
        return false;
    }
    let (mut first, mut second) = (zone, zone);
    first[axis + 2] = at - zone[axis];
    second[axis] = at;
    second[axis + 2] = end - at;
    zones.splice(i..=i, [first, second]);
    true
}

/// The zones a merge of `picked` takes in: whatever it needs for the result
/// to be a rectangle. Returns them with that rectangle.
pub fn merge_reach(zones: &[Zone], picked: &[usize]) -> Option<(Vec<usize>, Zone)> {
    let mut reach = picked.to_vec();
    loop {
        let inside: Vec<&Zone> = reach.iter().filter_map(|&i| zones.get(i)).collect();
        let x1 = inside.iter().map(|z| z[0]).min()?;
        let y1 = inside.iter().map(|z| z[1]).min()?;
        let x2 = inside.iter().map(|z| z[0] + z[2]).max()?;
        let y2 = inside.iter().map(|z| z[1] + z[3]).max()?;
        let grown: Vec<usize> = (0..zones.len())
            .filter(|&i| {
                let [x, y, w, h] = zones[i];
                x < x2 && x + w > x1 && y < y2 && y + h > y1
            })
            .collect();
        if grown.len() == reach.len() {
            return Some((grown, [x1, y1, x2 - x1, y2 - y1]));
        }
        reach = grown;
    }
}

/// Makes one zone of `picked` and whatever [`merge_reach`] adds to them.
/// Returns where it is in the list.
pub fn merge(zones: &mut Vec<Zone>, picked: &[usize]) -> Option<usize> {
    let (reach, merged) = merge_reach(zones, picked)?;
    let at = *reach.first()?;
    zones[at] = merged;
    let mut i = 0;
    zones.retain(|_| {
        i += 1;
        i - 1 == at || !reach.contains(&(i - 1))
    });
    Some(at)
}

/// The line between zones, and every zone that touches it: dragging it
/// resizes them all, so the layout never gets a hole.
#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    /// A vertical line, moved along x.
    pub vertical: bool,
    pub at: u32,
    /// The zones ending at the line, and those starting there.
    before: Vec<usize>,
    after: Vec<usize>,
}

/// The divider within `reach` (in units, along x and y) of a point.
pub fn divider_at(zones: &[Zone], x: u32, y: u32, reach: [u32; 2]) -> Option<Divider> {
    for vertical in [true, false] {
        let axis = usize::from(!vertical);
        let (along, across) = if vertical { (x, y) } else { (y, x) };
        let spans = |z: &Zone, v: u32| z[1 - axis] <= v && v < z[1 - axis] + z[3 - axis];
        let Some(at) = zones
            .iter()
            .filter(|z| z[axis] > 0 && spans(z, across) && z[axis].abs_diff(along) <= reach[axis])
            .map(|z| z[axis])
            .next()
        else {
            continue;
        };
        // Grow along the line while zones on either side overhang.
        let (mut from, mut to) = (across, across + 1);
        loop {
            let touching = |edge: fn(&Zone, usize) -> u32| -> Vec<usize> {
                (0..zones.len())
                    .filter(|&i| {
                        let z = &zones[i];
                        edge(z, axis) == at && z[1 - axis] < to && z[1 - axis] + z[3 - axis] > from
                    })
                    .collect()
            };
            let before = touching(|z, axis| z[axis] + z[axis + 2]);
            let after = touching(|z, axis| z[axis]);
            let all = || before.iter().chain(&after).map(|&i| &zones[i]);
            let start = all().map(|z| z[1 - axis]).min()?;
            let end = all().map(|z| z[1 - axis] + z[3 - axis]).max()?;
            if (start, end) == (from, to) {
                return Some(Divider { vertical, at, before, after });
            }
            (from, to) = (start.min(from), end.max(to));
            if (start, end) != (from, to) {
                // Nothing on one side (a hole in a hand-written layout).
                return None;
            }
        }
    }
    None
}

/// Moves a divider to `to`, as far as the zones beside it allow.
pub fn move_divider(zones: &mut [Zone], divider: &mut Divider, to: u32) {
    let axis = usize::from(!divider.vertical);
    let low = divider.before.iter().map(|&i| zones[i][axis]).max().unwrap_or(0) + MIN;
    let high = divider.after.iter().map(|&i| zones[i][axis] + zones[i][axis + 2]).min().unwrap_or(UNIT).saturating_sub(MIN);
    if low > high {
        return;
    }
    let to = to.clamp(low, high);
    for &i in &divider.before {
        zones[i][axis + 2] = to - zones[i][axis];
    }
    for &i in &divider.after {
        let end = zones[i][axis] + zones[i][axis + 2];
        zones[i][axis] = to;
        zones[i][axis + 2] = end - to;
    }
    divider.at = to;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Covers the screen exactly: nothing overlaps and no hole is left.
    fn assert_tiles(zones: &[Zone]) {
        assert!(zones.iter().all(on_screen), "{zones:?}");
        let area: u64 = zones.iter().map(|z| u64::from(z[2]) * u64::from(z[3])).sum();
        assert_eq!(area, u64::from(UNIT) * u64::from(UNIT), "{zones:?}");
        for (i, a) in zones.iter().enumerate() {
            for b in &zones[i + 1..] {
                let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    fn layout(kind: &str, count: u32) -> Vec<Zone> {
        ZoneLayout { kind: kind.into(), count, ..Default::default() }.zones()
    }

    #[test]
    fn ready_made_layouts_fill_the_screen() {
        for (kind, _) in ZoneLayout::KINDS {
            for n in ZoneLayout::COUNTS {
                let zones = layout(kind, n);
                assert_eq!(zones.len(), n as usize, "{kind} {n}");
                assert_tiles(&zones);
            }
        }
        assert_eq!(layout("priority", 3), [[0, 0, 2500, UNIT], [2500, 0, 5000, UNIT], [7500, 0, 2500, UNIT]]);
        assert_eq!(layout("grid", 5).iter().filter(|z| z[1] == 0).count(), 2);
    }

    #[test]
    fn bad_config_falls_back() {
        assert_eq!(layout("spiral", 0), layout("priority", 1));
        for custom in [vec![], vec![[0, 0, 0, UNIT]], vec![[9000, 0, 2000, UNIT]], vec![[u32::MAX, 0, 5, 5]]] {
            let zones = ZoneLayout { kind: "custom".into(), count: 3, custom }.zones();
            assert_eq!(zones, layout("priority", 3));
        }
    }

    #[test]
    fn split_and_merge_are_opposites() {
        let mut zones = layout("columns", 2);
        assert!(split(&mut zones, 1, 4000, false));
        assert_eq!(zones[1..], [[5000, 0, 5000, 4000], [5000, 4000, 5000, 6000]]);
        assert_tiles(&zones);
        assert!(!split(&mut zones, 1, 100, false), "too small");
        assert!(!split(&mut zones, 9, 5000, true), "no such zone");
        assert_eq!(merge(&mut zones, &[1, 2]), Some(1));
        assert_eq!(zones, layout("columns", 2));
        assert_eq!(merge(&mut zones, &[]), None);
    }

    #[test]
    fn merging_takes_in_what_a_rectangle_needs() {
        // The left column and one of the two on the right: all three.
        let mut zones = layout("columns", 2);
        split(&mut zones, 1, 5000, false);
        assert_eq!(merge(&mut zones, &[0, 2]), Some(0));
        assert_eq!(zones, [[0, 0, UNIT, UNIT]]);
    }

    #[test]
    fn dividers_move_every_zone_they_touch() {
        // One tall zone beside two: the vertical line belongs to all three.
        let mut zones = layout("priority", 4);
        let mut line = divider_at(&zones, 7480, 9000, [100, 100]).unwrap();
        assert!(line.vertical);
        move_divider(&mut zones, &mut line, 6000);
        assert_eq!((line.at, zones[1][2], zones[2][0], zones[3][0]), (6000, 3500, 6000, 6000));
        assert_tiles(&zones);
        // It stops before a zone gets too small.
        move_divider(&mut zones, &mut line, 0);
        assert_eq!(line.at, 2500 + MIN);
        assert_tiles(&zones);

        // In a 2x2 grid the two halves of the cross move together.
        let mut zones = layout("grid", 4);
        let mut line = divider_at(&zones, 2000, 5010, [100, 100]).unwrap();
        assert!(!line.vertical);
        move_divider(&mut zones, &mut line, 7000);
        assert_tiles(&zones);
        assert_eq!(divider_at(&zones, 2000, 2000, [100, 100]), None);
        assert_eq!(divider_at(&zones, 20, 2000, [100, 100]), None, "the screen's edge isn't one");
    }
}
