#!/usr/bin/env bash
# Builds the release binary, static musl binary, .deb and .rpm into dist/.
#
# Environment:
#   MUSL_BIN       optional path to an already-built x86_64-unknown-linux-musl binary
#   (the musl build needs a musl-capable C compiler, e.g. musl-tools or CC_x86_64_unknown_linux_musl)
#   CARGO_TARGET_DIR  honoured for the GNU release build (default: <repo>/target)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
DIST="$ROOT/dist"
BUILD="$ROOT/packaging/build"
DESKTOP="$ROOT/packaging/linux/obsidian-music-tui.desktop"
MANPAGE="$ROOT/packaging/linux/obsidian-music-tui.1"
SPEC="$ROOT/packaging/rpm/obsidian-music-tui.spec"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

echo "==> Packaging obsidian-music-tui $VERSION"
mkdir -p "$DIST"
rm -rf "$BUILD"
mkdir -p "$BUILD"

echo "==> Building full release workspace (cargo build --release)"
cargo build --release

BIN="$TARGET_DIR/release/obsidian-music-tui"
if [ ! -f "$BIN" ]; then
  echo "error: release binary not found at $BIN" >&2
  exit 1
fi

echo "==> Producing static musl binary"
if [ -n "${MUSL_BIN:-}" ] && [ -f "${MUSL_BIN}" ]; then
  STATIC_BIN="$MUSL_BIN"
else
  cargo build --release --target x86_64-unknown-linux-musl -p obsidian-cli
  STATIC_BIN="$TARGET_DIR/x86_64-unknown-linux-musl/release/obsidian-music-tui"
fi
if [ ! -f "$STATIC_BIN" ]; then
  echo "error: static musl binary not found at $STATIC_BIN" >&2
  exit 1
fi
STATIC_OUT="$DIST/obsidian-music-tui-${VERSION}-linux-x86_64-musl"
cp "$STATIC_BIN" "$STATIC_OUT"
strip "$STATIC_OUT" 2>/dev/null || true
chmod 0755 "$STATIC_OUT"
GNU_OUT="$DIST/obsidian-music-tui-${VERSION}-linux-x86_64"
cp "$BIN" "$GNU_OUT"
strip "$GNU_OUT" 2>/dev/null || true
chmod 0755 "$GNU_OUT"

echo "==> Building .deb"
DEB_ROOT="$BUILD/deb/obsidian-music-tui_${VERSION}_amd64"
mkdir -p "$DEB_ROOT/DEBIAN" \
         "$DEB_ROOT/usr/bin" \
         "$DEB_ROOT/usr/share/applications" \
         "$DEB_ROOT/usr/share/man/man1" \
         "$DEB_ROOT/usr/share/doc/obsidian-music-tui"
install -m 0755 "$GNU_OUT" "$DEB_ROOT/usr/bin/obsidian-music-tui"
install -m 0644 "$DESKTOP" "$DEB_ROOT/usr/share/applications/obsidian-music-tui.desktop"
gzip -9 -n -c "$MANPAGE" > "$DEB_ROOT/usr/share/man/man1/obsidian-music-tui.1.gz"
install -m 0644 "$ROOT/LICENSE" "$DEB_ROOT/usr/share/doc/obsidian-music-tui/copyright"
install -m 0644 "$ROOT/NOTICE.md" "$DEB_ROOT/usr/share/doc/obsidian-music-tui/NOTICE.md"
install -m 0644 "$ROOT/README.md" "$DEB_ROOT/usr/share/doc/obsidian-music-tui/README.md"
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: obsidian-music-tui
Version: ${VERSION}
Section: sound
Priority: optional
Architecture: amd64
Depends: mpv
Recommends: yt-dlp, ffmpeg, chafa, libnotify-bin, dbus-user-session
Maintainer: Ravani Roshan <153442693+RavaniRoshan@users.noreply.github.com>
Homepage: https://github.com/RavaniRoshan/obsidian-music-tui
Description: keyboard-driven terminal music player powered by mpv
 Obsidian Music TUI is a terminal music player for Linux and WSL with a local
 SQLite library, YouTube Music search and streaming via yt-dlp, ranked lossless
 sources (Addon/OpenSubsonic/Jellyfin, Monochrome, JioSaavn), synced lyrics
 from 16 providers, downloads with ffmpeg tagging, playlists, Android/Windows
 JSON backup v1 import/export, a 15-band EQ/DSP chain, MPRIS and desktop
 notifications.
EOF
DEB_OUT="$DIST/obsidian-music-tui_${VERSION}_amd64.deb"
dpkg-deb --root-owner-group --build "$DEB_ROOT" "$DEB_OUT"
echo "    $DEB_OUT"

echo "==> Building .rpm"
if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "error: rpmbuild is required to build the .rpm (install rpm-build)" >&2
  exit 1
fi
RPMTOP="$BUILD/rpm"
mkdir -p "$RPMTOP/BUILD" "$RPMTOP/RPMS" "$RPMTOP/SOURCES" "$RPMTOP/SPECS" "$RPMTOP/SRPMS" "$RPMTOP/tmp"
cp "$GNU_OUT" "$RPMTOP/SOURCES/obsidian-music-tui"
cp "$DESKTOP" "$RPMTOP/SOURCES/obsidian-music-tui.desktop"
cp "$MANPAGE" "$RPMTOP/SOURCES/obsidian-music-tui.1"
cp "$ROOT/LICENSE" "$RPMTOP/SOURCES/LICENSE"
cp "$ROOT/NOTICE.md" "$RPMTOP/SOURCES/NOTICE.md"
cp "$SPEC" "$RPMTOP/SPECS/obsidian-music-tui.spec"
rpmbuild -bb \
  --define "_topdir $RPMTOP" \
  --define "_prefix /usr" \
  --define "_exec_prefix /usr" \
  --define "version $VERSION" \
  --define "__os_install_post %{nil}" \
  --define "_build_id_links none" \
  --define "debug_package %{nil}" \
  "$RPMTOP/SPECS/obsidian-music-tui.spec"
RPM_BUILT="$(find "$RPMTOP/RPMS" -name '*.rpm' | head -1)"
if [ -z "$RPM_BUILT" ]; then
  echo "error: rpmbuild produced no rpm" >&2
  exit 1
fi
RPM_OUT="$DIST/obsidian-music-tui-${VERSION}-1.x86_64.rpm"
cp "$RPM_BUILT" "$RPM_OUT"
echo "    $RPM_OUT"

echo "==> Checksums"
(
  cd "$DIST"
  sha256sum "obsidian-music-tui_${VERSION}_amd64.deb" \
            "obsidian-music-tui-${VERSION}-1.x86_64.rpm" \
            "obsidian-music-tui-${VERSION}-linux-x86_64-musl" \
            "obsidian-music-tui-${VERSION}-linux-x86_64" \
    > SHA256SUMS.txt
  cat SHA256SUMS.txt
)

echo "==> Artifacts in $DIST"
ls -lh "$DIST"
