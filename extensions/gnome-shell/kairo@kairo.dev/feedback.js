// Copy & Paste Feedback (docs/PLAN.md §4): a brief lift over what was
// copied and a soft ripple where it was pasted, drawn above every window.
//
// A paste is recognised from AT-SPI2, the accessibility bus: a text
// insertion equal to the clipboard's text, so ordinary typing costs one
// string comparison and never a call back into the app.
//
// Positions, best first: AT-SPI2 extents (exact, but GTK 4 before 4.16
// doesn't report them), then the caret rectangle and surrounding text that
// apps give the input method over Wayland's text-input protocol (GTK, Qt,
// Firefox), then the pointer.

import Atspi from 'gi://Atspi';
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Graphene from 'gi://Graphene';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Hard ceilings: an effect seen fifty times a day must never feel slow.
const COPY_MS = 180;
const PASTE_MS = 200;
// Apps also set the clipboard on their own (a password manager clearing it,
// say); only show feedback right after the user did something.
const RECENT_INPUT_MS = 1500;
// A paste from a Kairo picker animates at the caret even in apps that don't
// report text changes, if none was seen by then.
const KAIRO_PASTE_FALLBACK_MS = 300;
const MAX_CLIPBOARD_CHARS = 200000;
// Selections bigger than this get the small marker instead of a ghost of
// the whole area.
const MAX_GHOST_AREA = 600 * 160;
// One paste can arrive as more than one insertion event.
const RIPPLE_DEDUPE_US = 150 * 1000;
// Average character width as a share of line height, for sizing a selection
// known only by its length.
const CHAR_WIDTH = 0.5;
// Opacity at the subtle intensity; kairod sends a multiplier.
const GHOST_ALPHA = 0.22;
const RING_ALPHA = 0.55;
const IRIS = '167, 139, 250';
const KAIRO_APP_ID = 'dev.kairo.Kairo';

export class Feedback {
    constructor() {
        this._settings = {copy: false, paste: false, strength: 1, ignore: []};
        this._clipboardText = null;
        this._focused = null;
        this._listener = null;
        this._lastRipple = 0;
        this._fallbackId = 0;
    }

    destroy() {
        this._stopListening();
        if (this._fallbackId)
            GLib.source_remove(this._fallbackId);
        this._fallbackId = 0;
    }

    /** kairod's Feedback property: [copy, paste, strength, ignored app ids]. */
    apply([copy, paste, strength, ignore]) {
        this._settings = {copy, paste, strength, ignore: ignore.map(a => a.toLowerCase())};
        if (copy || paste)
            this._listen();
        else
            this._stopListening();
    }

    /** The clipboard changed (any app, any type). */
    copied() {
        const {copy, paste} = this._settings;
        if (!copy && !paste)
            return;
        this._clipboardText = null;
        St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_clipboard, text) => {
            if (text && text.length <= MAX_CLIPBOARD_CHARS)
                this._clipboardText = text;
        });
        if (copy && this._shouldShow())
            this._showCopy();
    }

    /** A Kairo picker just pressed Ctrl+V. */
    kairoPasted() {
        if (!this._settings.paste)
            return;
        const pressedAt = GLib.get_monotonic_time();
        if (this._fallbackId)
            GLib.source_remove(this._fallbackId);
        this._fallbackId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, KAIRO_PASTE_FALLBACK_MS, () => {
            this._fallbackId = 0;
            if (this._lastRipple < pressedAt && !this._ignored())
                this._showPasteAtCaret();
            return GLib.SOURCE_REMOVE;
        });
    }

    /** Plays both effects under the pointer (the hub's "Try it"). */
    preview() {
        const [x, y] = global.get_pointer();
        this._ghost({x: x - 60, y: y - 14, width: 120, height: 28});
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, COPY_MS + 120, () => {
            this._ripple(x, y - 10, 20);
            return GLib.SOURCE_REMOVE;
        });
        GLib.Source.set_name_by_id(id, '[kairo] feedback preview');
    }

    _listen() {
        if (this._listener)
            return;
        // 0: initialised now; 1: GNOME Shell had already done it.
        const status = Atspi.init();
        if (status === 0)
            Atspi.set_timeout(250, 250);
        else if (status !== 1)
            return;
        this._listener = Atspi.EventListener.new(event => {
            try {
                this._onEvent(event);
            } catch (e) {
                console.warn(`Kairo feedback: ${e}\n${e.stack ?? ''}`);
            }
        });
        this._listener.register('object:state-changed:focused');
        this._listener.register('object:text-changed:insert');
    }

    _stopListening() {
        if (!this._listener)
            return;
        this._listener.deregister('object:state-changed:focused');
        this._listener.deregister('object:text-changed:insert');
        this._listener = null;
        this._focused = null;
    }

    _onEvent(event) {
        if (event.type.startsWith('object:state-changed:focused')) {
            if (event.detail1 === 1)
                this._focused = event.source;
            return;
        }
        if (!this._settings.paste || !this._clipboardText)
            return;
        // event.any_data is the inserted text.
        const value = event.any_data;
        const inserted = typeof value === 'string' ? value : value?.get_string?.();
        if (!inserted || inserted.length < 2 || !samePaste(inserted, this._clipboardText))
            return;
        if (!this._shouldShow())
            return;
        if (GLib.get_monotonic_time() - this._lastRipple < RIPPLE_DEDUPE_US)
            return;
        // event.detail1 is where the text went in and detail2 its length; the
        // caret sits after its last character.
        const at = atspiCaret(event.source, event.detail1 + event.detail2 - 1) ?? imeCaret();
        if (at)
            this._ripple(at.x, at.y, at.height);
        else
            this._rippleAtPointer();
    }

    _showCopy() {
        const rect = this._atspiSelection() ?? imeSelection(this._clipboardText);
        if (rect && rect.width * rect.height <= MAX_GHOST_AREA) {
            this._ghost(rect);
            return;
        }
        const caret = imeCaret();
        const [x, y, h] = caret ? [caret.x, caret.y, caret.height] : [...this._fallbackPoint(), 20];
        this._ghost({x: x - h, y, width: 2 * h, height: h});
    }

    _showPasteAtCaret() {
        let at = null;
        try {
            const text = this._focused?.get_text_iface();
            if (text)
                at = atspiCaret(this._focused, Math.max(0, text.get_caret_offset() - 1));
        } catch (e) {
            // Fall through.
        }
        at ??= imeCaret();
        if (at)
            this._ripple(at.x, at.y, at.height);
        else
            this._rippleAtPointer();
    }

    _rippleAtPointer() {
        const [x, y] = this._fallbackPoint();
        this._ripple(x, y - 10, 20);
    }

    _atspiSelection() {
        try {
            return this._selectionRect();
        } catch (e) {
            // The app doesn't report selection extents.
            return null;
        }
    }

    _selectionRect() {
        const text = this._focused?.get_text_iface();
        if (!text || text.get_n_selections() < 1)
            return null;
        // Atspi.Accessible has a get_selection() of its own (the Selection
        // interface's); call the Text interface's explicitly.
        const range = Atspi.Text.prototype.get_selection.call(text, 0);
        if (range.end_offset <= range.start_offset)
            return null;
        return toScreen(text.get_range_extents(
            range.start_offset, range.end_offset, Atspi.CoordType.WINDOW));
    }

    // The pointer if it's over the focused window, else that window's center.
    _fallbackPoint() {
        const [x, y] = global.get_pointer();
        const window = global.display.focus_window;
        if (!window)
            return [x, y];
        const r = window.get_frame_rect();
        if (x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
            return [x, y];
        return [r.x + r.width / 2, r.y + r.height / 2];
    }

    _shouldShow() {
        if (!St.Settings.get().enable_animations || this._ignored())
            return false;
        try {
            const idle = global.backend.get_core_idle_monitor().get_idletime();
            return idle <= RECENT_INPUT_MS;
        } catch (e) {
            return true;
        }
    }

    _ignored() {
        const app = Shell.WindowTracker.get_default().focus_app;
        const id = (app?.get_id() ?? '').toLowerCase();
        if (id.startsWith(KAIRO_APP_ID.toLowerCase()))
            return true;
        return id !== '' && this._settings.ignore.some(i => i && id.includes(i));
    }

    // Copy: a tinted ghost of the selection lifts, shrinks and fades.
    _ghost({x, y, width, height}) {
        const alpha = Math.min(GHOST_ALPHA * this._settings.strength, 0.6);
        const ghost = new St.Widget({
            style: `background-color: rgba(${IRIS}, ${alpha});` +
                `border: 1px solid rgba(${IRIS}, ${Math.min(alpha * 2.2, 0.9)});` +
                'border-radius: 6px;',
            x: Math.round(x - 3),
            y: Math.round(y - 2),
            width: Math.round(width + 6),
            height: Math.round(height + 4),
            pivot_point: new Graphene.Point({x: 0.5, y: 0.5}),
            reactive: false,
        });
        Main.uiGroup.add_child(ghost);
        ghost.ease({
            opacity: 0,
            scale_x: 0.94,
            scale_y: 0.94,
            translation_y: -8,
            duration: COPY_MS,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            onStopped: () => ghost.destroy(),
        });
    }

    // Paste: a ring grows out of the insertion point and fades.
    _ripple(x, y, lineHeight) {
        this._lastRipple = GLib.get_monotonic_time();
        const alpha = Math.min(RING_ALPHA * this._settings.strength, 0.95);
        const size = Math.round(Math.min(Math.max(lineHeight * 1.8, 20), 64));
        const ring = new St.Widget({
            style: `border: 2px solid rgba(${IRIS}, ${alpha});` +
                `background-color: rgba(${IRIS}, ${alpha * 0.25});` +
                `border-radius: ${size / 2}px;`,
            x: Math.round(x - size / 2),
            y: Math.round(y + lineHeight / 2 - size / 2),
            width: size,
            height: size,
            pivot_point: new Graphene.Point({x: 0.5, y: 0.5}),
            scale_x: 0.4,
            scale_y: 0.4,
            reactive: false,
        });
        Main.uiGroup.add_child(ring);
        ring.ease({
            opacity: 0,
            scale_x: 1.3,
            scale_y: 1.3,
            duration: PASTE_MS,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            onStopped: () => ring.destroy(),
        });
    }
}

// Where the caret sits after `offset` (the right edge of that character),
// from the app's accessibility interface; null when it doesn't say.
function atspiCaret(accessible, offset) {
    try {
        const text = accessible.get_text_iface();
        const e = text ? toScreen(text.get_character_extents(offset, Atspi.CoordType.WINDOW)) : null;
        return e && e.height > 0 ? {x: e.x + e.width, y: e.y, height: e.height} : null;
    } catch (e) {
        return null;
    }
}

// The caret the focused app last reported to the input method, in stage
// coordinates. GNOME Shell keeps it on its InputMethod; it is internal, so
// read it defensively.
function imeCaret() {
    const im = Main.inputMethod;
    const rect = im?._cursorRect;
    if (!im?._currentFocus || !rect || !(rect.height > 0) || !inFocusWindow(rect.x, rect.y))
        return null;
    return {x: rect.x, y: rect.y, height: rect.height};
}

// The selection the focused app last reported to the input method, sized
// from its length: single lines only, and only if it is what was copied
// (otherwise the report is stale).
function imeSelection(copied) {
    const im = Main.inputMethod;
    const caret = imeCaret();
    const text = im?._surroundingText;
    const cursor = im?._surroundingTextCursor;
    const anchor = im?._surroundingTextAnchor;
    if (!caret || typeof text !== 'string' || !(cursor >= 0) || !(anchor >= 0) || cursor === anchor)
        return null;
    const selected = text.slice(Math.min(cursor, anchor), Math.max(cursor, anchor));
    if (selected.includes('\n') || (copied && selected !== copied))
        return null;
    const width = Math.min(selected.length * caret.height * CHAR_WIDTH, 800);
    // The caret is at the end the selection was dragged to.
    const x = cursor > anchor ? caret.x - width : caret.x;
    return {x, y: caret.y, width, height: caret.height};
}

function inFocusWindow(x, y) {
    const window = global.display.focus_window;
    if (!window)
        return false;
    const r = window.get_frame_rect();
    return x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height;
}

// Line endings differ between what was copied and what an app inserts.
function samePaste(inserted, clipboard) {
    if (inserted === clipboard)
        return true;
    const norm = s => s.replace(/\r\n?/g, '\n');
    return norm(inserted) === norm(clipboard);
}

// AT-SPI extents in WINDOW coordinates → stage coordinates, as GNOME
// Shell's magnifier does: relative to the focused window's client area,
// in units of the UI scale.
function toScreen(extents) {
    if (!extents || (extents.width === 0 && extents.height === 0))
        return null;
    const window = global.display.focus_window;
    if (!window)
        return null;
    let rect = window.get_frame_rect();
    if (!window.is_client_decorated())
        rect = window.frame_rect_to_client_rect(rect);
    const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
    return {
        x: rect.x + scale * extents.x,
        y: rect.y + scale * extents.y,
        width: scale * extents.width,
        height: scale * extents.height,
    };
}
