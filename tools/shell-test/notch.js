// Scenario "notch": the Notch replaces the clock, a click opens its panel
// under it, and a running Pomodoro shows in it.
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

    _click(x, y) {
        const seat = Clutter.get_default_backend().get_default_seat();
        this._pointer ??= seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const t = GLib.get_monotonic_time();
        this._pointer.notify_absolute_motion(t, x, y);
        this._pointer.notify_button(t + 10, Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        this._pointer.notify_button(t + 20, Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
    }

    _daemon(method) {
        Gio.DBus.session.call('dev.kairo.Daemon', '/dev/kairo/Daemon', 'dev.kairo.Daemon1', method,
            null, null, Gio.DBusCallFlags.NONE, -1, null, null);
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        for (let i = 0; i < 300 && Main.layoutManager._startingUp; i++)
            await sleep(200);
        // Desktop Icons takes focus once as it starts; in a real session
        // that's long before anyone clicks the Notch.
        for (let i = 0; i < 300; i++) {
            if (global.get_window_actors().some(a => a.meta_window.get_title()?.startsWith('Desktop Icons')))
                break;
            await sleep(200);
        }
        await sleep(3000);
        const dateMenu = Main.panel.statusArea.dateMenu;
        for (let i = 0; i < 100 && dateMenu._clockDisplay.visible; i++)
            await sleep(200);
        console.log(`KAIROTEST check clock-hidden=${!dateMenu._clockDisplay.visible}`);
        await sleep(1000);
        await this._shot('notch-idle');

        const [x, y] = dateMenu.get_transformed_position();
        const [w, h] = dateMenu.get_transformed_size();
        this._click(x + w / 2, y + h / 2);
        let panel;
        for (let i = 0; i < 300 && !panel; i++) {
            await sleep(200);
            panel = global.get_window_actors().map(a => a.meta_window).find(win => win.get_title() === 'Kairo Notch');
        }
        if (!panel) {
            console.log('KAIROTEST error no panel window');
            return;
        }
        await sleep(2500);
        const f = panel.get_frame_rect();
        const m = Main.layoutManager.primaryMonitor;
        console.log(`KAIROTEST check panel=${f.x},${f.y} ${f.width}x${f.height} centered=${Math.abs(f.x + f.width / 2 - (m.x + m.width / 2)) <= 2} below-bar=${f.y >= Main.panel.height} focused=${global.display.focus_window === panel} focus=${global.display.focus_window?.get_wm_class()}/${global.display.focus_window?.get_title()}`);
        await this._shot('notch-panel');
        const inDock = Shell.AppSystem.get_default().get_running().some(a => a.get_windows().includes(panel));
        console.log(`KAIROTEST check notch-in-dock=${inDock}`);

        this._daemon('PomodoroToggle');
        await sleep(2500);
        await this._shot('notch-pomodoro');
        // Paused shows a pause icon, not the word.
        this._daemon('PomodoroToggle');
        await sleep(1500);
        await this._shot('notch-paused');
        console.log(`KAIROTEST check mic-indicator-found=${Boolean(Main.panel.statusArea.quickSettings?._volumeInput?._indicator)}`);
        this._daemon('PomodoroToggle');
        await sleep(500);
        // Ending focus starts a break, with a notification.
        this._daemon('PomodoroSkip');
        await sleep(2000);
        await this._shot('notch-break');
        this._daemon('PomodoroReset');

        // A dropdown's list is a popup that takes focus: the panel must
        // stay open for it, and still close when focus really leaves.
        this._click(f.x + 522, f.y + 378);
        await sleep(1500);
        await this._shot('notch-convert');
        this._click(f.x + 705, f.y + 216);
        await sleep(1500);
        const open = () => global.get_window_actors().some(a => a.meta_window.get_title() === 'Kairo Notch');
        // Clicking another app moves focus; the bare wallpaper doesn't
        // without Desktop Icons, which the harness turns off.
        const clickAway = () => {
            const other = global.get_window_actors().map(a => a.meta_window).find(win => win.get_title() === 'Feedback test');
            const r = other.get_frame_rect();
            this._click(r.x + r.width / 2, r.y + r.height - 20);
        };
        console.log(`KAIROTEST check dropdown-open panel-open=${open()} focus=${global.display.focus_window?.get_title()}`);
        await this._shot('notch-dropdown');
        this._key(Clutter.KEY_Escape);
        await sleep(800);
        console.log(`KAIROTEST check dropdown-closed panel-open=${open()}`);
        clickAway();
        await sleep(1500);
        console.log(`KAIROTEST check clicked-away panel-open=${open()} focus=${global.display.focus_window?.get_title()}`);

        // Pinned, it stays open when you click elsewhere; the Notch still
        // closes it.
        this._click(x + w / 2, y + h / 2);
        await sleep(2500);
        const g = global.get_window_actors().map(a => a.meta_window).find(win => win.get_title() === 'Kairo Notch').get_frame_rect();
        this._click(g.x + g.width - 72, g.y + 28);
        await sleep(800);
        await this._shot('notch-pinned');
        clickAway();
        await sleep(1500);
        const panelWindow = () => global.get_window_actors().map(a => a.meta_window).find(win => win.get_title() === 'Kairo Notch');
        const onTop = () => {
            const windows = global.get_window_actors().map(a => a.meta_window).filter(win => !win.is_override_redirect());
            return global.display.sort_windows_by_stacking(windows).at(-1) === panelWindow();
        };
        console.log(`KAIROTEST check pinned-clicked-away panel-open=${open()} on-top=${onTop()} focus=${global.display.focus_window?.get_title()}`);
        // Over a full-screen app too.
        const other = global.get_window_actors().map(a => a.meta_window).find(win => win.get_title() === 'Feedback test');
        other.make_fullscreen();
        await sleep(1000);
        clickAway();
        await sleep(1000);
        console.log(`KAIROTEST check pinned-fullscreen panel-open=${open()} on-top=${onTop()} other-fullscreen=${other.is_fullscreen()} focus=${global.display.focus_window?.get_title()}`);
        await this._shot('notch-pinned-fullscreen');
        other.unmake_fullscreen();
        await sleep(500);
        this._click(x + w / 2, y + h / 2);
        await sleep(1500);
        console.log(`KAIROTEST check pinned-notch-click panel-open=${open()}`);
        console.log('KAIROTEST done');
    }
}
