#!/usr/bin/env bash
# Builds the Linux release files into dist/:
#   crabshot-<version>-<arch>.tar.gz   binary, desktop entry and icon, with install.sh
#   Crabshot-<version>-<arch>.AppImage
#   SHA256SUMS
#
# The binary needs the glibc of the machine it was built on or newer, so release builds
# run on the oldest distribution we support (see .github/workflows/release.yml).
#
# Options: --skip-build reuses target/release/crabshot.
# appimagetool is taken from PATH, or downloaded into target/tools.
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

app_id=dev.crabshot.Crabshot
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
arch=$(uname -m)
dist=$repo/dist
work=$repo/target/package

if [ "${1:-}" != "--skip-build" ]; then
    cargo build --release --locked
fi
exe=$repo/target/release/crabshot
[ -x "$exe" ] || { echo "missing $exe" >&2; exit 1; }

rm -rf "$work" && mkdir -p "$work" "$dist"

# --- tarball -------------------------------------------------------------------------

name=crabshot-$version-$arch
root=$work/$name
install -Dm755 "$exe" "$root/bin/crabshot"
install -Dm644 "packaging/linux/$app_id.desktop" "$root/share/applications/$app_id.desktop"
install -Dm644 assets/icon.svg "$root/share/icons/hicolor/scalable/apps/$app_id.svg"
install -Dm755 packaging/linux/install.sh "$root/install.sh"
install -Dm644 README.md "$root/README.md"
tar -C "$work" --owner=0 --group=0 --numeric-owner -czf "$dist/$name.tar.gz" "$name"

# --- AppImage ------------------------------------------------------------------------

appdir=$work/Crabshot.AppDir
install -Dm755 "$exe" "$appdir/usr/bin/crabshot"
install -Dm755 packaging/linux/AppRun "$appdir/AppRun"
install -Dm644 "packaging/linux/$app_id.desktop" "$appdir/$app_id.desktop"
install -Dm644 "packaging/linux/$app_id.desktop" "$appdir/usr/share/applications/$app_id.desktop"
install -Dm644 assets/icon.svg "$appdir/$app_id.svg"
install -Dm644 assets/icon.svg "$appdir/usr/share/icons/hicolor/scalable/apps/$app_id.svg"
ln -s "$app_id.svg" "$appdir/.DirIcon"

# Bundle the shared libraries the binary links to, except the ones every system has and
# must provide itself (glibc, and libxcb, which talks to the system's X server).
mkdir -p "$appdir/usr/lib"
ldd "$exe" | awk '/=> \// { print $3 }' | while read -r lib; do
    case $(basename "$lib") in
        libc.so* | libm.so* | libdl.so* | librt.so* | libpthread.so* | ld-linux*.so* | \
            libgcc_s.so* | libxcb.so* | libXau.so* | libXdmcp.so*) ;;
        *) cp -L "$lib" "$appdir/usr/lib/" ;;
    esac
done

appimagetool=$(command -v appimagetool || true)
if [ -z "$appimagetool" ]; then
    appimagetool=$repo/target/tools/appimagetool-$arch.AppImage
    if [ ! -x "$appimagetool" ]; then
        mkdir -p "$(dirname "$appimagetool")"
        curl -fsSL -o "$appimagetool" \
            "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$arch.AppImage"
        chmod +x "$appimagetool"
    fi
fi
# Extract-and-run needs no FUSE, which CI runners and containers often lack.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$arch "$appimagetool" --no-appstream \
    "$appdir" "$dist/Crabshot-$version-$arch.AppImage"

# --- checksums -----------------------------------------------------------------------

(cd "$dist" && sha256sum "$name.tar.gz" "Crabshot-$version-$arch.AppImage" > SHA256SUMS)
echo
ls -lh "$dist"
