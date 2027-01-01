# Kairo — Architecture & Delivery Plan

This document turns Kairo's product requirements (PRD) into an
engineering plan: how Kairo is built in Rust, how it survives the Linux desktop
fragmentation (X11 vs. Wayland, GNOME vs. KDE vs. wlroots), and in what order we
ship.

---

## 1. The core problem we are actually solving

PowerToys is "easy" on Windows because Win32 gives every app global hotkeys,
screen capture, clipboard access, input injection and window control. On Linux
under Wayland **none of that is free**; each capability is available through a
different mechanism per compositor, or not at all. Kairo's real product is a
**capability layer** that hides this, with utilities sitting on top.

| Capability | X11 | GNOME (Mutter) | KDE Plasma 6 | wlroots (Sway/Hyprland/…) |
|---|---|---|---|---|
| Global shortcuts | XGrabKey | GlobalShortcuts portal (GNOME 48+) | GlobalShortcuts portal | Portal where available, else compositor IPC / user binds `kairo trigger …` |
| Screen capture | XGetImage / XShm | Screenshot portal | Screenshot portal / KWin D-Bus | `ext-image-copy-capture` / `wlr-screencopy` |
| Fullscreen overlay | override-redirect window | fullscreen toplevel (no layer-shell) | `wlr-layer-shell` | `wlr-layer-shell` |
| Clipboard history (background read) | XFixes selection events | **not exposed** → Shell extension | `ext-data-control` | `ext-data-control` / `wlr-data-control` |
| Paste into focused app | XTest | RemoteDesktop portal | RemoteDesktop portal | `virtual-keyboard-v1` |
| Always on top | `_NET_WM_STATE_ABOVE` | **not exposed** → Shell extension | KWin script via D-Bus | Sway/Hyprland IPC |
| Inhibit sleep | logind / Inhibit portal | same | same | same |
| Pointer position | XQueryPointer | **not exposed** → Shell extension (`global.get_pointer()`) | KWin script | compositor IPC |
| Focused app & window title | EWMH `_NET_ACTIVE_WINDOW` | **not exposed** → Shell extension | KWin script | Sway/Hyprland IPC |
| Idle detection | XScreenSaver extension | `ext-idle-notify-v1` / Mutter IdleMonitor | `ext-idle-notify-v1` | `ext-idle-notify-v1`; logind `IdleHint` fallback |
| Live overlay (over moving content) | override-redirect ARGB window | **not exposed** → Clutter actor in Shell extension | `wlr-layer-shell` | `wlr-layer-shell` |
| Caret & widget under pointer | AT-SPI2 | AT-SPI2 | AT-SPI2 | AT-SPI2 |

Consequences that shape everything below:

- **We ship a small GNOME Shell extension and a KWin script.** They are
  unavoidable for clipboard history and window control on GNOME, which is the
  largest Wayland user base. Keep them tiny: they forward events/commands over
  D-Bus to the Rust daemon and contain no logic.
- **"Freeze-frame" overlays.** Text Extractor and Color Picker both
  capture the screen *first*, then show a fullscreen window displaying the frozen
  image for selection. This works identically on every backend (no layer-shell
  needed, no live-capture permission prompts per frame) and gives pixel-exact
  results.
- **Every trigger is also a CLI/D-Bus call** (`kairo trigger color-picker`). When
  a desktop has no shortcut API, the user binds the command in their DE settings
  and nothing is lost.

Verify the GNOME/Mutter row at kickoff — it moves with each GNOME release.

---

## 2. Architecture

```
               ┌───────────────────────────────────────────────┐
  hotkey ─────►│ kairod  (headless daemon, systemd --user)      │
  tray   ─────►│  • shortcut manager    • tray (SNI)            │
  CLI    ─────►│  • clipboard watcher   • utility registry      │
  extension ──►│  • config watcher      • D-Bus: dev.kairo.*    │
               └───────┬──────────────────────────┬─────────────┘
                       │ spawn / D-Bus            │ spawn on demand
              ┌────────▼────────┐        ┌────────▼──────────┐
              │ kairo-ui        │        │ kairo-ocr worker  │
              │ (GTK4, kept warm│        │ (ONNX models,     │
              │  N min, exits)  │        │  exits when idle) │
              │ overlays,pickers│        └───────────────────┘
              │ hub/settings    │
              └─────────────────┘
```

**Why split this way**

- The daemon runs 24/7, so it must be tiny: no GTK, no GPU context, no models.
  Target **< 15 MB RSS, ~0% CPU idle**.
- UI is a separate process, spawned on first use and kept warm for a
  configurable window (default 10 min), then exits and releases its memory.
  Warm hotkey→overlay **< 100 ms**; cold **< 350 ms**.
- Heavy processing (OCR) runs in a worker process: memory is reclaimed when it
  exits, and a crash in a model runtime can never take the daemon down. This is
  the PRD's "each utility operates independently" made literal.
- IPC is **D-Bus via `zbus`**: native to Linux, introspectable, and the same
  interface serves the CLI, the Shell extension, the KWin script and third-party
  scripts.

### Rust workspace layout

```
kairo/
  crates/
    kairo-core/        Utility trait, ids, events, error types, tracing setup
    kairo-config/      TOML schema (serde), defaults, migrations, hot reload
    kairo-ipc/         zbus interface definitions shared by all processes
    kairo-platform/    capability traits + feature-gated backends:
                         portal (ashpd), wayland (wayland-client + protocols),
                         x11 (x11rb), gnome, kde, sway, hyprland
    kairo-daemon/      kairod binary
    kairo-ui/          GTK4 process: shared widgets, freeze-frame overlay, hub
    kairo-cli/         `kairo` binary: trigger, status, config get/set, doctor
    kairo-ocr/         OCR engine (detection + recognition + layout)
  utilities/
    color-picker/  emoji-picker/  clipboard/  text-extractor/
    power-rename/  launcher/
  extensions/
    gnome-shell/       JS: clipboard events, window ops → D-Bus
    kwin/              KWin script: window ops
  bench/
    ocr-eval/          dataset + scoring harness
    perf/              startup/RSS/latency harness
  packaging/           deb, rpm, AUR, Nix, (Flatpak later — see §6)
```

Each utility crate implements one trait and declares what it needs, so the hub
can show "unavailable on this desktop" with a reason instead of failing at
runtime:

```rust
pub trait Utility: Send + Sync {
    fn id(&self) -> UtilityId;
    fn required_capabilities(&self) -> &[Capability];
    fn default_shortcut(&self) -> Option<Shortcut>;
    fn on_trigger(&self, ctx: &Context) -> Result<()>;
}
```

### Key crates

| Need | Crate |
|---|---|
| Async runtime | `tokio` (daemon), glib main loop in UI |
| D-Bus | `zbus` |
| Portals | `ashpd` |
| Wayland / X11 | `wayland-client`, `wayland-protocols(-wlr)`, `x11rb` |
| UI | `gtk4`, `libadwaita`, `relm4`, `gtk4-layer-shell` |
| Tray | `ksni` (StatusNotifierItem, pure D-Bus — no GTK in daemon) |
| Fuzzy search | `nucleo` (Helix's matcher) |
| Storage | `rusqlite` with FTS5 |
| OCR inference | `ort` (ONNX Runtime) |
| QR/barcodes | `rxing` |
| Config / paths | `serde`, `toml`, `directories`, `notify` |
| Logging | `tracing` |

### UI toolkit — decided: GTK4 + libadwaita (via Relm4)

Chosen because it is the only Rust-usable toolkit today with all of: working
IME (the emoji picker *is* a text-input tool), AT-SPI accessibility, fractional
scaling, layer-shell support and mature Wayland handling. Accepted trade-off:
libadwaita looks GNOME-flavoured on KDE.

Version floor follows Ubuntu 24.04 LTS: **GTK 4.14, libadwaita 1.5** (gtk4-rs
feature `v4_14`, libadwaita feature `v1_5`). Newer APIs go behind runtime
version checks, never raise the floor silently.

---

## 3. Utility designs (V1)

### Color Picker — first utility shipped
Smallest utility, but it exercises capture + overlay + clipboard end-to-end, so
it proves the platform layer.
- Freeze-frame overlay with a magnifier loupe (pixel grid, crosshair), arrow
  keys for 1-px nudges, scroll to zoom.
- Formats: HEX, RGB, HSL, HSV, OKLCH, CMYK, CSS name, plus user templates
  (`rgb({r} {g} {b} / {a})`). History with palette export (CSS vars, JSON, GPL).
- Correctness: sample in physical pixels under fractional scaling; test at 1.0,
  1.25, 1.5, 2.0 scale.
- Status (2026-11-22): implemented on the Screenshot portal. Measured capture
  latency on GNOME 46 is 1.1–1.6 s (Shell flash + PNG encode), well over the
  hotkey budget. Fast path: capture in-process via the Kairo GNOME Shell
  extension. Note GNOME grants non-interactive screenshots per cgroup app id;
  kairod-launched UI runs unidentified and is allowed.

### Emoji & Symbol Picker
- Data compiled at build time from Unicode `emoji-test.txt`, CLDR annotations
  (keywords in many languages), and `UnicodeData.txt` names for symbols → static
  tables, zero parse cost at runtime.
- `nucleo` fuzzy search across names + keywords; recents and frecency ranking;
  skin-tone and gender variants; categories (math, arrows, Greek, currency,
  box-drawing…).
- Insert: copy to clipboard, then optionally auto-paste via XTest /
  RemoteDesktop portal (permission persisted with restore token) /
  virtual-keyboard. Always works in copy-only mode as fallback.
- Target: open-to-first-result < 16 ms per keystroke over the full ~40k entries.
- Status (2026-11-22): implemented. Data is Unicode 15.1 + CLDR 45 (matching
  Ubuntu 24.04's emoji font), ~1.9k emoji + curated symbol blocks. Search is a
  word/keyword scorer rather than `nucleo`: fuzzy matching surfaced junk for
  short emoji names. Paste uses the RemoteDesktop portal (Ctrl+V, restore
  token persisted); terminals need Ctrl+Shift+V, which Wayland can't detect.

### Clipboard Manager
- Capture via XFixes (X11), `ext-data-control` (KDE/wlroots/COSMIC), GNOME Shell
  extension (GNOME).
- SQLite store with FTS5 search; text, rich text, images (stored as files,
  deduped by hash), file lists. Pin, search, delete, merge, "paste as plain
  text".
- **Privacy is a feature here:** honor `x-kde-passwordManagerHint` /
  password-manager hints and skip those entries; per-app ignore list; size
  limits; retention rules; optional encryption-at-rest; one-click "clear all".
- Daemon owns capture (must run 24/7); UI only reads.
- Status (2026-11-22): GNOME path implemented. The extension
  (`extensions/gnome-shell/kairo@kairo.dev`) reports each copy's MIME types to
  kairod (`ClipboardOffer`), which applies policy (secret hint, ignored apps,
  utility off) and names the type to send to `ClipboardAdd`. Store is the
  `kairo-clipboard` crate: SQLite (WAL) shared by daemon and UI, FTS5 trigram
  index over the first 64 KiB of text and decoded file paths, images as
  hash-named files. Text, images and file lists; pins, search, delete, clear,
  size cap. Not yet: rich text, encryption at rest, retention by age, ignore
  list editing in the hub, the X11 and ext-data-control backends. Dev install:
  symlink the extension into `~/.local/share/gnome-shell/extensions/`, add a
  D-Bus activation file for `target/debug/kairod`, then log out and back in.

### Text Extractor — the flagship, and the biggest risk
Generic OCR is tuned for scanned paper; screen text is low-DPI, anti-aliased,
often light-on-dark, and full of code and UI labels. Winning here is the product.

- **Engine:** detection + recognition models (PP-OCRv5 family as baseline) run
  through ONNX Runtime in the `kairo-ocr` worker. Evaluate `ocrs` (pure Rust) and
  Tesseract as comparison points, not defaults.
- **Screen-specific preprocessing:** auto-invert dark themes, upscale small
  regions (screen text is often 9–12 px tall), detect monospace blocks.
- **Layout reconstruction:** line grouping, paragraph detection, preserved
  indentation for code/terminal text, table-to-TSV option.
- Extras that are cheap once capture exists: QR/barcode decode (`rxing`),
  "copy as single line", language packs downloaded on demand (never bundled
  beyond English).
- Fully offline. Nothing leaves the machine.
- Status (2026-11-23): prototype working, benchmark not built yet (the user
  chose prototype first). `kairo-ocr` worker runs PP-OCRv5 mobile detection +
  English recognition (official PaddlePaddle ONNX exports, Apache-2.0) on
  ONNX Runtime 1.31 via `ort`, linked statically. Models live in
  `$XDG_DATA_HOME/kairo/models/{det,rec-en}` (downloaded by hand for now).
  Axis-aligned DB boxes (screen text is horizontal), auto-invert, 2× upscale
  of small regions, width-bucketed recognition batches, layout with
  indentation and paragraph gaps. On rendered samples: prose and code 0% CER,
  12 px terminal text ~2%. On the dev box (i5-4210U, 2 cores, 2014) a small
  region takes ~0.3 s model load + 0.3–0.8 s reading; recognition cost grows
  with line width. Next: benchmark, keep the worker warm, recognise lines in
  parallel, model download in the hub, QR codes.

**Benchmark (`bench/ocr-eval`) — built in M0, before the feature:**
- Dataset: real screenshots across GTK/Qt/Electron apps, browsers, terminals,
  IDEs, PDFs; light/dark; scales 1.0–2.0; multiple fonts; with ground-truth text.
- Metrics: CER, WER, line-order accuracy, code-indentation fidelity, latency
  p50/p95, peak RSS.
- Initial targets (revise after baseline): **CER < 1% on UI/code text at 1.0
  scale**, p95 < 400 ms for a 1000×300 region on a 4-core laptop CPU.
- CI fails on regression beyond a set tolerance.

---

## 4. V2 utilities — notes on feasibility

| Utility | Approach | Difficulty |
|---|---|---|
| Power Rename | Standalone GTK window + `kairo rename` CLI; regex, case, numbering, date/EXIF tokens; live preview; collision & cycle detection (a→b, b→a via temp names); undo journal; Nautilus/Dolphin/Thunar integrations | Medium, no platform risk |
| Quick Launcher | `.desktop` index, file search (own inotify index or plocate), calculator, unit conversion, shell commands, plugin API | Large — its own mini-product |

### Kairo originals — utilities PowerToys doesn't have

Ideas that go beyond porting PowerToys and could make Kairo stand out on
Linux specifically. Built one at a time, in this order, after V1. Each adds a
capability to the matrix in §1; the ones marked *shares plumbing* get cheaper
as earlier ones land.

| # | Utility | One line | New capability | Difficulty |
|---|---|---|---|---|
| 1 | Unified App Manager | Every installed app across apt, snap, Flatpak, AppImage and `/opt`, with true size including user data, and orphaned data from apps removed long ago | none (filesystem + package DBs) | Large, low platform risk |
| 2 | Copy & Paste Feedback (**shelved**) | A brief, subtle animation on copy and at the caret on paste | AT-SPI2 caret, Shell-extension drawing | Medium |
| 3 | Draw on Screen | Annotate over the screen with pen, stylus pressure, undo | Live overlay (freeze mode needs none) | Medium (freeze) / large (live) |
| 4 | Animated Idle Screen | A modern, smart screensaver that steps aside for media and the lock screen | Idle detection, live overlay | Medium |
| 5 | Screen Time | Local, private statistics of which apps had focus, and for how long | Focused app, idle detection | Medium |
| 6 | Voice Typing | Speak into any text box; offline speech-to-text with noise filtering | Microphone, input injection (shared with the pickers) | Large |
| 7 | Volume Booster | Speakers past 100%, to 200%, through PipeWire's software gain (`wpctl`); turns on GNOME's over-amplification so its keys and slider don't pull it back | none | Small |
| 8 | Closing Window Effect | Windows burn, dissolve, pixelate, switch off like a TV or glide away as they close | Shell-extension shaders on the window actor | Medium |
| 9 | Always On Top | Pin a window above all others, with a border | Window layers and a border actor, in the Shell extension | Small |
| 10 | Window Zones | Divide each monitor into zones and snap windows into them | Window placement and an overlay, in the Shell extension | Medium |
| 11 | Magic Lamp Effect | Minimized windows pour into their dock icon and back | Shell-extension shader | Medium |
| 12 | Desktop Cube | Workspaces as the sides of a turning cube | Shell-extension patches to the workspace animation and overview | Medium |

#### 1. Unified App Manager
- **What:** one view of every application however it was installed (apt,
  snap, Flatpak, AppImage, vendor packages in `/opt`), each with install size,
  user-data size, cache size and a true total.
- **Why:** Linux's many packaging formats are a strength and a blind spot. No
  tool sees across them, and none sees `$HOME` at all. Uninstalling never
  removes user data, so gigabytes pile up invisibly: apps show sizes for
  things that occupy nothing, while leftover data from removed apps shows
  nowhere. **Orphan detection** (data whose app is gone) is the standout
  feature; nothing else does it.
- **How:** a `PackageSource` trait per backend, normalised into one
  `AppRecord`. Three states matter: Installed, ConfigOnly (dpkg `rc`) and
  Orphaned (data with no owner). Sizes from `st_blocks` with hardlink dedup.
  Data directories (`~/.config`, `~/.local/share`, `~/.cache`, `~/.var/app`,
  `~/snap`) matched to apps by normalised-name heuristics.
- **Risks:** name-to-directory matching is a heuristic and will sometimes be
  wrong, so **never delete on a guess**: the user confirms every suggestion.
  Removal generates commands to review rather than running them, with a
  protect-list that can never touch kernel or desktop meta-packages. Full
  scans are slow; cache results and rescan incrementally.
- **Status (2026-11-23):** built. Utility id `app-manager`, no default
  shortcut (it isn't something you summon mid-task). The model is the
  `kairo-apps` crate (no GTK; `cargo run -p kairo-apps --example scan` prints
  what it finds), read straight from each system's own records with no
  subprocess: dpkg's `status` and `info/*.list`, `/snap/*/current/meta/snap.yaml`
  with snapd's `.snap` files and seed, Flatpak installations, menu entries,
  AppImages (by name or the `AI` ELF magic) and `/opt`. Decisions:
  - *apt apps* are the package owning a visible menu entry (or its program,
    or its `/opt` folder), grouped with same-source packages that can go
    without breaking anything else. The group and "also removes" follow
    apt's resolution (alternatives, virtual packages, transitive breakage);
    verified identical to `apt-get -s purge` for VLC, IBus and Xfce settings.
    Packages a distribution metapackage depends on, or Essential/required/
    important ones, are *System*: listed, never offered for removal.
    Recommends are "came with the system". Entries shown only on other
    desktops (`OnlyShowIn`) don't name an app; a user's launchers for a
    program (web apps) never outrank the app's own entry.
  - *Snaps*: a snap with no apps, or used by another snap as base or content
    provider, is a runtime (Mesa's snap has a service but is drivers).
    Unused runtimes are found transitively and removed users-first.
    Flatpak runtimes defer to `flatpak uninstall --unused`.
  - *Home folders* match apps at two strengths (`names.rs`): attribution to
    an app's size needs the folder's whole name to be one of the app's names
    (display names only for apps the user installed: "Terminal" isn't
    GNOME Terminal's); recognition only needs a shared prefix with anything
    installed: packages, PATH programs (with nvm, cargo, pnpm bins), snaps,
    editor extensions, distinctive words of user apps' names. Only folders
    nothing recognises are reported, as *Unrecognised* (≥ 1 MB, a guess,
    plain button, "Used recently" when changed within 30 days) apart from
    certain leftovers: `~/snap/<name>` and `~/.var/app/<id>` of removed
    snaps/Flatpaks, `rc` packages (with `sudo apt purge '~c'` for the rest),
    menu entries whose program is gone. Toolchains (npm, nvm, rustup,
    Maven…) claim their folders first and are never leftovers.
  - *Removal*: package removals are `kairo_apps::Command` steps. Remove…
    runs apt's dry run (`apt-get -s`, no rights needed), shows exactly which
    packages go and the commands, then runs them as one `sh` script behind a
    single `pkexec` prompt (`-y` and `DEBIAN_FRONTEND=noninteractive`
    added only there) and rescans; the same command can still be copied.
    Flatpak removals run unprivileged (Flatpak asks itself). Home-folder
    files go to the Trash after a confirmation that lists them,
    recoverably. App caches have a Clear Cache button; settings and data go
    one folder at a time with a warning, never in bulk. "Not a leftover" is
    remembered.
  - *Open apps are held back* (`proc.rs`): Trash and Remove refuse while an
    app runs, found by the systemd scope GNOME starts it in
    (`app-<id>-<n>.scope`, `app-flatpak-…`, `snap.<name>.…`), its programs
    or their own folder (not shared bin folders), or a running AppImage's
    `APPIMAGE`.
  - *Reclaim*: snap revisions kept for rollback (`snap remove <name>
    --revision <rev>`) and packages `apt-get -s autoremove` lists (removed
    with `apt-get autoremove --purge`) show as leftovers.
  - Sizes are `st_blocks` with hardlink dedup, no symlinks, one filesystem,
    in parallel; the last scan is cached and shown at once (~5 s warm, ~25 s
    cold on the dev box, dominated by npm's cache).

#### 2. Copy & Paste Feedback
- **Shelved** (November 2026) for Voice Typing. The code stays: the
  `paste-feedback` id still loads from existing config files, but the hub
  hides it (`UtilityId::is_shelved`) and kairod reports its animations off,
  so the extension draws nothing. Unshelving is removing it from
  `is_shelved`.
- **What:** a brief animation when you copy (lift and shrink) and when you
  paste (scale and fade at the insertion point).
- **Why:** copy and paste is among the most repeated actions on a computer
  and has no feedback on any desktop OS; you press the keys and trust it
  worked. With clipboard history ("did I paste item 2 or 3?") the
  uncertainty compounds. A real gap, not decoration.
- **How:** uniquely feasible for Kairo because the Shell extension already
  synthesises the paste keypress (`dev.kairo.Shell1.Paste`) and sees every
  copy, so it knows the exact instant without polling, and draws inside
  Mutter above everything, including fullscreen windows. The insertion point
  comes from AT-SPI2 `GetCharacterExtents` (GTK, Qt, Electron, browsers),
  falling back to the pointer.
- **Risks:** the highest annoyance ceiling here. Hard limit of ~200 ms,
  subtle by default, an intensity setting and per-app disable. An effect seen
  fifty times a day becomes hateful if it is even slightly slow or loud.
- **Status (2026-11-23): incomplete — the animations need more design work
  before this counts as done.** Built (utility id `paste-feedback`). The extension
  draws a 180 ms ghost over the copied text and a 200 ms ring at the
  insertion point; intensity scales opacity only, and nothing plays unless
  there was input in the last 1.5 s or if GNOME animations are off. Pastes
  are AT-SPI `text-changed:insert` events equal to the clipboard text (plus
  Kairo's own pastes). GTK 4.14 reports no AT-SPI extents, so positions fall
  back to the caret rectangle and surrounding text apps send the input
  method (GNOME Shell's `Main.inputMethod`, internal), then the pointer.
  Verified in a headless GNOME Shell with a GTK 4 app. Not yet: per-app
  exclusion in the hub (config `ignore_apps` only); Chrome/Electron pastes
  you make yourself (they only report to screen readers).

#### 3. Draw on Screen
- **What:** a shortcut opens a small floating palette (pen size, color,
  eraser, undo, close) for drawing freehand over the screen.
- **Why:** essential for teaching, demos, screen sharing, bug reports and
  support calls. gromit-mpx is X11-only and dated; on Wayland there is
  effectively nothing.
- **How:** two modes. **Freeze mode** reuses the freeze-frame overlay (capture
  → annotate → copy or save) and works on every desktop with no new
  capability: ship it first. **Live mode** draws over moving content and needs
  a real transparent overlay: `wlr-layer-shell` on KDE and wlroots, a Clutter
  actor in the extension on GNOME. The Linux-specific edge is **stylus
  support**: pressure and tilt via `GtkGestureStylus`, where Wacom hardware
  works well and no existing tool uses it.
- **Risks:** live mode is gated on compositor support. Undo is
  non-negotiable, and keyboard shortcuts matter more than buttons for serious
  users.
- **Status (2026-11-23):** live mode built, freeze mode dropped (a
  screenshot editor already does that). Utility id `draw`,
  <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>. A transparent window per
  monitor over the running screen, and a palette in its own window. Modes:
  drawing, or "use apps" (clicks fall through to the apps below, the drawing
  stays), switched by the palette's first button, M, or the shortcut again.
  On GNOME the windows are registered with the extension as one group
  (`RegisterOverlayGroup`, with each canvas's monitor; `overlay.js`; an
  extension still running from before that only has `RegisterOverlay`, by
  title, until the next login), which keeps invariants for the group's
  lifetime from GNOME's own signals: each canvas covers its monitor's work
  area in the "above" layer on every workspace (checked by actual layer: a
  window auto-maximized when it became "above" stays in the normal layer);
  the palette stays above the canvases whatever GNOME raises (`restacked`);
  click-through makes the canvases' actors unreactive (GTK's input region
  worked headless but not on the user's 125% session); the group is dropped
  when its windows go away. Canvases can't be fullscreen on GNOME (black
  backdrop, no "above" layer). Without the extension: fullscreen canvases
  and GTK's input region. Monitor changes close the overlay. Palette: grip
  (compositor move), labelled Use apps / Draw first, pen / highlighter /
  eraser, one color button (popover: 7 colors, 3 sizes), undo / redo, ⋯
  (copy, save, clear), distinct close last. Copy and save capture
  the live screen with the drawing (palette hidden). Verified in
  `tools/shell-test` over a live window (transparency, stays above a
  focused app, save, copy, close, twice). Not verified: real pointer and
  stylus input and click-through, since a headless shell doesn't deliver
  virtual pointer input to apps. Next: shapes (arrow, rectangle), text, a
  movable palette, the top-bar area.

#### 4. Animated Idle Screen
- **What:** after some minutes idle, an animated screen (bouncing text or
  logo, clock, photos, shader backgrounds). Not a lock screen, not blank.
- **Why:** screensavers are extinct on Linux: GNOME removed its own,
  xscreensaver is X11-only, and Wayland has nothing modern. The space is
  partly empty because the need left with CRTs, so it must be delightful and
  cheap to earn its place.
- **How:** idle detection via `ext-idle-notify-v1`, the XScreenSaver extension
  on X11, or logind `IdleHint`. Display uses the live-overlay capability, one
  surface per monitor. **Layered suppression** is the clever part: honour
  `org.freedesktop.ScreenSaver` inhibitors (browsers, VLC, mpv set them during
  playback), then PipeWire output streams for audio-only playback, then
  fullscreen windows for games.
- **Risks:** power (cap the frame rate, render on the GPU, never wake fans);
  dismissal (instant on any input, and never swallow the first keystroke);
  and it must step aside for the real lock screen, never compete with it.
- **Status (2026-11-24):** built for GNOME, off until turned on. Utility
  id `idle-screen` (background, like Copy & Paste Feedback). Drawn by the
  extension (`idle_screen.js`) as non-reactive St layers on `Main.uiGroup`,
  one per monitor: only the Shell can cover the top bar and fullscreen
  windows. No grab, so the first key or click reaches the app below; any
  input ends it (Mutter's `add_user_active_watch`). It shows after
  kairod's `IdleScreen` property's minutes (default 5) via the core idle
  monitor, unless a window is fullscreen, an app inhibits idle
  (`org.gnome.SessionManager.IsInhibited`) or an MPRIS player is playing
  (`session.js`, shared with Screen Time), rechecked every 30 s while idle.
  The lock screen disables extensions, which ends it; the hub warns when
  the delay isn't below GNOME's own screen-off delay. Power: the only
  animation is the clock moving every minute (4 s ease) and its text
  changing; the glow is a static opaque radial gradient. The hub's
  "Try it" calls `PreviewIdleScreen`. Tested headless
  (`tools/shell-test/idle.js`): appears on both monitors after a minute,
  isn't reactive, one key ends it. Styles (config `style`, hub picker):
  *clock*; *text* (the user's `text` extruded as stacked copies stepping
  back and darkening, swinging ±20° in Clutter's perspective every 7 s);
  *aurora* (three palette-colored radial lights easing to new spots
  over 14–20 s, small clock); *bounce* ("Kairo" gliding wall to wall at
  90 px/s, recoloring at each wall); *photos* (Pictures and its folders,
  up to 300, cross-fading every 20 s with a slow zoom; the clock if none).
  The styles that move continuously (aurora, bounce, photos' zoom, text's
  swing) cost more GPU than the clock's minute steps. Each style was tested
  headless (`KAIRO_IDLE_STYLE=<style> tools/shell-test/run.sh idle …`).

#### 5. Screen Time
- **What:** local statistics of which applications had focus, for how long,
  across days and weeks.
- **Why:** a flagship feature on iOS, Android and macOS with no first-party
  Linux equivalent. ActivityWatch already does this well (open source,
  local-first), so Kairo competes here rather than filling a vacuum. Be sure
  before committing.
- **How:** the extension (or a KWin script) reports focused app id and title
  changes over D-Bus, since Wayland hides them from normal clients. Idle time
  must not count as use, so it pairs with idle detection. Storage is a small
  SQLite time series with configurable retention, written by `kairod`.
- **Differentiators:** no extra daemon (it rides `kairod`), title-level
  privacy controls with per-app exclusion, and it lives in the hub people
  already open.
- **Risks:** privacy above all: window titles leak documents, URLs and
  conversations. Local only, never synced, titles off by default, one-click
  purge, exclusions honoured. Data must stay small, or the tracker becomes
  its own storage problem.
- **Status (2026-11-24):** built, GNOME only, off until turned on. Utility
  id `screen-time`. The extension (`screen_time.js`) sends kairod
  `ScreenTimeFocus(app, idle_secs)`: the focused app's id (`wmclass:X` for
  windows GNOME can't match to an app) on every focus change, "" on idle
  (5 minutes without input, unless `org.gnome.SessionManager` says idle is
  inhibited, as by a video, rechecked each minute), on the lock screen (the
  extension is disabled there) and at logout; it reports again when kairod
  restarts. No titles are sent at all. `kairo_usage::Tracker` turns reports
  into spans: idle time is taken back from the previous app, a clock jump
  (suspend) ends the span where it began, and long spans are written every
  minute except the last 10 minutes, held so a late idle report can still
  remove them; the window asks kairod for that unwritten part
  (`ScreenTimePending`). Storage: seconds per app per 15-minute slot (every
  time zone is a multiple of 15 minutes, so local days are whole slots) in
  `screen-time.db`, pruned to `keep_days` (90). The window shows today or
  the last 7 days with a per-day chart; "Stop tracking" deletes an app's
  history and adds it to `ignore_apps`, which the hub can undo; the hub
  clears everything. Config changes from outside the hub go through the
  open hub (`shell::change_config`) so its copy doesn't overwrite them.

---


#### 6. Voice Typing
- **What:** put the cursor in any text box, press <kbd>Super</kbd>+<kbd>Space</kbd> (taken
  over from GNOME's layout switching, which keeps its Keyboard key)
  and speak; a pill at the bottom of the screen shows the mic level, and
  the words are typed where you were. Stops on a pause, Enter, Done or the
  shortcut again; Esc cancels.
- **How:** `kairo-voice` (worker, one run per dictation) records the
  default microphone with PipeWire's `pw-record` (48 kHz mono float, no
  audio library to build against), removes DC offset, runs RNNoise
  (`nnnoiseless`) for per-10 ms speech probability, which drives the
  end-of-speech detection and trims silence, and downsamples to 16 kHz.
  Moonshine (Tiny or Base, quantized ONNX, MIT) on the ONNX Runtime the OCR
  already ships transcribes: encoder once, greedy decoder with KV cache,
  ≤30 s chunks cut at the quietest point. Or TinyASR (Telegram, INT4,
  Apache 2.0), plain Rust with no ONNX Runtime, in the language chosen in
  the hub. The model loads while you speak.
  Text goes in through the pickers' clipboard + Ctrl+V path.
- **Noise:** fully denoised audio cost Moonshine accuracy on noisy speech
  (0 dB SNR: "fellow Americans" became "fellow nurse"), so the model hears
  30% RNNoise output and 70% raw; detection always uses RNNoise.
- **Models:** downloaded in the hub from Hugging Face at a pinned revision,
  each file SHA-256 checked before it's renamed into place, into
  `~/.local/share/kairo/models/moonshine-<size>` or `…/tinyasr`. None ship in the `.deb`.
- **Limits:** English only with Moonshine; one language at a time
  with TinyASR; text appears after you stop, not
  word by word; the clipboard keeps the dictated text.

#### 8. Closing Window Effect
- **What:** app windows close with an effect: Fire, Dissolve, Pixelate, Old
  TV or Glide, at one of four speeds. Off until turned on; "Try it" in the
  hub opens a sample window and closes it.
- **Reference:** Burn My Windows (GPL, so its code isn't used) showed the
  approach; the shaders and the hook here are Kairo's own.
- **How:** the extension (`closing_effect.js`) wraps
  `Main.wm._shouldAnimateActor`. When `_destroyWindow` asks about a NORMAL
  window, the shell's next `ease` on that actor (its fade-out) is swapped for
  a `Shell.GLSLEffect` that ends with the ease's own `onStopped`, so the
  shell completes the close as usual. Nothing on the actor tells a close from
  a map at that point (`is_destroyed()` is still false), so the caller is
  read from the stack, as Burn My Windows does. Progress comes from the
  monotonic clock: a closing window's frame clock can jump and would end a
  `Clutter.Timeline` at once. Effects are laid out on the window's frame
  rect, not the actor: a GTK window's actor includes its client-side shadow,
  a wide margin on a small window, so an effect over the whole actor started
  off the window; the shadow just fades. The Notch's panel (Kairo's app id,
  title "Kairo Notch") is skipped. One GLSLEffect class per effect, since the
  class caches its pipeline. Settings come from kairod's `ClosingEffect`
  property `(bsu)`: on, effect id, duration (kept to 300–2000 ms).
- **Limits:** dialogs, menus and the overview keep GNOME's animation; nothing
  happens with GNOME's animations off. Tested headless
  (`tools/shell-test/run.sh closing …`): each effect attaches mid-close and
  every close completes.

#### 9. Always On Top, Window Zones, Magic Lamp, Desktop Cube
- **What:** the first two are PowerToys' Always On Top and FancyZones, the
  other two Compiz favourites. Each is a file in the extension
  (`always_on_top.js`, `window_zones.js`, `magic_lamp.js`, `desktop_cube.js`)
  that follows a kairod property of the same name and undoes itself when
  turned off. References (Desktop Cube, Compiz's magic lamp) are GPL; the
  code is Kairo's own.
- **Zones:** layouts are in ten-thousandths of the work area, so one file
  works at any size; `kairo-config/src/zones.rs` has the split, merge and
  divider rules, tested there. The editor is `kairo-ui/src/zone_editor.rs`.
- **Magic lamp:** hooks `_shouldAnimateActor` like the closing effect. A
  canvas over the monitor holds a clone of the window, and the shader works
  backwards from each pixel to the point of the window that lands there.
  `Clutter.DeformEffect` would be the obvious tool, but draws nothing on
  GNOME 46.
- **Cube:** GNOME still does the switching; `MonitorGroup`'s progress setter
  and `WorkspacesView`'s layout are patched to place each workspace with a
  matrix that holds its own perspective, since the stage's is centered on all
  monitors together and would shear each cube.
- **Limits:** zones can't overlap. The cube needs workspaces side by side.
  Tested headless on GNOME 46 (`tools/shell-test/`), at 100% and 200%, with
  two monitors.

#### 10. All-utilities switch (enable/disable everything)
- **What:** one switch on the hub's Home page turns every Kairo utility on or
  off at once. Off stops all of Kairo in a click; on turns everything on and,
  if GNOME still needs to load the extension, offers to log out.
- **Why:** a fresh install leaves the background and global tools off (see
  below), so there has to be a single, obvious way to turn the whole toolkit
  on — and, once on, to quiet it completely without visiting every switch.
- **Defaults:** `UtilityConfig::default_for` enables only the on-demand tools
  (Color Picker, Emoji & Symbols, Text Extractor, Draw, Quick Launcher, Power
  Rename, Volume Booster, App Manager). Clipboard, Voice Typing, the Notch,
  the Idle Screen, the Closing Window Effect and Screen Time start off, so
  nothing background or global runs uninvited. A file that names a utility
  keeps the user's own choice; the defaults only fill gaps.
- **How:** `Config::set_all_enabled` flips every non-shelved utility and
  returns the count; the hub's `win.enable-all` action writes config once,
  saves once (one daemon reload, one shortcut sync) and then moves each
  `win.enable-<id>` switch with `g_simple_action_set_state`, which notifies
  without re-entering the change handler. The switch reads ON only when every
  switchable utility is on. `Config::enabled_count` feeds the "N of M on"
  label.
- **Extension:** `kairod`'s `Enabled` property is true while any utility is
  on. The extension follows it: while false it skips clipboard watching and
  Screen Time reporting, so "off" means the extension does nothing rather
  than kairod discarding what it sends. Turning it back on re-reports the
  focused app.
- **Restart:** after enabling all, the hub reads
  `gnome_extension::state()`; only `NeedsRelogin` prompts, with a **Log out
  now** button that calls `org.gnome.SessionManager.Logout(0)` (GNOME shows
  its own confirmation), else a toast. A non-GNOME session falls back to a
  message.

## 5. Quality & performance budgets

Enforced in CI, not aspirational:

| Metric | Budget |
|---|---|
| `kairod` idle RSS | < 15 MB |
| `kairod` idle CPU | < 0.1% averaged over 10 min |
| Hotkey → overlay visible (warm / cold) | < 100 ms / < 350 ms |
| Picker keystroke → results | < 16 ms |
| UI process RSS while open | < 80 MB |
| OCR | per §3 targets |

**Testing strategy**
- Unit tests per crate; property tests (`proptest`) for rename planning, color
  conversion, layout reconstruction.
- **Integration tests on real headless compositors in CI:** `sway` headless
  (wlroots), `kwin_wayland --virtual`, `mutter --headless --virtual-monitor`,
  `Xvfb`. Each capability backend gets tested against the compositor it targets.
- `cargo-deny` (licenses, advisories), `clippy -D warnings`, fuzzing for parsers
  (config, clipboard MIME payloads).
- `kairo doctor` command: prints detected session, compositor, portal versions,
  and which capabilities/utilities are available — the first thing bug reports
  include.

**Support tiers**
- Tier 1 (tested every PR): GNOME Wayland, KDE Plasma 6 Wayland, X11.
- Tier 2 (tested before release): Hyprland, Sway, COSMIC.
- Tier 3: best effort.

---

## 6. Packaging & distribution

- **Native packages first:** `.deb`, `.rpm`, AUR, Nix flake, plus a static-ish
  tarball. Kairo needs compositor IPC, uinput/virtual-keyboard and a Shell
  extension — all awkward or impossible inside the Flatpak sandbox.
- Flatpak later, with an explicit reduced-capability matrix.
- Installs: binaries, systemd user unit, `.desktop` + autostart, D-Bus service
  file (daemon auto-activates on first `kairo` call), GNOME extension, KWin
  script.
- OCR models fetched on first use with checksum verification, or included in a
  separate `kairo-ocr-models` package for offline installs.

---

## 7. Roadmap

Effort assumes 1–2 full-time developers; scale accordingly.

| Milestone | Scope | Exit criteria |
|---|---|---|
| **M0 Foundations** (~4–5 wk) | Workspace, `kairod`, D-Bus API, CLI, config + hot reload, session/compositor detection, shortcuts (portal / X11 / CLI fallback), tray, hub skeleton, freeze-frame overlay, capture backends, CI with headless compositors, `kairo doctor`. **OCR benchmark dataset + baseline started in parallel.** | `kairo trigger demo` opens an overlay on all Tier-1 desktops; budgets measured in CI |
| **M1 Color Picker** (~2 wk) | Full utility per §3 | Pixel-exact at all tested scales on Tier 1 |
| **M2 Emoji Picker** (~2–3 wk) | Data pipeline, search, auto-paste paths | < 16 ms search; paste works on Tier 1 |
| **M3 Clipboard Manager** (~4 wk) | data-control backend, GNOME extension, storage, privacy features | 7-day dogfood with no lost entries, idle budget held |
| **M4 Text Extractor** (~5–6 wk) | OCR worker, preprocessing, layout, QR | Meets benchmark targets |
| **M5 V1 hardening** (~3 wk) | Packaging, docs, onboarding (permissions explained up front), accessibility pass, public beta | Tier-1 & Tier-2 release checklist green |
| **V2** | Power Rename → Quick Launcher (Screen Ruler dropped) | Ordered by value ÷ platform risk |
| **Originals** | Unified App Manager → Copy & Paste Feedback → Draw on Screen → Animated Idle Screen → Screen Time (§4) | One at a time; each meets its own quality bar before the next starts |

Ordering rationale: Color Picker first because it validates the shared
capture/overlay stack cheaply; Text Extractor last in V1 because it depends on
that same stack *and* needs the most quality work — but its benchmark starts on
day one, since it is the feature most likely to define Kairo's reputation.

---

## 8. Top risks

| Risk | Mitigation |
|---|---|
| GNOME refuses needed protocols; Shell extension API breaks each release | Keep extension minimal and versioned; CI against GNOME's current + previous release; degrade gracefully |
| OCR quality not clearly better than alternatives | Benchmark-first; publish numbers; screen-specific preprocessing is the moat |
| Wayland auto-paste unreliable | Copy-only is always the fallback; auto-paste is opt-in |
| Fractional-scaling off-by-one errors in pickers | Dedicated scale-matrix tests on real compositors |
| Scope creep (PRD's "future" list is long) | PRD principle #2 is the gate: a utility ships only when it meets its quality bar |

---

## 9. Decisions to lock before M0

1. ~~**UI toolkit**~~ — decided: GTK4 + libadwaita (§2).
2. **License:** GPL-3.0 (protects the project, matches most Linux desktop tools)
   vs. MIT/Apache-2.0 (maximally permissive, Rust-ecosystem norm).
3. **Minimum supported versions:** proposed Ubuntu 24.04+ (GNOME 46),
   Plasma 6.1+, Fedora 41+. Note GNOME 46 predates the GlobalShortcuts portal
   (GNOME 48+), so on 24.04 shortcuts go through the `kairo trigger` fallback
   bound in GNOME Settings — the primary dev machine exercises that path daily.
4. **Team & timeline:** solo vs. small team, and target date for public beta.
5. **D-Bus name / app id:** e.g. `dev.kairo.Kairo` (needs a domain you control).
