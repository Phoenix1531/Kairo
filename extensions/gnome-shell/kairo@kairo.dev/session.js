// What keeps the screen in use without input, for Screen Time and the Idle
// Screen: an app inhibiting idle (browsers and video players do while
// playing), media playing (MPRIS), a fullscreen window (games).

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

// org.gnome.SessionManager's "inhibit idle" flag.
const INHIBIT_IDLE = 8;

function call(name, path, iface, method, args, type) {
    return new Promise(resolve => {
        Gio.DBus.session.call(name, path, iface, method, args, type ? new GLib.VariantType(type) : null,
            Gio.DBusCallFlags.NONE, 2000, null, (connection, result) => {
                try {
                    resolve(connection.call_finish(result).deepUnpack());
                } catch {
                    resolve(null);
                }
            });
    });
}

/** Whether an app asks GNOME not to treat the session as idle. */
export async function idleInhibited() {
    const reply = await call('org.gnome.SessionManager', '/org/gnome/SessionManager',
        'org.gnome.SessionManager', 'IsInhibited', new GLib.Variant('(u)', [INHIBIT_IDLE]), '(b)');
    return reply?.[0] ?? false;
}

/** Whether any MPRIS player (music, video, browser tab) is playing. */
export async function mediaPlaying() {
    const names = await call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
        'ListNames', null, '(as)');
    const players = (names?.[0] ?? []).filter(n => n.startsWith('org.mpris.MediaPlayer2.'));
    const states = await Promise.all(players.map(name => call(name, '/org/mpris/MediaPlayer2',
        'org.freedesktop.DBus.Properties', 'Get',
        new GLib.Variant('(ss)', ['org.mpris.MediaPlayer2.Player', 'PlaybackStatus']), '(v)')));
    return states.some(s => s?.[0]?.deepUnpack?.() === 'Playing');
}

/** Whether a window covers a monitor fullscreen. */
export function fullscreenWindow() {
    const display = global.display;
    for (let i = 0; i < display.get_n_monitors(); i++) {
        if (display.get_monitor_in_fullscreen(i))
            return true;
    }
    return false;
}
