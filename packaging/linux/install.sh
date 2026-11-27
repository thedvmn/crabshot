#!/bin/sh
# Installs Crabshot from the release tarball into ~/.local, or into $PREFIX if set:
# the binary, the desktop entry (which the capture shortcut needs) and the icon.
# `./install.sh --uninstall` removes them again.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
app_id=dev.crabshot.Crabshot
prefix=${PREFIX:-$HOME/.local}
bin=$prefix/bin/crabshot
entry=$prefix/share/applications/$app_id.desktop
icon=$prefix/share/icons/hicolor/scalable/apps/$app_id.svg

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin" "$entry" "$icon"
    echo "Removed $bin, $entry and $icon"
    exit 0
fi

install -Dm755 "$here/bin/crabshot" "$bin"
mkdir -p "$(dirname "$entry")"
# An absolute Exec works even when the prefix's bin directory is not on PATH.
sed "s|^Exec=crabshot$|Exec=$bin|" "$here/share/applications/$app_id.desktop" > "$entry"
install -Dm644 "$here/share/icons/hicolor/scalable/apps/$app_id.svg" "$icon"
command -v update-desktop-database >/dev/null && update-desktop-database "$(dirname "$entry")" || true
echo "Installed $bin, $entry and $icon"
