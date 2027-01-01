// Scenario "desktop-cube": switches workspaces by shortcut and by dragging
// the top bar, opens the overview and the app grid, screenshots each, and
// checks that GNOME's own animation is back when the cube is off.
// KAIRO_TEST_SCALE=2 checks 200%.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {MonitorGroup} from 'resource:///org/gnome/shell/ui/workspaceAnimation.js';
import {WorkspacesView} from 'resource:///org/gnome/shell/ui/workspacesView.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SHOTS = GLib.getenv('KAIRO_TEST_SHOTS');
const UUID = 'kairo@kairo.dev';
const DURATION = 1200;
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

export default class Driver extends Extension {
    enable() {
        const seat = Clutter.get_default_backend().get_default_seat();
        this._kb = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._mouse = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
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

    async _keys(...keys) {
        const t = GLib.get_monotonic_time();
        keys.forEach(k => this._kb.notify_keyval(t, k, Clutter.KeyState.PRESSED));
        await sleep(30);
        keys.reverse().forEach(k => this._kb.notify_keyval(t, k, Clutter.KeyState.RELEASED));
    }

    async _glide(x, y, steps = 12) {
        const [fromX, fromY] = global.get_pointer();
        for (let i = 1; i <= steps; i++) {
            this._mouse.notify_absolute_motion(GLib.get_monotonic_time(),
                fromX + (x - fromX) * i / steps, fromY + (y - fromY) * i / steps);
            await sleep(25);
        }
    }

    _active() {
        return global.workspace_manager.get_active_workspace_index();
    }

    _groups() {
        return Main.uiGroup.get_children().filter(a => a instanceof MonitorGroup);
    }

    _views() {
        return Main.overview._overview.controls._workspacesDisplay._workspacesViews.map(v => v._workspacesView ?? v)
            .filter(v => v instanceof WorkspacesView);
    }

    // Whether perspective makes one side of it smaller than the other.
    _turned(actor) {
        return actor.get_transform().get_value(0, 3) !== 0;
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        const mutter = new Gio.Settings({schema_id: 'org.gnome.mutter'});
        mutter.set_boolean('dynamic-workspaces', false);
        mutter.set_boolean('workspaces-only-on-primary', false);
        new Gio.Settings({schema_id: 'org.gnome.desktop.wm.preferences'}).set_int('num-workspaces', 4);
        new Gio.Settings({schema_id: 'org.gnome.desktop.background'}).set_string('primary-color', '#26304a');
        const windows = () => global.get_window_actors().map(a => a.meta_window)
            .filter(w => w.get_title()?.startsWith('Close '));
        await this._until(() => windows().length === 5, 90000);
        await sleep(1500);
        const tool = () => Main.extensionManager.lookup(UUID).stateObj._desktopCube;
        Gio.DBus.session.call('dev.kairo.Daemon', '/dev/kairo/Daemon', 'org.freedesktop.DBus.Peer', 'Ping',
            null, null, Gio.DBusCallFlags.NONE, -1, null, null);
        this._check('on, from kairod', await this._until(() => tool()._settings.enabled, 10000));
        const s = global.display.get_monitor_geometry(0).width / 1280;
        console.log(`KAIROTEST check scale=${s} workspaces=${global.workspace_manager.n_workspaces}`);
        for (const [i, w] of windows().entries()) {
            w.move_frame(true, (i === 4 ? 1500 : 250 + i * 120) * s, (150 + i * 60) * s);
            w.change_workspace_by_index([0, 1, 2, 1, 1][i], false);
        }
        await sleep(1000);

        // By shortcut.
        const next = () => this._keys(Clutter.KEY_Control_L, Clutter.KEY_Alt_L, Clutter.KEY_Right);
        const switching = next();
        await sleep(DURATION * 0.35);
        this._check('the cube turns', this._groups().length === 2 &&
            this._groups().every(g => g.progress > 0 && g.progress < 1));
        await this._shot('turn-1');
        await sleep(DURATION * 0.2);
        await this._shot('turn-2');
        await switching;
        this._check('on the next workspace', await this._until(() => this._active() === 1 && this._groups().length === 0));

        // By dragging the top bar, held halfway.
        const width = Main.layoutManager.primaryMonitor.width;
        const button = state => this._mouse.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, state);
        await this._glide(width * 0.75, 12 * s);
        button(Clutter.ButtonState.PRESSED);
        await this._glide(width * 0.3, 12 * s);
        await sleep(200);
        const [held] = this._groups();
        this._check('dragging the top bar turns it', held?.progress > 1.2 && held?.progress < 1.8, `${held?.progress}`);
        await this._shot('dragged');
        await this._glide(width * 0.1, 12 * s);
        button(Clutter.ButtonState.RELEASED);
        this._check('and lands on a workspace', await this._until(() => this._active() === 2 && this._groups().length === 0, 4000));

        // The overview.
        global.workspace_manager.get_workspace_by_index(1).activate(global.get_current_time());
        await this._until(() => this._groups().length === 0, 4000);
        await sleep(300);
        Main.overview.show();
        await sleep(100);
        await this._shot('overview-opening');
        await sleep(1200);
        await this._shot('overview');
        const [view] = this._views();
        this._check('sides turned away in the overview', this._turned(view._workspaces[0]) &&
            !this._turned(view._workspaces[1]) && this._turned(view._workspaces[2]));
        // A click on a side you see goes there.
        const monitor = Main.layoutManager.primaryMonitor;
        const y = monitor.y + monitor.height * 0.5;
        const hit = (x, actor) => {
            let a = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, x, y);
            while (a && a !== actor)
                a = a.get_parent();
            return a === actor;
        };
        this._check('the next side takes clicks where it shows', hit(monitor.x + monitor.width * 0.97, view._workspaces[2]) &&
            hit(monitor.x + monitor.width * 0.5, view._workspaces[1]));
        await this._glide(monitor.x + monitor.width * 0.97, y);
        button(Clutter.ButtonState.PRESSED);
        await sleep(40);
        button(Clutter.ButtonState.RELEASED);
        await sleep(120);
        if (Main.overview.visible)
            await this._shot('overview-turning');
        this._check('and goes there', await this._until(() => this._active() === 2));
        await sleep(600);
        // To the app grid and back.
        const apps = Main.overview._overview.controls.dash.showAppsButton;
        apps.checked = true;
        await sleep(1200);
        await this._shot('app-grid');
        this._check('unfolded above the app grid', this._views()[0]._workspaces.every(w => !this._turned(w)));
        apps.checked = false;
        await sleep(800);
        tool().apply([false, DURATION, true, true]);
        await sleep(300);
        await this._shot('overview-off');
        this._check('turning it off restores the overview', this._views()[0]._workspaces.every(w =>
            !this._turned(w) && w.opacity === 255 && w.pivot_point.x === 0.5));
        tool().apply([true, DURATION, true, true]);
        Main.overview.hide();
        await sleep(800);

        // Off mid-turn, then the extension.
        const wasGesture = Main.panel.get_actions().length;
        global.workspace_manager.get_workspace_by_index(1).activate(global.get_current_time());
        await sleep(DURATION * 0.3);
        Main.extensionManager.disableExtension(UUID);
        this._check('disabled mid-turn, the switch still completes',
            await this._until(() => this._active() === 1 && this._groups().length === 0));
        this._check('nothing of GNOME stays changed', !Object.hasOwn(MonitorGroup.prototype, 'ease_property') &&
            WorkspacesView.prototype._getSpacing.toString().includes('WORKSPACE_MIN_SPACING') &&
            Main.panel.get_actions().length === wasGesture - 1);
        await next();
        await sleep(600);
        this._check('and GNOME switches as before', this._active() === 2 && this._groups().length === 0);
        console.log('KAIROTEST done');
    }
}
