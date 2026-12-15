// The Closing Window Effect: app windows burn, dissolve, pixelate, switch
// off like an old TV or glide away as they close, following kairod's
// ClosingEffect property.
//
// GNOME's WindowManager eases a closing window out itself (_destroyWindow)
// and completes the close when that ease stops. Its 'destroy' handler is
// bound at startup and can't be replaced, so this steps in one call earlier:
// _shouldAnimateActor, which _destroyWindow asks first. For a window that is
// closing, it lets the shell go ahead and swaps the actor's next
// ease for a shader that runs for the same purpose, ending with the shell's
// own onStopped. Only NORMAL windows: dialogs, menus and the Notch's panel
// keep GNOME's animation, and the overview (where the shell doesn't animate)
// is left alone.

import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Shell's own hook enum went to Cogl in later GNOME versions.
const SnippetHook = Cogl.SnippetHook ?? Shell.SnippetHook;
const EFFECT_NAME = 'kairo-closing-effect';

// Kairo's own utilities (pickers, overlays, the Notch) close instantly, as
// tools should; only the hub, Kairo's app window, gets the effect.
const isKairoUtility = window =>
    window.get_gtk_application_id() === 'dev.kairo.Kairo' && window.get_title() !== 'Kairo';

// Shared by every effect. The window arrives premultiplied in cogl_sampler0,
// and every effect works premultiplied too: fading is a multiply. Effects
// work on the window's visible frame (uFrame), not the whole actor: a GTK
// window's actor has its client-side shadow around it, a wide margin on a
// small window, and an effect laid over that starts off the window.
const COMMON = `
uniform float uProgress;
// The frame's size in pixels.
uniform vec2 uSize;
uniform float uSeed;
// The frame within the actor, in texture coordinates: x0, y0, x1, y1.
uniform vec4 uFrame;

float kHash(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float kNoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = kHash(i);
    float b = kHash(i + vec2(1.0, 0.0));
    float c = kHash(i + vec2(0.0, 1.0));
    float d = kHash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

float kFbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        v += a * kNoise(p);
        p *= 2.03;
        a *= 0.5;
    }
    return v;
}

float kInside(vec2 f) {
    return step(0.0, f.x) * step(f.x, 1.0) * step(0.0, f.y) * step(f.y, 1.0);
}

// This pixel as a position on the frame: 0..1 across it, y down.
vec2 kUv() {
    return (cogl_tex_coord_in[0].st - uFrame.xy) / (uFrame.zw - uFrame.xy);
}

// The window at a frame position; nothing outside the frame.
vec4 kWindow(vec2 f) {
    return texture2D(cogl_sampler0, uFrame.xy + f * (uFrame.zw - uFrame.xy)) * kInside(f);
}

// The effect's colour over the shadow around the frame, which fades early.
vec4 kOverShadow(vec4 c) {
    float fade = (1.0 - kInside(kUv())) * (1.0 - smoothstep(0.0, 0.3, uProgress));
    return c + texture2D(cogl_sampler0, cogl_tex_coord_in[0].st) * fade * (1.0 - c.a);
}
`;

// Each body sets cogl_color_out from uv (the frame position) and uProgress (0..1).
const SHADERS = {
    // Flames sweep up from the bottom edge on a noisy front, scorching the
    // window just ahead of them and leaving nothing behind.
    fire: `
    vec2 uv = kUv();
    float n = kFbm(uv * uSize / 90.0 + vec2(uSeed, uSeed - uProgress * 3.0));
    float front = mix(1.3, -0.4, uProgress);
    float e = (uv.y + (n - 0.5) * 0.45 - front) / 0.16;
    vec4 w = kWindow(uv);
    w.rgb *= 1.0 - 0.65 * smoothstep(-1.6, 0.0, e);
    float flame = 1.0 - clamp(e, 0.0, 1.0);
    vec3 hot = mix(vec3(1.0, 0.36, 0.02), vec3(1.0, 0.92, 0.55), flame * flame);
    vec3 rgb = mix(vec3(0.3, 0.03, 0.0), hot, flame);
    float a = kInside(uv) * step(0.0, e) * pow(flame, 1.6) * (0.55 + 0.45 * kNoise(uv * uSize / 14.0 + uProgress * 9.0));
    vec4 fire = vec4(rgb * a, a);
    vec4 c = fire + w * (1.0 - smoothstep(-0.06, 0.06, e)) * (1.0 - fire.a);
    cogl_color_out = kOverShadow(c * (1.0 - smoothstep(0.92, 1.0, uProgress))) * cogl_color_in.a;
    `,

    // The window crumbles away in a noisy pattern, its fraying edge glowing
    // in Kairo's iris.
    dissolve: `
    vec2 uv = kUv();
    float n = clamp((kFbm(uv * uSize / 70.0 + uSeed) - 0.2) / 0.6, 0.0, 1.0);
    float d = n - (uProgress * 1.15 - 0.08);
    float keep = smoothstep(0.0, 0.015, d);
    float edge = (1.0 - smoothstep(0.0, 0.09, d)) * keep * kInside(uv);
    vec4 c = kWindow(uv) * keep;
    vec3 glow = vec3(0.65, 0.55, 0.98);
    c.rgb = mix(c.rgb, glow * c.a, edge * 0.85) + glow * edge * 0.35;
    c.a = max(c.a, edge * keep);
    cogl_color_out = kOverShadow(c) * cogl_color_in.a;
    `,

    // Pixels grow into chunky blocks, then the blocks blink out one by one.
    pixelate: `
    vec2 uv = kUv();
    float px = floor(mix(1.0, 28.0, smoothstep(0.0, 0.45, uProgress)));
    vec2 cell = floor(uv * uSize / px);
    vec2 center = (cell + 0.5) * px / uSize;
    float r = kHash(cell + uSeed);
    float start = 0.42 + r * 0.48;
    float a = 1.0 - clamp((uProgress - start) / 0.1, 0.0, 1.0);
    cogl_color_out = kOverShadow(kWindow(center) * a) * cogl_color_in.a;
    `,

    // A CRT switching off: the picture squeezes into a bright line, the line
    // into a dot, and the dot fades.
    tv: `
    vec2 uv = kUv();
    float sy = mix(1.0, 0.004, smoothstep(0.0, 0.5, uProgress));
    float sx = mix(1.0, 0.006, smoothstep(0.45, 0.82, uProgress));
    vec2 c = uv - 0.5;
    vec4 w = kWindow(c / vec2(sx, sy) + 0.5);
    float white = smoothstep(0.15, 0.5, uProgress);
    w.rgb = mix(w.rgb, vec3(w.a), white);
    float line = white * step(abs(c.x), sx * 0.5)
        * exp(-max(abs(c.y) - sy * 0.5, 0.0) * uSize.y / 3.0) * 0.8;
    vec4 col = w + vec4(vec3(line), line) * (1.0 - w.a);
    cogl_color_out = kOverShadow(col * (1.0 - smoothstep(0.82, 1.0, uProgress))) * cogl_color_in.a;
    `,

    // The window tips back and drifts up as it fades.
    glide: `
    vec2 uv = kUv();
    float p = uProgress;
    float s = mix(1.0, 0.78, p);
    vec2 c = uv - 0.5;
    c.y = (c.y + 0.14 * p) / s;
    float narrow = 1.0 - 0.35 * p * (0.5 - c.y);
    c.x = c.x / (s * narrow);
    float fade = (1.0 - p) * (1.0 - p);
    cogl_color_out = kOverShadow(kWindow(c + 0.5) * fade) * cogl_color_in.a;
    `,
};

// One class per effect: Shell.GLSLEffect builds its pipeline once per class.
const classes = new Map();

function shaderClass(id) {
    if (!classes.has(id)) {
        const body = SHADERS[id];
        classes.set(id, GObject.registerClass({GTypeName: `KairoClosingEffect_${id}`},
            class extends Shell.GLSLEffect {
                vfunc_build_pipeline() {
                    this.add_glsl_snippet(SnippetHook.FRAGMENT, COMMON, body, false);
                }
            }));
    }
    return classes.get(id);
}

export class ClosingEffect {
    constructor() {
        // Off until kairod says otherwise.
        this._settings = {enabled: false, effect: 'fire', duration: 800};
        this._runs = new Map();
        const self = this;
        const wm = Main.wm;
        this._hadOwn = Object.prototype.hasOwnProperty.call(wm, '_shouldAnimateActor');
        this._original = wm._shouldAnimateActor;
        this._patched = function (actor, types) {
            const animate = self._original.call(this, actor, types);
            if (animate && self._wants(actor))
                self._takeOverEase(actor);
            return animate;
        };
        wm._shouldAnimateActor = this._patched;
        this._killId = global.window_manager.connect('kill-window-effects',
            (_wm, actor) => this._finish(actor));
    }

    destroy() {
        global.window_manager.disconnect(this._killId);
        for (const actor of [...this._runs.keys()])
            this._finish(actor);
        // Only undo our own patch: another extension may have wrapped it since.
        if (Main.wm._shouldAnimateActor === this._patched) {
            if (this._hadOwn)
                Main.wm._shouldAnimateActor = this._original;
            else
                delete Main.wm._shouldAnimateActor;
        }
        this._original = null;
        this._patched = null;
    }

    /** kairod's ClosingEffect property: [on, effect id, duration in ms]. */
    apply([enabled, effect, duration]) {
        this._settings = {
            enabled,
            effect: effect in SHADERS ? effect : 'fire',
            duration: Math.max(100, duration),
        };
    }

    _wants(actor) {
        return this._settings.enabled &&
            St.Settings.get().enable_animations &&
            actor instanceof Meta.WindowActor &&
            actor.meta_window?.get_window_type() === Meta.WindowType.NORMAL &&
            !isKairoUtility(actor.meta_window) &&
            // A close, not a map, minimize or resize, which ask the same
            // question with the same types. Nothing on the actor or window
            // tells them apart yet (is_destroyed() is still false), so ask
            // who's calling.
            new Error().stack.includes('_destroyWindow@') &&
            !this._runs.has(actor);
    }

    // The shell's next ease on this actor is its fade-out; play the effect in
    // its place and finish the way the ease would have.
    _takeOverEase(actor) {
        actor.ease = params => {
            delete actor.ease;
            this._play(actor, () => params.onStopped?.(true));
        };
    }

    _play(actor, done) {
        const {effect: id, duration} = this._settings;
        const effect = new (shaderClass(id))();
        const set = (name, values) =>
            effect.set_uniform_float(effect.get_uniform_location(name), values.length, values);
        // The actor covers the window's buffer; the frame is the part you see.
        const frame = actor.meta_window.get_frame_rect();
        const buffer = actor.meta_window.get_buffer_rect();
        const [bw, bh] = [Math.max(1, buffer.width), Math.max(1, buffer.height)];
        set('uProgress', [0]);
        set('uSize', [Math.max(1, frame.width), Math.max(1, frame.height)]);
        set('uFrame', [
            (frame.x - buffer.x) / bw, (frame.y - buffer.y) / bh,
            (frame.x + frame.width - buffer.x) / bw, (frame.y + frame.height - buffer.y) / bh,
        ]);
        set('uSeed', [Math.random() * 100]);
        actor.add_effect_with_name(EFFECT_NAME, effect);

        // The timeline only ticks once per frame: progress comes from the
        // monotonic clock, since the frame clock of a window that has just
        // stopped drawing can jump ahead and end a timeline at once.
        const start = GLib.get_monotonic_time();
        const timeline = new Clutter.Timeline({actor, duration, repeat_count: -1});
        timeline.connect('new-frame', () => {
            const progress = Math.min(1, (GLib.get_monotonic_time() - start) / 1000 / duration);
            set('uProgress', [progress]);
            effect.queue_repaint();
            if (progress >= 1)
                this._finish(actor);
        });
        const destroyId = actor.connect('destroy', () => {
            const run = this._runs.get(actor);
            if (run)
                run.destroyed = true;
            this._finish(actor);
        });
        this._runs.set(actor, {timeline, effect, done, destroyId, destroyed: false});
        timeline.start();
    }

    _finish(actor) {
        const run = this._runs.get(actor);
        if (!run)
            return;
        this._runs.delete(actor);
        run.timeline.stop();
        if (!run.destroyed) {
            actor.disconnect(run.destroyId);
            actor.remove_effect(run.effect);
        }
        // Completes the close; a no-op if the shell already did (kill-window-effects).
        run.done();
    }
}
