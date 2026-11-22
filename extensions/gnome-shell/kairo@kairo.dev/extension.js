// Kairo's GNOME Shell extension.
//
// GNOME doesn't let ordinary apps watch the clipboard or type into other
// apps, so this does both for Kairo (docs/PLAN.md §1):
//
// - forwards each copy to kairod over D-Bus. kairod says which type to
//   send, or to skip the copy (secrets, ignored apps, history turned off);
// - serves dev.kairo.Shell1.Paste, which presses Ctrl+V once focus has left
//   Kairo's picker. Kairo says which apps need Ctrl+Shift+V (terminals).

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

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
  </interface>
</node>`;
const KAIRO_APP_ID = 'dev.kairo.Kairo';
// How long Paste waits for focus to leave Kairo, in milliseconds.
const FOCUS_TIMEOUT_MS = 1000;

export default class KairoExtension extends Extension {
    enable() {
        this._cancellable = new Gio.Cancellable();
        this._reportedError = false;
        this._selection = global.display.get_selection();
        this._ownerChangedId = this._selection.connect(
            'owner-changed', (_selection, type, source) => {
                if (type === Meta.SelectionType.SELECTION_CLIPBOARD && source)
                    this._onCopy(source.get_mimetypes());
            });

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

    PasteAsync([shiftApps], invocation) {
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
            this._pressPaste(shift);
            invocation.return_value(new GLib.Variant('(s)', [appId]));
            return GLib.SOURCE_REMOVE;
        });
        this._timeouts.add(id);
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

    _onCopy(mimes) {
        const app = Shell.WindowTracker.get_default().focus_app;
        const source = app?.get_id() ?? '';
        const cancellable = this._cancellable;
        this._call('ClipboardOffer', new GLib.Variant('(ass)', [mimes, source]), reply => {
            const [mime] = reply.deepUnpack();
            if (!mime)
                return;
            St.Clipboard.get_default().get_content(
                St.ClipboardType.CLIPBOARD, mime, (_clipboard, bytes) => {
                    if (cancellable.is_cancelled() || !bytes || bytes.get_size() === 0)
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

    _call(method, args, onReply) {
        const cancellable = this._cancellable;
        Gio.DBus.session.call(
            BUS_NAME, OBJECT_PATH, INTERFACE, method, args, null,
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
