// Magic Lamp: a minimized window pours into its dock icon like a genie into
// its lamp, and back out when it's restored. Follows kairod's MagicLamp
// property. Takes the place of the shell's own animation the way
// closing_effect.js does.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Without a dock icon (no dock), pour to the middle of the bottom edge.
const NO_ICON = 64;
// Shares of the time: reaching for the icon, and when the far edge follows.
const REACH = 0.45;
const FOLLOW = 0.25;

const clamp = v => Math.max(0, Math.min(1, v));
const lerp = (a, b, t) => a + (b - a) * t;
const smooth = t => t * t * (3 - 2 * t);

// Works backwards: which point of the window lands on this pixel. "Along"
// is towards the icon (x for a dock at the side), "across" the other way;
// all in pixels of the canvas.
const DECLARATIONS = `
uniform vec2 uSize;
uniform float uSideways;
// The window's edges along: the far one from the icon, the near one.
uniform vec2 uEdges;
// Where those are now.
uniform vec2 uNow;
// The window across, and the icon: start and size.
uniform vec2 uWindow;
uniform vec2 uIcon;
// The icon along.
uniform float uEnd;
// How far the window has bent towards the icon, 0 to 1.
uniform float uReach;
`;
const CODE = `
vec2 p = cogl_tex_coord_in[0].st * uSize;
if (uSideways > 0.5)
    p = p.yx;
float span = uNow.y - uNow.x;
float part = (p.y - uNow.x) / (abs(span) < 0.5 ? 0.5 : span);
// The closer to the icon, the narrower: an S on both sides.
float narrow = smoothstep(0.0, 1.0, (p.y - uEdges.x) / (uEnd - uEdges.x)) * uReach;
vec2 slice = mix(uWindow, uIcon, narrow);
vec2 from = vec2(uWindow.x + (p.x - slice.x) / slice.y * uWindow.y, mix(uEdges.x, uEdges.y, part));
if (uSideways > 0.5)
    from = from.yx;
from /= uSize;
bool inside = from.x >= 0.0 && from.x <= 1.0 && from.y >= 0.0 && from.y <= 1.0;
cogl_color_out = inside ? texture2D(cogl_sampler0, from) * cogl_color_in.a : vec4(0.0);
`;

/** The screen edge `icon` sits at on `monitor`: where the dock is. */
function side(icon, monitor) {
    const x = icon.x + icon.width / 2;
    const y = icon.y + icon.height / 2;
    const distances = {
        bottom: monitor.y + monitor.height - y,
        left: x - monitor.x,
        right: monitor.x + monitor.width - x,
        top: y - monitor.y,
    };
    return Object.keys(distances).reduce((a, b) => distances[b] < distances[a] ? b : a);
}

const Lamp = GObject.registerClass(
class KairoMagicLamp extends Shell.GLSLEffect {
    // `frame` and `icon` are in the canvas's own coordinates; `to` is the
    // screen edge the icon is at.
    _init(size, frame, icon, to) {
        super._init();
        const sideways = to === 'left' || to === 'right';
        const [near, far] = {
            bottom: [frame.y + frame.height, frame.y],
            top: [frame.y, frame.y + frame.height],
            right: [frame.x + frame.width, frame.x],
            left: [frame.x, frame.x + frame.width],
        }[to];
        let end = sideways ? icon.x + icon.width / 2 : icon.y + icon.height / 2;
        if (end === far)
            end++;
        this._edges = [far, near, end];
        this._set('uSize', size);
        this._set('uSideways', [sideways ? 1 : 0]);
        this._set('uEdges', [far, near]);
        this._set('uWindow', sideways ? [frame.y, frame.height] : [frame.x, frame.width]);
        this._set('uIcon', sideways ? [icon.y, icon.height] : [icon.x, icon.width]);
        this._set('uEnd', [end]);
    }

    vfunc_build_pipeline() {
        this.add_glsl_snippet(Shell.SnippetHook.FRAGMENT, DECLARATIONS, CODE, false);
    }

    _set(name, values) {
        this.set_uniform_float(this.get_uniform_location(name), values.length, values);
    }

    /** From 0, the window as it is, to 1, in the icon. */
    pour(t) {
        const [far, near, end] = this._edges;
        const reach = smooth(clamp(t / REACH));
        // The near edge stretches to the icon, then the far edge catches up.
        const follow = smooth(clamp((t - FOLLOW) / (1 - FOLLOW)));
        this._set('uReach', [reach]);
        this._set('uNow', [lerp(far, end, follow), lerp(near, end, reach)]);
        // Not queue_repaint: that reuses the first picture of the window, and
        // one being restored may not have drawn itself yet.
        this.get_actor()?.queue_redraw();
    }
});

export class MagicLamp {
    constructor() {
        // Off until kairod says otherwise.
        this._settings = {enabled: false, duration: 500};
        // Window actor → its running effect.
        this._runs = new Map();
        const self = this;
        const wm = Main.wm;
        this._hadOwn = Object.prototype.hasOwnProperty.call(wm, '_shouldAnimateActor');
        this._original = wm._shouldAnimateActor;
        this._patched = function (actor, types) {
            const animate = self._original.call(this, actor, types);
            if (animate && self._settings.enabled && actor instanceof Meta.WindowActor) {
                // Every animation asks this; only the caller tells them apart.
                const {stack} = new Error();
                if (stack.includes('_minimizeWindow@'))
                    self._takeOverEase(actor, false);
                else if (stack.includes('_unminimizeWindow@'))
                    self._takeOverEase(actor, true);
            }
            return animate;
        };
        wm._shouldAnimateActor = this._patched;
        this._killId = global.window_manager.connect('kill-window-effects',
            (_wm, actor) => this._finish(actor));
    }

    /** Undoes the patch; what patched after this must be gone already. */
    destroy() {
        global.window_manager.disconnect(this._killId);
        for (const actor of [...this._runs.keys()])
            this._finish(actor);
        if (Main.wm._shouldAnimateActor === this._patched) {
            if (this._hadOwn)
                Main.wm._shouldAnimateActor = this._original;
            else
                delete Main.wm._shouldAnimateActor;
        }
        // If another extension wrapped it since, it just passes calls on.
        this._settings.enabled = false;
    }

    /** kairod's MagicLamp property: [on, duration in ms]. */
    apply([enabled, duration]) {
        this._settings = {enabled, duration};
    }

    // The shell's next ease on this actor is its own animation.
    _takeOverEase(actor, restoring) {
        this._finish(actor);
        actor.ease = params => {
            delete actor.ease;
            if (restoring) {
                // The shell has just put it, tiny, on the icon.
                const buffer = actor.meta_window.get_buffer_rect();
                actor.set_scale(1, 1);
                actor.set_position(buffer.x, buffer.y);
            }
            this._play(actor, restoring, () => params.onStopped?.(true));
        };
    }

    _play(actor, restoring, done) {
        const window = actor.meta_window;
        const monitor = Main.layoutManager.monitors[window.get_monitor()] ?? Main.layoutManager.primaryMonitor;
        let [found, icon] = window.get_icon_geometry();
        // A dock on another monitor is too far to pour to.
        found &&= icon.x >= monitor.x && icon.x < monitor.x + monitor.width &&
            icon.y >= monitor.y && icon.y < monitor.y + monitor.height;
        if (!found) {
            icon = {
                x: monitor.x + (monitor.width - NO_ICON) / 2, y: monitor.y + monitor.height,
                width: NO_ICON, height: 1,
            };
        }
        const to = found ? side(icon, monitor) : 'bottom';
        // A canvas over the whole way from the window to the icon, with a
        // copy of the window for the shader to bend. It sits where the window
        // does among the others, so the dock covers the end of the way.
        const buffer = window.get_buffer_rect();
        const x = Math.min(monitor.x, buffer.x);
        const y = Math.min(monitor.y, buffer.y);
        const width = Math.max(monitor.x + monitor.width, buffer.x + buffer.width) - x;
        const height = Math.max(monitor.y + monitor.height, buffer.y + buffer.height) - y;
        const canvas = new St.Widget({x, y, width, height, clip_to_allocation: true, reactive: false});
        canvas.add_child(new Clutter.Clone({source: actor, x: buffer.x - x, y: buffer.y - y}));
        const within = r => ({x: r.x - x, y: r.y - y, width: r.width, height: r.height});
        const effect = new Lamp([width, height], within(window.get_frame_rect()), within(icon), to);
        effect.pour(restoring ? 1 : 0);
        canvas.add_effect(effect);
        global.window_group.insert_child_above(canvas, actor);
        actor.opacity = 0;

        // Progress from the clock: see closing_effect.js.
        const {duration} = this._settings;
        const start = GLib.get_monotonic_time();
        const timeline = new Clutter.Timeline({actor: canvas, duration, repeat_count: -1});
        timeline.connect('new-frame', () => {
            const t = Math.min(1, (GLib.get_monotonic_time() - start) / 1000 / duration);
            effect.pour(restoring ? 1 - t : t);
            if (t >= 1)
                this._finish(actor);
        });
        const destroyId = actor.connect('destroy', () => {
            const run = this._runs.get(actor);
            if (run)
                run.destroyed = true;
            this._finish(actor);
        });
        this._runs.set(actor, {timeline, canvas, done, destroyId, destroyed: false});
        timeline.start();
    }

    _finish(actor) {
        const run = this._runs.get(actor);
        if (!run)
            return;
        this._runs.delete(actor);
        run.timeline.stop();
        run.canvas.destroy();
        if (!run.destroyed) {
            actor.disconnect(run.destroyId);
            actor.opacity = 255;
        }
        run.done();
    }
}
