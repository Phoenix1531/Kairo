#!/bin/bash
# Runs Kairo's GNOME Shell extension in a headless GNOME Shell with a test
# driver, without touching the user's session.
#
# Usage: tools/shell-test/run.sh <scenario> <workdir>
#
# <scenario> names tools/shell-test/<scenario>.js, a small extension that
# drives the test (virtual keyboard and pointer) and writes screenshots to
# <workdir>/shots. Everything is isolated: a private D-Bus session, a
# separate dconf database ("kairotest"), and XDG_DATA_HOME / XDG_CONFIG_HOME
# under <workdir> for everything in the session, kairod included, so the
# user's settings, clipboard history and Pictures stay untouched; kairod is
# stopped at the end. Logs: <workdir>/shell.log and <workdir>/app.log.
set -euo pipefail

SCENARIO=$1
WORK=$(realpath -m "$2")
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
HERE="$ROOT/tools/shell-test"

if [ -z "${KAIRO_SHELL_TEST_INNER:-}" ]; then
    [ -f "$HERE/$SCENARIO.js" ] || { echo "no scenario $SCENARIO" >&2; exit 2; }
    rm -rf "$WORK"
    EXT="$WORK/data/gnome-shell/extensions"
    mkdir -p "$EXT/kairo-test@kairo.dev" "$WORK/data/dbus-1/services" \
        "$WORK/config/kairo" "$WORK/shots" "$WORK/saved"
    ln -s "$ROOT/extensions/gnome-shell/kairo@kairo.dev" "$EXT/kairo@kairo.dev"
    cp "$HERE/$SCENARIO.js" "$EXT/kairo-test@kairo.dev/extension.js"
    printf '{"uuid": "kairo-test@kairo.dev", "name": "Kairo test driver", "description": "Drives a Kairo test scenario", "shell-version": ["46", "47", "48"]}\n' \
        >"$EXT/kairo-test@kairo.dev/metadata.json"
    printf '[D-BUS Service]\nName=dev.kairo.Daemon\nExec=%s/target/debug/kairod\n' "$ROOT" \
        >"$WORK/data/dbus-1/services/dev.kairo.Daemon.service"
    printf '[draw]\nsave_dir = "%s/saved"\n\n[utilities.screen-time]\nenabled = true\n' "$WORK" \
        >"$WORK/config/kairo/config.toml"
    if [ "$SCENARIO" = idle ]; then
        # KAIRO_IDLE_STYLE picks the style; photos come from a test folder.
        printf '\n[utilities.idle-screen]\nenabled = true\n\n[idle-screen]\nminutes = 1\nstyle = "%s"\ntext = "Be right back"\nphotos_dir = "%s/pictures"\n' \
            "${KAIRO_IDLE_STYLE:-clock}" "$WORK" >>"$WORK/config/kairo/config.toml"
        mkdir -p "$WORK/pictures"
        convert -size 640x400 gradient:'#5B9DF5'-'#F0506E' "$WORK/pictures/test.png" 2>/dev/null || true
    fi
    # KAIRO_TEST_SEED: a folder copied into Kairo's data folder (sample notes).
    [ -n "${KAIRO_TEST_SEED:-}" ] && mkdir -p "$WORK/data/kairo" && cp -r "$KAIRO_TEST_SEED"/. "$WORK/data/kairo/"
    # KAIRO_TEST_CONFIG: extra config.toml lines, e.g. to turn a utility on.
    [ -n "${KAIRO_TEST_CONFIG:-}" ] && printf '\n%b\n' "$KAIRO_TEST_CONFIG" >>"$WORK/config/kairo/config.toml"
    if [ "$SCENARIO" = notch ]; then
        printf '\n[utilities.notch]\nenabled = true\n' >>"$WORK/config/kairo/config.toml"
    fi
    if [ "$SCENARIO" = cat ]; then
        printf '\n[utilities.cat]\nenabled = true\n\n[cat]\ncharacter = "%s"\n' \
            "${KAIRO_CAT_CHARACTER:-madhav}" >>"$WORK/config/kairo/config.toml"
    fi
    if [ "$SCENARIO" = closing ]; then
        printf '\n[utilities.closing-effect]\nenabled = true\n\n[closing-effect]\neffect = "fire"\nduration_ms = 1200\n' \
            >>"$WORK/config/kairo/config.toml"
    fi
    if [ "$SCENARIO" = window-zones ]; then
        # The first monitor keeps the default layout, the second has its own.
        printf '\n[utilities.window-zones]\nenabled = true\n\n[window-zones.monitors.Meta-1]\nkind = "custom"\ncustom = [[0, 0, 10000, 3000], [0, 3000, 4000, 7000], [4000, 3000, 6000, 7000]]\n' \
            >>"$WORK/config/kairo/config.toml"
    fi
    if [ "$SCENARIO" = magic-lamp ]; then
        printf '\n[utilities.magic-lamp]\nenabled = true\n\n[magic-lamp]\nduration_ms = 1200\n' >>"$WORK/config/kairo/config.toml"
    fi
    if [ "$SCENARIO" = desktop-cube ]; then
        printf '\n[utilities.desktop-cube]\nenabled = true\n\n[desktop-cube]\nduration_ms = 1200\n' >>"$WORK/config/kairo/config.toml"
    fi
    if [ "$SCENARIO" = voice ]; then
        # KAIRO_VOICE_WAV (a spoken 16-bit WAV) stands in for the microphone;
        # the user's downloaded Base model is borrowed, read-only.
        : "${KAIRO_VOICE_WAV:?set KAIRO_VOICE_WAV to a spoken WAV file}"
        MODEL="${XDG_DATA_HOME:-$HOME/.local/share}/kairo/models/moonshine-base"
        [ -f "$MODEL/encoder.onnx" ] || { echo "no voice model in $MODEL" >&2; exit 2; }
        mkdir -p "$WORK/data/kairo/models"
        ln -s "$MODEL" "$WORK/data/kairo/models/moonshine-base"
        export KAIRO_VOICE_FILE=$(realpath "$KAIRO_VOICE_WAV")
    fi
    printf 'user-db:kairotest\n' >"$WORK/dconf-profile"
    # Set before the bus starts: services it activates (kairod) inherit the
    # bus's environment, and must use the test's data, not the user's.
    export DCONF_PROFILE="$WORK/dconf-profile" XDG_DATA_HOME="$WORK/data" \
        XDG_CONFIG_HOME="$WORK/config" KAIRO_TEST_SHOTS="$WORK/shots" KAIRO_TEST_UI="$ROOT/target/debug/kairo-ui"
    # The session's services inherit its output; send it to a file so this
    # returns as soon as the test ends rather than when the last one exits.
    KAIRO_SHELL_TEST_INNER=1 timeout 240 dbus-run-session -- "$0" "$SCENARIO" "$WORK" \
        >"$WORK/session.log" 2>&1 || true
    grep "KAIROTEST" "$WORK/shell.log" || echo "no test output; see $WORK/shell.log" >&2
    exit 0
fi

# Inside the private session.
# gnome-shell reads dconf for its settings; XDG_CONFIG_HOME only matters for
# Kairo, so the shell gets the user's own config dir for everything else.
gsettings set org.gnome.shell enabled-extensions "['kairo@kairo.dev', 'kairo-test@kairo.dev']"
gsettings set org.gnome.shell disable-user-extensions false
# No desktop icons: screenshots would show the user's ~/Desktop.
gsettings set org.gnome.shell disabled-extensions "['ding@rastersoft.com']"
gsettings set org.gnome.shell welcome-dialog-last-shown-version '999'
# A plain black desktop: screenshots and videos for the website show Kairo,
# not the distribution's wallpaper.
gsettings set org.gnome.desktop.background picture-options 'none'
gsettings set org.gnome.desktop.background color-shading-type 'solid'
gsettings set org.gnome.desktop.background primary-color '#000000'
gsettings set org.gnome.desktop.interface enable-animations true
# KAIRO_TEST_SCALE: the display scale, 1 (100%) or 2 (200%); the monitors get
# as many more pixels, so the layout stays the same.
SCALE=${KAIRO_TEST_SCALE:-1}
gsettings set org.gnome.desktop.interface scaling-factor "$SCALE"
# Two monitors: Draw on Screen must put a canvas on each.
gnome-shell --headless --virtual-monitor $((1280 * SCALE))x$((800 * SCALE)) \
    --virtual-monitor $((1024 * SCALE))x$((768 * SCALE)) --wayland --no-x11 \
    --wayland-display kairo-test-0 --sm-disable >"$WORK/shell.log" 2>&1 &
SHELL_PID=$!
for _ in $(seq 1 30); do
    [ -S "$XDG_RUNTIME_DIR/kairo-test-0" ] && grep -q "KAIROTEST waiting" "$WORK/shell.log" && break
    sleep 1
done

# Services the bus starts from here on (kairod, and the kairo-ui it runs)
# must reach this shell.
dbus-update-activation-environment WAYLAND_DISPLAY=kairo-test-0 GDK_BACKEND=wayland
[ -n "${KAIRO_VOICE_FILE:-}" ] && dbus-update-activation-environment KAIRO_VOICE_FILE="$KAIRO_VOICE_FILE"
[ -n "${GSK_RENDERER:-}" ] && dbus-update-activation-environment GSK_RENDERER="$GSK_RENDERER"
# A kairod the extension already started has neither; the next call
# starts a fresh one.
for pid in $(pgrep -x kairod); do
    tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null \
        | grep -qxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS" && kill "$pid"
done

# The app the scenario works with. (GTK apps take ~25 s to start on a
# fresh bus while a portal lookup times out; the drivers wait for them.)
export WAYLAND_DISPLAY=kairo-test-0 GDK_BACKEND=wayland
case "$SCENARIO" in
    # KAIRO_SHOT_CMD: any command, run with this session's environment.
    shot) bash -c "$KAIRO_SHOT_CMD" >"$WORK/app.log" 2>&1 & ;;
    # notch: another window to click, so focus really leaves the panel.
    # KAIRO_VOICE_APP=chrome: dictate into a browser's text box instead;
    # the page puts what it holds in its title for the driver to read.
    voice) if [ "${KAIRO_VOICE_APP:-}" = chrome ]; then
            google-chrome --user-data-dir="$WORK/chrome" --no-first-run --no-default-browser-check \
                --password-store=basic --ozone-platform=wayland \
                --app="data:text/html,<title>Voice test</title><textarea autofocus style='width:90%;height:200px' oninput=\"document.title='TYPED:'+this.value\"></textarea>" \
                >"$WORK/app.log" 2>&1 &
            # A GTK app takes the fresh bus's slow portal lookup first, as
            # in a real session, instead of Kairo's popup.
            python3 -u "$HERE/text-app.py" >"$WORK/text-app.log" 2>&1 &
        else
            python3 -u "$HERE/text-app.py" >"$WORK/app.log" 2>&1 &
        fi ;;
    # notch: another window to click, so focus really leaves the panel.
    feedback | notch | cat | cat-video) python3 -u "$HERE/text-app.py" >"$WORK/app.log" 2>&1 & ;;
    closing)
        python3 -u "$HERE/closing-app.py" >"$WORK/app.log" 2>&1 &
        python3 -u "$HERE/closing-app.py" notch >"$WORK/notch-app.log" 2>&1 & ;;
    window-zones)
        python3 -u "$HERE/closing-app.py" >"$WORK/app.log" 2>&1 &
        python3 -u "$HERE/text-app.py" >"$WORK/text-app.log" 2>&1 & ;;
    always-on-top | magic-lamp | desktop-cube) python3 -u "$HERE/closing-app.py" >"$WORK/app.log" 2>&1 & ;;
    shortcut)
        KAIRO_NON_UNIQUE=1 KAIRO_HUB_PAGE=edit:clipboard \
            "$ROOT/target/debug/kairo-ui" >"$WORK/app.log" 2>&1 & ;;
    launcher)
        KAIRO_NON_UNIQUE=1 KAIRO_LAUNCHER_QUERY=te \
            "$ROOT/target/debug/kairo-ui" --utility quick-launcher >"$WORK/app.log" 2>&1 & ;;
    draw)
        python3 -u "$HERE/live-app.py" >"$WORK/live-app.log" 2>&1 &
        GSK_RENDERER="${GSK_RENDERER:-}" KAIRO_NON_UNIQUE=1 KAIRO_DRAW_DEMO=1 \
            "$ROOT/target/debug/kairo-ui" --utility draw >"$WORK/app.log" 2>&1 & ;;
esac

for _ in $(seq 1 180); do
    grep -q "KAIROTEST done\|KAIROTEST error" "$WORK/shell.log" && break
    sleep 1
done
kill "$SHELL_PID" 2>/dev/null || true
sleep 1
kill -9 "$SHELL_PID" 2>/dev/null || true
# What ended up in the text app, for scenarios that type into it. (After
# the shell is gone: it doesn't append, so it would write over this.)
if [ "$SCENARIO" = voice ]; then
    echo "KAIROTEST check typed=$(grep '^TEXT ' "$WORK/app.log" | tail -1 | cut -c6-)" >>"$WORK/shell.log"
fi
# Services this bus activated would outlive it; stop them.
for pid in $(pgrep -x kairod); do
    tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null \
        | grep -qxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS" && kill "$pid"
done
