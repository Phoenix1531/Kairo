// Draw on Screen's overlay group: the canvas windows (one per monitor) and
// the palette window of one kairo-ui process.
//
// Wayland apps can't position their windows, keep them above others, or
// make them click-through, and a palette in its own window can end up under
// a canvas whenever GNOME raises one (a click, an activation). So the
// compositor side owns the group and keeps these invariants for its
// lifetime, in response to GNOME's own signals:
//
// 1. Each canvas covers its monitor's work area, stays above normal windows
//    and is on every workspace. Not fullscreen: Mutter paints a black
//    backdrop behind fullscreen windows and keeps only unmaximized,
//    non-fullscreen windows in the "above" layer.
// 2. The palette is above every canvas.
// 3. In pass-through mode the canvases don't take pointer input (pointer
//    focus goes to the topmost reactive actor); the palette always does.
// 4. When any of the windows goes away, the group is dropped.

import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// How long registration waits for the windows to appear.
const FIND_TIMEOUT_MS = 3000;
// Gap between the palette and the work area's edge.
const EDGE = 18;

export class OverlayManager {
    constructor() {
        // pid → Group
        this._groups = new Map();
    }

    destroy() {
        for (const group of this._groups.values())
            group.destroy();
        this._groups.clear();
    }

    /**
     * Registers (or replaces) pid's group. Resolves to whether every window
     * was found.
     */
    async register(pid, canvasTitles, paletteTitle, anchor) {
        this._groups.get(pid)?.destroy();
        const group = new Group(pid, canvasTitles, paletteTitle, anchor, () => {
            if (this._groups.get(pid) === group)
                this._groups.delete(pid);
        });
        this._groups.set(pid, group);
        const found = await group.attach();
        if (!found && this._groups.get(pid) === group) {
            group.destroy();
            return false;
        }
        return found;
    }

    /** Whether pid has a group to switch. */
    setPassThrough(pid, on) {
        const group = this._groups.get(pid);
        group?.setPassThrough(on);
        return !!group;
    }
}

class Group {
    constructor(pid, canvasTitles, paletteTitle, anchor, onDropped) {
        this._pid = pid;
        this._canvasTitles = canvasTitles;
        this._paletteTitle = paletteTitle;
        this._anchor = anchor;
        this._onDropped = onDropped;
        this._canvases = [];
        this._palette = null;
        this._passThrough = false;
        this._paletteAnchored = false;
        this._signals = [];
        this._sources = new Set();
        this._destroyed = false;
    }

    // Waits for every window, then establishes the invariants.
    async attach() {
        const deadline = GLib.get_monotonic_time() + FIND_TIMEOUT_MS * 1000;
        for (;;) {
            if (this._destroyed)
                return false;
            if (this._findWindows())
                break;
            if (GLib.get_monotonic_time() > deadline)
                return false;
            await new Promise(resolve => this._later(50, resolve));
        }

        for (const canvas of this._canvases) {
            const actor = canvas.get_compositor_private();
            if (actor)
                this._connect(actor, 'child-added', () => this._applyPassThrough());
            this._connect(canvas, 'position-changed', () => this._cover(canvas));
            this._connect(canvas, 'size-changed', () => this._cover(canvas));
            this._connect(canvas, 'unmanaged', () => this.destroy());
            this._cover(canvas);
        }
        const palette = this._palette;
        this._connect(palette, 'unmanaged', () => this.destroy());
        // Until the palette has been placed once, Mutter's own placement may
        // still move it; after that it's wherever the user drags it.
        this._connect(palette, 'position-changed', () => this._anchorPalette());
        this._connect(palette, 'size-changed', () => this._anchorPalette());
        palette.make_above();
        palette.stick();
        this._anchorPalette();

        this._connect(global.display, 'restacked', () => this._keepPaletteOnTop());
        this._connect(global.display, 'workareas-changed', () => {
            this._canvases.forEach(canvas => this._cover(canvas));
        });
        this._keepPaletteOnTop();
        this._applyPassThrough();
        return true;
    }

    setPassThrough(on) {
        this._passThrough = on;
        this._applyPassThrough();
    }

    destroy() {
        if (this._destroyed)
            return;
        this._destroyed = true;
        for (const [object, id] of this._signals)
            object.disconnect(id);
        this._signals = [];
        for (const id of this._sources)
            GLib.source_remove(id);
        this._sources.clear();
        // Leave surviving windows taking input again.
        this._passThrough = false;
        this._applyPassThrough();
        this._onDropped();
    }

    _findWindows() {
        const mine = global.get_window_actors()
            .map(actor => actor.meta_window)
            .filter(w => w.get_pid() === this._pid);
        const canvases = this._canvasTitles.map(t => mine.find(w => w.get_title() === t));
        const palette = mine.find(w => w.get_title() === this._paletteTitle);
        if (canvases.some(c => !c) || !palette)
            return false;
        this._canvases = canvases;
        this._palette = palette;
        return true;
    }

    // Invariant 1. Only acts when the window is off target, so its own moves
    // don't loop.
    _cover(canvas) {
        if (this._destroyed)
            return;
        const area = Main.layoutManager.getWorkAreaForMonitor(canvas.get_monitor());
        if (canvas.is_fullscreen())
            canvas.unmake_fullscreen();
        if (canvas.get_maximized())
            canvas.unmaximize(Meta.MaximizeFlags.BOTH);
        // The layer, not just the flag: a window that was (auto-)maximized
        // when it became "above" keeps the normal layer after unmaximizing.
        if (canvas.get_layer() !== Meta.StackLayer.TOP) {
            if (canvas.is_above())
                canvas.unmake_above();
            canvas.make_above();
        }
        if (!canvas.is_on_all_workspaces())
            canvas.stick();
        const r = canvas.get_frame_rect();
        if (r.x !== area.x || r.y !== area.y || r.width !== area.width || r.height !== area.height)
            canvas.move_resize_frame(true, area.x, area.y, area.width, area.height);
    }

    _anchorPalette() {
        if (this._destroyed || this._paletteAnchored)
            return;
        const palette = this._palette;
        const area = Main.layoutManager.getWorkAreaForMonitor(palette.get_monitor());
        const frame = palette.get_frame_rect();
        if (frame.width <= 1 || frame.height <= 1)
            return; // not laid out yet; size-changed comes back here
        const a = this._anchor;
        const x = a.endsWith('left') ? area.x + EDGE
            : a.endsWith('right') ? area.x + area.width - frame.width - EDGE
                : area.x + Math.round((area.width - frame.width) / 2);
        const y = a.startsWith('bottom')
            ? area.y + area.height - frame.height - EDGE
            : area.y + EDGE;
        if (frame.x === x && frame.y === y)
            this._paletteAnchored = true;
        else
            palette.move_frame(true, x, y);
    }

    // Invariant 2.
    _keepPaletteOnTop() {
        if (this._destroyed)
            return;
        const order = global.display.sort_windows_by_stacking([...this._canvases, this._palette]);
        if (order[order.length - 1] !== this._palette)
            this._palette.raise();
    }

    // Invariant 3: every actor of the canvases, so a surface added later
    // (when the canvas is shown again) can't take input either.
    _applyPassThrough() {
        const reactive = !this._passThrough;
        const set = actor => {
            actor.reactive = reactive;
            for (const child of actor.get_children())
                set(child);
        };
        for (const canvas of this._canvases) {
            const actor = canvas.get_compositor_private();
            if (actor)
                set(actor);
        }
    }

    _connect(object, signal, handler) {
        this._signals.push([object, object.connect(signal, handler)]);
    }

    _later(ms, callback) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._sources.delete(id);
            callback();
            return GLib.SOURCE_REMOVE;
        });
        this._sources.add(id);
    }
}
