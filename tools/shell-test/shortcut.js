// Scenario "shortcut": the hub's shortcut editor records keys typed into it.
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
        const seat = Clutter.get_default_backend().get_default_seat();
        this._kb = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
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
        let hub;
        for (let i = 0; i < 300 && !hub; i++) {
            await sleep(200);
            hub = global.get_window_actors().map(a => a.meta_window).find(w => w.get_title() === 'Kairo');
        }
        if (!hub) {
            console.log('KAIROTEST error no hub window');
            return;
        }
        // The hub opens the editor half a second after its page.
        await sleep(6000);
        hub.activate(global.get_current_time());
        await sleep(800);
        console.log(`KAIROTEST check focus=${global.display.focus_window?.get_title()}`);
        await this._shot('editor-open');
        // GNOME asks once whether Kairo may inhibit shortcuts; Allow is the
        // default button.
        if (GLib.getenv('KAIRO_TEST_ALLOW')) {
            this._key(Clutter.KEY_Return);
            await sleep(1500);
        }
        console.log(`KAIROTEST check typing into focus=${global.display.focus_window?.get_title() ?? 'none'}`);
        this._key(Clutter.KEY_Control_L, Clutter.KEY_Alt_L, Clutter.KEY_k);
        await sleep(800);
        await this._shot('after-ctrl-alt-k');
        this._key(Clutter.KEY_Super_L, Clutter.KEY_Shift_L, Clutter.KEY_1);
        await sleep(800);
        await this._shot('after-super-shift-1');
        console.log('KAIROTEST done');
    }
}
