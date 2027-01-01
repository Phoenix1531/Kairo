# Kairo Cats

Four desktop companions on top of the Kairo Cat utility: Madhav, Chiku,
Professor Whiskers and Mochi. Only one is active at a time.

## Architecture

| Layer | Where | Job |
|---|---|---|
| Settings and system awareness | `crates/kairo-daemon` | The `Cat` property carries everything the cat needs to know about its settings. `GreetToday()` returns true once per local day. `Love(character, points)` keeps Mochi's love meter, saved at most once a minute and again on exit. The `CatEvent(s)` signal comes from `cat_events.rs`. |
| Desktop side | `extensions/…/cat.js` | Surfaces (the floor, or a bottom dock, and window tops, riding a window as it moves), gravity and jumps, drag/stretch/drop, double-click petting, pupils, typing inferred from activity with no keys read, idle and return, speech bubbles, floating effects, sounds, and the "poof" when switching character. |
| Behaviour engine | `extensions/…/behaviour.js` | Current mood, current action and its priority, cooldowns, a recent-actions ring, autonomous scheduling, and each character's special behaviour. |
| Characters | `extensions/…/characters.js` | Data only: moods, actions, interaction responses, the system-event table, dialogue pools, eye style and pace. |
| Art and voices | `tools/gen_cat.py` → `cat/<character>/` (sounds are synthesized in the same script) | 64×64 pixel frames at three scales, eye sockets per frame, a synthesized mew and purr-trill per character, and the portraits used in the hub. |
| Hub | `crates/kairo-ui/src/pages/detail.rs` | The character picker (with Mochi's love meter), a switch for every behaviour setting, and previews ("Say hi", plus every reaction). |

**Mood and animation are separate.** The mood decides the idle animation, which actions are likely, how long the mood lasts and which mood comes next. An action is the physical thing the cat does.

**Priorities** (the highest wins):
1. Direct interaction
2. System reaction
3. Character special
4. Greeting
5. Autonomous
6. Idle

Nothing autonomous starts during a drag or a pet. Follow-up actions after an interaction drop back to autonomous priority, so a pet that ends in a nap doesn't block the next pet.

**Speech bubbles** wait 45 s between lines, and a dialogue pool repeats no sooner than every 5 min. Replies to you and system reactions use a shorter 20 s gap. A line isn't reused until half of its pool has been shown.

## The characters

| | Madhav | Chiku | Professor Whiskers | Mochi |
|---|---|---|---|---|
| Look | Midnight-black fur with a sheen, amber eyes, a gold tilak, a swaying peacock feather behind the right ear (with an eye-spot), a fluttering yellow scarf, a flute pendant and an anklet | Caramel fur with chocolate tabby stripes, dark paws, big ears, chubby body, fluffy tail, red-orange bandana and a gold bell | Snowy white and extra fluffy, half-lidded grey-blue eyes, round brown spectacles, a green cardigan, a maroon bow tie, and sometimes a book or mug | Cream fur with peach and strawberry patches, big rose-brown eyes with sparkle, a heart nose, blush, a pink ear bow, a frilly collar, a heart bell and toe beans |
| Moods | joyful, meditative, mischievous, supportive, curious, sleepy, worried | overexcited, curious, hyperactive, exhausted, sleepy, furious, dramatic, affectionate, confused (mood swings through a graph, each lasting at least 40 s) | content, deepSleep, unimpressed, intellectual, curious, annoyed, disturbed | affectionate, playful, excited, happy, begging, dramatic, jealous, sad, sleepy |
| Signature animations | meditate, flute, bow, tilt, worried, wink, hop, lookup, annoyed (mild) | run (zoomies), pounce, dizzy (spins), chase, stomp, puff, bounce, fall, toy, confused, sweat, dramatic | doze, adjust, slide, pillow, read, upside, yawn, glance, dream, fan, sip, disturbed | beg, sparkle, flop, belly, rub, purr, hop, wiggle, pout, away, curl, love, sad |
| Eyes | Smooth | Rapid, overshooting | Slow (moves every 3rd tick) | Eager |
| Special | Wisdom: a supportive line after 90 min of activity, at most every 45 min | Mood swings, each with an entry animation | Highest sleep weight, with a doze → sleep chain | Attention loop (look, beg, then flop and look away if ignored) and the love meter |

Every character also has the shared animations: idle, blink, walk, run, sleep, stretch, happy, surprised, pet, drag, land, jump, type and greet.

**Love meter levels:** New Friend 0 · Favourite Human 25 · Best Friend 75 (unlocks a belly roll when petted) · Absolute Favourite 200 (unlocks heart eyes and best-friend lines). She gains 1 point per pet and 5 for each day's return.

## System awareness

kairod reads these every 30 s, and only while the cat is on and "React to the system" is enabled:
- the battery, through the `/sys` power supply
- CPU use, through `/proc/stat`
- temperature, through `/sys/class/thermal`
- connectivity, through NetworkManager's `Connectivity` property

| Event | Trigger |
|---|---|
| battery-low | 20 % or less, discharging |
| battery-critical | 7 % or less |
| charging | Plugged in |
| cpu-high | Over 85 % for 2 samples in a row |
| temperature-high | Over 85 °C for 2 samples in a row |
| offline / online | Connectivity leaves, or returns to, full |
| idle | No input for 10 min (comes from the extension) |

Events fire only when something changes. Each has a 20-minute cooldown (5 min for battery-critical). A metric that can't be read is skipped silently.

| Event | Madhav | Chiku | Professor | Mochi |
|---|---|---|---|---|
| battery-low | worried, gentle reminder | panicked zoomies | annoyed | sad, asks for a charge |
| battery-critical | calm but serious | dramatic despair | wakes up, disturbed | begs |
| charging | happy | bounces | dozes off | purrs |
| cpu-high | looks up, observes | sweats | judgmental glance | concerned sparkle |
| temperature-high | supportive tilt | runs for shade | fans with his tail | moves away, worried |
| idle | meditates | plays with the toy | dozes off | curls up |
| offline | philosophical tilt | angry stomp | yawns, doesn't care | sad, confused |
| online | happy | celebratory bounce | keeps sleeping | happy hop |

## Settings (persisted in `config.toml` under `[cat]`)

- `character`
- `size` (small, medium, large)
- `dialogue`
- `random_behaviour`
- `reduced_motion` (no walking or jumping)
- `roam_windows`
- `system_reactions`
- `greeting`
- `sounds` (off by default)
- `attention_minutes`

State files (in the Kairo data directory): `cat-greeted` and `cat-love-<character>`.

## Tests

- **Rust:** the event detector (fires only on a change, cooldowns, sustained load, unknown readings), the once-a-day greeting, `CatConfig` fallbacks, and the love levels.
- **Headless GNOME Shell:** `KAIRO_CAT_CHARACTER=<id> tools/shell-test/run.sh cat <dir>` runs these checks for each character:
  - every named animation exists
  - the cat lands and greets you with its own line
  - dragging stretches it, and random behaviour can't interrupt the drag
  - the character's own drop reaction plays
  - the character's own pet reaction plays (and Mochi's love meter goes up)
  - the pupils follow the pointer
  - all 8 events play their mapped reactions and lines
  - live switching between characters works
  - every pixel of the cat is on screen, whole and sharp; `KAIRO_TEST_SCALE=2` runs it all at 200%, and then also changes the display scale to 100% and back while the cat is out

  Last run: Madhav, Chiku and Professor 21/21, Mochi 22/22; at 200%, 27/27 and 28/28.

## Known gaps

- **Some details are small at 64 px.** The art is generated pixel art, so a few details read only at Medium or Large size: Madhav's anklet, the title on the Professor's book, Mochi's toe beans.
- **Spins and flops are partly transforms.** Spinning is a rotation of the sprite, and Chiku's fall-over and Mochi's flop are lying poses, not multi-frame tumbles.
- **No internet events without NetworkManager.**
- **Temperature needs a recognised CPU sensor** (x86_pkg_temp, coretemp, k10temp, acpitz or cpu).
- **Typing is inferred, not detected.** It counts input while the pointer is still, so scrolling with the keyboard or a touchpad scroll can also count as typing.
- **Not tested** on multiple monitors, or with sounds audible.
