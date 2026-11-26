// Centers Kairo's popups (the Quick Launcher) on the screen in use, and
// hangs the Notch's panel under the top bar, when they open: Wayland apps
// can't place their own windows, and Mutter would put them wherever
// there's room.

import GLib from 'gi://GLib';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const APP_ID = 'dev.kairo.Kairo';
const CENTERED = new Set(['Quick Launcher']);
// Hangs from the top bar's middle, under the Notch.
const UNDER_NOTCH = 'Kairo Notch';

export class Placement {
    constructor() {
        this._createdId = global.display.connect('window-created', (_display, window) => {
            // The app id, title and size are only final once it first shows.
            const shownId = window.connect('shown', () => {
                window.disconnect(shownId);
                if (window.get_gtk_application_id() !== APP_ID)
                    return;
                if (CENTERED.has(window.get_title()))
                    this._center(window);
                if (window.get_title() === UNDER_NOTCH)
                    this._underNotch(window);
            });
        });
    }

    destroy() {
        global.display.disconnect(this._createdId);
    }

    _underNotch(window) {
        const monitor = Main.layoutManager.primaryMonitor;
        const frame = window.get_frame_rect();
        window.move_frame(true, monitor.x + Math.round((monitor.width - frame.width) / 2),
            monitor.y + Main.panel.height + 6);
        // Opened by a click on the Notch, which no app can hand focus to.
        // Right after it shows Mutter can still refuse; try a few frames.
        let tries = 0;
        const activate = () => {
            if (global.display.focus_window === window || ++tries > 10 || window.is_hidden())
                return GLib.SOURCE_REMOVE;
            Main.activateWindow(window);
            return GLib.SOURCE_CONTINUE;
        };
        activate();
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 50, activate);
    }

    _center(window) {
        const area = Main.layoutManager.getWorkAreaForMonitor(global.display.get_current_monitor());
        const frame = window.get_frame_rect();
        window.move_frame(true,
            area.x + Math.round((area.width - frame.width) / 2),
            area.y + Math.round((area.height - frame.height) / 2));
    }
}
