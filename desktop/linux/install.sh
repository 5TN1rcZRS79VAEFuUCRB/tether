#!/bin/sh
# Builds Tether and installs it for the current user, with a launcher entry
# and icon:
#
#   desktop/linux/install.sh              # into ~/.local
#   sudo PREFIX=/usr/local desktop/linux/install.sh --no-build
#
# Uninstall by deleting the four files it lists.
set -eu

prefix=${PREFIX:-$HOME/.local}
root=$(cd "$(dirname "$0")/../.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}

if [ "${1:-}" != "--no-build" ]; then
    cargo build --release -p tether-desktop --manifest-path "$root/Cargo.toml"
fi

# tether-sound captures the computer's sound for screen sharing; tether
# looks for it in its own folder.
install -Dm755 "$target/release/tether" "$prefix/bin/tether"
install -Dm755 "$target/release/tether-sound" "$prefix/bin/tether-sound"
install -Dm644 "$root/desktop/data/tether.svg" \
    "$prefix/share/icons/hicolor/scalable/apps/xyz._3500000.Tether.svg"
mkdir -p "$prefix/share/applications"
sed "s|@BINDIR@|$prefix/bin|" "$root/desktop/data/xyz._3500000.Tether.desktop.in" \
    > "$prefix/share/applications/xyz._3500000.Tether.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefix/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -qtf "$prefix/share/icons/hicolor" 2>/dev/null || true

echo "Installed:"
echo "  $prefix/bin/tether"
echo "  $prefix/bin/tether-sound"
echo "  $prefix/share/icons/hicolor/scalable/apps/xyz._3500000.Tether.svg"
echo "  $prefix/share/applications/xyz._3500000.Tether.desktop"
