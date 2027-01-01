// Scenario "window-zones": drags one of closing-app.py's windows with and
// without Shift and drops it on zones, on both monitors (the second has its
// own layout, see run.sh), then moves it with Super+Ctrl+arrows. Ubuntu's
// Tiling Assistant runs too where it's installed, and must not take the drop.
// KAIRO_TEST_SCALE=2 checks 200%.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const UUID = 'kairo@kairo.dev';
const GAP = 12;
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
        const seat = Clutter.get_default_backend().get_default_seat();
        this._kb = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._mouse = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._run().catch(e => console.log(`KAIROTEST error ${e}\n${e.stack}`));
    }

    disable() {}

    _check(name, ok, detail = '') {
        console.log(`KAIROTEST check ${ok ? 'ok' : 'FAILED'}: ${name}${detail && ` (${detail})`}`);
    }

    async _until(condition, ms = 3000) {
        for (let t = 0; t < ms && !condition(); t += 50)
            await sleep(50);
        return Boolean(condition());
    }

    async _shot(name) {
        const stream = Gio.File.new_for_path(`${SHOTS}/${name}.png`)
            .replace(null, false, Gio.FileCreateFlags.NONE, null);
        await new Promise((resolve, reject) => new Shell.Screenshot().screenshot(false, stream, (s, r) => {
            try {
                s.screenshot_finish(r);
                resolve();
            } catch (e) {
                reject(e);
            }
        }));
        stream.close(null);
    }

    _tool() {
        return Main.extensionManager.lookup(UUID).stateObj._windowZones;
    }

    _key(key, down) {
        this._kb.notify_keyval(GLib.get_monotonic_time(), key,
            down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
    }

    async _combo(...keys) {
        keys.forEach(k => this._key(k, true));
        await sleep(50);
        keys.reverse().forEach(k => this._key(k, false));
        await sleep(500);
    }

    async _glide(x, y) {
        const [fromX, fromY] = global.get_pointer();
        for (let i = 1; i <= 8; i++) {
            this._mouse.notify_absolute_motion(GLib.get_monotonic_time(),
                fromX + (x - fromX) * i / 8, fromY + (y - fromY) * i / 8);
            await sleep(25);
        }
    }

    // Drags the window by its title bar to a point; `during` runs before the drop.
    async _drag(window, x, y, {shift = true, during = async () => {}} = {}) {
        const frame = window.get_frame_rect();
        await this._glide(frame.x + frame.width / 3, frame.y + 16 * this._s);
        const button = state => this._mouse.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, state);
        button(Clutter.ButtonState.PRESSED);
        await sleep(100);
        // Not right after the press: GTK apps then don't start the move.
        await this._glide(frame.x + frame.width / 3 + 40 * this._s, frame.y + 40 * this._s);
        if (shift)
            this._key(Clutter.KEY_Shift_L, true);
        await this._glide(x, y);
        await sleep(150);
        await during();
        button(Clutter.ButtonState.RELEASED);
        await sleep(50);
        if (shift)
            this._key(Clutter.KEY_Shift_L, false);
        await sleep(700);
    }

    // A zone in pixels, worked out from the layout by hand.
    _rect(monitor, [x, y, w, h]) {
        const work = Main.layoutManager.getWorkAreaForMonitor(monitor);
        const gap = GAP * this._s;
        const at = (v, from, size) => from + Math.round(v * size / 10000);
        const inset = v => v === 0 || v === 10000 ? gap : gap / 2;
        const left = at(x, work.x, work.width) + inset(x);
        const top = at(y, work.y, work.height) + inset(y);
        return [left, top, at(x + w, work.x, work.width) - inset(x + w) - left,
            at(y + h, work.y, work.height) - inset(y + h) - top];
    }

    _fills(name, window, rect) {
        const f = window.get_frame_rect();
        // At 200% apps only take even sizes.
        this._check(name, [f.x, f.y, f.width, f.height].every((v, i) => Math.abs(v - rect[i]) < this._s),
            `${f.x},${f.y} ${f.width}x${f.height}, wanted ${rect}`);
    }

    _overlays() {
        return global.window_group.get_children()
            .filter(a => a.get_children().length > 0 && a.get_children().every(c => c instanceof St.Label));
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        const windows = title => global.get_window_actors().map(a => a.meta_window)
            .filter(w => w.get_title()?.startsWith(title));
        await this._until(() => windows('Close ').length === 5 && windows('Feedback').length === 1, 90000);
        const s = this._s = global.display.get_monitor_geometry(0).width / 1280;
        Gio.DBus.session.call('dev.kairo.Daemon', '/dev/kairo/Daemon', 'org.freedesktop.DBus.Peer', 'Ping',
            null, null, Gio.DBusCallFlags.NONE, -1, null, null);
        this._check('on, from kairod', await this._until(() => this._tool()._settings.enabled, 10000));
        const tiling = Main.extensionManager.lookup('tiling-assistant@ubuntu.com');
        console.log(`KAIROTEST check scale=${s} tiling assistant state=${tiling?.state}`);
        const [window] = windows('Feedback');
        const [wide, ...rest] = windows('Close ');
        rest.forEach(w => w.minimize());
        window.move_frame(true, 500 * s, 300 * s);
        window.activate(global.get_current_time());
        await sleep(1000);

        // The default layout: 25%, 50%, 25%.
        const [left, middle, right] = [[0, 0, 2500, 10000], [2500, 0, 5000, 10000], [7500, 0, 2500, 10000]];
        const work = Main.layoutManager.getWorkAreaForMonitor(0);
        const at = (x, y) => [work.x + work.width * x / 10000, work.y + work.height * y / 10000];

        await this._drag(window, ...at(5000, 5000), {shift: false, during: async () =>
            this._check('no zones without Shift', this._overlays().length === 0)});
        const f = window.get_frame_rect();
        this._check('not snapped without Shift', f.width !== this._rect(0, middle)[2], `${f.width}x${f.height}`);

        await this._drag(window, ...at(5000, 5000), {during: async () => {
            this._check('three zones while Shift is down', this._overlays()[0]?.get_n_children() === 3);
            await this._shot('dragging');
        }});
        this._fills('dropped on the middle zone', window, this._rect(0, middle));
        this._check('no zones after the drop', this._overlays().length === 0);

        await this._drag(window, ...at(7500, 5000), {during: () => this._shot('between')});
        this._fills('dropped between two zones', window, this._rect(0, [2500, 0, 7500, 10000]));

        // The very edge, where Tiling Assistant offers the left half.
        let offered = false;
        await this._drag(window, work.x, work.y + work.height / 2, {during: async () => {
            offered = Boolean(tiling?.stateObj?._moveHandler?._tileRect);
            await this._shot('at-the-edge');
        }});
        this._fills('dropped at the screen edge', window, this._rect(0, left));
        this._check('Tiling Assistant left it alone', !offered && !window.isTiled);

        // The second monitor's own layout.
        const other = Main.layoutManager.getWorkAreaForMonitor(1);
        await this._drag(window, other.x + other.width * 0.7, other.y + other.height * 0.7,
            {during: () => this._shot('second-monitor')});
        this._fills('dropped on the second monitor', window, this._rect(1, [4000, 3000, 6000, 7000]));

        // Keyboard: along the second monitor, and over to the first.
        const arrow = key => this._combo(Clutter.KEY_Super_L, Clutter.KEY_Control_L, key);
        await arrow(Clutter.KEY_Up);
        this._fills('Super+Ctrl+Up', window, this._rect(1, [0, 0, 10000, 3000]));
        await arrow(Clutter.KEY_Down);
        this._fills('Super+Ctrl+Down', window, this._rect(1, [4000, 3000, 6000, 7000]));
        await arrow(Clutter.KEY_Left);
        this._fills('Super+Ctrl+Left', window, this._rect(1, [0, 3000, 4000, 7000]));
        await arrow(Clutter.KEY_Left);
        this._fills('Super+Ctrl+Left to the other monitor', window, this._rect(0, right));
        await arrow(Clutter.KEY_Left);
        await arrow(Clutter.KEY_Left);
        this._fills('Super+Ctrl+Left twice more', window, this._rect(0, left));
        await arrow(Clutter.KEY_Left);
        this._fills('stays at the edge', window, this._rect(0, left));
        window.maximize(3);
        await sleep(600);
        await arrow(Clutter.KEY_Right);
        this._fills('from maximized', window, this._rect(0, right));

        // Too wide for the zone (its text needs 328): at it, and on screen.
        wide.move_frame(true, 1500 * s, 300 * s);
        wide.activate(global.get_current_time());
        await sleep(600);
        await this._drag(wide, ...at(9000, 5000));
        const w = wide.get_frame_rect();
        this._check('a window too wide for its zone stays on the monitor',
            wide.get_monitor() === 0 && w.x + w.width === work.x + work.width && w.y === this._rect(0, right)[1],
            `${w.x},${w.y} ${w.width}x${w.height}`);
        await arrow(Clutter.KEY_Left);
        this._fills('and moves on from there', wide, this._rect(0, middle));
        wide.minimize();
        window.activate(global.get_current_time());
        await sleep(600);

        // Gone when it's turned off, even mid-drag.
        const state = [true, GAP, true, this._tool()._settings.monitors, this._tool()._settings.fallback];
        await this._drag(window, ...at(5000, 5000), {during: async () => {
            this._tool().apply([false, ...state.slice(1)]);
            this._check('turning it off mid-drag hides the zones', this._overlays().length === 0);
        }});
        this._check('and the drop does nothing', 
            Math.abs(window.get_frame_rect().width - this._rect(0, right)[2]) < s);
        const before = window.get_frame_rect();
        await arrow(Clutter.KEY_Left);
        this._check('the arrows are off too', window.get_frame_rect().x === before.x);
        this._tool().apply(state);
        await arrow(Clutter.KEY_Left);
        this._check('and on again', window.get_frame_rect().x !== before.x);
        const tool = this._tool();
        await this._drag(window, ...at(5000, 5000), {during: async () => {
            Main.extensionManager.disableExtension(UUID);
            await sleep(300);
            this._check('disabling the extension leaves nothing',
                this._overlays().length === 0 && !tool._drag && tool._keys.size === 0);
        }});
        console.log('KAIROTEST done');
    }
}
