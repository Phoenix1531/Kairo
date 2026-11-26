// Follows media players (MPRIS: Spotify, browsers, Rhythmbox, Kairo's own
// player) and tells the Notch what's playing.

import Gio from 'gi://Gio';

const PREFIX = 'org.mpris.MediaPlayer2.';

export class Players {
    /** `onChange()` runs whenever what's playing may have changed. */
    constructor(onChange) {
        this._onChange = onChange;
        this._proxies = new Map();
        this._cancellable = new Gio.Cancellable();
        this._ownerId = Gio.DBus.session.signal_subscribe(
            'org.freedesktop.DBus', 'org.freedesktop.DBus', 'NameOwnerChanged', '/org/freedesktop/DBus',
            null, Gio.DBusSignalFlags.NONE, (...args) => {
                const [name, , owner] = args[5].deepUnpack();
                if (!name.startsWith(PREFIX))
                    return;
                if (owner)
                    this._add(name);
                else
                    this._remove(name);
            });
        Gio.DBus.session.call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
            'ListNames', null, null, Gio.DBusCallFlags.NONE, -1, this._cancellable, (conn, result) => {
                try {
                    const [names] = conn.call_finish(result).deepUnpack();
                    names.filter(n => n.startsWith(PREFIX)).forEach(n => this._add(n));
                } catch (e) {
                    if (!this._cancellable.is_cancelled())
                        console.warn(`Kairo: listing media players: ${e.message}`);
                }
            });
    }

    destroy() {
        this._cancellable.cancel();
        Gio.DBus.session.signal_unsubscribe(this._ownerId);
        for (const name of [...this._proxies.keys()])
            this._remove(name);
    }

    /** The playing player's {title, artist}, else null. */
    playing() {
        for (const proxy of this._proxies.values()) {
            if (proxy.get_cached_property('PlaybackStatus')?.unpack() !== 'Playing')
                continue;
            const meta = proxy.get_cached_property('Metadata')?.deepUnpack() ?? {};
            const title = meta['xesam:title']?.unpack() ?? '';
            const artists = meta['xesam:artist']?.deepUnpack() ?? [];
            if (title)
                return {title, artist: artists.join(', ')};
        }
        return null;
    }

    _add(name) {
        if (this._proxies.has(name))
            return;
        Gio.DBusProxy.new(Gio.DBus.session, Gio.DBusProxyFlags.GET_INVALIDATED_PROPERTIES, null, name,
            '/org/mpris/MediaPlayer2', 'org.mpris.MediaPlayer2.Player', this._cancellable, (_, result) => {
                let proxy;
                try {
                    proxy = Gio.DBusProxy.new_finish(result);
                } catch {
                    return;
                }
                if (this._cancellable.is_cancelled())
                    return;
                proxy._kairoId = proxy.connect('g-properties-changed', () => this._onChange());
                this._proxies.set(name, proxy);
                this._onChange();
            });
    }

    _remove(name) {
        const proxy = this._proxies.get(name);
        if (!proxy)
            return;
        proxy.disconnect(proxy._kairoId);
        this._proxies.delete(name);
        this._onChange();
    }
}
