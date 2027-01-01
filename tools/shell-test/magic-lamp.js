// Scenario "magic-lamp": minimizes and restores one of closing-app.py's
// windows with the dock on the left (Ubuntu's place for it) and at the
// bottom, screenshots the way there and back, and checks that windows end up
// as they should, also when interrupted. KAIRO_TEST_SCALE=2 checks 200%.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const UUID = 'kairo@kairo.dev';
const DURATION = 1200;
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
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

    _canvases() {
        return global.window_group.get_children().filter(a => a.get_effects().some(e => e instanceof Shell.GLSLEffect));
    }

    // The window is whole, in place and has no effect left on it.
    _intact(window, frame) {
        const actor = window.get_compositor_private();
        const now = window.get_frame_rect();
        const buffer = window.get_buffer_rect();
        return !window.minimized && actor.visible && this._canvases().length === 0 &&
            actor.scale_x === 1 && actor.opacity === 255 && now.equal(frame) &&
            actor.x === buffer.x && actor.y === buffer.y && !Object.hasOwn(actor, 'ease');
    }

    async _there_and_back(name, window) {
        const actor = window.get_compositor_private();
        const frame = window.get_frame_rect();
        const attached = () => this._canvases().length === 1;
        window.minimize();
        await sleep(DURATION * 0.25);
        this._check(`${name}: pours`, attached());
        await this._shot(`${name}-down-1`);
        await sleep(DURATION * 0.15);
        await this._shot(`${name}-down-2`);
        await sleep(DURATION * 0.8);
        this._check(`${name}: minimized`, window.minimized && !actor.visible && !attached());
        window.unminimize();
        await sleep(DURATION * 0.4);
        this._check(`${name}: pours back`, attached());
        await this._shot(`${name}-up`);
        await sleep(DURATION);
        this._check(`${name}: restored`, this._intact(window, frame));
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        const windows = () => global.get_window_actors().map(a => a.meta_window)
            .filter(w => w.get_title()?.startsWith('Close '));
        await this._until(() => windows().length === 5, 90000);
        // Moved before they're placed, they'd be placed again.
        await sleep(1500);
        const tool = () => Main.extensionManager.lookup(UUID).stateObj._magicLamp;
        Gio.DBus.session.call('dev.kairo.Daemon', '/dev/kairo/Daemon', 'org.freedesktop.DBus.Peer', 'Ping',
            null, null, Gio.DBusCallFlags.NONE, -1, null, null);
        this._check('on, from kairod', await this._until(() => tool()._settings.enabled, 10000));
        const s = global.display.get_monitor_geometry(0).width / 1280;
        const [window, other, ...rest] = windows();
        tool().apply([false, DURATION]);
        rest.forEach(w => w.minimize());
        other.move_frame(true, 1500 * s, 300 * s);
        window.move_resize_frame(true, 520 * s, 90 * s, 620 * s, 420 * s);
        await sleep(1000);
        this._check('off, GNOME animates as usual', tool()._runs.size === 0);
        tool().apply([true, DURATION]);

        console.log(`KAIROTEST check scale=${s} icon=${JSON.stringify(window.get_icon_geometry()[0])}`);
        await this._there_and_back('left', window);
        // No dock on the second monitor.
        await this._there_and_back('no-dock', other);
        const dock = Gio.SettingsSchemaSource.get_default().lookup('org.gnome.shell.extensions.dash-to-dock', true);
        if (dock) {
            new Gio.Settings({settings_schema: dock}).set_string('dock-position', 'BOTTOM');
            await sleep(1500);
            await this._there_and_back('bottom', window);
        }

        // Changing your mind halfway.
        const frame = window.get_frame_rect();
        window.minimize();
        await sleep(DURATION * 0.3);
        window.unminimize();
        await sleep(DURATION + 500);
        this._check('restored halfway down', this._intact(window, frame));
        // Closing it, or turning the tool or the extension off, halfway.
        other.minimize();
        await sleep(DURATION * 0.3);
        other.delete(global.get_current_time());
        await sleep(DURATION + 500);
        this._check('closed halfway down', tool()._runs.size === 0 && !windows().includes(other));
        window.minimize();
        await sleep(DURATION * 0.3);
        Main.extensionManager.disableExtension(UUID);
        await sleep(300);
        this._check('disabling the extension finishes it', window.minimized &&
            this._canvases().length === 0 &&
            !Object.hasOwn(Main.wm, '_shouldAnimateActor'));
        window.unminimize();
        await sleep(800);
        this._check('and GNOME restores it', this._intact(window, frame));
        console.log('KAIROTEST done');
    }
}
