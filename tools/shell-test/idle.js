// Scenario "idle": the Idle Screen (enabled for 1 minute by run.sh) appears
// after a minute without input, takes no input itself, and one key ends it.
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

    // The Idle Screen's layers: Main.uiGroup children with its gradient.
    _layers() {
        return Main.uiGroup.get_children().filter(a => a.style?.includes?.('background-gradient-direction: radial'));
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        await sleep(20 * 1000);
        console.log(`KAIROTEST check before idle: layers=${this._layers().length}`);
        // 1 minute idle, plus the suppression checks and the fade.
        for (let i = 0; i < 60 && this._layers().length === 0; i++)
            await sleep(1000);
        await sleep(2000);
        const layers = this._layers();
        console.log(`KAIROTEST check idle: layers=${layers.length} monitors=${Main.layoutManager.monitors.length} ` +
            `reactive=${layers.some(l => l.reactive)} idle_ms=${global.backend.get_core_idle_monitor().get_idletime()}`);
        await this._shot('idle');
        // Moving styles have moved a few seconds later.
        await sleep(4000);
        await this._shot('idle-later');
        this._kb.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Shift_L, Clutter.KeyState.PRESSED);
        this._kb.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Shift_L, Clutter.KeyState.RELEASED);
        await sleep(600);
        console.log(`KAIROTEST check after key: layers=${this._layers().length}`);
        console.log('KAIROTEST done');
    }
}
