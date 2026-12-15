#!/bin/sh
# Checks an AppImage where nothing was built: as root, in a clean container of a release. The
# release workflow's appimage-check job runs it (.github/workflows/release.yml), and a podman
# container runs it the same way locally.
#
#     scripts/check-appimage.sh APPIMAGE
#
# The AppImage runs with --appimage-extract-and-run, since a container has no FUSE, for a user
# whose home is a new folder. A container has no systemd user manager either: AppRun says that the
# service cannot start, and goes on as it does on a desktop. Dolphin is installed where the release
# has KDE Frameworks 6, so that the plugins are installed and checked; Debian 12 checks the AppImage
# without it. In order, and the first failure stops it:
#
#   1. with /usr/bin/konedrived there, as the packages have it, it installs nothing;
#   2. it installs the programs, the unit, the D-Bus activation file, the launcher entry with an
#      absolute Exec=, and where Dolphin is the plugins and the env file that shows them to Qt;
#   3. the window it starts comes up, hidden, on a display and a bus of its own (Xvfb,
#      dbus-daemon); the installed konedrived and konedrivectl start (`--version`);
#   4. every program and plugin finds its libraries and their symbols (`ldd -r`);
#   5. run again, it installs nothing: its version is installed;
#   6. --uninstall refuses while config.toml has an account;
#   7. --uninstall leaves no file of the program: only the window's settings stay.
set -eu

appimage=$(realpath "${1:?usage: $0 APPIMAGE}")

# shellcheck source=/dev/null # the release the container runs
. /etc/os-release
kde=yes
case $ID in
    debian | ubuntu) family=deb ;;
    arch) family=arch ;;
    *) echo "no package manager known for $ID" >&2; exit 2 ;;
esac
[ "$ID" = debian ] && [ "$VERSION_ID" = 12 ] && kde=no

step() {
    echo
    echo "== $*"
}

step "the tools: a session bus, a display, the libraries the window loads, and Dolphin with KDE Frameworks 6"
case $family in
    deb)
        apt-get update -q
        set -- dbus-daemon xvfb procps libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libx11-6 \
            libx11-xcb1 libxcursor1 libxi6 libfontconfig1 libfreetype6
        [ "$kde" = yes ] && set -- "$@" dolphin
        DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends "$@"
        ;;
    arch)
        set -- dbus xorg-server-xvfb procps-ng libxkbcommon libxkbcommon-x11 wayland libx11 \
            libxcursor libxi fontconfig freetype2
        [ "$kde" = yes ] && set -- "$@" dolphin
        pacman -Syu --noconfirm --needed "$@"
        ;;
esac

home=$(mktemp -d)
runtime=$(mktemp -d)
chmod 700 "$runtime"
export HOME="$home" XDG_RUNTIME_DIR="$runtime" DISPLAY=:99
unset XDG_CONFIG_HOME XDG_DATA_HOME
Xvfb :99 -nolisten tcp >/dev/null 2>&1 &
xvfb=$!
dbus-daemon --session --address="unix:path=$runtime/bus" --nofork >/dev/null 2>&1 &
bus=$!
trap 'pkill -x konedrive || true; kill "$xvfb" "$bus" 2>/dev/null || true' EXIT
export DBUS_SESSION_BUS_ADDRESS="unix:path=$runtime/bus"
for _ in $(seq 50); do
    [ -S /tmp/.X11-unix/X99 ] && [ -S "$runtime/bus" ] && break
    sleep 0.1
done

programs="$home/.local/bin/konedrived $home/.local/bin/konedrivectl $home/.local/bin/konedrive"
session_files="$home/.config/systemd/user/konedrived.service
$home/.local/share/dbus-1/services/org.konedrive.Daemon.service
$home/.local/share/applications/org.konedrive.KOneDrive.desktop"
plugins="$home/.local/lib64/plugins/kf6/overlayicon/konedriveoverlay.so
$home/.local/lib64/plugins/kf6/kfileitemaction/konedriveactions.so"
plugin_env=$home/.config/plasma-workspace/env/konedrive-dolphin.sh
log=$home/appimage.log

# The AppImage with these arguments, its output and the window's in the log.
run() {
    "$appimage" --appimage-extract-and-run "$@" >"$log" 2>&1
}

# The window the AppImage started comes up, and is quit again.
window_comes_up() {
    for _ in $(seq 300); do
        grep -q 'ready, window hidden' "$log" && break
        sleep 0.1
    done
    pkill -x konedrive || true
    # Until no window runs. One that ended may stay a zombie: AppRun has exited, and a container's
    # first process may reap nothing.
    # shellcheck disable=SC2009 # pgrep finds a zombie too
    while ps -o stat= -C konedrive | grep -qv '^Z'; do sleep 0.1; done
    cat "$log"
    if ! grep -q 'ready, window hidden' "$log"; then
        echo "the window did not come up" >&2
        exit 1
    fi
}

step "1. over the packages, it installs nothing"
touch /usr/bin/konedrived
if run --background; then
    cat "$log"
    echo "it ran with /usr/bin/konedrived there" >&2
    exit 1
fi
rm /usr/bin/konedrived
cat "$log"
left=$(find "$home" -mindepth 1 ! -path "$log")
[ -z "$left" ] || { echo "it left files in $home: $left" >&2; exit 1; }

step "2. it installs"
run --background
# shellcheck disable=SC2086 # lists of paths
for file in $programs $session_files; do
    [ -f "$file" ] || { cat "$log"; echo "$file is not installed" >&2; exit 1; }
done
grep -qx "Exec=$home/.local/bin/konedrive" "$home/.local/share/applications/org.konedrive.KOneDrive.desktop"
for file in $plugins "$plugin_env"; do
    if [ "$kde" = yes ] && [ ! -f "$file" ]; then
        echo "$file is not installed, with Dolphin here" >&2
        exit 1
    elif [ "$kde" = no ] && [ -e "$file" ]; then
        echo "$file is installed, with no Dolphin here" >&2
        exit 1
    fi
done
find "$home/.local" "$home/.config" -type f | sort

step "3. the window comes up, and the programs start"
window_comes_up
"$home/.local/bin/konedrived" --version
"$home/.local/bin/konedrivectl" --version

step "4. the programs and plugins find their libraries"
objects=$programs
[ "$kde" = yes ] && objects="$objects $plugins"
missing=0
for object in $objects; do
    echo "-- $object"
    if ldd -r "$object" 2>&1 | grep -e 'not found' -e 'undefined symbol'; then
        missing=1
    fi
done
[ "$missing" = 0 ] || { echo "a library or a symbol is missing" >&2; exit 1; }

step "5. run again, it installs nothing"
installed=$(stat -c %i "$home/.local/bin/konedrived")
run --background
window_comes_up
[ "$(stat -c %i "$home/.local/bin/konedrived")" = "$installed" ] || { echo "it installed again" >&2; exit 1; }

step "6. --uninstall refuses while an account is connected"
mkdir -p "$home/.config/konedrive"
printf 'config_version = 2\n\n[[accounts]]\nid = "3f9a1c0e5b7d"\n' >"$home/.config/konedrive/config.toml"
if run --uninstall; then
    cat "$log"
    echo "--uninstall removed it with an account connected" >&2
    exit 1
fi
cat "$log"
[ -f "$home/.local/bin/konedrived" ] || { echo "--uninstall refused, and removed konedrived" >&2; exit 1; }
rm -r "$home/.config/konedrive"

step "7. --uninstall leaves no file of the program"
run --uninstall
cat "$log"
# shellcheck disable=SC2086 # lists of paths
for file in $programs $session_files $plugins "$plugin_env" "$home/.local/lib64"; do
    [ ! -e "$file" ] || { echo "$file is left" >&2; exit 1; }
done
echo "Left in the home folder besides caches, the window's settings:"
find "$home" -type f ! -path "$log" ! -path "$home/.cache/*" | sort

echo
echo "The AppImage installs, starts and is removed on $PRETTY_NAME."
