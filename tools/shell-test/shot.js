// Scenario "shot": screenshots of one app window for the website.
// KAIRO_SHOT_CMD starts the app (see run.sh), KAIRO_SHOT_TITLE is its window
// title (prefix match), KAIRO_SHOT_WAIT how long to let it settle, in ms.
// Writes shots/window.png (the window alone) and shots/screen.png.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const TITLE = GLib.getenv('KAIRO_SHOT_TITLE') ?? '';
const WAIT = Number(GLib.getenv('KAIRO_SHOT_WAIT') ?? '3000');
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
        this._run().catch(e => console.log(`KAIROTEST error ${e}\n${e.stack}`));
    }

    disable() {}

    async _save(name, take) {
        const stream = Gio.File.new_for_path(`${SHOTS}/${name}.png`)
            .replace(null, false, Gio.FileCreateFlags.NONE, null);
        await new Promise((resolve, reject) => take(stream, (s, r) => {
            try {
                s[take.finish](r);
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
        let win;
        for (let i = 0; i < 400 && !win; i++) {
            await sleep(200);
            win = global.get_window_actors().map(a => a.meta_window)
                .find(w => w.get_gtk_application_id() === 'dev.kairo.Kairo' &&
                    (w.get_title() ?? '').startsWith(TITLE));
        }
        if (!win) {
            console.log('KAIROTEST error no window');
            return;
        }
        win.activate(global.get_current_time());
        await sleep(WAIT);
        const shooter = new Shell.Screenshot();
        const windowShot = (stream, cb) => shooter.screenshot_window(true, false, stream, cb);
        windowShot.finish = 'screenshot_window_finish';
        await this._save('window', windowShot);
        const screenShot = (stream, cb) => shooter.screenshot(false, stream, cb);
        screenShot.finish = 'screenshot_finish';
        await this._save('screen', screenShot);
        console.log('KAIROTEST done');
    }
}
