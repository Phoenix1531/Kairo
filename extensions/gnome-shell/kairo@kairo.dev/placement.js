// Centers Kairo's popups (the Quick Launcher) on the screen in use, and
// hangs the Notch's panel under the top bar, when they open: Wayland apps
// can't place their own windows, and Mutter would put them wherever
// there's room. Also keeps the Notch's panel out of the dock and Alt+Tab:
// it's part of the top bar, not an app window.

import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const APP_ID = 'dev.kairo.Kairo';
const CENTERED = new Set(['Quick Launcher']);
// Hangs from the top bar's middle, under the Notch.
const UNDER_NOTCH = 'Kairo Notch';
// Sits at the bottom middle while you speak, out of the way of the text.
const AT_BOTTOM = 'Voice Typing';
// Parts of the desktop rather than app windows: kept out of the dock.
const NOT_APPS = new Set([UNDER_NOTCH, AT_BOTTOM]);

const getRunning = Shell.AppSystem.prototype.get_running;

export class Placement {
    constructor() {
        // Wayland apps can't ask to skip the taskbar and Mutter won't let
        // us set it, so Kairo isn't "running" while the panel is its only
        // window. The dock and Alt+Tab ask through here.
        Shell.AppSystem.prototype.get_running = function () {
            const panel = w => w.get_gtk_application_id() === APP_ID && NOT_APPS.has(w.get_title());
            return getRunning.call(this).filter(app => !app.get_windows().every(panel));
        };
        this._createdId = global.display.connect('window-created', (_display, window) => {
            // Where you were typing, before the new window can take focus.
            const before = global.display.focus_window;
            // The app id, title and size are only final once it first shows.
            const shownId = window.connect('shown', () => {
                window.disconnect(shownId);
                if (window.get_gtk_application_id() !== APP_ID)
                    return;
                this._refreshDock();
                window.connect('unmanaged', () => this._refreshDock());
                if (CENTERED.has(window.get_title()))
                    this._center(window);
                if (window.get_title() === UNDER_NOTCH)
                    this._underNotch(window);
                if (window.get_title() === AT_BOTTOM)
                    this._atBottom(window, before);
            });
        });
    }

    destroy() {
        Shell.AppSystem.prototype.get_running = getRunning;
        global.display.disconnect(this._createdId);
        if (this._restackedId)
            global.display.disconnect(this._restackedId);
    }

    // Kairo's real state doesn't change when the hub opens beside the panel
    // (it was already running), so the dock and Alt+Tab would keep hiding it
    // until something else made them ask get_running again.
    _refreshDock() {
        const appSystem = Shell.AppSystem.get_default();
        const app = appSystem.lookup_app(`${APP_ID}.desktop`);
        if (app)
            GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
                appSystem.emit('app-state-changed', app);
                return GLib.SOURCE_REMOVE;
            });
    }

    _underNotch(window) {
        const monitor = Main.layoutManager.primaryMonitor;
        const frame = window.get_frame_rect();
        window.move_frame(true, monitor.x + Math.round((monitor.width - frame.width) / 2),
            monitor.y + Main.panel.height + 6);
        // Opened by a click on the Notch, which no app can hand focus to.
        this._activate(window);
        // Pinned, it stays open while you use other apps, so it must stay
        // above them, full-screen ones included: always on top, and raised
        // again whenever another window goes over it.
        window.make_above();
        this._restackedId ??= global.display.connect('restacked', () => this._keepOnTop());
        window.connect('unmanaged', () => {
            if (this._restackedId && !this._notchPanel()) {
                global.display.disconnect(this._restackedId);
                this._restackedId = 0;
            }
        });
    }

    _notchPanel() {
        return global.get_window_actors().map(a => a.meta_window)
            .find(w => !w.is_hidden() && w.get_gtk_application_id() === APP_ID && w.get_title() === UNDER_NOTCH);
    }

    _keepOnTop() {
        const panel = this._notchPanel();
        if (!panel)
            return;
        const windows = global.get_window_actors().map(a => a.meta_window).filter(w => !w.is_override_redirect());
        // Only when something is over it, or raising would restack forever.
        if (global.display.sort_windows_by_stacking(windows).at(-1) !== panel)
            panel.raise();
    }

    _atBottom(window, before) {
        const area = Main.layoutManager.getWorkAreaForMonitor(global.display.get_current_monitor());
        const frame = window.get_frame_rect();
        window.move_frame(true, area.x + Math.round((area.width - frame.width) / 2),
            area.y + area.height - frame.height - 32);
        this._activate(window);
        // The text goes where you were typing, so focus must go back there,
        // not to whichever window GNOME would pick. Unless you clicked
        // somewhere else, which is why it closed.
        window.connect('unmanaged', () => {
            const now = global.display.focus_window;
            const stillOurs = !now || now === window;
            const alive = before && global.get_window_actors().some(a => a.meta_window === before);
            if (stillOurs && alive)
                Main.activateWindow(before);
        });
    }

    // Right after a window shows Mutter can still refuse it focus; try a
    // few frames.
    _activate(window) {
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
