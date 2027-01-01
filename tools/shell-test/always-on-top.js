// Scenario "always-on-top": pins one of closing-app.py's windows through
// kairo-ui, as the shortcut does, then checks it stays above the others, its
// border follows it (both monitors, maximized, fullscreen), and that nothing
// is left behind however it ends. KAIRO_TEST_SCALE=2 checks 200%.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const UUID = 'kairo@kairo.dev';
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

    _tool() {
        return Main.extensionManager.lookup(UUID).stateObj._alwaysOnTop;
    }

    _borders() {
        return global.get_window_actors().flatMap(a => a.get_children().filter(c => c instanceof St.Widget));
    }

    // The border is there, and its inner edge is the window's visible frame.
    _bordered(window) {
        const [border] = window.get_compositor_private().get_children().filter(c => c instanceof St.Widget);
        if (!border?.visible)
            return false;
        const t = 3 * St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const [x, y] = border.get_transformed_position();
        const [width, height] = border.get_transformed_size();
        const f = window.get_frame_rect();
        return Math.round(x) === f.x - t && Math.round(y) === f.y - t &&
            Math.round(width) === f.width + 2 * t && Math.round(height) === f.height + 2 * t;
    }

    _onTop(window, other) {
        return window.get_layer() === Meta.StackLayer.TOP &&
            global.display.sort_windows_by_stacking([window, other])[1] === window;
    }

    _clean(window) {
        return !window.is_above() && window.get_layer() === Meta.StackLayer.NORMAL && this._borders().length === 0;
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        const windows = () => global.get_window_actors().map(a => a.meta_window)
            .filter(w => w.get_title()?.startsWith('Close '));
        await this._until(() => windows().length === 5, 90000);
        // run.sh may have stopped the kairod that was about to send these.
        Gio.DBus.session.call('dev.kairo.Daemon', '/dev/kairo/Daemon', 'org.freedesktop.DBus.Peer', 'Ping',
            null, null, Gio.DBusCallFlags.NONE, -1, null, null);
        this._check('on, from kairod', await this._until(() => this._tool()._settings.enabled, 10000));
        const [pinned, other, ...rest] = windows();
        const s = global.display.get_monitor_geometry(0).width / 1280;
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        console.log(`KAIROTEST check scale=${s} theme scale=${scale}`);
        rest.forEach(w => w.minimize());
        pinned.move_frame(true, 300 * s, 200 * s);
        other.move_frame(true, 420 * s, 280 * s);
        pinned.activate(global.get_current_time());
        await sleep(1000);

        // The shortcut's command.
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
        for (const [k, v] of [['KAIRO_NON_UNIQUE', '1'], ['GDK_BACKEND', 'wayland'], ['WAYLAND_DISPLAY', 'kairo-test-0']])
            launcher.setenv(k, v, true);
        const ui = launcher.spawnv([GLib.getenv('KAIRO_TEST_UI'), '--utility', 'always-on-top']);
        const pinnedByUi = await this._until(() => pinned.is_above(), 40000);
        this._check('kairo-ui pins the focused window', pinnedByUi);
        ui.force_exit();
        if (!pinnedByUi)
            throw new Error(`not pinned; focus is ${global.display.focus_window?.get_title()}`);
        await sleep(500);
        other.activate(global.get_current_time());
        await sleep(500);
        this._check('stays above the focused window',
            this._onTop(pinned, other) && global.display.focus_window === other);
        this._check('border on the frame', this._bordered(pinned));
        await this._shot('pinned');

        pinned.move_frame(true, 1400 * s, 150 * s);
        this._check('border on the second monitor',
            await this._until(() => pinned.get_monitor() === 1 && this._bordered(pinned)));
        await this._shot('second-monitor');
        pinned.move_resize_frame(true, 320 * s, 180 * s, 620 * s, 420 * s);
        this._check('border after a resize', await this._until(() =>
            pinned.get_frame_rect().width === 620 * s && this._bordered(pinned)));

        pinned.maximize(Meta.MaximizeFlags.BOTH);
        await sleep(800);
        this._check('no border while maximized', !this._borders().some(b => b.visible));
        pinned.unmaximize(Meta.MaximizeFlags.BOTH);
        await sleep(800);
        this._check('on top again once restored', this._onTop(pinned, other) && this._bordered(pinned),
            `layer ${pinned.get_layer()}`);
        pinned.make_fullscreen();
        await sleep(800);
        this._check('no border while fullscreen', !this._borders().some(b => b.visible));
        pinned.unmake_fullscreen();
        await sleep(800);
        this._check('on top again after fullscreen', this._onTop(pinned, other) && this._bordered(pinned),
            `layer ${pinned.get_layer()}`);

        // Pinned while maximized: says why nothing changes, then works.
        other.maximize(Meta.MaximizeFlags.BOTH);
        other.activate(global.get_current_time());
        await sleep(800);
        this._tool().toggle();
        await sleep(300);
        await this._shot('pinned-maximized');
        other.unmaximize(Meta.MaximizeFlags.BOTH);
        await sleep(800);
        this._check('pinned while maximized, on top once restored',
            other.get_layer() === Meta.StackLayer.TOP && this._bordered(other), `layer ${other.get_layer()}`);
        other.activate(global.get_current_time());
        this._tool().toggle();
        this._check('the shortcut unpins', !other.is_above() && this._borders().length === 1);

        pinned.unmake_above();
        this._check('unpinned from the title bar menu', this._clean(pinned));

        // A locked screen disables extensions; the pin comes back after.
        pinned.activate(global.get_current_time());
        await sleep(300);
        this._tool().toggle();
        Main.extensionManager.disableExtension(UUID);
        await sleep(500);
        this._check('disabling the extension leaves nothing', this._clean(pinned));
        Main.extensionManager.enableExtension(UUID);
        this._check('the pin returns with the extension', await this._until(() => this._bordered(pinned), 10000));

        // Settings, then off, both through kairod.
        const config = `${GLib.get_user_config_dir()}/kairo/config.toml`;
        const before = new TextDecoder().decode(GLib.file_get_contents(config)[1]);
        const reload = async text => {
            GLib.file_set_contents(config, `${before}\n${text}\n`);
            Gio.DBus.session.call_sync('dev.kairo.Daemon', '/dev/kairo/Daemon', 'dev.kairo.Daemon1',
                'ReloadConfig', null, null, Gio.DBusCallFlags.NONE, 5000, null);
            await sleep(500);
        };
        await reload('[always-on-top]\ncolor = "#42C7B7"\nthickness = 8');
        this._check('new color and thickness', this._borders()[0]?.style.includes('8px solid #42C7B7'));
        await this._shot('teal');
        await reload('[utilities.always-on-top]\nenabled = false');
        this._check('turning it off leaves nothing', this._clean(pinned));
        this._tool().toggle();
        this._check('off, the shortcut does nothing', this._clean(pinned));

        await reload('');
        this._tool().toggle();
        this._check('pinned again', pinned.is_above());
        pinned.delete(global.get_current_time());
        await sleep(1500);
        this._check('closing a pinned window', this._tool()._pins.size === 0 && this._borders().length === 0);
        console.log('KAIROTEST done');
    }
}
