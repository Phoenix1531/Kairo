#!/bin/bash
# Builds dist/kairo_<version>_amd64.deb from a release build.
#
# Usage: packaging/build-deb.sh [MODELS_DIR]
#
# MODELS_DIR holds the OCR models (det/ and rec-en/, as downloaded from
# PaddlePaddle on Hugging Face); default ~/.local/share/kairo/models. They are
# checked against the hashes below before packaging.
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$PWD
MODELS=${1:-${XDG_DATA_HOME:-$HOME/.local/share}/kairo/models}
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
ARCH=$(dpkg --print-architecture)
STAGE=$ROOT/target/deb/kairo_${VERSION}_${ARCH}
OUT=$ROOT/dist/kairo_${VERSION}_${ARCH}.deb

# PP-OCRv5_mobile_det_onnx and en_PP-OCRv5_mobile_rec_onnx, inference.onnx.
DET_SHA=a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d
REC_SHA=b5f833dfc5d0eb71da397b4efa06ebeee9b431b690a47d6af40d77d8eabc557f
check() {
    [ -f "$1" ] || { echo "missing $1" >&2; exit 1; }
    [ -z "${2:-}" ] || echo "$2  $1" | sha256sum --check --quiet - \
        || { echo "checksum mismatch: $1" >&2; exit 1; }
}
check "$MODELS/det/inference.onnx" "$DET_SHA"
check "$MODELS/rec-en/inference.onnx" "$REC_SHA"
check "$MODELS/det/inference.yml"
check "$MODELS/rec-en/inference.yml"

cargo build --release --workspace --bins --exclude kairo-voice
# Its own run: one build merges features across crates, which would link
# the speech engine (ONNX Runtime) into kairo-ui too.
cargo build --release -p kairo-voice

rm -rf "$STAGE"
install -Dm755 -t "$STAGE/usr/bin" \
    target/release/kairo target/release/kairod target/release/kairo-ui target/release/kairo-ocr \
    target/release/kairo-voice
install -Dm644 packaging/kairod.service "$STAGE/usr/lib/systemd/user/kairod.service"
install -Dm644 packaging/dev.kairo.Daemon.service \
    "$STAGE/usr/share/dbus-1/services/dev.kairo.Daemon.service"
install -Dm644 packaging/dev.kairo.Kairo.desktop \
    "$STAGE/usr/share/applications/dev.kairo.Kairo.desktop"
install -Dm644 crates/kairo-ui/resources/icons/scalable/apps/dev.kairo.Kairo.svg \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/dev.kairo.Kairo.svg"
EXT=extensions/gnome-shell/kairo@kairo.dev
install -Dm644 -t "$STAGE/usr/share/gnome-shell/extensions/kairo@kairo.dev" \
    "$EXT/metadata.json" "$EXT"/*.js
for cat in "$EXT"/cat/*/; do
    install -Dm644 -t "$STAGE/usr/share/gnome-shell/extensions/kairo@kairo.dev/cat/$(basename "$cat")" "$cat"*
done
for model in det rec-en; do
    install -Dm644 -t "$STAGE/usr/share/kairo/models/$model" \
        "$MODELS/$model/inference.onnx" "$MODELS/$model/inference.yml"
done
# Public key of apt.getkairo.tech; postinst points APT at the repo with it.
check packaging/kairo-archive-keyring.gpg
install -Dm644 packaging/kairo-archive-keyring.gpg "$STAGE/usr/share/keyrings/kairo-archive-keyring.gpg"
install -Dm644 /dev/stdin "$STAGE/usr/share/doc/kairo/copyright" <<'COPYRIGHT'
Kairo
Source: https://github.com/Phoenix1531/Kairo
License: GPL-3.0-or-later, see /usr/share/common-licenses/GPL-3

OCR models (/usr/share/kairo/models): PP-OCRv5_mobile_det and
en_PP-OCRv5_mobile_rec by PaddlePaddle, Apache License 2.0,
https://huggingface.co/PaddlePaddle

ONNX Runtime (linked into /usr/bin/kairo-ocr and kairo-voice): Microsoft,
MIT License.

Voice Typing models, downloaded on request into ~/.local/share/kairo/models:
Moonshine Tiny and Base by Useful Sensors, MIT License,
https://huggingface.co/onnx-community; TinyASR by Telegram, Apache License 2.0,
https://huggingface.co/TelegramMessenger/TinyASR. Noise suppression: nnnoiseless, a
port of Xiph's RNNoise, BSD 3-Clause License.
COPYRIGHT

# Library dependencies, from what the binaries actually link.
SHLIB=$(mktemp -d)
mkdir -p "$SHLIB/debian"
printf 'Source: kairo\n\nPackage: kairo\nArchitecture: any\n' > "$SHLIB/debian/control"
DEPENDS=$(cd "$SHLIB" && dpkg-shlibdeps -O "$STAGE"/usr/bin/* 2>/dev/null \
    | sed -n 's/^shlibs:Depends=//p')
rm -rf "$SHLIB"

MAINTAINER="$(git config user.name) <$(git config user.email)>"
SIZE=$(du -sk "$STAGE/usr" | cut -f1)
install -d "$STAGE/DEBIAN"
cat > "$STAGE/DEBIAN/control" <<CONTROL
Package: kairo
Version: $VERSION
Architecture: $ARCH
Maintainer: $MAINTAINER
Installed-Size: $SIZE
Depends: $DEPENDS
Recommends: gnome-shell (>= 46), xdg-desktop-portal-gnome | xdg-desktop-portal-backend, pipewire-bin
Section: utils
Priority: optional
Homepage: https://github.com/Phoenix1531/Kairo
Description: The Linux power toolkit
 A lightweight, powerful companion that helps you do more on Linux:
 a color picker, emoji picker, clipboard history, screen text extraction,
 offline voice typing, quick launcher, bulk rename, screen time, drawing on
 screen and the Kairo Notch, each a shortcut away, with one settings hub.
 .
 On GNOME, clipboard history, pasting and flash-free capture use the
 bundled Kairo Shell extension; log out and back in after installing.
 .
 Installing adds the Kairo APT repository, so updates arrive through
 Software Updater.
CONTROL
install -m755 packaging/postinst packaging/postrm "$STAGE/DEBIAN/"

mkdir -p "$ROOT/dist"
# xz rather than Ubuntu's default zstd, so Debian's dpkg can read it too.
dpkg-deb --root-owner-group -Zxz --build "$STAGE" "$OUT" >/dev/null
echo "$OUT"
