// Window Zones: hold Shift while dragging a window and the monitor's zones
// light up; drop it on one and it fills it, or on the line between two to
// fill both. Super+Ctrl+arrows do the same from the keyboard. Layouts come
// from kairod's WindowZones property, in 10,000ths of the work area.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const UNIT = 10000;
// How often a drag is looked at: Shift alone sends no event.
const POLL_MS = 30;
// How long an app has to answer a new size.
const SETTLE_MS = 400;
// How near the line between two zones takes both, in pixels at 100%.
const REACH = 16;
// Mutter adds this to a grab it doesn't constrain to the screen.
const GRAB_UNCONSTRAINED = 1024;
const ARROWS = {Left: [-1, 0], Right: [1, 0], Up: [0, -1], Down: [0, 1]};
const ZONE_STYLE = 'border: 2px solid rgba(167, 139, 250, 0.75); border-radius: 12px; ' +
    'color: #D9DEE8; font-size: 40px; font-weight: bold;';
const IDLE = 'background-color: rgba(34, 40, 50, 0.55);';
const LIT = 'background-color: rgba(167, 139, 250, 0.5);';

const contains = (r, x, y) => x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
// Where a window is meant to be, when it's too big to be there (_settle).
const center = r => r.at ?? [r.x + r.width / 2, r.y + r.height / 2];
const same = (a, b) => a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;
const scaleFactor = () => St.ThemeContext.get_for_stage(global.stage).scale_factor;

/**
 * Zones in pixels inside `work`, a rectangle; `gap` goes around each zone,
 * as wide between two as at the edges.
 */
export function toPixels(zones, work, gap) {
    const cut = ([at, size], from, length) => {
        const start = from + Math.round(at * length / UNIT) + (at === 0 ? gap : Math.ceil(gap / 2));
        const end = from + Math.round((at + size) * length / UNIT) - (at + size === UNIT ? gap : Math.floor(gap / 2));
        return [start, Math.max(1, end - start)];
    };
    return zones.map(([x, y, w, h]) => {
        const [left, width] = cut([x, w], work.x, work.width);
        const [top, height] = cut([y, h], work.y, work.height);
        return {x: left, y: top, width, height};
    });
}

/**
 * The zone a point picks, as one zone: the one it's in, or what the zones
 * within `reach` (along x and y) of it make together when that's a
 * rectangle. Everything in layout units.
 */
export function pick(zones, x, y, [reachX, reachY]) {
    const near = zones.filter(([zx, zy, w, h]) =>
        x >= zx - reachX && x <= zx + w + reachX && y >= zy - reachY && y <= zy + h + reachY);
    // All of them, or else two: four meet where the lines of a grid cross.
    const sets = [near, ...near.flatMap((a, i) => near.slice(i + 1).map(b => [a, b]))];
    for (const set of sets.filter(zs => zs.length > 1)) {
        const left = Math.min(...set.map(z => z[0]));
        const top = Math.min(...set.map(z => z[1]));
        const width = Math.max(...set.map(z => z[0] + z[2])) - left;
        const height = Math.max(...set.map(z => z[1] + z[3])) - top;
        if (set.reduce((sum, z) => sum + z[2] * z[3], 0) === width * height)
            return [left, top, width, height];
    }
    const distance = ([zx, zy, w, h]) => Math.hypot(Math.max(zx - x, 0, x - zx - w), Math.max(zy - y, 0, y - zy - h));
    return zones.toSorted((a, b) => distance(a) - distance(b))[0] ?? null;
}

/**
 * The zone an arrow moves a window at `from` to, or null at the edge: the
 * nearest that way, those level with the window first.
 */
export function neighbour(rects, from, [dx, dy]) {
    const [cx, cy] = center(from);
    const level = r => dx
        ? r.y < from.y + from.height && r.y + r.height > from.y
        : r.x < from.x + from.width && r.x + r.width > from.x;
    const ranked = rects
        .map(r => {
            const [x, y] = center(r);
            const along = (x - cx) * dx + (y - cy) * dy;
            const aside = Math.abs((x - cx) * dy) + Math.abs((y - cy) * dx);
            return {r, along, rank: [level(r) ? 0 : 1, along, aside]};
        })
        .filter(({along}) => along > 1)
        .sort((a, b) => a.rank[0] - b.rank[0] || a.rank[1] - b.rank[1] || a.rank[2] - b.rank[2]);
    return ranked[0]?.r ?? null;
}

export class WindowZones {
    constructor() {
        // Off until kairod says otherwise.
        this._settings = {enabled: false, gap: 12, keyboard: false, monitors: {}, fallback: []};
        // Keybinding action → arrow.
        this._keys = new Map();
        // Meta.Window → the rectangle it was put in: an app with a large
        // minimum size sits there without filling it.
        this._placed = new WeakMap();
        this._drag = null;
        this._settling = null;
        this._signals = [
            global.display.connect('grab-op-begin', (_display, window, op) => this._begin(window, op)),
            global.display.connect('grab-op-end', () => this._end()),
            global.display.connect('accelerator-activated', (_display, action) => {
                if (this._keys.has(action))
                    this._move(this._keys.get(action));
            }),
        ];
    }

    destroy() {
        this._signals.forEach(id => global.display.disconnect(id));
        this._cancel();
        this._unsettle();
        this._setKeys(false);
    }

    /**
     * kairod's WindowZones property: [on, gap, arrows, zones by connector,
     * zones of the other monitors].
     */
    apply([enabled, gap, keyboard, monitors, fallback]) {
        this._settings = {enabled, gap, keyboard, monitors, fallback};
        if (!enabled)
            this._cancel();
        this._setKeys(enabled && keyboard);
    }

    _setKeys(on) {
        if (on === this._keys.size > 0)
            return;
        for (const action of this._keys.keys())
            global.display.ungrab_accelerator(action);
        this._keys.clear();
        if (!on)
            return;
        for (const [key, arrow] of Object.entries(ARROWS)) {
            const action = global.display.grab_accelerator(`<Super><Control>${key}`, Meta.KeyBindingFlags.NONE);
            if (action === Meta.KeyBindingAction.NONE) {
                console.warn(`Kairo: Super+Ctrl+${key} is taken, so it won't move windows between zones`);
                continue;
            }
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NORMAL);
            this._keys.set(action, arrow);
        }
    }

    _layout(monitor) {
        const {monitors, fallback} = this._settings;
        const manager = global.backend.get_monitor_manager();
        const connector = Object.keys(monitors).find(c => manager.get_monitor_for_connector(c) === monitor);
        return monitors[connector] ?? fallback;
    }

    _toPixels(zones, monitor) {
        return toPixels(zones, Main.layoutManager.getWorkAreaForMonitor(monitor), this._settings.gap * scaleFactor());
    }

    _begin(window, op) {
        this._cancel();
        op &= ~GRAB_UNCONSTRAINED;
        if (!this._settings.enabled || window?.get_window_type() !== Meta.WindowType.NORMAL ||
            (op !== Meta.GrabOp.MOVING && op !== Meta.GrabOp.KEYBOARD_MOVING))
            return;
        this._drag = {window, picked: null, monitor: -1, overlay: null, labels: []};
        this._drag.timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS, () => {
            this._look();
            return GLib.SOURCE_CONTINUE;
        });
    }

    // Shows the zones under the pointer while Shift is down.
    _look() {
        const drag = this._drag;
        const [x, y, modifiers] = global.get_pointer();
        if (!(modifiers & Clutter.ModifierType.SHIFT_MASK)) {
            this._hide();
            return;
        }
        this._calmTilingAssistant();
        const monitor = global.display.get_current_monitor();
        if (drag.monitor !== monitor) {
            this._hide();
            drag.monitor = monitor;
            drag.zones = this._layout(monitor);
            this._show();
        }
        const work = Main.layoutManager.getWorkAreaForMonitor(monitor);
        const units = [UNIT / work.width, UNIT / work.height];
        drag.picked = pick(drag.zones, (x - work.x) * units[0], (y - work.y) * units[1],
            units.map(u => u * REACH * scaleFactor()));
        // Whole zones only, so one is lit if it starts inside what's picked.
        const [left, top, width, height] = drag.picked;
        drag.labels.forEach((label, i) => {
            const [zx, zy] = drag.zones[i];
            const lit = zx >= left && zx < left + width && zy >= top && zy < top + height;
            label.set_style(ZONE_STYLE + (lit ? LIT : IDLE));
        });
    }

    _show() {
        const drag = this._drag;
        drag.overlay = new Clutter.Actor({reactive: false});
        for (const [i, r] of this._toPixels(drag.zones, drag.monitor).entries()) {
            const label = new St.Label({text: `${i + 1}`, ...r, style: ZONE_STYLE + IDLE});
            label.clutter_text.set({x_expand: true, x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER});
            drag.overlay.add_child(label);
            drag.labels.push(label);
        }
        // Over the other windows, under the one being dragged.
        global.window_group.insert_child_below(drag.overlay, drag.window.get_compositor_private());
    }

    _hide() {
        const drag = this._drag;
        drag.overlay?.destroy();
        Object.assign(drag, {overlay: null, labels: [], picked: null, monitor: -1});
    }

    _cancel() {
        if (!this._drag)
            return;
        GLib.source_remove(this._drag.timer);
        this._hide();
        this._drag = null;
    }

    _end() {
        if (!this._drag)
            return;
        // Where the button came up, which the last look may have missed.
        this._look();
        const {window, picked, monitor} = this._drag;
        this._cancel();
        if (picked)
            this._place(window, this._toPixels([picked], monitor)[0]);
    }

    // Ubuntu's Tiling Assistant offers its own tiling at the screen's edges,
    // and would tile the window over the zone: while zones show, it has
    // nothing to offer. (It reads this when the drag ends, after _end.)
    _calmTilingAssistant() {
        const mover = Main.extensionManager.lookup('tiling-assistant@ubuntu.com')?.stateObj?._moveHandler ??
            Main.extensionManager.lookup('tiling-assistant@leleat-on-github')?.stateObj?._moveHandler;
        if (!mover?._tileRect)
            return;
        mover._tileRect = null;
        mover._tilePreview?.close?.();
    }

    _place(window, rect) {
        if (window.is_fullscreen())
            return;
        if (window.get_maximized())
            window.unmaximize(Meta.MaximizeFlags.BOTH);
        window.move_resize_frame(true, rect.x, rect.y, rect.width, rect.height);
        this._placed.set(window, rect);
        this._settle(window, rect);
    }

    // An app that can't get as small as its zone answers with a larger size,
    // and Mutter may then move it, even to the next monitor: once it has
    // answered, put it back at the zone, or as near as the screen allows.
    _settle(window, rect) {
        this._unsettle();
        const settle = () => {
            const frame = window.get_frame_rect();
            if (frame.width <= rect.width && frame.height <= rect.height)
                return;
            const [x, y] = center(rect).map(Math.floor);
            const monitor = Main.layoutManager.monitors.find(m => contains(m, x, y));
            const work = Main.layoutManager.getWorkAreaForMonitor(monitor?.index ?? window.get_monitor());
            const near = (at, size, from, length) => Math.max(from, Math.min(at, from + length - size));
            const to = {
                x: near(rect.x, frame.width, work.x, work.width),
                y: near(rect.y, frame.height, work.y, work.height),
            };
            this._placed.set(window, {...rect, ...to, at: center(rect)});
            if (frame.x !== to.x || frame.y !== to.y)
                window.move_frame(true, to.x, to.y);
        };
        const sizeId = window.connect('size-changed', settle);
        const goneId = window.connect('unmanaging', () => this._unsettle());
        const timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SETTLE_MS, () => {
            settle();
            this._unsettle(true);
            return GLib.SOURCE_REMOVE;
        });
        this._settling = {window, ids: [sizeId, goneId], timer};
    }

    _unsettle(fromTimer = false) {
        if (!this._settling)
            return;
        const {window, ids, timer} = this._settling;
        this._settling = null;
        ids.forEach(id => window.disconnect(id));
        if (!fromTimer)
            GLib.source_remove(timer);
    }

    _move(arrow) {
        const window = global.display.focus_window;
        if (window?.get_window_type() !== Meta.WindowType.NORMAL)
            return;
        const frame = window.get_frame_rect();
        const placed = this._placed.get(window);
        const from = placed && placed.x === frame.x && placed.y === frame.y ? placed : frame;
        const rects = Main.layoutManager.monitors.flatMap(m => this._toPixels(this._layout(m.index), m.index));
        // At the edge, a window that isn't in a zone yet still gets one.
        const to = neighbour(rects, from, arrow) ??
            (rects.some(r => same(r, from)) ? null : rects.find(r => contains(r, ...center(from))));
        if (to)
            this._place(window, to);
    }
}
