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
    if [ "$SCENARIO" = notch ]; then
        printf '\n[utilities.notch]\nenabled = true\n' >>"$WORK/config/kairo/config.toml"
    fi
    printf 'user-db:kairotest\n' >"$WORK/dconf-profile"
    # Set before the bus starts: services it activates (kairod) inherit the
    # bus's environment, and must use the test's data, not the user's.
    export DCONF_PROFILE="$WORK/dconf-profile" XDG_DATA_HOME="$WORK/data" \
        XDG_CONFIG_HOME="$WORK/config" KAIRO_TEST_SHOTS="$WORK/shots"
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
gsettings set org.gnome.shell welcome-dialog-last-shown-version '999'
gsettings set org.gnome.desktop.interface enable-animations true
# Two monitors: Draw on Screen must put a canvas on each.
gnome-shell --headless --virtual-monitor 1280x800 --virtual-monitor 1024x768 --wayland --no-x11 \
    --wayland-display kairo-test-0 --sm-disable >"$WORK/shell.log" 2>&1 &
SHELL_PID=$!
for _ in $(seq 1 30); do
    [ -S "$XDG_RUNTIME_DIR/kairo-test-0" ] && grep -q "KAIROTEST waiting" "$WORK/shell.log" && break
    sleep 1
done

# Services the bus starts from here on (kairod, and the kairo-ui it runs)
# must reach this shell.
dbus-update-activation-environment WAYLAND_DISPLAY=kairo-test-0 GDK_BACKEND=wayland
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
    feedback) python3 -u "$HERE/text-app.py" >"$WORK/app.log" 2>&1 & ;;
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
# Services this bus activated would outlive it; stop them.
for pid in $(pgrep -x kairod); do
    tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null \
        | grep -qxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS" && kill "$pid"
done
