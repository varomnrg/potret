#!/bin/sh
# Install or update potret in /Applications from the latest GitHub release.
#   curl -fsSL https://github.com/varomnrg/potret/releases/latest/download/install.sh | sh
# Pin a version with: ... | POTRET_VERSION=v0.1.0 sh
set -eu

repo="varomnrg/potret"
version="${POTRET_VERSION:-}"
if [ -z "$version" ]; then
  version="$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest")"
  version="${version##*/}"
fi
case "$version" in v[0-9]*) ;; *) echo "potret: could not find the latest version" >&2; exit 1 ;; esac

[ "$(uname -s)" = "Darwin" ] || { echo "potret runs on macOS only" >&2; exit 1; }

zip="potret-$version-macos-universal.zip"
base="https://github.com/$repo/releases/download/$version"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Keep ${braces} on variables next to non-ASCII text: macOS's bash 3.2 reads UTF-8 bytes as part of
# a bare $name, which fails under set -u.
echo "Downloading potret ${version}..."
curl -fsSL -o "$tmp/$zip" "$base/$zip"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"
(cd "$tmp" && grep " $zip\$" SHA256SUMS | shasum -a 256 -c -) >/dev/null \
  || { echo "potret: checksum mismatch, nothing installed" >&2; exit 1; }

ditto -x -k "$tmp/$zip" "$tmp/out"
pkill -x potret 2>/dev/null || true
sleep 1
rm -rf /Applications/potret.app
ditto "$tmp/out/potret.app" /Applications/potret.app
# curl does not set the quarantine flag; clear it anyway in case a proxy or tool added it.
xattr -dr com.apple.quarantine /Applications/potret.app 2>/dev/null || true

open /Applications/potret.app
echo "potret ${version} installed. Press ⌘⇧2 to capture an area."
echo "First run: paste your gambar token in Settings, then allow Screen Recording when macOS asks"
echo "(System Settings → Privacy & Security → Screen & System Audio Recording)."
