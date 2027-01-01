// Scenario "cat": a Kairo Cats character (KAIRO_CAT_CHARACTER, default
// madhav) drops in and greets you with its own lines; drags, drops and pets
// get its own reactions; its pupils follow the pointer; random behaviour
// never interrupts a drag; every system event plays its mapped reaction;
// every animation the character names exists; switching character works; and
// it's drawn whole and sharp at the display scale (KAIRO_TEST_SCALE) and after
// that changes.
import Clutter from 'gi://Clutter';
import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const CHARACTER = GLib.getenv('KAIRO_CAT_CHARACTER') || 'madhav';
const EVENTS = ['battery-low', 'battery-critical', 'charging', 'cpu-high', 'temperature-high', 'idle', 'offline', 'online'];
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
        const seat = Clutter.get_default_backend().get_default_seat();
        this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._run().catch(e => console.log(`KAIROTEST error ${e}\n${e.stack}`));
    }

    disable() {}

    async _shot(name) {
        const stream = Gio.File.new_for_path(`${SHOTS}/${CHARACTER}-${name}.png`)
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

    _move(x, y) {
        this._pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
    }

    _button(state) {
        this._pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, state);
    }

    _check(name, ok, detail = '') {
        console.log(`KAIROTEST check ${CHARACTER} ${name}=${Boolean(ok)}${detail ? ` (${detail})` : ''}`);
    }

    async _until(test, ms = 15000) {
        for (let t = 0; t < ms && !test(); t += 100)
            await sleep(100);
        return test();
    }

    // Sets every monitor's scale, as the Displays settings do.
    async _setScale(scale) {
        const call = (method, args) => new Promise((resolve, reject) => Gio.DBus.session.call(
            'org.gnome.Mutter.DisplayConfig', '/org/gnome/Mutter/DisplayConfig', 'org.gnome.Mutter.DisplayConfig',
            method, args, null, Gio.DBusCallFlags.NONE, -1, null, (bus, r) => {
                try {
                    resolve(bus.call_finish(r).recursiveUnpack());
                } catch (e) {
                    reject(e);
                }
            }));
        const [serial, monitors, logical] = await call('GetCurrentState', null);
        const mode = connector => monitors.find(m => m[0][0] === connector)[1].find(m => m[6]['is-current'])[0];
        const config = logical.map(([x, y, , transform, primary, specs]) =>
            [x, y, scale, transform, primary, specs.map(([connector]) => [connector, mode(connector), {}])]);
        await call('ApplyMonitorsConfig', new GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})', [serial, 1, config, {}]));
    }

    // Whether every opaque pixel of the frame is on screen as a solid block
    // of `n` screen pixels (not cropped, shifted or blurred), pupils on top.
    async _drawnWhole(cat, name) {
        const n = 2 * St.ThemeContext.get_for_stage(global.stage).scale_factor;
        // Held still while the screen is read.
        GLib.source_remove(cat._tick);
        cat._tick = cat._tickMs = 0;
        await sleep(200);
        await this._shot(name);
        const screen = GdkPixbuf.Pixbuf.new_from_file(`${SHOTS}/${CHARACTER}-${name}.png`);
        const strip = GdkPixbuf.Pixbuf.new_from_file(`${cat._dir}/cat/${cat._character}/${cat._anim}@1.png`);
        const size = cat._meta.frame;
        const pupils = cat._pupils.filter(p => p.visible);
        const covers = (p, x, y) => x * n >= p.x && x * n < p.x + p.width && y * n >= p.y && y * n < p.y + p.height;
        const reader = pixbuf => {
            const [bytes, stride, channels] = [pixbuf.get_pixels(), pixbuf.rowstride, pixbuf.n_channels];
            return (x, y) => bytes.subarray(y * stride + x * channels, y * stride + (x + 1) * channels);
        };
        const want = reader(strip), got = reader(screen);
        let wrong = 0, seen = 0;
        for (let y = 0; y < size; y++) {
            for (let x = 0; x < size; x++) {
                const [r, g, b, a] = want(cat._frame * size + x, y);
                if (a < 255 || pupils.some(p => covers(p, x, y)))
                    continue;
                seen++;
                const left = Math.round(cat._x) + (cat._facing > 0 ? x : size - 1 - x) * n;
                const top = Math.round(cat._y) + y * n;
                if ([0, n - 1].some(dy => [0, n - 1].some(dx => {
                    const p = got(left + dx, top + dy);
                    return Math.max(Math.abs(p[0] - r), Math.abs(p[1] - g), Math.abs(p[2] - b)) > 2;
                })))
                    wrong++;
            }
        }
        // Each pupil's far corner, away from its shine.
        const dark = pupils.filter(p => {
            const x = p.x + p.width - 1;
            const at = got(Math.round(cat._x) + (cat._facing > 0 ? x : cat._size - 1 - x),
                Math.round(cat._y) + p.y + p.height - 1);
            return [0x1A, 0x16, 0x20].every((v, i) => Math.abs(at[i] - v) <= 2);
        });
        this._check(`${name}-pupils`, pupils.length === 2 && dark.length === 2, `${dark.length} drawn`);
        this._check(`${name}-whole`, seen && !wrong && cat._size === size * n,
            `${seen - wrong}/${seen} pixels, ${cat._size} px wide`);
        cat._reschedule();
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        for (let i = 0; i < 300 && Main.layoutManager._startingUp; i++)
            await sleep(200);
        const ext = Main.extensionManager.lookup('kairo@kairo.dev');
        const {CHARACTERS} = await import(`file://${ext.path}/characters.js`);
        const c = CHARACTERS[CHARACTER];
        let cat;
        await this._until(() => (cat = ext?.stateObj?._cat)?._actor, 30000);
        if (!cat?._actor)
            throw new Error('no cat');
        cat.systemEvent = () => {}; // not this computer's own load and battery
        // Every animation the character names exists in its sprites.
        const named = new Set(['idle', 'land', 'drag', 'walk', 'run', 'jump']);
        Object.values(c.moods).forEach(m => named.add(m.idle));
        Object.values(c.actions).forEach(a => named.add(a.anim));
        Object.values(c.interactions).forEach(i => typeof i === 'object' && named.add(i.anim));
        const missing = [...named].filter(a => !cat._meta.anims[a]);
        this._check('animations-exist', !missing.length, missing.join(' '));

        // Drops in, lands, and greets with one of its own lines.
        const area = Main.layoutManager.getWorkAreaForMonitor(0);
        const standing = () => [area.y + area.height, ...cat._ledges().map(l => l.y)]
            .some(y => Math.abs(cat._y + cat._size - y) < 2);
        await this._until(() => cat._bubble, 8000);
        const greeting = cat._bubble?.text;
        this._check('landed', standing(), `${cat._character} at ${Math.round(cat._x)},${Math.round(cat._y)}`);
        this._check('own-greeting', c.dialogue.greeting.includes(greeting), greeting);
        await this._shot('1-greet');
        cat._brain.settings.random = false; // quiet while testing

        // Drag: stretches; random behaviour can't interrupt it; drop lands
        // and plays the character's drop reaction.
        await this._until(() => cat.free(5));
        const gx = cat._x + cat._size / 2, gy = cat._y + cat._size / 2;
        this._move(gx, gy);
        await sleep(100);
        this._button(Clutter.ButtonState.PRESSED);
        for (let i = 1; i <= 10; i++) {
            this._move(gx - i * 20, gy - i * 25);
            await sleep(30);
        }
        cat._brain.settings.random = true;
        cat._brain.nextAuto = 0;
        await sleep(300);
        this._check('drag-stretch', cat._mode === 'drag' && cat._actor.scale_y > 1);
        this._check('drag-not-interrupted', cat._mode === 'drag', cat._anim);
        cat._brain.settings.random = false;
        await this._shot('2-drag');
        this._button(Clutter.ButtonState.RELEASED);
        const drop = c.interactions.drop;
        const dropAnim = typeof drop === 'string' ? c.actions[drop].anim : drop.anim;
        const dropped = await this._until(() => cat._anim === dropAnim, 5000);
        this._check('drop-reaction', dropped && standing(), `${cat._anim}, wanted ${dropAnim}`);

        // Double-click: the character's pet reaction.
        await this._until(() => cat.free(5), 10000);
        await sleep(1200);
        const petAnims = new Set([c.actions[c.interactions.pet].anim, 'belly', 'love']);
        const cx = cat._x + cat._size / 2, cy = cat._y + cat._size / 2;
        this._move(cx, cy);
        await sleep(100);
        for (let i = 0; i < 2; i++) {
            this._button(Clutter.ButtonState.PRESSED);
            await sleep(40);
            this._button(Clutter.ButtonState.RELEASED);
            await sleep(80);
        }
        const petted = await this._until(() => petAnims.has(cat._anim), 3000);
        this._check('pet-reaction', petted, cat._anim);
        await this._shot('3-pet');
        if (CHARACTER === 'mochi')
            this._check('love-meter', cat._brain.love > 0, `${cat._brain.love} points`);
        await this._until(() => cat.free(5), 15000);

        // Pupils follow the pointer (when the eyes are open).
        cat.setIdle('idle');
        await sleep(600);
        const pupil = () => (cat._pupils[0].visible ? cat._pupils[0].x : null);
        this._move(5, cat._y);
        await sleep(3000); // the Professor's eyes are slow
        const left = pupil();
        this._move(area.width - 5, cat._y);
        await this._until(() => pupil() !== null && pupil() !== left, 5000);
        const right = pupil();
        this._check('eyes-follow', left !== null && right !== null && left !== right, `${left} vs ${right}`);

        // Drawn whole at this display scale, and still after it changes (at
        // 1, the test's monitors are too small to go to 2).
        const scaleFactor = () => St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const scale = scaleFactor();
        this._check('display-scale', scale === Number(GLib.getenv('KAIRO_TEST_SCALE') || 1), `${scale}`);
        for (const [name, to] of [['6-scale', scale], ['7-rescaled', 1], ['8-scaled-back', scale]].slice(0, scale > 1 ? 3 : 1)) {
            if (to !== scaleFactor())
                await this._setScale(to);
            await this._until(() => scaleFactor() === to, 5000);
            cat._brain.settings.random = false; // it may be a new one
            await this._until(() => cat._mode === 'idle' && cat._anim === 'idle' && !cat._bubble, 15000);
            this._check(`${name}-stands`, scaleFactor() === to && standing(), `scale ${scaleFactor()}, ${cat._mode}`);
            await this._drawnWhole(cat, name);
        }

        // Every system event plays the character's mapped reaction.
        this._move(area.width - 5, area.y + 40);
        for (const event of EVENTS) {
            if (!await this._until(() => cat.free(2), 20000))
                console.log(`KAIROTEST busy before ${event}: mode=${cat._mode} prio=${cat._prio} anim=${cat._anim} until=${Math.round(cat._until - cat.now())}`);
            const r = c.system[event];
            const want = new Set([c.actions[r.act].anim, c.actions[c.interactions.wake]?.anim ?? c.interactions.wake?.anim]);
            const reacted = cat._brain.system(event);
            const ok = reacted && await this._until(() => want.has(cat._anim), 3000);
            this._check(`event-${event}`, ok, `${cat._anim}, mood ${cat._brain.mood}, says "${cat._bubble?.text ?? ""}"`);
            if (event === 'battery-low')
                await this._shot('4-battery-low');
            // Let it finish before the next.
            cat._until = 0;
        }

        // Switching character: poof, then the new one.
        const next = CHARACTER === 'mochi' ? 'madhav' : 'mochi';
        cat.apply([true, next, 2, false, true, true, true, false, 5]);
        const switched = await this._until(() => cat._character === next && cat._actor, 5000);
        this._check('switch-character', switched, cat._character);
        await sleep(1500);
        await this._shot('5-switched');
        console.log('KAIROTEST done');
    }
}
