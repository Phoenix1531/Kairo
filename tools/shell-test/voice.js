// Scenario "voice": with a text field focused, Voice Typing opens at the
// bottom middle, listens (to KAIRO_VOICE_WAV instead of the microphone),
// and types what was said into the field. run.sh reports what the field
// ends up holding.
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
const windowTitled = title => global.get_window_actors().map(a => a.meta_window).find(w => w.get_title() === title);
// The app dictated into: run.sh's text app, or a browser page (whose
// title then starts with what was typed).
const TARGET = GLib.getenv('KAIRO_VOICE_APP') === 'chrome' ? 'Voice test' : 'Feedback test';
const target = () => global.get_window_actors().map(a => a.meta_window)
    .find(w => w.get_title()?.startsWith(TARGET) || w.get_title()?.startsWith('TYPED:'));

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
        console.log(`KAIROTEST shot ${name}`);
    }

    async _run() {
        Main.overview.hide();
        console.log('KAIROTEST waiting');
        for (let i = 0; i < 300 && Main.layoutManager._startingUp; i++)
            await sleep(200);
        // With Chrome, run.sh also starts the GTK text app (it takes the
        // fresh bus's slow start); let it appear first, or it takes focus.
        if (GLib.getenv('KAIRO_VOICE_APP') === 'chrome') {
            for (let i = 0; i < 300 && !windowTitled('Feedback test'); i++)
                await sleep(200);
            await sleep(1000);
        }
        // The target app takes a while on a fresh bus; wait until it has focus.
        let app;
        for (let i = 0; i < 300 && !(app && global.display.focus_window === app); i++) {
            await sleep(200);
            app = target();
            if (app && global.display.focus_window !== app)
                Main.activateWindow(app);
        }
        if (!app) {
            console.log('KAIROTEST error no text app');
            return;
        }
        await sleep(1500);

        // As the shortcut does: kairod runs kairo-ui --utility voice-typing.
        Gio.DBus.session.call('dev.kairo.Daemon', '/dev/kairo/Daemon', 'dev.kairo.Daemon1', 'Trigger',
            new GLib.Variant('(ss)', ['voice-typing', '']), null, Gio.DBusCallFlags.NONE, -1, null, null);
        let popup;
        for (let i = 0; i < 300 && !popup; i++) {
            await sleep(100);
            popup = windowTitled('Voice Typing');
        }
        if (!popup) {
            console.log('KAIROTEST error no popup');
            return;
        }
        await sleep(400);
        const f = popup.get_frame_rect();
        const area = Main.layoutManager.getWorkAreaForMonitor(popup.get_monitor());
        const centred = Math.abs(f.x + f.width / 2 - (area.x + area.width / 2)) <= 2;
        // It can grow a few pixels after it's placed.
        const bottom = Math.abs(area.y + area.height - 32 - (f.y + f.height)) <= 8;
        console.log(`KAIROTEST check popup=${f.x},${f.y} ${f.width}x${f.height} centred=${centred} at-bottom=${bottom} focused=${global.display.focus_window === popup} in-dock=${Shell.AppSystem.get_default().get_running().some(a => a.get_windows().includes(popup))}`);
        await this._shot('voice-listening');

        // The clip plays through, then it's written down and typed.
        for (let i = 0; i < 600 && windowTitled('Voice Typing'); i++)
            await sleep(100);
        await sleep(1500);
        console.log(`KAIROTEST check popup-closed=${!windowTitled('Voice Typing')} focus=${global.display.focus_window?.get_title()}`);
        console.log(`KAIROTEST check target-title=${target()?.get_title()}`);
        await this._shot('voice-typed');
        console.log('KAIROTEST done');
    }
}
