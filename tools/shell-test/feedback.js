// Scenario "feedback": in a GTK 4 text view, select the first line, copy,
// move to the end and paste. Each Copy & Paste Feedback effect is frozen on
// its first frame and screenshotted (fx_ghost.png, fx_ripple.png).
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
        this._kb = Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._run().catch(e => console.log(`KAIROTEST error ${e}\n${e.stack}`));
    }

    disable() {}

    _key(...keys) {
        const t = GLib.get_monotonic_time();
        for (const k of keys)
            this._kb.notify_keyval(t, k, Clutter.KeyState.PRESSED);
        for (const k of [...keys].reverse())
            this._kb.notify_keyval(t, k, Clutter.KeyState.RELEASED);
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
        console.log(`KAIROTEST shot ${name}`);
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        for (let i = 0; i < 400 && global.display.focus_window?.get_title() !== 'Feedback test'; i++)
            await sleep(200);
        await sleep(4000);
        const fb = Main.extensionManager.lookup('kairo@kairo.dev')?.stateObj?._feedback;
        console.log(`KAIROTEST settings ${JSON.stringify(fb?._settings)}`);
        for (const name of ['_ghost', '_ripple']) {
            const orig = fb[name];
            fb[name] = (...args) => {
                orig.apply(fb, args);
                console.log(`KAIROTEST ${name} ${JSON.stringify(args)}`);
                // Freeze the effect on its first frame for the shot.
                const actor = Main.uiGroup.get_last_child();
                actor.remove_all_transitions();
                this._shot(`fx${name}`).then(() => actor.destroy()).catch(() => {});
            };
        }
        this._key(Clutter.KEY_Control_L, Clutter.KEY_Home);
        await sleep(200);
        this._key(Clutter.KEY_Shift_L, Clutter.KEY_End);
        await sleep(500);
        this._key(Clutter.KEY_Control_L, Clutter.KEY_c);
        await sleep(900);
        this._key(Clutter.KEY_Control_L, Clutter.KEY_End);
        await sleep(300);
        this._key(Clutter.KEY_Control_L, Clutter.KEY_v);
        await sleep(900);
        await this._shot('after');
        console.log('KAIROTEST done');
    }
}
