// The Notch: takes the top bar clock's place and shows the time, the
// Pomodoro countdown or the song playing. A click opens Kairo's Notch panel
// below it; right-click (or Super+M) still opens GNOME's calendar and
// notifications, whose button the Notch lives in.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Players} from './mpris.js';

const PHASE_COLORS = {
    'focus': '#F0506E',
    'short-break': '#42C7B7',
    'long-break': '#A78BFA',
};

export class Notch {
    /** `open()` opens Kairo's Notch panel. */
    constructor(open) {
        this._open = open;
        this._pomodoro = null;
        this._tickId = 0;
        this._dateMenu = Main.panel.statusArea.dateMenu;
        this._clock = this._dateMenu._clockDisplay;

        this._dot = new St.Widget({style: 'width: 8px; height: 8px; border-radius: 4px;', y_align: Clutter.ActorAlign.CENTER, visible: false});
        this._icon = new St.Icon({icon_size: 14, y_align: Clutter.ActorAlign.CENTER, visible: false});
        this._time = new St.Label({y_align: Clutter.ActorAlign.CENTER, style: 'font-weight: bold;'});
        this._activity = new St.Label({y_align: Clutter.ActorAlign.CENTER, visible: false, style: 'max-width: 260px; color: rgba(217, 222, 232, 0.8);'});
        this._activity.clutter_text.ellipsize = 3; // Pango.EllipsizeMode.END
        this.actor = new St.BoxLayout({
            style: 'background-color: #0B0D11; border: 1px solid rgba(217, 222, 232, 0.10); ' +
                'border-radius: 999px; padding: 2px 14px; spacing: 8px; color: #D9DEE8;',
            y_align: Clutter.ActorAlign.CENTER,
        });
        for (const child of [this._dot, this._icon, this._time, this._activity])
            this.actor.add_child(child);

        this._clock.get_parent().insert_child_above(this.actor, this._clock);
        this._clock.hide();
        this._clockId = this._clock.connect('notify::text', () => this._update());
        // Left click opens Kairo; the rest goes on to GNOME's menu.
        this._eventId = this._dateMenu.connect('captured-event', (_, event) => {
            const type = event.type();
            if ((type === Clutter.EventType.BUTTON_PRESS && event.get_button() === Clutter.BUTTON_PRIMARY) ||
                type === Clutter.EventType.TOUCH_BEGIN) {
                this._open();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });
        this._players = new Players(() => this._update());
        this._update();
    }

    destroy() {
        this._players.destroy();
        if (this._tickId)
            GLib.source_remove(this._tickId);
        this._dateMenu.disconnect(this._eventId);
        this._clock.disconnect(this._clockId);
        this._clock.show();
        this.actor.destroy();
    }

    /** kairod's Pomodoro property. */
    setPomodoro([phase, running, endsAt, left, , , started]) {
        this._pomodoro = {phase, running, endsAt, left, started};
        if (running && !this._tickId) {
            this._tickId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 1, () => {
                this._update();
                return GLib.SOURCE_CONTINUE;
            });
        } else if (!running && this._tickId) {
            GLib.source_remove(this._tickId);
            this._tickId = 0;
        }
        this._update();
    }

    _update() {
        this._time.text = this._clock.text;
        const p = this._pomodoro;
        const song = this._players.playing();
        this._dot.visible = this._icon.visible = this._activity.visible = false;
        if (p?.started) {
            const ms = p.running ? Math.max(0, p.endsAt - Date.now()) : p.left;
            const secs = Math.ceil(ms / 1000);
            const text = `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`;
            this._dot.set_style(`width: 8px; height: 8px; border-radius: 4px; background-color: ${PHASE_COLORS[p.phase]};` +
                (p.running ? '' : ' opacity: 0.5;'));
            this._dot.visible = true;
            this._activity.text = p.running ? text : `${text} · paused`;
            this._activity.visible = true;
        } else if (song) {
            this._icon.icon_name = 'audio-x-generic-symbolic';
            this._icon.visible = true;
            this._activity.text = song.artist ? `${song.title} — ${song.artist}` : song.title;
            this._activity.visible = true;
        }
    }
}
