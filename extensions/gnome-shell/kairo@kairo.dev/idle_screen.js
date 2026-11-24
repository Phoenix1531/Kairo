// Idle Screen: after some minutes without input, a calm animated screen
// over every monitor, in one of five styles: a drifting clock, the user's
// text in 3D, aurora lights, a bouncing logo, or photos from Pictures.
// Whatever moves keeps moving (no burn-in). Drawn here because only the
// Shell can cover the top bar and fullscreen windows.
//
// It never takes input: no grab and nothing reactive, so the first key or
// click still reaches the app underneath, and any input ends it (Mutter's
// idle monitor). It steps aside for whatever keeps the screen in use
// (session.js) and for the lock screen, where GNOME disables extensions.
// Settings come from kairod's IdleScreen property.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Graphene from 'gi://Graphene';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {fullscreenWindow, idleInhibited, mediaPlaying} from './session.js';

// While something keeps the screen in use, look again this often.
const RECHECK_MS = 30 * 1000;
// The clock moves this often, taking MOVE_MS: the only animation, so the
// GPU idles in between.
const MOVE_EVERY_S = 60;
const MOVE_MS = 4000;
const FADE_IN_MS = 1500;
const FADE_OUT_MS = 120;
// A preview ignores input this long: the click that started it.
const PREVIEW_GRACE_MS = 1500;
const IRIS = '167, 139, 250';
// The Eclipse palette's accents, for aurora lights and the bouncing logo.
const ACCENTS = ['167, 139, 250', '66, 199, 183', '240, 80, 110', '245, 196, 81', '91, 157, 245'];
// 3D Text: copies stepping back behind the face, and how far it swings.
const DEPTH = 14;
const SWING_DEG = 20;
const SWING_MS = 7000;
// Bouncing logo speed, in pixels a second.
const BOUNCE_SPEED = 90;
// Photos: each shows this long; at most this many are picked from.
const PHOTO_S = 20;
const MAX_PHOTOS = 300;
// Iris at 16% over the near-black background, as an opaque color.
const GLOW = '#241F36';

export class IdleScreen {
    constructor() {
        this._monitor = global.backend.get_core_idle_monitor();
        this._delayMs = 0;
        this._style = 'clock';
        this._text = '';
        // Bumped when hidden, so a chained animation stops.
        this._generation = 0;
        this._idleWatch = 0;
        this._activeWatch = 0;
        this._sources = new Set();
        this._layers = [];
        this._monitorsId = Main.layoutManager.connect('monitors-changed', () => this._hide());
        this._interface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    }

    destroy() {
        this._destroyed = true;
        Main.layoutManager.disconnect(this._monitorsId);
        this._unwatch();
        this._hide();
    }

    /** kairod's IdleScreen property: [enabled, minutes, style, text, photos folder]. */
    apply([enabled, minutes, style = 'clock', text = '', photosDir = '']) {
        this._style = style;
        this._text = text;
        this._photosDir = photosDir;
        this._unwatch();
        this._delayMs = enabled && minutes > 0 ? minutes * 60 * 1000 : 0;
        if (this._delayMs)
            this._idleWatch = this._monitor.add_idle_watch(this._delayMs, () => this._onIdle());
    }

    /** Shows it now, until input (the hub's "Try it"). */
    preview() {
        this._show(PREVIEW_GRACE_MS);
    }

    _unwatch() {
        if (this._idleWatch)
            this._monitor.remove_watch(this._idleWatch);
        this._idleWatch = 0;
    }

    async _onIdle() {
        if (this._layers.length || this._destroyed)
            return;
        const busy = fullscreenWindow() || await idleInhibited() || await mediaPlaying();
        if (this._destroyed || !this._delayMs)
            return;
        // Input meanwhile: the next idle period starts over.
        if (this._monitor.get_idletime() < this._delayMs)
            return;
        if (busy)
            this._later(RECHECK_MS, () => this._onIdle());
        else
            this._show(0);
    }

    _show(graceMs) {
        if (this._layers.length)
            return;
        const primary = Main.layoutManager.primaryMonitor;
        for (const m of Main.layoutManager.monitors) {
            const layer = new St.Widget({
                x: m.x, y: m.y, width: m.width, height: m.height,
                reactive: false,
                opacity: 0,
                // Opaque both ends: nothing of the desktop shows through.
                style: 'background-color: #0B0D11;' +
                    'background-gradient-direction: radial;' +
                    `background-gradient-start: ${GLOW};` +
                    'background-gradient-end: #0B0D11;',
            });
            Main.uiGroup.add_child(layer);
            layer.ease({opacity: 255, duration: FADE_IN_MS, mode: Clutter.AnimationMode.EASE_OUT_QUAD});
            this._layers.push(layer);
            if (m !== primary)
                continue;
            const style = {
                text: () => this._addText(layer, m),
                aurora: () => this._addAurora(layer, m),
                bounce: () => this._addBounce(layer, m),
                photos: () => this._addPhotos(layer, m),
            }[this._style] ?? (() => this._addClock(layer, m));
            style();
        }
        this._later(graceMs, () => {
            this._activeWatch = this._monitor.add_user_active_watch(() => {
                this._activeWatch = 0;
                this._hide();
            });
        });
    }

    // Clock: the time and date, moving to a new spot every minute.
    _addClock(layer, monitor) {
        const time = new St.Label({style: 'font-size: 96px; font-weight: 300; color: #D9DEE8;'});
        const date = new St.Label({style: `font-size: 22px; color: rgba(${IRIS}, 0.9);`});
        const clock = new St.BoxLayout({vertical: true, style: 'spacing: 4px;'});
        clock.add_child(time);
        clock.add_child(date);
        layer.add_child(clock);
        this._keepTime(time, date);
        this._drift(clock, monitor);
    }

    // 3D Text: the user's text extruded in depth (copies stepping back and
    // darkening behind the face), swinging slowly in perspective, and
    // drifting like the clock.
    _addText(layer, monitor) {
        const text = this._text.trim() || 'Kairo';
        const group = new Clutter.Actor();
        for (let i = DEPTH; i >= 0; i--) {
            // Deep iris at the back, lighter toward the face; the face mist.
            const shade = i === 0
                ? '#EEF0F6'
                : `rgba(${IRIS}, ${(0.25 + 0.6 * (1 - i / DEPTH)).toFixed(2)})`;
            group.add_child(new St.Label({
                text,
                x: i * 1.5,
                y: i * 1.5,
                style: `font-size: 120px; font-weight: 800; color: ${shade};`,
            }));
        }
        layer.add_child(group);
        group.set_pivot_point(0.5, 0.5);
        let side = 1;
        const swing = () => {
            side = -side;
            group.ease({
                rotation_angle_y: side * SWING_DEG,
                rotation_angle_x: side * SWING_DEG / 4,
                duration: SWING_MS,
                mode: Clutter.AnimationMode.EASE_IN_OUT_SINE,
            });
        };
        swing();
        this._every(SWING_MS / 1000, swing);
        this._drift(group, monitor);
    }

    // Aurora: large soft lights in the palette's colors drifting across a
    // dark sky, and a small clock.
    _addAurora(layer, monitor) {
        layer.style = 'background-color: #070910;';
        const size = Math.round(Math.max(monitor.width, monitor.height) * 0.7);
        const generation = this._generation;
        ACCENTS.slice(0, 3).forEach((rgb, i) => {
            const light = new St.Widget({
                width: size,
                height: size,
                style: 'background-gradient-direction: radial;' +
                    `background-gradient-start: rgba(${rgb}, 0.35);` +
                    'background-gradient-end: rgba(7, 9, 16, 0);',
            });
            layer.add_child(light);
            const spot = () => [
                Math.random() * (monitor.width - size / 2) - size / 4,
                Math.random() * (monitor.height - size / 2) - size / 4,
            ];
            const go = () => {
                if (generation !== this._generation)
                    return;
                const [x, y] = spot();
                light.ease({
                    x, y,
                    duration: 14000 + i * 3000,
                    mode: Clutter.AnimationMode.EASE_IN_OUT_SINE,
                    onComplete: go,
                });
            };
            light.set_position(...spot());
            go();
        });
        this._smallClock(layer, monitor);
    }

    // Bounce: the Kairo name gliding across the screen, changing color at
    // each wall.
    _addBounce(layer, monitor) {
        const style = color => `font-size: 72px; font-weight: 800; color: rgb(${ACCENTS[color]});`;
        const logo = new St.Label({text: 'Kairo', style: style(0)});
        layer.add_child(logo);
        const [w, h] = logo.get_preferred_size().slice(2);
        const generation = this._generation;
        let x = Math.random() * (monitor.width - w);
        let y = Math.random() * (monitor.height - h);
        let [dx, dy] = [1, 1];
        let color = 0;
        logo.set_position(x, y);
        const leg = () => {
            if (generation !== this._generation)
                return;
            // Seconds to the nearer wall along the current direction.
            const tx = (dx > 0 ? monitor.width - w - x : x) / BOUNCE_SPEED;
            const ty = (dy > 0 ? monitor.height - h - y : y) / BOUNCE_SPEED;
            const t = Math.max(Math.min(tx, ty), 0.05);
            x += dx * t * BOUNCE_SPEED;
            y += dy * t * BOUNCE_SPEED;
            logo.ease({
                x, y,
                duration: t * 1000,
                mode: Clutter.AnimationMode.LINEAR,
                onComplete: () => {
                    if (tx <= ty)
                        dx = -dx;
                    if (ty <= tx)
                        dy = -dy;
                    color = (color + 1) % ACCENTS.length;
                    logo.style = style(color);
                    leg();
                },
            });
        };
        leg();
    }

    // Photos: pictures from the chosen folder (Pictures unless set) and the folders in it, one
    // at a time, cross-fading and slowly zooming. Without any, the clock.
    _addPhotos(layer, monitor) {
        const photos = findPhotos(this._photosDir);
        if (!photos.length) {
            this._addClock(layer, monitor);
            return;
        }
        layer.style = 'background-color: #000;';
        let shown = null;
        const next = () => {
            const file = photos[Math.floor(Math.random() * photos.length)];
            const photo = new St.Widget({
                width: monitor.width,
                height: monitor.height,
                opacity: 0,
                pivot_point: new Graphene.Point({x: 0.5, y: 0.5}),
                style: `background-image: url("${file.get_uri()}");` +
                    'background-size: cover; background-position: center;',
            });
            // Under the corner clock.
            layer.insert_child_at_index(photo, 0);
            photo.ease({opacity: 255, duration: 2000, mode: Clutter.AnimationMode.EASE_IN_OUT_QUAD});
            photo.ease({
                scale_x: 1.06,
                scale_y: 1.06,
                duration: (PHOTO_S + 4) * 1000,
                mode: Clutter.AnimationMode.LINEAR,
            });
            const old = shown;
            shown = photo;
            old?.ease({
                opacity: 0,
                duration: 2000,
                mode: Clutter.AnimationMode.EASE_IN_OUT_QUAD,
                onStopped: () => old.destroy(),
            });
        };
        next();
        this._every(PHOTO_S, next);
        this._smallClock(layer, monitor);
    }

    // A small time in the bottom-left corner, for the styles without a clock.
    _smallClock(layer, monitor) {
        const time = new St.Label({
            style: 'font-size: 28px; font-weight: 300; color: rgba(238, 240, 246, 0.85);' +
                'text-shadow: 0 1px 6px rgba(0, 0, 0, 0.6);',
        });
        layer.add_child(time);
        this._keepTime(time, null);
        time.set_position(48, monitor.height - 88);
    }

    // Keeps `time` (and `date`, if given) current, rewriting only on change.
    _keepTime(time, date) {
        const tick = () => {
            const now = GLib.DateTime.new_now_local();
            const h12 = this._interface.get_string('clock-format') === '12h';
            const text = now.format(h12 ? '%l:%M %p' : '%H:%M').trim();
            if (time.text !== text)
                time.text = text;
            const day = now.format('%A, %B %-d');
            if (date && date.text !== day)
                date.text = day;
        };
        tick();
        this._every(1, tick);
    }

    // Puts `actor` somewhere on `monitor`, moving it to a new spot every
    // minute: nothing stays still long enough to burn in.
    _drift(actor, monitor) {
        const place = animate => {
            const [w, h] = actor.get_preferred_size().slice(2);
            const x = Math.round(Math.random() * Math.max(monitor.width - w - 120, 0)) + 60;
            const y = Math.round(Math.random() * Math.max(monitor.height - h - 120, 0)) + 60;
            if (animate)
                actor.ease({x, y, duration: MOVE_MS, mode: Clutter.AnimationMode.EASE_IN_OUT_SINE});
            else
                actor.set_position(x, y);
        };
        place(false);
        this._every(MOVE_EVERY_S, () => place(true));
    }

    _hide() {
        if (this._activeWatch)
            this._monitor.remove_watch(this._activeWatch);
        this._activeWatch = 0;
        for (const id of this._sources)
            GLib.source_remove(id);
        this._sources.clear();
        this._generation++;
        for (const layer of this._layers) {
            layer.ease({
                opacity: 0, duration: FADE_OUT_MS, mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onStopped: () => layer.destroy(),
            });
        }
        this._layers = [];
    }

    _later(ms, callback) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._sources.delete(id);
            callback();
            return GLib.SOURCE_REMOVE;
        });
        this._sources.add(id);
    }

    _every(seconds, callback) {
        const id = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, seconds, () => {
            callback();
            return GLib.SOURCE_CONTINUE;
        });
        this._sources.add(id);
    }
}

// Up to MAX_PHOTOS pictures in `dir` (or Pictures) and the folders in it.
function findPhotos(dir) {
    const root = dir || GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_PICTURES);
    if (!root)
        return [];
    const found = [];
    const scan = (dir, depth) => {
        let entries;
        try {
            entries = dir.enumerate_children('standard::name,standard::type,standard::content-type',
                Gio.FileQueryInfoFlags.NONE, null);
        } catch {
            return;
        }
        let info;
        while ((info = entries.next_file(null)) && found.length < MAX_PHOTOS) {
            const child = dir.get_child(info.get_name());
            if (info.get_file_type() === Gio.FileType.DIRECTORY) {
                if (depth > 0 && !info.get_name().startsWith('.'))
                    scan(child, depth - 1);
            } else if (['image/jpeg', 'image/png', 'image/webp'].includes(info.get_content_type())) {
                found.push(child);
            }
        }
        entries.close(null);
    };
    scan(Gio.File.new_for_path(root), 1);
    return found;
}
