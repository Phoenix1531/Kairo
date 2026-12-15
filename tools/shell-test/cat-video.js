// Scenario "cat-video": records a Kairo Cats character (KAIRO_CAT_CHARACTER,
// default chiku) doing its signature moves, for the website. Frames of the
// strip along the bottom of the screen go to <shots>/rec-<n>.png, with each
// frame's time in rec.json; tools/shell-test/cat-video.py makes the video.
// Turn the cat on with KAIRO_TEST_CONFIG (see run.sh).
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
// What it does, and for how long, in ms. The first is its greeting.
const MOVES = [['greet', 3500], ['run', 3500], ['pounce', 2500], ['chase', 3500], ['spin', 3000], ['bounce', 2500], ['pet', 3000]];
const HEIGHT = 360;
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
        this._run().catch(e => console.log(`KAIROTEST error ${e}\n${e.stack}`));
    }

    disable() {}

    async _capture(name, area) {
        const stream = Gio.File.new_for_path(`${SHOTS}/${name}.png`)
            .replace(null, false, Gio.FileCreateFlags.NONE, null);
        await new Promise((resolve, reject) => new Shell.Screenshot().screenshot_area(
            area.x, area.y + area.height - HEIGHT, area.width, HEIGHT, stream, (s, r) => {
                try {
                    s.screenshot_area_finish(r);
                    resolve();
                } catch (e) {
                    reject(e);
                }
            }));
        stream.close(null);
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        for (let i = 0; i < 300 && Main.layoutManager._startingUp; i++)
            await sleep(200);
        const ext = Main.extensionManager.lookup('kairo@kairo.dev');
        let cat;
        for (let i = 0; i < 900 && !(cat = ext?.stateObj?._cat)?._actor; i++)
            await sleep(100);
        if (!cat?._actor)
            throw new Error('no cat');
        cat._brain.settings.random = false;
        // Let it land first, so the video starts with it on the floor.
        await sleep(2500);
        const area = Main.layoutManager.getWorkAreaForMonitor(0);
        const times = [];
        const start = GLib.get_monotonic_time();
        let n = 0;
        for (const [move, ms] of MOVES) {
            cat._until = 0;
            if (move === 'greet')
                cat._brain.greet();
            else if (move === 'pet')
                cat.preview('pet');
            else
                cat._brain.perform(move, 1);
            const end = (GLib.get_monotonic_time() - start) / 1000 + ms;
            while ((GLib.get_monotonic_time() - start) / 1000 < end) {
                times.push((GLib.get_monotonic_time() - start) / 1000);
                await this._capture(`rec-${n++}`, area);
            }
        }
        GLib.file_set_contents(`${SHOTS}/rec.json`, JSON.stringify({times}));
        console.log(`KAIROTEST check recorded frames=${n}`);
        console.log('KAIROTEST done');
    }
}
