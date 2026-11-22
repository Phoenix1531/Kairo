# Kairo — Architecture & Delivery Plan

Companion to `Kairo Product Requirements.md`. This document turns the PRD into an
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

Consequences that shape everything below:

- **We ship a small GNOME Shell extension and a KWin script.** They are
  unavoidable for clipboard history and window control on GNOME, which is the
  largest Wayland user base. Keep them tiny: they forward events/commands over
  D-Bus to the Rust daemon and contain no logic.
- **"Freeze-frame" overlays.** Text Extractor, Color Picker and Screen Ruler all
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
    awake/  power-rename/  screen-ruler/  always-on-top/  launcher/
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
| Awake | logind `Inhibit` (idle/sleep), timed/indefinite/while-process-runs, tray toggle | Trivial — candidate to pull into V1 as a bonus |
| Power Rename | Standalone GTK window + `kairo rename` CLI; regex, case, numbering, date/EXIF tokens; live preview; collision & cycle detection (a→b, b→a via temp names); undo journal; Nautilus/Dolphin/Thunar integrations | Medium, no platform risk |
| Screen Ruler | Reuses freeze-frame overlay; edge detection with tolerance (bounds, spacing, H/V measure); physical vs logical px toggle | Medium |
| Always on Top | X11 EWMH; KWin script; GNOME extension; Sway/Hyprland IPC. Per-backend, honest "unsupported" elsewhere | Medium, high fragmentation |
| Quick Launcher | `.desktop` index, file search (own inotify index or plocate), calculator, unit conversion, shell commands, plugin API | Large — its own mini-product |

---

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
| **V2** | Awake → Power Rename → Screen Ruler → Always on Top → Quick Launcher | Ordered by value ÷ platform risk |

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
| Fractional-scaling off-by-one errors in pickers/ruler | Dedicated scale-matrix tests on real compositors |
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
