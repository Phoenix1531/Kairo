#!/bin/bash
# Adds a .deb to the APT repository at apt.getkairo.tech (a Cloudflare R2
# bucket), re-signs the index and uploads it.
#
# Usage: tools/apt-repo.sh <kairo_X_amd64.deb> [REPO_DIR]
#
# Environment: R2_BUCKET, R2_ENDPOINT (https://<account>.r2.cloudflarestorage.com),
# AWS_ACCESS_KEY_ID / AWS_SECRET_ACCESS_KEY (an R2 API token), and the
# signing key imported into gpg. Without R2_BUCKET it only builds REPO_DIR
# (default target/apt-repo), for testing.
set -euo pipefail

DEB=$(realpath "$1")
REPO=$(realpath -m "${2:-target/apt-repo}")
KEEP=3 # versions kept in the pool, so users can downgrade
s3() { aws s3 --endpoint-url "$R2_ENDPOINT" "$@"; }

mkdir -p "$REPO/pool/main/k/kairo"
[ -z "${R2_BUCKET:-}" ] || s3 sync "s3://$R2_BUCKET/pool" "$REPO/pool"
# A version is published once: a rebuilt .deb under the same version has a
# new checksum, and clients holding the old index would reject it.
[ ! -e "$REPO/pool/main/k/kairo/$(basename "$DEB")" ] \
    || { echo "$(basename "$DEB") is already published; bump the version" >&2; exit 1; }
cp "$DEB" "$REPO/pool/main/k/kairo/"
# Newest first; drop the rest.
ls "$REPO"/pool/main/k/kairo/*.deb | sort -V -r | tail -n +$((KEEP + 1)) | xargs -r rm

cd "$REPO"
BIN=dists/stable/main/binary-amd64
mkdir -p "$BIN"
apt-ftparchive packages pool > "$BIN/Packages"
gzip -9kf "$BIN/Packages"
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Kairo \
    -o APT::FTPArchive::Release::Label=Kairo \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release dists/stable > dists/stable/Release.new
mv dists/stable/Release.new dists/stable/Release
gpg --batch --yes --clearsign -o dists/stable/InRelease dists/stable/Release
gpg --batch --yes --armor --detach-sign -o dists/stable/Release.gpg dists/stable/Release

if [ -n "${R2_BUCKET:-}" ]; then
    # New packages, then the index, then pruning: a client never sees an
    # index naming a .deb that isn't there.
    s3 sync pool "s3://$R2_BUCKET/pool"
    s3 sync dists "s3://$R2_BUCKET/dists" --cache-control "max-age=60"
    s3 sync pool "s3://$R2_BUCKET/pool" --delete
fi
echo "$REPO"
