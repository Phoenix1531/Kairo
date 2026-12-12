// Screen Time: tells kairod which app has focus, and when nothing should
// count: idle (unless an app such as a video player keeps the screen on),
// the lock screen (GNOME disables extensions there), no window. Only app
// ids are sent, never window titles; kairod drops them when Screen Time is
// off.

import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import {idleInhibited} from './session.js';

// No input for this long is idle. Under kairod's HOLD_SECS, which keeps
// that much recent time unwritten so it can still be taken back.
const IDLE_MS = 5 * 60 * 1000;
// While an app inhibits idling, check again this often.
const INHIBIT_RECHECK_S = 60;

export class ScreenTime {
    /** `send(app, idleSecs)` calls kairod's ScreenTimeFocus. */
    constructor(send) {
        this._send = send;
        this._idle = false;
        this._recheckId = 0;
        this._activeWatch = 0;
        this._tracker = Shell.WindowTracker.get_default();
        this._focusId = this._tracker.connect('notify::focus-app', () => this.report());
        this._monitor = global.backend.get_core_idle_monitor();
        this._idleWatch = this._monitor.add_idle_watch(IDLE_MS, () => this._onIdle());
        this.report();
    }

    destroy() {
        this._tracker.disconnect(this._focusId);
        this._monitor.remove_watch(this._idleWatch);
        if (this._activeWatch)
            this._monitor.remove_watch(this._activeWatch);
        if (this._recheckId)
            GLib.source_remove(this._recheckId);
        this._destroyed = true;
        // Locking or logging out: stop counting.
        this._send('', 0);
    }

    /** Reports the focused app (again: kairod may have restarted). */
    report() {
        if (!this._idle && !this._destroyed && !this._suspended)
            this._send(this._appId(), 0);
    }

    /**
     * Whether Kairo is on at all (the hub's master switch). While off, nothing
     * is reported, and turning it back on reports what has focus since kairod
     * saw nothing in between.
     */
    setActive(on) {
        if (on === !this._suspended)
            return;
        this._suspended = !on;
        // Let kairod close (or restart) the span it was counting.
        this._send('', 0);
        if (on)
            this.report();
    }

    _appId() {
        const app = this._tracker.focus_app;
        if (!app)
            return '';
        // Windows GNOME can't match to an app get a per-window id; their
        // class is the stable name.
        if (app.is_window_backed()) {
            const wmClass = global.display.focus_window?.get_wm_class();
            return wmClass ? `wmclass:${wmClass}` : '';
        }
        return app.get_id();
    }

    _onIdle() {
        this._idle = true;
        this._activeWatch = this._monitor.add_user_active_watch(() => {
            this._activeWatch = 0;
            this._idle = false;
            if (this._recheckId)
                GLib.source_remove(this._recheckId);
            this._recheckId = 0;
            this.report();
        });
        this._checkInhibited(IDLE_MS / 1000);
    }

    // Idle without input, but a video or call may be keeping the screen
    // on: that's still use. `idleSecs` is the time to take back if not.
    async _checkInhibited(idleSecs) {
        const inhibited = await idleInhibited();
        if (!this._idle || this._destroyed)
            return;
        if (!inhibited) {
            this._send('', idleSecs);
            return;
        }
        // Time until the inhibitor goes away counts as use.
        this._recheckId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, INHIBIT_RECHECK_S, () => {
            this._recheckId = 0;
            this._checkInhibited(0);
            return GLib.SOURCE_REMOVE;
        });
    }
}
