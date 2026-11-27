#!/usr/bin/env sh
# Installs a dev desktop entry and the app icon (--remove to undo). GLib skips entries
# whose Exec can't be found, so Exec points at the build output.
set -eu

app_id=dev.crabshot.Crabshot
repo=$(cd "$(dirname "$0")/.." && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
# In distrobox the portal and the desktop run on the host.
if [ -n "${DISTROBOX_HOST_HOME:-}" ]; then
    data=$DISTROBOX_HOST_HOME/.local/share
fi
dest_dir=$data/applications
dest=$dest_dir/$app_id.desktop
icon=$data/icons/hicolor/scalable/apps/$app_id.svg

if [ "${1:-}" = "--remove" ]; then
    rm -f "$dest" "$icon" && echo "removed $dest and $icon"
    exit 0
fi

profile=${CRABSHOT_PROFILE:-release}
exe=$repo/target/$profile/crabshot
[ -x "$exe" ] || { echo "build it first: cargo build --$profile (missing $exe)" >&2; exit 1; }

mkdir -p "$dest_dir"
sed -e "s|^Exec=crabshot$|Exec=$exe|" \
    -e "s|^Terminal=false$|Terminal=false\nNoDisplay=true|" \
    "$repo/packaging/linux/$app_id.desktop" > "$dest"
mkdir -p "$(dirname "$icon")"
cp "$repo/assets/icon.svg" "$icon"
echo "installed $dest (Exec=$exe) and $icon"
