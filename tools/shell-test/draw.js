// Scenario "draw": Kairo's Draw on Screen overlay over a live, animating
// window. Checks that the drawing stays above the app when the app is
// focused, and that save and copy capture the live screen with the drawing.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const BTN_LEFT = 0x110;
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));
const now = () => GLib.get_monotonic_time();

export default class Driver extends Extension {
    enable() {
        const seat = Clutter.get_default_backend().get_default_seat();
        this._kb = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._ptr = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._run().catch(e => console.log(`KAIROTEST error ${e}\n${e.stack}`));
    }

    disable() {}

    _key(...keys) {
        const t = now();
        for (const k of keys)
            this._kb.notify_keyval(t, k, Clutter.KeyState.PRESSED);
        for (const k of [...keys].reverse())
            this._kb.notify_keyval(t, k, Clutter.KeyState.RELEASED);
    }

    async _stroke(points) {
        const [x0, y0] = points[0];
        this._ptr.notify_absolute_motion(now(), x0, y0);
        await sleep(30);
        this._ptr.notify_button(now(), BTN_LEFT, Clutter.ButtonState.PRESSED);
        for (const [x, y] of points.slice(1)) {
            await sleep(12);
            this._ptr.notify_absolute_motion(now(), x, y);
        }
        await sleep(30);
        this._ptr.notify_button(now(), BTN_LEFT, Clutter.ButtonState.RELEASED);
        await sleep(80);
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

    _window(title) {
        return global.get_window_actors().map(a => a.meta_window).find(w => w.get_title() === title);
    }

    // Which window GNOME would send a click at (x, y) to: picking honours
    // each surface's input region, as pointer focus does.
    _pickTitle(x, y) {
        let actor = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, x, y);
        while (actor && !(actor.meta_window))
            actor = actor.get_parent();
        return actor?.meta_window?.get_title() ?? 'none';
    }

    // The invariants the extension's overlay manager keeps: canvas over the
    // work area in the "above" layer, palette on top of the canvas and
    // taking clicks, canvas taking clicks only while drawing.
    _check(label) {
        const canvas = this._window('Kairo Draw on Screen 1');
        const palette = this._window('Kairo Draw on Screen palette');
        if (!canvas || !palette) {
            console.log(`KAIROTEST check ${label}: windows missing`);
            return;
        }
        // Every monitor has its own canvas over its work area.
        const canvases = global.get_window_actors().map(a => a.meta_window)
            .filter(w => w.get_title()?.startsWith('Kairo Draw on Screen ') && w !== palette);
        const covers = Main.layoutManager.monitors.every((_, i) => {
            const work = Main.layoutManager.getWorkAreaForMonitor(i);
            return canvases.some(c => {
                const r = c.get_frame_rect();
                return r.x === work.x && r.y === work.y && r.width === work.width && r.height === work.height;
            });
        }) && canvases.length === Main.layoutManager.monitors.length;
        const order = global.display.sort_windows_by_stacking([canvas, palette]);
        const p = palette.get_frame_rect();
        const paletteClick = this._pickTitle(p.x + p.width / 2, p.y + p.height / 2);
        const canvasClick = this._pickTitle(640, 500);
        console.log(`KAIROTEST check ${GLib.get_monotonic_time() / 1000 | 0} ${label}: covers=${covers} layer=${canvas.get_layer()} ` +
            `paletteOnTop=${order[1] === palette} paletteClick=${paletteClick === palette.get_title() ? 'palette' : paletteClick} ` +
            `canvasClick=${canvasClick === canvas.get_title() ? 'canvas' : canvasClick}`);
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        for (let i = 0; i < 400 && !(this._window('Kairo Draw on Screen 1') &&
            this._window('Kairo Draw on Screen palette') && this._window('Live test')); i++)
            await sleep(200);
        const canvas = this._window('Kairo Draw on Screen 1');
        const palette = this._window('Kairo Draw on Screen palette');
        const live = this._window('Live test');
        // kairo-ui draws demo strokes after 1.5 s (KAIRO_DRAW_DEMO).
        await sleep(2500);
        this._check('registered (drawing)');

        // Each step: an action, a short settle, then the invariants. M on
        // the palette switches modes, as a user would press it.
        const step = async (label, action) => {
            action();
            await sleep(400);
            this._check(label);
        };
        const pressM = () => {
            palette.activate(global.get_current_time());
            this._key(Clutter.KEY_m);
        };
        await step('use apps', pressM);
        await this._shot('d1a-use-apps');
        await step('use apps, live app clicked', () => live.activate(global.get_current_time()));
        await step('drawing again', pressM);
        await step('drawing, canvas clicked', () => canvas.activate(global.get_current_time()));
        await this._shot('d1b-drawing');
        await step('use apps again', pressM);
        await step('drawing, from use apps', pressM);

        // Save, copy and close with keys on the palette.
        palette.activate(global.get_current_time());
        await sleep(300);
        this._key(Clutter.KEY_Control_L, Clutter.KEY_s);
        await sleep(1500);
        await this._shot('d4-saved');
        this._key(Clutter.KEY_Control_L, Clutter.KEY_c);
        await sleep(1500);
        const mimes = St.Clipboard.get_default().get_mimetypes(St.ClipboardType.CLIPBOARD);
        console.log(`KAIROTEST clipboard has png: ${mimes.includes('image/png')}`);
        this._key(Clutter.KEY_Escape);
        await sleep(800);
        const titles = global.get_window_actors().map(a => a.meta_window.get_title());
        console.log(`KAIROTEST after-close windows [${titles}]`);
        console.log('KAIROTEST done');
    }
}
