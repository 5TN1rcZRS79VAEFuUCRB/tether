#!/bin/sh
# Installs Tether for the current user, with a launcher entry and icon.
#
# From a release's archive for Linux, where it is next to the programs:
#
#   ./install.sh
#
# From the source code, which it builds first:
#
#   desktop/linux/install.sh              # into ~/.local
#   sudo PREFIX=/usr/local desktop/linux/install.sh --no-build
#
# Uninstall by deleting the four files it lists.
set -eu

prefix=${PREFIX:-$HOME/.local}
here=$(cd "$(dirname "$0")" && pwd)
if [ -x "$here/tether" ]; then
    programs=$here data=$here
    if ! "$here/tether" --version > /dev/null; then
        echo "Tether can't be installed here:" >&2
        # In one line: Tether shows the last one when it can't update itself.
        echo "it needs GTK 4.14, libadwaita 1.7, GStreamer, PipeWire and glibc 2.41 or newer: a newer version of your Linux, or build it from the source code" >&2
        exit 1
    fi
else
    root=$(cd "$here/../.." && pwd)
    programs=${CARGO_TARGET_DIR:-$root/target}/release data=$root/desktop/data
    if [ "${1:-}" != "--no-build" ]; then
        cargo build --release -p tether-desktop --manifest-path "$root/Cargo.toml"
    fi
fi

# In one step each: Tether may be running, and updates itself with this.
put() {
    install -Dm"$1" "$2" "$3.new"
    mv -f "$3.new" "$3"
}

# tether-sound captures the computer's sound for screen sharing; tether
# looks for it in its own folder.
put 755 "$programs/tether-sound" "$prefix/bin/tether-sound"
put 755 "$programs/tether" "$prefix/bin/tether"
put 644 "$data/tether.svg" "$prefix/share/icons/hicolor/scalable/apps/xyz._3500000.Tether.svg"
mkdir -p "$prefix/share/applications"
sed "s|@BINDIR@|$prefix/bin|" "$data/xyz._3500000.Tether.desktop.in" \
    > "$prefix/share/applications/xyz._3500000.Tether.desktop"

# wlroots desktops (Mango, Sway, river and others) share screens through
# xdg-desktop-portal-wlr, which has no picker of its own: make Tether's its
# picker. The config it replaces is kept as <config>.before-tether.
picker_note=
if [ "$prefix" = "$HOME/.local" ] && { [ -x /usr/lib/xdg-desktop-portal-wlr ] || [ -x /usr/libexec/xdg-desktop-portal-wlr ]; }; then
    folder=${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal-wlr
    config=$folder/config
    # A config named after the desktop wins over the plain one.
    for desktop in $(echo "${XDG_CURRENT_DESKTOP:-}" | tr ':' ' '); do
        if [ -f "$folder/$desktop" ]; then config=$folder/$desktop; break; fi
    done
    picker="$prefix/bin/tether --share-picker"
    if ! grep -qsxF "chooser_cmd=$picker" "$config"; then
        mkdir -p "$folder"
        if [ -f "$config" ]; then cp "$config" "$config.before-tether"; else : > "$config"; fi
        awk -v picker="$picker" '
            function ours() { print "chooser_type=dmenu"; print "chooser_cmd=" picker; done = 1 }
            /^\[/ { if (inside && !done) ours(); inside = ($0 == "[screencast]") }
            inside && /^[ \t]*chooser_(type|cmd)[ \t]*=/ { next }
            { print }
            END { if (!done) { if (!inside) print "[screencast]"; ours() } }
        ' "$config" > "$config.new"
        mv "$config.new" "$config"
        picker_note="  $config (Tether picks what to share; takes effect when the portal next starts:
    systemctl --user restart xdg-desktop-portal-wlr)"
    fi
fi

command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefix/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -qtf "$prefix/share/icons/hicolor" 2>/dev/null || true
# KDE's panel and launcher keep the icons they have drawn, an older Tether's
# too, until they are told that icons changed.
command -v dbus-send >/dev/null && dbus-send --session --type=signal /KIconLoader \
    org.kde.KIconLoader.iconChanged int32:0 2>/dev/null || true

# Without these Tether runs, but not all of it works.
missing=
if command -v gst-inspect-1.0 >/dev/null; then
    for part in "pipewiresrc gst-plugin-pipewire (screen sharing)" \
        "v4l2src gst-plugins-good (the camera, sharing a single window, videos)" \
        "avdec_h264 gst-libav (playing videos)"; do
        gst-inspect-1.0 --exists "${part%% *}" || missing="$missing  ${part#* }
"
    done
fi

echo "Installed:"
echo "  $prefix/bin/tether"
echo "  $prefix/bin/tether-sound"
echo "  $prefix/share/icons/hicolor/scalable/apps/xyz._3500000.Tether.svg"
echo "  $prefix/share/applications/xyz._3500000.Tether.desktop"
if [ -n "$picker_note" ]; then echo "Changed:"; echo "$picker_note"; fi
if [ -n "$missing" ]; then echo "Missing; install these packages (Arch's names):"; printf %s "$missing"; fi
