// Kairo's GNOME Shell extension.
//
// GNOME doesn't let ordinary apps watch the clipboard or type into other
// apps, so this does both for Kairo (docs/PLAN.md §1):
//
// - forwards each copy to kairod over D-Bus. kairod says which type to
//   send, or to skip the copy (secrets, ignored apps, history turned off);
// - serves dev.kairo.Shell1.Paste, which presses Ctrl+V once focus has left
//   Kairo's picker. Kairo says which apps need Ctrl+Shift+V (terminals);
// - serves dev.kairo.Shell1.Screenshot, which captures the screen without
//   the flash and the delay of the screenshot portal;
// - draws Copy & Paste Feedback (feedback.js), following kairod's Feedback
//   property for its settings;
// - reports the focused app and idleness to kairod for Screen Time
//   (screen_time.js);
// - shows the Idle Screen (idle_screen.js), following kairod's IdleScreen
//   property;
// - serves dev.kairo.Shell1.RegisterOverlayGroup and SetOverlayPassThrough for
//   Draw on Screen; overlay.js keeps the overlay's windows placed, stacked
//   and click-through as needed (Wayland apps can't do that themselves);
// - centers the Quick Launcher on the screen in use, and puts the Notch's
//   panel under the top bar (placement.js);
// - replaces the clock with the Notch when it's on (notch.js, mpris.js);
// - plays the Closing Window Effect as app windows close (closing_effect.js),
//   following kairod's ClosingEffect property;
// - serves dev.kairo.Shell1.ToggleAlwaysOnTop, which pins the focused window
//   above the others (always_on_top.js), following kairod's AlwaysOnTop property;
// - shows Window Zones while a window is dragged with Shift and puts windows
//   in them (window_zones.js), following kairod's WindowZones property;
// - pours minimized windows into their dock icon (magic_lamp.js), following
//   kairod's MagicLamp property;
// - turns workspaces into the sides of a cube (desktop_cube.js), following
//   kairod's DesktopCube property.
//
// dev.kairo.Shell1 only answers kairo-ui: a silent screenshot or synthetic
// keypress for any app on the session would undo protections GNOME has on
// purpose.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {AlwaysOnTop} from './always_on_top.js';
import {Cat} from './cat.js';
import {ClosingEffect} from './closing_effect.js';
import {DesktopCube} from './desktop_cube.js';
import {Feedback} from './feedback.js';
import {IdleScreen} from './idle_screen.js';
import {MagicLamp} from './magic_lamp.js';
import {Notch} from './notch.js';
import {OverlayManager} from './overlay.js';
import {Placement} from './placement.js';
import {ScreenTime} from './screen_time.js';
import {WindowZones} from './window_zones.js';

const BUS_NAME = 'dev.kairo.Daemon';
const OBJECT_PATH = '/dev/kairo/Daemon';
const INTERFACE = 'dev.kairo.Daemon1';

const SHELL_BUS_NAME = 'dev.kairo.Shell';
const SHELL_OBJECT_PATH = '/dev/kairo/Shell';
const SHELL_INTERFACE = `
<node>
  <interface name="dev.kairo.Shell1">
    <!-- Presses Ctrl+V in the focused app, once that isn't Kairo. Apps whose
         id contains one of shift_apps get Ctrl+Shift+V. Returns that app's id. -->
    <method name="Paste">
      <arg type="as" name="shift_apps" direction="in"/>
      <arg type="s" name="app_id" direction="out"/>
    </method>
    <!-- Captures every monitor to a PNG in $XDG_RUNTIME_DIR and returns its
         path, without the caller's Draw on Screen palette. The caller
         deletes the file. -->
    <method name="Screenshot">
      <arg type="s" name="path" direction="out"/>
    </method>
    <!-- Plays the Copy & Paste Feedback effects under the pointer. -->
    <method name="PreviewFeedback"/>
    <!-- Shows the Idle Screen until the next input. -->
    <method name="PreviewIdleScreen"/>
    <!-- Kairo Cats: the cat drops in (if it isn't out) and shows a
         reaction: "" says hi, "pet", or a system event's name
         (battery-low, charging, cpu-high, offline, ...). -->
    <method name="PreviewCat">
      <arg type="s" name="what" direction="in"/>
    </method>
    <!-- Draw on Screen: registers the caller's overlay group (canvas
         windows by title, each with the monitor it covers as x, y, width,
         height in layout pixels, and the palette window by title) and
         keeps it placed and stacked until its windows go away. anchor is
         where the palette starts: top, bottom, top-left, top-right,
         bottom-left or bottom-right. Returns whether all windows appeared. -->
    <method name="RegisterOverlayGroup">
      <arg type="a(siiii)" name="canvases" direction="in"/>
      <arg type="s" name="palette" direction="in"/>
      <arg type="s" name="anchor" direction="in"/>
      <arg type="b" name="registered" direction="out"/>
    </method>
    <!-- Lets clicks fall through the caller's canvases to the apps below
         (on = true), or makes them take input again. The palette always
         takes input. Returns whether the caller has a registered overlay. -->
    <method name="SetOverlayPassThrough">
      <arg type="b" name="on" direction="in"/>
      <arg type="b" name="registered" direction="out"/>
    </method>
    <!-- Always On Top: pins the focused window above all others, or unpins it. -->
    <method name="ToggleAlwaysOnTop"/>
  </interface>
</node>`;
const KAIRO_APP_ID = 'dev.kairo.Kairo';
const KAIRO_EXECUTABLE = 'kairo-ui';
// How long Paste waits for focus to leave Kairo, in milliseconds.
const FOCUS_TIMEOUT_MS = 1000;
// Then how long it lets the app settle: a browser puts focus back in the
// page's text box a moment after its window gets focus, and a paste before
// that goes nowhere.
const SETTLE_MS = 120;

export default class KairoExtension extends Extension {
    enable() {
        this._cancellable = new Gio.Cancellable();
        this._reportedError = false;
        // Whether any Kairo utility is on (kairod's Enabled property). While
        // false — the hub's "All utilities" switch is off — the extension does
        // nothing: no clipboard watching, no focus reporting. Starts true so
        // an older or unreachable kairod never silently stops clipboard history.
        this._enabled = true;
        this._selection = global.display.get_selection();
        // Counts clipboard changes, so a copy whose content arrives after
        // the next copy is dropped (see _onCopy).
        this._copySeq = 0;
        this._ownerChangedId = this._selection.connect(
            'owner-changed', (_selection, type, source) => {
                if (type !== Meta.SelectionType.SELECTION_CLIPBOARD)
                    return;
                this._copySeq++;
                if (!this._enabled)
                    return;
                if (source) {
                    this._onCopy(source.get_mimetypes());
                    this._feedback.copied();
                }
            });

        this._feedback = new Feedback();
        this._idleScreen = new IdleScreen();
        this._closingEffect = new ClosingEffect();
        this._alwaysOnTop = new AlwaysOnTop();
        this._windowZones = new WindowZones();
        this._magicLamp = new MagicLamp();
        this._desktopCube = new DesktopCube();
        this._overlays = new OverlayManager();
        this._placement = new Placement();
        this._screenTime = new ScreenTime((app, idleSecs) =>
            this._call('ScreenTimeFocus', new GLib.Variant('(su)', [app, idleSecs]), () => {}));
        // Settings come from kairod, now and whenever it (re)starts or
        // reloads its config.
        this._feedbackChangedId = Gio.DBus.session.signal_subscribe(
            BUS_NAME, 'org.freedesktop.DBus.Properties', 'PropertiesChanged', OBJECT_PATH,
            null, Gio.DBusSignalFlags.NONE, (...args) => {
                const [iface, changed] = args[5].deepUnpack();
                if (iface !== INTERFACE)
                    return;
                if (changed.Feedback)
                    this._feedback.apply(changed.Feedback.deepUnpack());
                if (changed.IdleScreen)
                    this._idleScreen.apply(changed.IdleScreen.deepUnpack());
                if (changed.ClosingEffect)
                    this._closingEffect.apply(changed.ClosingEffect.deepUnpack());
                if (changed.AlwaysOnTop)
                    this._alwaysOnTop.apply(changed.AlwaysOnTop.deepUnpack());
                if (changed.WindowZones)
                    this._windowZones.apply(changed.WindowZones.deepUnpack());
                if (changed.MagicLamp)
                    this._magicLamp.apply(changed.MagicLamp.deepUnpack());
                if (changed.DesktopCube)
                    this._desktopCube.apply(changed.DesktopCube.deepUnpack());
                if (changed.Notch)
                    this._setNotch(changed.Notch.deepUnpack());
                if (changed.Pomodoro)
                    this._notch?.setPomodoro(changed.Pomodoro.deepUnpack());
                if (changed.Cat)
                    this._setCat(changed.Cat.deepUnpack());
                if (changed.Enabled)
                    this._setEnabled(changed.Enabled.deepUnpack());
            });
        // Kairo Cats' system awareness: kairod says what changed.
        this._catEventId = Gio.DBus.session.signal_subscribe(
            BUS_NAME, INTERFACE, 'CatEvent', OBJECT_PATH, null, Gio.DBusSignalFlags.NONE,
            (...args) => this._cat?.systemEvent(args[5].deepUnpack()[0]));
        this._daemonWatchId = Gio.bus_watch_name_on_connection(
            Gio.DBus.session, BUS_NAME, Gio.BusNameWatcherFlags.NONE,
            () => {
                this._loadFeedbackSettings();
                // A restarted kairod doesn't know what has focus.
                this._screenTime.report();
            }, null);
        this._loadFeedbackSettings();

        this._keyboard = Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._timeouts = new Set();
        this._dbus = Gio.DBusExportedObject.wrapJSObject(SHELL_INTERFACE, this);
        this._dbus.export(Gio.DBus.session, SHELL_OBJECT_PATH);
        this._nameId = Gio.bus_own_name_on_connection(
            Gio.DBus.session, SHELL_BUS_NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    disable() {
        this._selection.disconnect(this._ownerChangedId);
        Gio.DBus.session.signal_unsubscribe(this._feedbackChangedId);
        Gio.DBus.session.signal_unsubscribe(this._catEventId);
        Gio.bus_unwatch_name(this._daemonWatchId);
        this._feedback.destroy();
        this._idleScreen.destroy();
        this._idleScreen = null;
        this._desktopCube.destroy();
        this._desktopCube = null;
        // Before the closing effect, which patched the same function first.
        this._magicLamp.destroy();
        this._magicLamp = null;
        this._closingEffect.destroy();
        this._closingEffect = null;
        this._alwaysOnTop.destroy();
        this._alwaysOnTop = null;
        this._windowZones.destroy();
        this._windowZones = null;
        // Before the cancellable: its last report must still go out.
        this._screenTime.destroy();
        this._screenTime = null;
        this._overlays.destroy();
        this._overlays = null;
        this._placement.destroy();
        this._placement = null;
        this._notch?.destroy();
        this._notch = null;
        this._cat?.destroy();
        this._cat = null;
        this._feedback = null;
        this._cancellable.cancel();
        Gio.bus_unown_name(this._nameId);
        this._dbus.unexport();
        for (const id of this._timeouts)
            GLib.source_remove(id);
        this._selection = null;
        this._cancellable = null;
        this._dbus = null;
        this._keyboard = null;
        this._timeouts = null;
    }

    async PasteAsync([shiftApps], invocation) {
        if (!await this._fromKairo(invocation))
            return;
        const deadline = GLib.get_monotonic_time() + FOCUS_TIMEOUT_MS * 1000;
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
            const window = global.display.focus_window;
            const app = window ? Shell.WindowTracker.get_default().get_window_app(window) : null;
            const appId = app?.get_id() ?? '';
            const kairo = window?.get_gtk_application_id() === KAIRO_APP_ID ||
                appId.startsWith(KAIRO_APP_ID);
            if (kairo && GLib.get_monotonic_time() < deadline)
                return GLib.SOURCE_CONTINUE;
            this._timeouts.delete(id);
            if (kairo) {
                invocation.return_dbus_error(
                    'dev.kairo.Shell1.Error.FocusStuck', 'Kairo still has focus');
                return GLib.SOURCE_REMOVE;
            }
            const lower = appId.toLowerCase();
            const shift = shiftApps.some(s => s && lower.includes(s.toLowerCase()));
            const settle = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SETTLE_MS, () => {
                this._timeouts.delete(settle);
                this._pressPaste(shift);
                this._feedback.kairoPasted();
                invocation.return_value(new GLib.Variant('(s)', [appId]));
                return GLib.SOURCE_REMOVE;
            });
            this._timeouts.add(settle);
            return GLib.SOURCE_REMOVE;
        });
        this._timeouts.add(id);
    }

    async ScreenshotAsync(_params, invocation) {
        const pid = await this._fromKairo(invocation);
        if (!pid)
            return;
        const path = GLib.build_filenamev([
            GLib.get_user_runtime_dir(), `kairo-capture-${GLib.get_monotonic_time()}.png`,
        ]);
        try {
            const stream = Gio.File.new_for_path(path)
                .replace(null, false, Gio.FileCreateFlags.PRIVATE, null);
            const shooter = new Shell.Screenshot();
            // Draw on Screen's palette stays out of its own captures.
            const restore = this._overlays.hidePalette(pid);
            await new Promise((resolve, reject) => {
                shooter.screenshot(false, stream, (source, result) => {
                    try {
                        source.screenshot_finish(result);
                        resolve();
                    } catch (e) {
                        reject(e);
                    }
                });
            }).finally(restore);
            stream.close(null);
            invocation.return_value(new GLib.Variant('(s)', [path]));
        } catch (e) {
            GLib.unlink(path);
            invocation.return_dbus_error('dev.kairo.Shell1.Error.Failed', e.message);
        }
    }

    async PreviewCatAsync([what], invocation) {
        if (!await this._fromKairo(invocation))
            return;
        this._makeCat().preview(what);
        invocation.return_value(null);
    }

    async PreviewIdleScreenAsync(_params, invocation) {
        if (!await this._fromKairo(invocation))
            return;
        this._idleScreen.preview();
        invocation.return_value(null);
    }

    async PreviewFeedbackAsync(_params, invocation) {
        if (!await this._fromKairo(invocation))
            return;
        this._feedback.preview();
        invocation.return_value(null);
    }

    async ToggleAlwaysOnTopAsync(_params, invocation) {
        if (!await this._fromKairo(invocation))
            return;
        this._alwaysOnTop.toggle();
        invocation.return_value(null);
    }

    async RegisterOverlayGroupAsync([canvases, palette, anchor], invocation) {
        const pid = await this._fromKairo(invocation);
        if (!pid)
            return;
        const registered = await this._overlays.register(pid, canvases, palette, anchor);
        invocation.return_value(new GLib.Variant('(b)', [registered]));
    }

    async SetOverlayPassThroughAsync([on], invocation) {
        const pid = await this._fromKairo(invocation);
        if (!pid)
            return;
        invocation.return_value(new GLib.Variant('(b)', [this._overlays.setPassThrough(pid, on)]));
    }

    // Stops or resumes the extension's own watching when Kairo is toggled all
    // on or all off. Individual features (feedback, idle screen, closing
    // effect, notch) already follow their own properties; this is the master.
    _setEnabled(on) {
        this._enabled = Boolean(on);
        this._screenTime?.setActive(this._enabled);
    }

    _loadFeedbackSettings() {
        // Reading the property starts kairod if it isn't running.
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'Enabled']),
            reply => this._setEnabled(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'Feedback']),
            reply => this._feedback?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'IdleScreen']),
            reply => this._idleScreen?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'ClosingEffect']),
            reply => this._closingEffect?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'AlwaysOnTop']),
            reply => this._alwaysOnTop?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'WindowZones']),
            reply => this._windowZones?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'MagicLamp']),
            reply => this._magicLamp?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'DesktopCube']),
            reply => this._desktopCube?.apply(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'Notch']),
            reply => this._setNotch(reply.deepUnpack()[0].deepUnpack()));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'Cat']),
            reply => this._setCat(reply.deepUnpack()[0].deepUnpack()));
    }

    // Kairo Cat, made on first use; follows kairod's Cat property.
    _makeCat() {
        this._cat ??= new Cat(this.path, {
            greetToday: done => this._call('GreetToday', null, reply => done(reply.deepUnpack()[0])),
            love: (character, points, done) => this._call('Love',
                new GLib.Variant('(su)', [character, points]), reply => done(reply.deepUnpack()[0])),
        });
        return this._cat;
    }

    _setCat(state) {
        if (this._cancellable && (state[0] || this._cat))
            this._makeCat().apply(state);
    }

    // Shows or removes the Notch, following kairod's Notch property.
    _setNotch(on) {
        if (!this._cancellable || on === Boolean(this._notch))
            return;
        if (!on) {
            this._notch.destroy();
            this._notch = null;
            return;
        }
        this._notch = new Notch(() =>
            this._call('Trigger', new GLib.Variant('(ss)', ['notch', '']), () => {}));
        this._call('org.freedesktop.DBus.Properties.Get',
            new GLib.Variant('(ss)', [INTERFACE, 'Pomodoro']),
            reply => this._notch?.setPomodoro(reply.deepUnpack()[0].deepUnpack()));
    }

    // The caller's pid if it is kairo-ui (judged by its executable), else 0
    // after answering the invocation with an error.
    async _fromKairo(invocation) {
        try {
            const reply = await new Promise((resolve, reject) => {
                Gio.DBus.session.call(
                    'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
                    'GetConnectionUnixProcessID',
                    new GLib.Variant('(s)', [invocation.get_sender()]), null,
                    Gio.DBusCallFlags.NONE, -1, null, (connection, result) => {
                        try {
                            resolve(connection.call_finish(result));
                        } catch (e) {
                            reject(e);
                        }
                    });
            });
            const [pid] = reply.deepUnpack();
            // A rebuilt binary reads as "<path> (deleted)" while it runs.
            const exe = GLib.file_read_link(`/proc/${pid}/exe`).replace(/ \(deleted\)$/, '');
            if (GLib.path_get_basename(exe) === KAIRO_EXECUTABLE)
                return pid;
        } catch (e) {
            console.warn(`Kairo: couldn't identify a caller: ${e.message}`);
        }
        invocation.return_dbus_error(
            'org.freedesktop.DBus.Error.AccessDenied', 'only Kairo may use this');
        return 0;
    }

    _pressPaste(shift) {
        const keys = shift
            ? [Clutter.KEY_Control_L, Clutter.KEY_Shift_L, Clutter.KEY_v]
            : [Clutter.KEY_Control_L, Clutter.KEY_v];
        const time = GLib.get_monotonic_time();
        for (const key of keys)
            this._keyboard.notify_keyval(time, key, Clutter.KeyState.PRESSED);
        for (const key of [...keys].reverse())
            this._keyboard.notify_keyval(time, key, Clutter.KeyState.RELEASED);
    }

    // Reading the clipboard reads whatever it holds *now*, so this checks
    // that no newer copy came in meanwhile: otherwise a password copied
    // right after would be stored under this copy's app, past the
    // password-manager hint and the ignore list.
    _onCopy(mimes) {
        const app = Shell.WindowTracker.get_default().focus_app;
        const source = app?.get_id() ?? '';
        const cancellable = this._cancellable;
        const seq = this._copySeq;
        const current = () => !cancellable.is_cancelled() && seq === this._copySeq;
        this._call('ClipboardOffer', new GLib.Variant('(ass)', [mimes, source]), reply => {
            const [mime] = reply.deepUnpack();
            if (!mime || !current())
                return;
            St.Clipboard.get_default().get_content(
                St.ClipboardType.CLIPBOARD, mime, (_clipboard, bytes) => {
                    if (!current() || !bytes || bytes.get_size() === 0)
                        return;
                    const args = GLib.Variant.new_tuple([
                        new GLib.Variant('s', mime),
                        new GLib.Variant('s', source),
                        GLib.Variant.new_from_bytes(new GLib.VariantType('ay'), bytes, true),
                    ]);
                    this._call('ClipboardAdd', args, () => {});
                });
        });
    }

    // Calls kairod. `method` is on dev.kairo.Daemon1 unless qualified with
    // another interface ("org.freedesktop.DBus.Properties.Get").
    _call(method, args, onReply) {
        const cancellable = this._cancellable;
        const dot = method.lastIndexOf('.');
        const [iface, name] = dot < 0
            ? [INTERFACE, method]
            : [method.slice(0, dot), method.slice(dot + 1)];
        Gio.DBus.session.call(
            BUS_NAME, OBJECT_PATH, iface, name, args, null,
            Gio.DBusCallFlags.NONE, -1, cancellable, (connection, result) => {
                let reply;
                try {
                    reply = connection.call_finish(result);
                } catch (e) {
                    // Kairo not running or not installed: say so once, not per copy.
                    if (!cancellable.is_cancelled() && !this._reportedError) {
                        this._reportedError = true;
                        console.warn(`Kairo: ${method} failed: ${e.message}`);
                    }
                    return;
                }
                this._reportedError = false;
                onReply(reply);
            });
    }
}
