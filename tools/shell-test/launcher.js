// Scenario "launcher": the Quick Launcher opens centered on its screen.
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
        let launcher;
        for (let i = 0; i < 300 && !launcher; i++) {
            await sleep(200);
            launcher = global.get_window_actors().map(a => a.meta_window)
                .find(w => w.get_title() === 'Quick Launcher');
        }
        if (!launcher) {
            console.log('KAIROTEST error no launcher window');
            return;
        }
        await sleep(1500);
        const f = launcher.get_frame_rect();
        const area = Main.layoutManager.getWorkAreaForMonitor(global.display.get_current_monitor());
        const dx = Math.abs(f.x + f.width / 2 - (area.x + area.width / 2));
        const dy = Math.abs(f.y + f.height / 2 - (area.y + area.height / 2));
        console.log(`KAIROTEST check frame=${f.x},${f.y} ${f.width}x${f.height} area=${area.x},${area.y} ${area.width}x${area.height} centered=${dx <= 2 && dy <= 2}`);
        await this._shot('launcher');
        console.log('KAIROTEST done');
    }
}
