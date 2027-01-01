# Kairo

**The Linux power toolkit.**

<a href="https://getkairo.tech/demo.mp4"><img src="website/public/demo.webp" alt="Watch the Kairo demo (2:27)" width="100%"></a>

<sub>Click to watch, with sound. Sample data, waiting times cut.</sub>

A lightweight, powerful companion that helps you do more on Linux. 

Kairo is a Linux-first productivity toolkit: everyday desktop utilities, each a
shortcut away, with one settings hub. It started as a PowerToys alternative for
Linux and goes further, with utilities built around what Linux in particular
is missing.

Everything runs locally, OCR included. Nothing leaves your computer unless
you ask for it, as with the Notch's speed test.

## Utilities

### Available now

| Utility                     | Shortcut                                            | What it does                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Color Picker**      | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>      | Freeze the screen, pick any pixel exactly (HiDPI and fractional scaling aware), copy it as HEX, RGB, HSL, OKLCH and more; editor with contrast check and history                                                                                                                                                                                                                |
| **Emoji & Symbols**   | <kbd>Ctrl</kbd>+<kbd>.</kbd>                        | Search emoji and Unicode symbols by name or keyword and insert them into the app you were in                                                                                                                                                                                                                                                                                    |
| **Clipboard Manager** | <kbd>Super</kbd>+<kbd>V</kbd>                       | Searchable history of text, images and copied files; pin, delete, paste back; skips password-manager copies                                                                                                                                                                                                                                                                     |
| **Text Extractor**    | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd>      | Drag over any text on screen and copy it, with offline OCR tuned for screen text, keeping code indentation                                                                                                                                                                                                                                                                      |
| **Draw on Screen**    | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>      | Draw over the live screen (a meeting, a video) with pen (stylus pressure), highlighter and eraser; press the shortcut again to use your apps while the drawing stays; copy or save                                                                                                                                                                                              |
| **Always On Top**     | <kbd>Super</kbd>+<kbd>Ctrl</kbd>+<kbd>T</kbd>       | Pin the window you're using above all others, and press again to unpin it; a colored border marks pinned windows, in the color and thickness you choose. A maximized window goes on top once it's restored (GNOME) |
| **Voice Typing**      | <kbd>Super</kbd>+<kbd>Space</kbd>                   | Click into any text box, press the shortcut and speak: your words are typed there. Speech recognition (Moonshine, or Telegram's TinyASR in over 70 languages) runs on this computer, with background-noise filtering; it stops by itself when you pause. Download a model once in Kairo → Voice Typing (32 to 67 MB)                                                                                                       |
| **Screen Time**       | from the hub (off until you turn it on)             | Which apps you used today and over the last 7 days. Only app ids, never window titles; idle time isn't counted; stays on this computer, with per-app opt-out and one-click clear (GNOME)                                                                                                                                                                                        |
| **Idle Screen**       | after a few idle minutes (off until you turn it on) | A calm animated screen when you step away, in five styles: drifting clock, your text in 3D, aurora lights, bouncing logo, or your photos; never over videos, music or fullscreen games; any input ends it and the first key still reaches your app (GNOME)                                                                                                                      |
| **Closing Window Effect** | as windows close (off until you turn it on)     | App windows close with style: they burn away, dissolve with a glowing edge, break into pixels, switch off like an old TV or glide back and fade; pick the effect and its speed in the hub and try it there. Dialogs, menus and the Activities overview keep GNOME's own animation (GNOME)                                                                                        |
| **Window Zones**      | <kbd>Shift</kbd>+drag, or <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> for the editor (off until you turn it on) | Divide each monitor into zones and drop windows into them: hold <kbd>Shift</kbd> while dragging and the zones light up; drop on the line between two to fill both. <kbd>Super</kbd>+<kbd>Ctrl</kbd>+arrows move the window from zone to zone. Columns, rows, a grid, a wide middle, or your own layout from the editor, per monitor (GNOME) |
| **Desktop Cube**      | as you switch workspaces (off until you turn it on) | Your workspaces become the sides of a cube that turns as you switch, by shortcut, by touchpad or by dragging the top bar; the Activities overview folds them around one too. Needs workspaces side by side, GNOME's default (GNOME) |
| **Magic Lamp Effect** | as you minimize (off until you turn it on)          | A minimized window pours into its dock icon like a genie into a lamp, and back out when you restore it, at the speed you choose (GNOME) |
| **Kairo Cats**        | always around (off until you turn it on)            | A desktop companion with a personality: pick **Madhav** (the wise one, black fur, peacock feather), **Chiku** (the chaos machine), **Professor Whiskers** (the lazy intellectual) or **Mochi** (the drama queen). Each has its own moods, animations and lines; walks on window tops and the dock; reacts to petting (double-click), dragging, typing (inferred from activity, never reading keys), you coming back, low battery, charging, a busy or hot computer and losing the internet; follows the pointer with its eyes; greets you once a day (GNOME) |
| **Quick Launcher**    | <kbd>Super</kbd>+<kbd>R</kbd>                       | One box for apps, files and folders in your home folder, sums (`12*4`), commands (`> htop` runs in a terminal) and a web search                                                                                                                                                                                                                                             |
| **Power Rename**      | from the hub, or Files → right-click → Scripts    | Rename many files at once: search and replace (or regex), case changes, numbering and dates, with a live preview that flags clashes; never overwrites a file, and the last batch can be undone                                                                                                                                                                                  |
| **Kairo Notch**       | click the clock (off until you turn it on)          | The top bar's clock becomes a notch that opens a panel of six small tools: notes with checklists, a Pomodoro timer that counts down in the notch, a music player (controls any app's music, and plays a folder of your own with shuffle and repeat), live CPU, memory, disk, network and battery, an internet speed test, and an image and PDF converter and compressor (GNOME) |
| **Volume Booster**    | from the hub                                        | Turn the speakers or headphones up past 100% (to 200%) when full volume isn't loud enough; amplified in software by PipeWire, with GNOME's own volume allowed past 100% to match                                                                                                                                                                                                |
| **App Manager**       | from the hub                                        | Every app however it was installed (apt, snap, Flatpak, AppImage, `/opt`) with its true size including its data, plus what removed apps left behind; exact removal commands, and the Trash for your own files                                                                                                                                                                 |

Every shortcut can be changed in the hub, which checks it against GNOME's
shortcuts and your own.

Voice Typing, Draw on Screen, the Kairo Notch, Kairo Cats, App Manager, Screen
Time, the Idle Screen, the Desktop Cube, and the Closing Window and Magic Lamp
effects go beyond PowerToys. Design notes, feasibility and risks are in
[docs/PLAN.md](docs/PLAN.md).

## Install

### Ubuntu 24.04 or newer (.deb)

```bash
sudo apt install ./kairo_0.1.0_amd64.deb
```

Then:

1. **Log out and back in**, so GNOME finds Kairo's Shell extension.
2. Open **Kairo** from the app menu once; this registers the shortcuts.

A fresh install starts with only the tools you summon and dismiss (the
pickers, the launcher, Text Extractor, Draw, Always On Top, Power Rename, the
Volume Booster and the App Manager). Everything that reaches past its own
window (Clipboard history, Voice Typing, the Notch, Kairo Cats, Window Zones,
the Desktop Cube, the Idle Screen, the Closing Window and Magic Lamp effects,
Screen Time) is off until you ask for it.

- The **All utilities** switch on the hub's Home page turns everything on at
  once; if GNOME hasn't loaded the extension yet, Kairo offers to log you out
  so it can. Switch it off again to stop all of Kairo in one click — shortcuts
  unregister, clipboard history and Screen Time stop, and the extension goes
  quiet.
- Turn on individual tools in Kairo → **Utilities**.
- For **Voice Typing**, download a voice model in Kairo → Voice Typing.

After an update that changes the extension, log out and back in again.

### Build from source

Requirements: Rust (stable, 2024 edition), GTK 4.14+, libadwaita 1.5+.

```bash
sudo apt install libgtk-4-dev libadwaita-1-dev
cargo build --release
```

The OCR models aren't in the repository. Put PaddlePaddle's
[`PP-OCRv5_mobile_det_onnx`](https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_det_onnx)
and [`en_PP-OCRv5_mobile_rec_onnx`](https://huggingface.co/PaddlePaddle/en_PP-OCRv5_mobile_rec_onnx)
(`inference.onnx` and `inference.yml` from each) in
`~/.local/share/kairo/models/det/` and `~/.local/share/kairo/models/rec-en/`.

To build the package yourself:

```bash
packaging/build-deb.sh
```

## Desktop support

Kairo targets GNOME, KDE Plasma and wlroots compositors on Wayland, plus X11.
Wayland deliberately keeps apps from watching the clipboard, reading the
screen or typing into other apps, so Kairo provides each capability the way
each desktop allows: portals where they exist, a small GNOME Shell extension
for clipboard history, flash-free capture and window effects, and plain CLI commands
(`kairo trigger <utility>`) you can bind anywhere. Today it is developed and
tested on **Ubuntu 24.04 with GNOME 46**; other desktops are on the roadmap.

`kairo doctor` shows what your session supports.

## How it fits together

| Part                       | Role                                                                                                                                                                                                |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `kairod`                 | Small background service (no GUI toolkit, ~8 MB RAM): D-Bus API, clipboard history. Its `Enabled` property is true while any utility is on, so the extension can go fully quiet when Kairo is switched all off |
| `kairo-ui`               | GTK 4 / libadwaita process for the hub, pickers and overlays; stays warm a few minutes after use, then exits                                                                                        |
| `kairo-ocr`              | OCR worker (PP-OCRv5 on ONNX Runtime), started per extraction so its memory is freed afterwards                                                                                                     |
| `kairo`                  | Command line: `kairo trigger`, `kairo doctor`                                                                                                                                                   |
| `extensions/gnome-shell` | The GNOME Shell extension: reports copies and pastes, captures without the screenshot flash, draws the Notch in place of the clock, pins windows and snaps them into zones, draws the window and workspace effects, and places Kairo's windows (Wayland apps can't place their own) |

Configuration lives in `~/.config/kairo/config.toml`; history, notes and models
in `~/.local/share/kairo/`.

## Releasing

The version lives in exactly one place: `[workspace.package] version` in
`Cargo.toml`. Everything else reads it from there.

1. Bump `version` in `Cargo.toml`.
2. Tag the commit (`git tag v0.1.5`) and push the tag.

Pushing the tag runs `.github/workflows/release.yml`, which builds the `.deb`,
publishes it to the APT repository at apt.getkairo.tech and attaches it to a
GitHub Release. The workflow refuses a tag that doesn't match `Cargo.toml`, so
a mistyped tag fails immediately rather than shipping a mismatched build.

The website takes its version from `Cargo.toml` too: `tools/gen_version.mjs`
writes `website/content/version.ts` before every build, and the file is
gitignored. There is no second copy to forget.

## Privacy

- OCR, voice typing, clipboard history, notes and every other feature run
  entirely on your machine; what you say is never recorded to disk or sent
  anywhere. Two things use the internet, only when you ask: the Notch's speed
  test (Cloudflare's speed-test servers, test data only) and downloading a
  voice model (from Hugging Face, checked against a pinned checksum).
- Clipboard history skips copies that password managers mark as secret, and
  apps you list in the ignore list.
- The GNOME extension only answers Kairo itself; other programs can't use it
  to take screenshots or press keys.

## Status

Version 0.1: every utility above works on GNOME. Not yet done: the OCR accuracy
benchmark, packaging for other distributions, KDE and wlroots backends,
first-run onboarding, and a license decision.
