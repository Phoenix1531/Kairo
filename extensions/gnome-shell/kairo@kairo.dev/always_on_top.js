// Always On Top: keeps the windows you pin above all others, with a border
// around each, following kairod's AlwaysOnTop property. It's GNOME's own
// "Always on Top" flag (the title bar menu's), so unpinning there works too.
//
// Mutter keeps maximized and fullscreen windows in the normal layer whatever
// the flag says; those show no border until they're restored and on top.

import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Of GNOME's windows, which has 12 to 15; the border goes around it.
const CORNER_RADIUS = 12;

// GNOME disables extensions whenever the screen locks. What was pinned then
// waits here, and is pinned again once the extension is back and kairod says
// Always On Top is still on.
let waiting = new Set();

const covers = window => window.get_maximized() === Meta.MaximizeFlags.BOTH || window.is_fullscreen();

export class AlwaysOnTop {
    constructor() {
        // Off until kairod says otherwise.
        this._settings = {enabled: false, border: true, color: '#A78BFA', thickness: 3};
        // Meta.Window → {border, signals}
        this._pins = new Map();
    }

    destroy() {
        waiting = new Set(this._pins.keys());
        this._unpinAll();
    }

    /** kairod's AlwaysOnTop property: [on, show a border, color, thickness]. */
    apply([enabled, border, color, thickness]) {
        this._settings = {enabled, border, color, thickness};
        if (enabled) {
            const open = new Set(global.get_window_actors().map(a => a.meta_window));
            for (const window of waiting) {
                if (open.has(window))
                    this._pin(window);
            }
        } else {
            this._unpinAll();
        }
        waiting.clear();
        for (const window of this._pins.keys())
            this._draw(window);
    }

    /** Pins the focused window, or unpins it. */
    toggle() {
        // A dialog belongs to its window: pin that, and it comes along.
        const window = global.display.focus_window?.find_root_ancestor();
        if (!this._settings.enabled || window?.get_window_type() !== Meta.WindowType.NORMAL)
            return;
        if (this._pins.has(window) || window.is_above()) {
            this._unpin(window);
            window.unmake_above();
            this._say(window, 'Unpinned');
        } else {
            this._pin(window);
            this._say(window, covers(window) ? 'On top once it’s not maximized' : 'Always on top');
        }
    }

    _pin(window) {
        if (this._pins.has(window))
            return;
        const border = new St.Widget({reactive: false});
        // In the window's own actor it moves, minimizes, changes workspace
        // and stacks with the window by itself.
        window.get_compositor_private().add_child(border);
        const signals = [
            window.connect('size-changed', () => this._draw(window)),
            window.connect('position-changed', () => this._draw(window)),
            window.connect('notify::fullscreen', () => this._draw(window)),
            // Unpinned from the title bar menu.
            window.connect('notify::above', () => {
                if (!window.is_above())
                    this._unpin(window);
            }),
            window.connect('unmanaging', () => this._unpin(window)),
        ];
        this._pins.set(window, {border, signals});
        this._draw(window);
    }

    // Forgets the window and its border; the caller clears the flag.
    _unpin(window) {
        const pin = this._pins.get(window);
        if (!pin)
            return;
        this._pins.delete(window);
        pin.signals.forEach(id => window.disconnect(id));
        pin.border.destroy();
    }

    _unpinAll() {
        for (const window of [...this._pins.keys()]) {
            this._unpin(window);
            window.unmake_above();
        }
    }

    _draw(window) {
        // Not before: a window flagged while maximized stays in the normal
        // layer even once it's restored.
        if (!covers(window) && !window.is_above())
            window.make_above();
        const {border} = this._pins.get(window);
        const {border: show, color, thickness} = this._settings;
        border.visible = show && !covers(window);
        if (!border.visible)
            return;
        // St scales the style's pixels on a 200% display; positions it doesn't.
        const t = thickness * St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const frame = window.get_frame_rect();
        const buffer = window.get_buffer_rect();
        border.set_style(`border: ${thickness}px solid ${color}; border-radius: ${CORNER_RADIUS + thickness}px;`);
        // Mutter scales what's inside a Wayland window by 2 on a 200% display.
        // Everything here is in screen pixels already, so scale it back.
        const k = window.get_compositor_private().get_child_transform().get_x_scale();
        border.set_scale(1 / k, 1 / k);
        border.set_position((frame.x - buffer.x - t) / k, (frame.y - buffer.y - t) / k);
        border.set_size(frame.width + 2 * t, frame.height + 2 * t);
    }

    // Says what happened when no border shows it.
    _say(window, text) {
        if (this._settings.border && !covers(window))
            return;
        Main.osdWindowManager.show(window.get_monitor(), Gio.ThemedIcon.new('view-pin-symbolic'), text, null, null);
    }
}
