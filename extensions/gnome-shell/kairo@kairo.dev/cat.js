// Kairo Cats: a pixel companion on the desktop, one of four characters
// (characters.js) whose behaviour engine (behaviour.js) decides what it does
// and says. This file is the desktop side: it walks along the floor of the
// screen (the top of a bottom dock, where there is one) and on window tops,
// riding a window that moves and falling when it goes; it can be dragged
// (stretching like mochi) and dropped; double-clicking pets it; its pupils
// follow the pointer; it notices typing, the pointer resting near it, you
// going idle and coming back, and kairod's system events; and it shows
// speech bubbles, floating effects and sounds.
//
// Drawn here because on Wayland only the Shell can put something above
// every window and know where the pointer and the windows are. Typing is
// inferred without seeing a single key: input is active while the pointer
// stays still. Sprites are tools/gen_cat.py's strips in cat/<character>/,
// pre-scaled for each size and drawn with Cairo (St smooths scaled
// backgrounds, which blurs pixel art).
// Settings come from kairod's Cat property; the day's first greeting from
// GreetToday, and Mochi's love meter from Love.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Graphene from 'gi://Graphene';
import Meta from 'gi://Meta';
import St from 'gi://St';
import Cairo from 'cairo';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Behaviour, PRIORITY} from './behaviour.js';
import {CHARACTERS} from './characters.js';

// Ticks while something moves or animates quickly; slower while resting.
const FAST_MS = 1000 / 12;
const SLOW_MS = 1000 / 4;
// Walking speed and gravity, in sprite pixels.
const WALK_PX = 0.8;
const RUN_PX = 2.4;
const GRAVITY_PX = 0.6;
const DOUBLE_CLICK_MS = 400;
// Typing: input this recent while the pointer stays still this long.
const TYPING_IDLE_MS = 400;
const TYPING_STILL_MS = 600;
// You're "idle" after this long without input, and "back" after this long.
const IDLE_MS = 10 * 60 * 1000;
const AWAY_MS = 30 * 60 * 1000;
// Too much fuss in a short time makes it grumble.
const FUSS_WINDOW_MS = 10 * 1000;
const FUSS_LIMIT = 4;
const BUBBLE_S = 7;
const WAKE_GAP_MS = 30 * 1000;
const ASLEEP = ['sleep', 'curl', 'dream', 'pillow', 'doze'];
const FX_COLORS = {'♥': '#F49AB4', '♪': '#F2C14E', 'z': '#D9DEE8', '★': '#F2C14E', '✦': '#FFFFFF', '?': '#D9DEE8', '💧': '#9AD0F5'};

export class Cat {
    /**
     * @param {string} dir the extension's folder (sprites in dir/cat)
     * @param {object} daemon {greetToday(done(bool)), love(character, points, done(total))}
     */
    constructor(dir, daemon) {
        this._dir = dir;
        this._daemon = daemon;
        this._monitor = global.backend.get_core_idle_monitor();
        this._settings = {};
        this._facing = 1;
        this._fuss = [];
        this._lastPointer = [0, 0];
        this._stillSince = 0;
        this._typingSince = 0;
        this._pupilAt = [[0, 0], [0, 0]];
        // The display scale changed: the same cat, drawn for the new one.
        // (One that's leaving in a _poof is replaced by one that fits.)
        this._theme = St.ThemeContext.get_for_stage(global.stage);
        this._themeId = this._theme.connect('notify::scale-factor', () => {
            if (!this._actor || this._actor.get_transition('opacity'))
                return;
            const x = this._x;
            this._hide();
            this._show(this._character, this._scale, x);
        });
    }

    destroy() {
        this._theme.disconnect(this._themeId);
        this._hide();
    }

    /** kairod's Cat property: [on, character, scale, sounds, walks on
     *  windows, speech bubbles, random behaviour, reduced motion, minutes
     *  before Mochi wants attention]. */
    apply([on, character = 'madhav', scale = 2, sounds = false, roam = true, dialogue = true,
        random = true, reduced = false, attentionMin = 5]) {
        if (!CHARACTERS[character])
            character = 'madhav';
        const rebuild = this._actor && (character !== this._character || scale !== this._scale);
        this._settings = {sounds, roam, dialogue, random, reduced, attentionMin};
        if (this._brain)
            Object.assign(this._brain.settings, this._settings);
        if (!on) {
            this._hide();
            return;
        }
        if (rebuild) {
            this._poof(() => this._show(character, scale, this._x));
            return;
        }
        if (!this._actor)
            this._show(character, scale);
    }

    /** The hub's previews: '' says hi; 'pet'; or a system event's name. */
    preview(what = '') {
        if (!this._actor)
            this._show(this._character ?? 'madhav', this._scale ?? 2);
        if (what === 'pet')
            this._pet();
        else if (what)
            this._brain.system(what);
        else
            this._brain.greet();
    }

    /** A kairod CatEvent. */
    systemEvent(event) {
        if (this._actor && this._actor.visible)
            this._brain.system(event);
    }

    // --- Showing and hiding -----------------------------------------------

    _show(character, scale, x = null) {
        this._character = character;
        this._scale = scale;
        this._meta = JSON.parse(new TextDecoder().decode(
            GLib.file_get_contents(`${this._dir}/cat/${character}/cat.json`)[1]));
        // Screen pixels per sprite pixel: St scales lengths in CSS for the
        // display, not an actor's own size and position.
        const px = scale * this._theme.scale_factor;
        this._px = px;
        const size = this._meta.frame * px;
        this._size = size;
        this._actor = new St.Widget({
            width: size, height: size, reactive: true, track_hover: true,
            pivot_point: new Graphene.Point({x: 0.5, y: 1}),
        });
        this._sprite = new St.Widget({
            width: size, height: size,
            pivot_point: new Graphene.Point({x: 0.5, y: 0.5}),
        });
        // Under the pupils: a drawing area doesn't paint its own children.
        this._canvas = new St.DrawingArea({width: size, height: size});
        this._canvas.connect('repaint', () => this._paintFrame());
        this._sprite.add_child(this._canvas);
        const [pw, ph] = this._meta.pupil;
        // Pupils with a shine (gen_cat.py draws the same in its sheets).
        this._pupils = [0, 1].map(() => {
            const pupil = new St.Widget({
                width: pw * px, height: ph * px, visible: false,
                style: 'background-color: #1A1620;',
            });
            pupil.add_child(new St.Widget({
                width: 2 * px, height: 2 * px, style: 'background-color: #FFFFFF;',
            }));
            return pupil;
        });
        this._pupils.forEach(p => this._sprite.add_child(p));
        this._actor.add_child(this._sprite);
        // Above windows, out of the way of fullscreen ones.
        Main.layoutManager.addTopChrome(this._actor, {affectsInputRegion: true, trackFullscreen: true});
        this._actor.connect('button-press-event', (_a, event) => this._onPress(event));
        // Hidden (a fullscreen window): no ticking until it's back.
        this._actor.connect('notify::visible', () => this._reschedule());

        this._anim = null;
        this._idleAnim = 'idle';
        this._mode = 'idle';
        this._prio = PRIORITY.idle;
        this._brain = new Behaviour(this, character, this._settings);
        // Drops in (near the pointer, or where the last cat was) and lands.
        const left = x ?? global.get_pointer()[0] - size / 2;
        const floor = this._floor(left + size / 2);
        this._x = Math.min(Math.max(left, floor.x1), floor.x2);
        this._y = Main.panel.height;
        this._surface = floor;
        this._fall();
        this._actor.set_position(Math.round(this._x), Math.round(this._y));
        this._tickMs = 0;
        this._reschedule();
        this._watchIdle();
        this._greetPending = x === null;
    }

    _hide() {
        if (this._tick)
            GLib.source_remove(this._tick);
        this._tick = 0;
        if (this._bubbleSource)
            GLib.source_remove(this._bubbleSource);
        this._bubbleSource = 0;
        for (const id of [this._idleWatch, this._awayWatch, this._activeWatch].filter(Boolean))
            this._monitor.remove_watch(id);
        this._idleWatch = this._awayWatch = this._activeWatch = 0;
        this._grab?.dismiss();
        this._grab = null;
        this._bubble?.destroy();
        this._bubble = null;
        if (this._actor) {
            Main.layoutManager.removeChrome(this._actor);
            this._actor.destroy();
        }
        this._actor = null;
        this._brain = null;
    }

    // Switching character: the old one shrinks away in a puff of sparkles.
    _poof(then) {
        const actor = this._actor;
        this.fx('✦');
        this.fx('✦');
        actor.ease({
            opacity: 0, scale_x: 0.6, scale_y: 0.6, duration: 300,
            mode: Clutter.AnimationMode.EASE_IN_QUAD,
            onStopped: () => {
                this._hide();
                then();
            },
        });
    }

    // One timer, at the speed the moment needs; none while hidden.
    _reschedule() {
        const moving = ['walk', 'fall', 'jump', 'drag'].includes(this._mode);
        const fps = this._meta?.anims[this._anim]?.fps ?? 4;
        const ms = !this._actor?.visible ? 0 : moving || fps > 4 || this._bubble ? FAST_MS : SLOW_MS;
        if (ms === this._tickMs)
            return;
        if (this._tick)
            GLib.source_remove(this._tick);
        this._tickMs = ms;
        this._tick = ms ? GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._step();
            return GLib.SOURCE_CONTINUE;
        }) : 0;
    }

    now() {
        return GLib.get_monotonic_time() / 1000;
    }

    // --- Where it can stand -----------------------------------------------

    // The floor under x: the bottom of that monitor's work area, which is
    // the top of a bottom dock.
    _floor(x) {
        const monitors = Main.layoutManager.monitors;
        const i = Math.max(monitors.findIndex(m => x >= m.x && x < m.x + m.width), 0);
        const area = Main.layoutManager.getWorkAreaForMonitor(i);
        return {x1: area.x, x2: area.x + area.width - this._size, y: area.y + area.height, window: null};
    }

    // Window tops it can stand on: normal, visible windows on this
    // workspace, wide enough and not right at the top bar.
    _ledges() {
        if (!this._settings.roam)
            return [];
        const workspace = global.workspace_manager.get_active_workspace();
        const top = Main.panel.height + this._size;
        return global.get_window_actors()
            .map(a => a.meta_window)
            .filter(w => w.get_window_type() === Meta.WindowType.NORMAL && !w.minimized &&
                !w.is_fullscreen() && w.located_on_workspace(workspace))
            .map(w => ({window: w, r: w.get_frame_rect()}))
            .filter(({r}) => r.width > this._size * 2 && r.y > top)
            .map(({window, r}) => ({x1: r.x, x2: r.x + r.width - this._size, y: r.y, window}));
    }

    // Whether the window under a ledge still holds it up there.
    _holds(surface) {
        const w = surface.window;
        if (!w)
            return true;
        if (w.minimized || !w.get_compositor_private() || w.is_fullscreen())
            return false;
        const r = w.get_frame_rect();
        surface.dx = r.x - surface.x1;
        surface.x1 = r.x;
        surface.x2 = r.x + r.width - this._size;
        surface.y = r.y;
        return this._x + this._size / 2 > r.x && this._x + this._size / 2 < r.x + r.width;
    }

    // --- Each tick --------------------------------------------------------

    _step() {
        const now = this.now();
        if (this._mode !== 'drag')
            this._move(now);
        this._watchTyping(now);
        if (this._mode === 'busy' && now >= this._until)
            this._finish();
        this._brain.tick(now);
        this._animate(now);
        this._eyes();
        this._actor.set_position(Math.round(this._x), Math.round(this._y));
        this._placeBubble();
        this._reschedule();
    }

    _move(now) {
        if (this._mode === 'fall') {
            this._vy += GRAVITY_PX * this._px;
            this._y += this._vy;
            const landing = this._landing();
            if (this._y + this._size >= landing.y) {
                this._y = landing.y - this._size;
                this._surface = landing;
                this._landed();
            }
            return;
        }
        if (this._mode === 'jump') {
            const t = Math.min((now - this._jump.start) / this._jump.ms, 1);
            const {from, to} = this._jump;
            this._x = from[0] + (to[0] - from[0]) * t;
            this._y = from[1] + (to[1] - from[1]) * t - Math.sin(t * Math.PI) * this._size * 0.8;
            if (t >= 1) {
                this._surface = this._jump.surface;
                this._landed();
            }
            return;
        }
        // Standing: ride the window, or fall when it goes.
        if (!this._holds(this._surface)) {
            this._fall();
            return;
        }
        if (this._surface.window) {
            this._x += this._surface.dx ?? 0;
            this._y = this._surface.y - this._size;
        }
        if (this._mode === 'walk') {
            this._x += this._speed * this._px * this._facing;
            if ((this._facing > 0 && this._x >= this._target) || (this._facing < 0 && this._x <= this._target))
                this._finish();
        }
        this._x = Math.min(Math.max(this._x, this._surface.x1), this._surface.x2);
    }

    // The highest surface under the cat's middle, at or below its feet.
    _landing() {
        const feet = this._y + this._size - this._vy;
        const floor = this._floor(this._x + this._size / 2);
        return [...this._ledges(), floor]
            .filter(s => s.x1 <= this._x && this._x <= s.x2 && s.y >= feet)
            .sort((a, b) => a.y - b.y)[0] ?? floor;
    }

    _fall() {
        this._mode = 'fall';
        this._vy = 0;
        this._setAnim('drag');
        this._reschedule();
    }

    _landed() {
        this._mode = 'busy';
        this._prio = PRIORITY.interaction;
        this._setAnim('land');
        const meta = this._meta.anims.land;
        this._until = this.now() + meta.frames / meta.fps * 1000;
        const dropped = this._dropped;
        this._dropped = false;
        this._then = () => {
            if (dropped)
                this._brain.dropped();
            else if (this._greetPending)
                this._greetOnce();
        };
    }

    // The day's first sight of you gets the character's greeting (and Mochi
    // a little love for your coming back).
    _greetOnce() {
        this._greetPending = false;
        this._daemon.greetToday(due => {
            if (!this._brain)
                return;
            if (due && this._character === 'mochi')
                this._daemon.love('mochi', 5, total => (this._brain.love = total));
            if (due)
                this._brain.greet();
        });
    }

    // An action or a move is over: what comes next, or back to resting.
    _finish() {
        const then = this._then;
        this._then = null;
        this._mode = 'idle';
        this._prio = PRIORITY.idle;
        this._setAnim(this._idleAnim);
        this._sprite.rotation_angle_z = 0;
        then?.();
    }

    // --- What behaviour.js can ask for ------------------------------------

    /** Whether something at `priority` may start now. */
    free(priority) {
        if (!this._actor || ['drag', 'fall', 'jump'].includes(this._mode))
            return false;
        return this._mode === 'idle' || priority < this._prio || priority === PRIORITY.interaction;
    }

    asleep() {
        return ASLEEP.includes(this._anim);
    }

    isSleep(anim) {
        return ASLEEP.includes(anim);
    }

    /** Rests in this animation between actions (the mood's). */
    setIdle(anim) {
        this._idleAnim = this._meta.anims[anim] ? anim : 'idle';
        if (this._mode === 'idle')
            this._setAnim(this._idleAnim);
    }

    /** Plays a characters.js action at `priority`; then() after. */
    play(action, priority, then = null) {
        if (!this.free(priority) || !this._meta.anims[action.anim])
            return false;
        this._prio = priority;
        this._then = then;
        switch (action.move) {
        case 'walk':
        case 'run':
        case 'toward':
            return this._walk(action);
        case 'jump':
            return this._jumpSomewhere() || (this._prio = PRIORITY.idle, false);
        }
        this._mode = 'busy';
        this._setAnim(action.anim);
        const meta = this._meta.anims[action.anim];
        this._until = this.now() + (action.seconds ? action.seconds * 1000 : meta.frames / meta.fps * 1000);
        if (action.spin) {
            this._sprite.rotation_angle_z = 0;
            this._sprite.ease({rotation_angle_z: 360 * this._facing, duration: 700, mode: Clutter.AnimationMode.EASE_IN_OUT_QUAD});
        }
        this._reschedule();
        return true;
    }

    _walk(action) {
        const s = this._surface;
        let target;
        if (action.move === 'toward') {
            // Stops a little short of the pointer, never on top of it.
            const px = global.get_pointer()[0] - this._size / 2;
            target = px + (px > this._x ? -this._size : this._size);
        } else if (action.move === 'run') {
            target = this._x > (s.x1 + s.x2) / 2 ? s.x1 : s.x2;
        } else {
            const reach = this._size * (1 + Math.random() * 3);
            target = this._x + (Math.random() < 0.5 ? -reach : reach);
        }
        this._target = Math.min(Math.max(target, s.x1), s.x2);
        if (Math.abs(this._target - this._x) < this._px * 4)
            return false;
        this._facing = this._target >= this._x ? 1 : -1;
        this._speed = action.move === 'run' ? RUN_PX : WALK_PX;
        this._mode = 'walk';
        this._setAnim(action.move === 'run' ? 'run' : 'walk');
        this._reschedule();
        return true;
    }

    // Jumps to a nearby ledge (or down to the floor), if one is in reach.
    _jumpSomewhere() {
        const reach = this._size * 4;
        const options = [...this._ledges(), this._floor(this._x)]
            .filter(s => s.window !== this._surface.window && Math.abs(s.y - this._surface.y) < reach &&
                s.x2 > this._x - reach && s.x1 < this._x + reach);
        if (!options.length)
            return false;
        const to = options[Math.floor(Math.random() * options.length)];
        const x = Math.min(Math.max(this._x + (Math.random() - 0.5) * reach, to.x1), to.x2);
        this._facing = x >= this._x ? 1 : -1;
        this._jump = {from: [this._x, this._y], to: [x, to.y - this._size], start: this.now(), ms: 700, surface: to};
        this._mode = 'jump';
        this._setAnim('jump');
        this._reschedule();
        return true;
    }

    lookAtPointer() {
        this._facing = global.get_pointer()[0] >= this._x + this._size / 2 ? 1 : -1;
    }

    // --- Drawing ----------------------------------------------------------

    _setAnim(name) {
        if (this._anim === name)
            return;
        this._anim = name;
        this._frame = 0;
        this._frameAt = this.now();
        this._strip = Cairo.ImageSurface.createFromPNG(`${this._dir}/cat/${this._character}/${name}@${this._scale}.png`);
        this._canvas.queue_repaint();
    }

    _animate(now) {
        const meta = this._meta.anims[this._anim];
        if (now - this._frameAt >= 1000 / meta.fps) {
            this._frameAt = now;
            this._frame = meta.loop ? (this._frame + 1) % meta.frames : Math.min(this._frame + 1, meta.frames - 1);
            this._canvas.queue_repaint();
        }
        this._sprite.scale_x = this._facing;
        // Wakes when the pointer comes close (as one does), not every tick.
        if (this.asleep() && this._prio >= PRIORITY.autonomous && now - (this._wokeAt ?? -WAKE_GAP_MS) > WAKE_GAP_MS &&
            this._near(this._size * 0.6)) {
            this._wokeAt = now;
            this._brain.perform(CHARACTERS[this._character].interactions.wake, PRIORITY.interaction);
        }
    }

    _paintFrame() {
        const cr = this._canvas.get_context();
        cr.scale(this._theme.scale_factor, this._theme.scale_factor);
        cr.setSourceSurface(this._strip, -this._frame * this._meta.frame * this._scale, 0);
        cr.getSource().setFilter(Cairo.Filter.NEAREST);
        cr.paint();
        cr.$dispose();
    }

    // Pupils lean toward the pointer within each eye, each character in its
    // own way: smooth, rapid and overshooting, slow, or eager.
    _eyes() {
        const sockets = this._meta.anims[this._anim].eyes[this._frame];
        const style = CHARACTERS[this._character].eyes;
        const [px, py] = global.get_pointer();
        const s = this._px;
        const [pw, ph] = this._meta.pupil;
        this._eyeTicks = (this._eyeTicks ?? 0) + 1;
        this._pupils.forEach((pupil, i) => {
            const socket = sockets?.[i];
            pupil.visible = Boolean(socket);
            if (!socket)
                return;
            const [x, y, w, h] = socket;
            // Where the pointer is, in the sprite's own (right-facing) frame.
            const cx = this._x + (x + w / 2) * s, cy = this._y + (y + h / 2) * s;
            let dx = Math.sign(px - cx) * this._facing, dy = Math.sign(py - cy);
            if (Math.abs(px - cx) < this._size * 0.2)
                dx = 0;
            if (Math.abs(py - cy) < this._size * 0.2)
                dy = 0;
            const target = [x + (w - pw) / 2 * (1 + dx), y + (h - ph) / 2 * (1 + dy)];
            const at = this._pupilAt[i];
            if (style === 'slow' && this._eyeTicks % 3)
                return;
            const k = {smooth: 0.35, slow: 0.25, rapid: 1, eager: 1}[style] ?? 1;
            // Chiku's eyes dart: a pixel past where they look, as they move.
            const jitter = style === 'rapid' ? Math.sign(target[0] - at[0]) : 0;
            at[0] += (target[0] - at[0]) * k;
            at[1] += (target[1] - at[1]) * k;
            const ox = Math.min(Math.max(Math.round(at[0]) + jitter, x), x + w - pw);
            const oy = Math.min(Math.max(Math.round(at[1]), y), y + h - ph);
            pupil.set_position(ox * s, oy * s);
        });
    }

    _near(distance) {
        const [px, py] = global.get_pointer();
        return Math.hypot(px - (this._x + this._size / 2), py - (this._y + this._size / 2)) < distance;
    }

    // --- Typing and the pointer, without seeing keys ----------------------

    _watchTyping(now) {
        const [px, py] = global.get_pointer();
        if (px !== this._lastPointer[0] || py !== this._lastPointer[1]) {
            this._lastPointer = [px, py];
            this._stillSince = now;
        }
        const still = now - this._stillSince;
        if (still > 1000 && this._near(this._size * 0.8))
            this._brain.pointerNear();
        const typing = this._monitor.get_idletime() < TYPING_IDLE_MS && still > TYPING_STILL_MS;
        if (!typing) {
            if (this._typingSince)
                this._brain.typingStopped();
            this._typingSince = 0;
            return;
        }
        this._typingSince ||= now;
        this._brain.typing(now - this._typingSince);
    }

    // You go idle (the character's idle reaction) and come back later.
    _watchIdle() {
        this._idleWatch = this._monitor.add_idle_watch(IDLE_MS, () => this._brain?.system('idle'));
        this._awayWatch = this._monitor.add_idle_watch(AWAY_MS, () => {
            this._activeWatch = this._monitor.add_user_active_watch(() => {
                this._activeWatch = 0;
                this._daemon.greetToday(due => {
                    if (!this._brain)
                        return;
                    if (due && this._character === 'mochi')
                        this._daemon.love('mochi', 5, total => (this._brain.love = total));
                    this._brain.returned(due);
                });
            });
        });
    }

    // --- Being handled ----------------------------------------------------

    _onPress(event) {
        if (event.get_button() !== Clutter.BUTTON_PRIMARY)
            return Clutter.EVENT_PROPAGATE;
        const now = this.now();
        if (now - (this._lastClick ?? 0) < DOUBLE_CLICK_MS) {
            this._lastClick = 0;
            this._pet();
            return Clutter.EVENT_STOP;
        }
        this._lastClick = now;
        const [x, y] = event.get_coords();
        this._press = {x, y, moved: false, t: now};
        this._grab = global.stage.grab(this._actor);
        this._motionId = this._actor.connect('motion-event', (_a, e) => this._onDrag(e));
        this._releaseId = this._actor.connect('button-release-event', () => this._onRelease());
        return Clutter.EVENT_STOP;
    }

    _onDrag(event) {
        const [x, y] = event.get_coords();
        const p = this._press;
        if (!p.moved && Math.hypot(x - p.x, y - p.y) < 6 * this._theme.scale_factor)
            return Clutter.EVENT_STOP;
        if (!p.moved) {
            p.moved = true;
            this._fussed();
            this._then = null;
            this._mode = 'drag';
            this._prio = PRIORITY.interaction;
            this._sprite.rotation_angle_z = 0;
            this._setAnim('drag');
            this._reschedule();
        }
        // Mochi stretch: the faster it's pulled, the longer it gets.
        const now = this.now();
        const speed = Math.hypot(x - p.x, y - p.y) / Math.max(now - p.t, 1);
        const stretch = Math.min(1 + speed * 0.25, 1.4);
        this._actor.scale_y = stretch;
        this._actor.scale_x = 1 / Math.sqrt(stretch);
        Object.assign(p, {x, y, t: now});
        this._x = x - this._size / 2;
        this._y = y - this._size * 0.25;
        return Clutter.EVENT_STOP;
    }

    _onRelease() {
        this._actor.disconnect(this._motionId);
        this._actor.disconnect(this._releaseId);
        this._grab?.dismiss();
        this._grab = null;
        this._actor.ease({scale_x: 1, scale_y: 1, duration: 250, mode: Clutter.AnimationMode.EASE_OUT_BACK});
        if (this._press?.moved) {
            this._dropped = !this._grumbled;
            this._grumbled = false;
            this._fall();
        }
        return Clutter.EVENT_STOP;
    }

    // Petting never makes it grumpy: every click gets a soft little sound.
    _pet() {
        this._petSound();
        if (this._character !== 'mochi') {
            this._brain.pet();
            return;
        }
        this._daemon.love('mochi', 1, total => this._brain?.pet(total));
    }

    // Counts handling; past the limit it grumbles instead. Returns whether.
    _fussed() {
        const now = this.now();
        this._fuss = this._fuss.filter(t => now - t < FUSS_WINDOW_MS);
        this._fuss.push(now);
        if (this._fuss.length <= FUSS_LIMIT)
            return false;
        this._fuss = [];
        if (this._mode === 'drag')
            this._grumbled = true;
        else
            this._brain.grumble();
        return true;
    }

    // --- Bubbles, effects, sounds -----------------------------------------

    /** A glyph floating up from the cat: ♥ ♪ z ★ ✦ ? 💧. */
    fx(glyph) {
        if (!this._actor)
            return;
        for (let i = 0; i < (glyph === '♥' ? 3 : 1); i++) {
            const label = new St.Label({
                text: glyph, reactive: false,
                style: `color: ${FX_COLORS[glyph] ?? '#FFFFFF'}; font-size: ${8 * this._scale}px; font-weight: bold;`,
                x: this._x + this._size * (0.35 + 0.2 * i * this._facing), y: this._y + this._size * 0.15,
                opacity: 0,
            });
            Main.uiGroup.add_child(label);
            label.ease({
                opacity: 255, translation_y: -this._size * 0.4, delay: i * 180, duration: 500,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onComplete: () => label.ease({
                    opacity: 0, translation_y: -this._size * 0.8, duration: 600,
                    onStopped: () => label.destroy(),
                }),
            });
        }
    }

    say(text) {
        if (!this._actor)
            return;
        this._bubble?.destroy();
        this._bubble = new St.Label({
            text, reactive: false,
            style: 'background-color: #222832; color: #D9DEE8; border: 1px solid #A78BFA;' +
                'border-radius: 12px; padding: 8px 12px; font-size: 10pt; max-width: 260px;',
            opacity: 0,
        });
        this._bubble.clutter_text.line_wrap = true;
        Main.uiGroup.add_child(this._bubble);
        this._placeBubble();
        this._bubble.ease({opacity: 255, duration: 200});
        if (this._bubbleSource)
            GLib.source_remove(this._bubbleSource);
        this._bubbleSource = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, BUBBLE_S, () => {
            this._bubbleSource = 0;
            const bubble = this._bubble;
            this._bubble = null;
            bubble?.ease({opacity: 0, duration: 300, onStopped: () => bubble.destroy()});
            return GLib.SOURCE_REMOVE;
        });
        this._reschedule();
    }

    // Above the cat, kept on its monitor.
    _placeBubble() {
        if (!this._bubble)
            return;
        const area = Main.layoutManager.getWorkAreaForMonitor(
            Math.max(Main.layoutManager.findIndexForActor(this._actor), 0));
        const [w, h] = [this._bubble.width, this._bubble.height];
        const gap = 8 * this._theme.scale_factor;
        const x = Math.min(Math.max(this._x + this._size / 2 - w / 2, area.x + gap), area.x + area.width - w - gap);
        const y = Math.max(this._y - h - gap / 2, area.y + gap);
        this._bubble.set_position(Math.round(x), Math.round(y));
    }

    // One of three soft "mew" boops per click, a quick pet apart.
    _petSound() {
        const now = this.now();
        if (!this._settings.sounds || now - (this._petSoundAt ?? 0) < 140)
            return;
        this._petSoundAt = now;
        const file = Gio.File.new_for_path(`${this._dir}/cat/${this._character}/pet${1 + Math.floor(Math.random() * 3)}.ogg`);
        global.display.get_sound_player().play_from_file(file, 'Kairo Cat pet', null);
    }

    sound(name) {
        // One at a time: rapid pets would stack purrs into a din.
        const now = this.now();
        if (!this._settings.sounds || now < (this._soundUntil ?? 0))
            return;
        this._soundUntil = now + 3000;
        const file = Gio.File.new_for_path(`${this._dir}/cat/${this._character}/${name}.ogg`);
        global.display.get_sound_player().play_from_file(file, `Kairo Cat ${name}`, null);
    }
}
