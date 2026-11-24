# Kairo

**Powerful utilities. Zero compromise.**

Kairo is a Linux-first productivity toolkit: everyday desktop utilities, each a
shortcut away, with one settings hub. It started as a PowerToys alternative for
Linux and goes further, with utilities built around what Linux in particular
is missing.

Everything runs locally. Nothing is sent anywhere, including OCR.

## Utilities

### Available now

| Utility | Shortcut | What it does |
|---|---|---|
| **Color Picker** | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Freeze the screen, pick any pixel exactly (HiDPI and fractional scaling aware), copy it as HEX, RGB, HSL, OKLCH and more; editor with contrast check and history |
| **Emoji & Symbols** | <kbd>Ctrl</kbd>+<kbd>.</kbd> | Search emoji and Unicode symbols by name or keyword and insert them into the app you were in |
| **Clipboard Manager** | <kbd>Super</kbd>+<kbd>V</kbd> | Searchable history of text, images and copied files; pin, delete, paste back; skips password-manager copies |
| **Text Extractor** | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Drag over any text on screen and copy it, with offline OCR tuned for screen text, keeping code indentation |
| **Draw on Screen** | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> | Draw over the live screen (a meeting, a video) with pen (stylus pressure), highlighter and eraser; press the shortcut again to use your apps while the drawing stays; copy or save |
| **Copy & Paste Feedback** | always on | A brief, subtle animation over what you copy and where you paste, so you know it worked (GNOME) |
| **App Manager** | from the hub | Every app however it was installed (apt, snap, Flatpak, AppImage, `/opt`) with its true size including its data, plus what removed apps left behind; exact removal commands, and the Trash for your own files |

Every shortcut can be changed in the hub, which checks it against GNOME's
shortcuts and your own.

### Coming next: PowerToys favourites

Awake · Power Rename · Screen Ruler · Always on Top · Quick Launcher

### Coming later: Kairo originals

Utilities PowerToys doesn't have, built one at a time (Copy & Paste
Feedback, Draw on Screen and App Manager, above, came first):

1. **Cursor Identifier:** the pointer pulses when focus jumps to another
   screen; hold a key to inspect the color, coordinates and widget under it.
2. **Animated Idle Screen:** a modern screensaver that stays out of the way of
   videos, music, games and the lock screen.
3. **Screen Time:** private, local statistics of which apps you used and for
   how long.

Design notes, feasibility and risks for each are in [docs/PLAN.md](docs/PLAN.md).

## Install

### Ubuntu 24.04 or newer (.deb)

```bash
sudo apt install ./kairo_0.1.0_amd64.deb
```

Then:

1. **Log out and back in**, so GNOME finds Kairo's Shell extension.
2. Open **Kairo** from the app menu once; this registers the shortcuts.
3. In Kairo → **Clipboard Manager**, turn the GNOME extension on.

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
for clipboard history and flash-free capture, and plain CLI commands
(`kairo trigger <utility>`) you can bind anywhere. Today it is developed and
tested on **Ubuntu 24.04 with GNOME 46**; other desktops are on the roadmap.

`kairo doctor` shows what your session supports.

## How it fits together

| Part | Role |
|---|---|
| `kairod` | Small background service (no GUI toolkit, ~3 MB RAM): D-Bus API, clipboard history |
| `kairo-ui` | GTK 4 / libadwaita process for the hub, pickers and overlays; stays warm a few minutes after use, then exits |
| `kairo-ocr` | OCR worker (PP-OCRv5 on ONNX Runtime), started per extraction so its memory is freed afterwards |
| `kairo` | Command line: `kairo trigger`, `kairo doctor` |
| `extensions/gnome-shell` | The GNOME Shell extension: reports copies, pastes, captures without the screenshot flash |

Configuration lives in `~/.config/kairo/config.toml`; history and models in
`~/.local/share/kairo/`.

## Privacy

- OCR, clipboard history and every other feature run entirely on your machine.
- Clipboard history skips copies that password managers mark as secret, and
  apps you list in the ignore list.
- The GNOME extension only answers Kairo itself; other programs can't use it
  to take screenshots or press keys.

## Status

Version 0.1: all four V1 utilities work on GNOME. Not yet done: the OCR accuracy
benchmark, packaging for other distributions, KDE and wlroots backends,
first-run onboarding, and a license decision.
