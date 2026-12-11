// Scenario "closing": the Closing Window Effect (enabled with Fire by run.sh)
// plays on each of closing-app.py's small windows in turn, one effect per
// window, and every close still completes. Checks the shader is attached
// mid-close, screenshots it twice, then checks the window is gone. Then the
// stand-in for the Notch's panel closes without the effect.
//
// With KAIRO_CLOSING_RECORD=1 it records instead: each effect slowed to
// RECORD_MS, the window's area captured frame by frame into
// <shots>/rec-<effect>-<n>.png with each frame's time in rec-<effect>.json,
// for tools/shell-test/closing-video.py to turn into videos.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const EFFECTS = ['fire', 'dissolve', 'pixelate', 'tv', 'glide'];
const DURATION = 1200;
const RECORD_MS = 5000;
// Where the recorded window sits, and the area captured around it (even
// sizes, for the video encoder).
const STAGE = {x: 420, y: 230, width: 440, height: 300};
const AREA = {x: 380, y: 190, width: 520, height: 380};
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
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
    }

    async _capture(name) {
        const stream = Gio.File.new_for_path(`${SHOTS}/${name}.png`)
            .replace(null, false, Gio.FileCreateFlags.NONE, null);
        const {x, y, width, height} = AREA;
        await new Promise((resolve, reject) => new Shell.Screenshot().screenshot_area(x, y, width, height, stream, (s, r) => {
            try {
                s.screenshot_area_finish(r);
                resolve();
            } catch (e) {
                reject(e);
            }
        }));
        stream.close(null);
    }

    // One effect, slowed down: frames from just before the close until the
    // window has gone, each with its time since the close.
    async _record(closing, window, id) {
        closing.apply([true, id, RECORD_MS]);
        window.activate(global.get_current_time());
        window.move_resize_frame(false, STAGE.x, STAGE.y, STAGE.width, STAGE.height);
        await sleep(800);
        const actor = window.get_compositor_private();
        let gone = false;
        actor.connect('destroy', () => (gone = true));
        const times = [];
        let closedAt = null;
        const start = GLib.get_monotonic_time();
        for (let n = 0; ; n++) {
            const now = (GLib.get_monotonic_time() - start) / 1000;
            if (closedAt === null && now > 300) {
                closedAt = now;
                window.delete(global.get_current_time());
            }
            await this._capture(`rec-${id}-${n}`);
            times.push(now);
            if (gone && now - closedAt > RECORD_MS + 300)
                break;
        }
        GLib.file_set_contents(`${SHOTS}/rec-${id}.json`,
            JSON.stringify({closedAt, durationMs: RECORD_MS, times}));
        console.log(`KAIROTEST check recorded ${id}: frames=${times.length}`);
    }

    _windows() {
        return global.get_window_actors()
            .map(a => a.meta_window)
            .filter(w => w.get_title()?.startsWith('Close '));
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        const notch = () => global.get_window_actors().map(a => a.meta_window)
            .find(w => w.get_title() === 'Kairo Notch');
        for (let i = 0; i < 90 && (this._windows().length < 5 || !notch()); i++)
            await sleep(1000);
        const kairo = Main.extensionManager.lookup('kairo@kairo.dev')?.stateObj;
        const closing = kairo?._closingEffect;
        // Fire and on come from kairod's ClosingEffect property, via run.sh's config.
        console.log(`KAIROTEST check settings from kairod: ${JSON.stringify(closing?._settings)}`);
        const windows = this._windows().sort((a, b) => a.get_title().localeCompare(b.get_title()));
        console.log(`KAIROTEST check windows=${windows.length}`);
        if (GLib.getenv('KAIRO_CLOSING_RECORD')) {
            // The others wait on the second monitor, out of the picture.
            for (const w of [...windows, notch()])
                w.move_frame(false, 1400, 100);
            await sleep(800);
            for (const [i, id] of EFFECTS.entries())
                await this._record(closing, windows[i], id);
            console.log('KAIROTEST done');
            return;
        }
        await sleep(1500);

        for (const [i, id] of EFFECTS.entries()) {
            const window = windows[i];
            closing.apply([true, id, DURATION]);
            window.activate(global.get_current_time());
            window.move_resize_frame(false, 460, 280, 360, 240);
            await sleep(700);
            const actor = window.get_compositor_private();
            const [frame, buffer] = [window.get_frame_rect(), window.get_buffer_rect()];
            const margin = `${frame.x - buffer.x},${frame.y - buffer.y}`;
            window.delete(global.get_current_time());
            await sleep(DURATION * 0.3);
            const attached = Boolean(actor.get_effect('kairo-closing-effect'));
            await this._shot(`${id}-a`);
            await sleep(DURATION * 0.25);
            await this._shot(`${id}-b`);
            await sleep(DURATION * 0.6 + 400);
            const gone = !global.get_window_actors().includes(actor);
            console.log(`KAIROTEST check ${id}: attached=${attached} gone=${gone} ` +
                `running=${closing._runs.size} shadow margin=${margin}`);
        }

        const panel = notch();
        const panelActor = panel.get_compositor_private();
        // With the effect it would last the whole DURATION; GNOME's own close
        // is over much sooner.
        const closedAt = GLib.get_monotonic_time();
        let lasted = -1;
        panelActor.connect('destroy', () => (lasted = (GLib.get_monotonic_time() - closedAt) / 1000));
        panel.delete(global.get_current_time());
        await sleep(DURATION);
        console.log(`KAIROTEST check notch panel: lasted=${Math.round(lasted)}ms ` +
            `effect=${lasted < 0 || lasted >= DURATION / 2} running=${closing._runs.size}`);

        console.log('KAIROTEST done');
    }
}
