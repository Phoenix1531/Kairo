// Kairo Cats' behaviour engine: decides what the character does and says;
// cat.js carries it out on the desktop. Moods (feelings) and actions (things
// done) are separate: the mood picks the resting animation and what is
// likely next; an action plays once and hands back to the mood.
//
// Priorities, highest first: 1 direct interaction, 2 system reaction,
// 3 character special (Mochi's attention, Madhav's wisdom), 4 greeting,
// 5 autonomous, 6 idle. A lower priority never interrupts a higher one, and
// nothing autonomous starts during a drag or a pet. Bubbles have a global
// cooldown and a per-pool one, and a line isn't reused until most of its
// pool has been shown.

import {CHARACTERS, loveLevel} from './characters.js';

export const PRIORITY = {interaction: 1, system: 2, special: 3, greeting: 4, autonomous: 5, idle: 6};

const BUBBLE_GAP_MS = 45 * 1000;
const POOL_GAP_MS = 5 * 60 * 1000;
// Lines said in reply to the user wait less.
const REPLY_GAP_MS = 20 * 1000;
const SUPPORT_AFTER_MS = 90 * 60 * 1000;
const SUPPORT_GAP_MS = 45 * 60 * 1000;
const ATTENTION_GAP_MS = 10 * 60 * 1000;
const ATTENTION_WAIT_MS = 20 * 1000;
const TYPING_LONG_MS = 2 * 60 * 1000;

const pick = list => list[Math.floor(Math.random() * list.length)];

// A weighted choice from {name: weight}, skipping `avoid` when possible.
function weighted(table, avoid = []) {
    let entries = Object.entries(table).filter(([name]) => !avoid.includes(name));
    if (!entries.length)
        entries = Object.entries(table);
    let roll = Math.random() * entries.reduce((sum, [, w]) => sum + w, 0);
    for (const [name, w] of entries) {
        roll -= w;
        if (roll < 0)
            return name;
    }
    return entries[0]?.[0];
}

export class Behaviour {
    /**
     * @param {object} cat cat.js's Cat (play, walk, jump, say, fx, sound, ...)
     * @param {string} id the character
     * @param {object} settings {dialogue, random, reduced, attentionMin}
     */
    constructor(cat, id, settings) {
        this.cat = cat;
        this.id = id;
        this.c = CHARACTERS[id];
        this.settings = settings;
        this.mood = this.c.mood;
        this.lastInteraction = this.cat.now();
        this.activeSince = this.cat.now();
        this.lastSupport = 0;
        this.lastAttention = this.cat.now();
        this.lastBubble = -BUBBLE_GAP_MS;
        this.poolSaid = new Map();
        this.said = new Set();
        this.recent = [];
        this.love = 0;
        this._enterMood(this.mood, false);
    }

    // --- Moods ------------------------------------------------------------

    _enterMood(mood, act = true) {
        const m = this.c.moods[mood] ?? this.c.moods[this.c.mood];
        this.mood = this.c.moods[mood] ? mood : this.c.mood;
        const [lo, hi] = m.s;
        this.moodUntil = this.cat.now() + 1000 * (lo + Math.random() * (hi - lo));
        this._scheduleNext();
        this.cat.setIdle(m.idle);
        const enter = this.c.enter?.[this.mood];
        if (act && enter)
            this.perform(enter, PRIORITY.autonomous);
    }

    _scheduleNext() {
        const [lo, hi] = this.c.pace;
        this.nextAuto = this.cat.now() + 1000 * (lo + Math.random() * (hi - lo));
    }

    // --- Doing things -----------------------------------------------------

    /** Plays an action (by name, or an action object) at `priority`. */
    perform(action, priority, after = null) {
        const a = typeof action === 'string' ? this.c.actions[action] : action;
        if (!a)
            return false;
        if (this.settings.reduced && a.move && a.move !== 'toward')
            return false;
        // Woken by something important: wake up first, then do it.
        // (Not to doze off again: that would wake it forever.)
        if (this.cat.asleep() && priority <= PRIORITY.system && action !== this.c.interactions.wake &&
            !this.cat.isSleep(a.anim)) {
            return this.perform(this.c.interactions.wake, priority,
                () => this.perform(action, priority, after));
        }
        // What follows an action is the character carrying on, not the user
        // still handling it: a pet that ends in a nap doesn't block the next pet.
        const then = a.then ? () => this.perform(a.then, Math.max(priority, PRIORITY.autonomous), after) : after;
        const started = this.cat.play(a, priority, then);
        if (!started)
            return false;
        if (a.fx)
            this.cat.fx(a.fx);
        if (a.sound)
            this.cat.sound(a.sound);
        if (a.line)
            this.say(a.line, priority);
        if (typeof action === 'string') {
            this.recent = [action, ...this.recent].slice(0, 3);
        }
        return true;
    }

    /** A line from `pool`, if the cooldowns and the setting allow. */
    say(pool, priority = PRIORITY.autonomous, force = false) {
        const lines = this.c.dialogue[pool];
        if (!lines?.length || !this.settings.dialogue)
            return false;
        const now = this.cat.now();
        const reply = priority <= PRIORITY.system;
        if (!force && now - this.lastBubble < (reply ? REPLY_GAP_MS : BUBBLE_GAP_MS))
            return false;
        if (!force && !reply && now - (this.poolSaid.get(pool) ?? -POOL_GAP_MS) < POOL_GAP_MS)
            return false;
        let fresh = lines.filter(l => !this.said.has(l));
        if (fresh.length <= lines.length / 2) {
            lines.forEach(l => this.said.delete(l));
            fresh = lines.filter(l => !this.said.has(l));
        }
        const line = pick(fresh.length ? fresh : lines);
        this.said.add(line);
        this.lastBubble = now;
        this.poolSaid.set(pool, now);
        this.cat.say(line);
        return true;
    }

    // --- Once a tick, when the cat is free --------------------------------

    tick(now) {
        if (now >= this.moodUntil && this.cat.free(PRIORITY.autonomous))
            this._enterMood(weighted(this.c.moods[this.mood].next));
        if (this._special(now))
            return;
        if (!this.settings.random || now < this.nextAuto || !this.cat.free(PRIORITY.autonomous))
            return;
        this._scheduleNext();
        const choice = weighted(this.c.moods[this.mood].do, this.recent.slice(0, 2));
        if (choice)
            this.perform(choice, PRIORITY.autonomous);
    }

    // Each character's special behaviour; true when it took the turn.
    _special(now) {
        if (this.id === 'mochi')
            return this._wantAttention(now);
        if (this.id === 'madhav' && now - this.activeSince > SUPPORT_AFTER_MS &&
            now - this.lastSupport > SUPPORT_GAP_MS && this.cat.free(PRIORITY.special)) {
            this.lastSupport = now;
            this.perform('tilt', PRIORITY.special);
            this.say('supportive', PRIORITY.special, true);
            return true;
        }
        return false;
    }

    // Mochi: ignored for a while, she looks at you and begs; unanswered, she
    // flops dramatically and looks away.
    _wantAttention(now) {
        if (this.begging) {
            if (now < this.begging)
                return false;
            this.begging = 0;
            this.lastAttention = now;
            this.perform('flop', PRIORITY.special, () => this.perform('away', PRIORITY.special));
            return true;
        }
        const quiet = this.settings.attentionMin * 60 * 1000;
        if (now - this.lastInteraction < quiet || now - this.lastAttention < ATTENTION_GAP_MS ||
            !this.cat.free(PRIORITY.special))
            return false;
        this.cat.lookAtPointer();
        if (this.perform('beg', PRIORITY.special))
            this.begging = now + ATTENTION_WAIT_MS;
        this.lastAttention = now;
        return true;
    }

    // --- What happens to it -----------------------------------------------

    pet(lovePoints) {
        this._interacted();
        if (this.id === 'mochi') {
            this.begging = 0;
            const [level] = loveLevel(lovePoints ?? this.love);
            this.love = lovePoints ?? this.love;
            if (level >= 2 && Math.random() < 0.3)
                return this.perform('belly', PRIORITY.interaction, () => this.perform('pet', PRIORITY.interaction));
            if (level >= 3 && Math.random() < 0.3) {
                this.say('bestFriend', PRIORITY.interaction);
                return this.perform('love', PRIORITY.interaction);
            }
        }
        this._enterMood(this.id === 'chiku' ? 'affectionate' : this.id === 'mochi' ? 'happy' : this.mood, false);
        return this.perform(this.c.interactions.pet, PRIORITY.interaction);
    }

    /** Too much fuss: the character's grumble. */
    grumble() {
        this._interacted();
        if (this.id === 'chiku')
            this._enterMood('furious', false);
        return this.perform('annoyed', PRIORITY.interaction);
    }

    dropped() {
        this._interacted();
        return this.perform(this.c.interactions.drop, PRIORITY.interaction);
    }

    typing(sinceMs) {
        this.activeSince ||= this.cat.now();
        if (!this.cat.free(PRIORITY.autonomous))
            return;
        if (sinceMs > TYPING_LONG_MS && !this.typedLong) {
            this.typedLong = true;
            this.perform(this.c.interactions.typingLong, PRIORITY.special);
        } else {
            this.perform(this.c.interactions.typing, PRIORITY.autonomous);
        }
    }

    typingStopped() {
        this.typedLong = false;
    }

    /** The pointer is resting close by (Mochi rubs her cheek on it). */
    pointerNear() {
        const near = this.c.interactions.near;
        if (near && Math.random() < 0.02 && this.cat.free(PRIORITY.autonomous))
            this.perform(near, PRIORITY.autonomous);
    }

    /** Back after a long time away; `greet` when it's the day's first. */
    returned(greet) {
        this.activeSince = this.cat.now();
        if (greet)
            return this.greet();
        return this.perform(this.c.interactions.returned, PRIORITY.greeting);
    }

    greet() {
        this.perform('greet', PRIORITY.greeting);
        this.say('greeting', PRIORITY.greeting, true);
    }

    /** A system event: battery-low, battery-critical, charging, cpu-high,
     *  temperature-high, idle, offline or online. */
    system(event) {
        const r = this.c.system[event];
        if (!r)
            return false;
        // Never over a drag or a pet in progress.
        if (!this.cat.free(PRIORITY.system))
            return false;
        if (event === 'idle')
            this.activeSince = 0;
        this._enterMood(r.mood, false);
        this.perform(r.act, event === 'idle' ? PRIORITY.autonomous : PRIORITY.system);
        if (r.line)
            this.say(r.line, PRIORITY.system, true);
        return true;
    }

    _interacted() {
        this.lastInteraction = this.cat.now();
        this.begging = 0;
    }
}
