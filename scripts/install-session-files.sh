#!/bin/sh
# Installs the files the user's session starts the programs by, for a package whose programs are
# in /usr/bin, under the directory DESTDIR (a package's root):
#
#     scripts/install-session-files.sh DESTDIR
#
#   - the user unit:            /usr/lib/systemd/user/k1drived.service
#   - the D-Bus activation file: /usr/share/dbus-1/services/io.github.kartas39.K1Drive.Daemon.service
#   - the launcher entry:        /usr/share/applications/io.github.kartas39.K1Drive.desktop
#
# The RPM's %install (packaging/rpm/k1drive.spec) and scripts/build-deb.sh both use it, so that
# every package holds the same files. Those in packaging/ are the developer install's, which runs
# the programs from ~/.local/bin: each path is rewritten to /usr/bin, and the script stops if a line
# it expects has changed, so the two installs keep one set of files and cannot drift apart silently.
set -eu

destdir=${1:?usage: $0 DESTDIR}
source=$(cd "$(dirname "$0")/.." && pwd)/packaging

unit=$destdir/usr/lib/systemd/user/k1drived.service
activation=$destdir/usr/share/dbus-1/services/io.github.kartas39.K1Drive.Daemon.service
launcher=$destdir/usr/share/applications/io.github.kartas39.K1Drive.desktop
mkdir -p "$(dirname "$unit")" "$(dirname "$activation")" "$(dirname "$launcher")"

sed 's|^ExecStart=%h/\.local/bin/k1drived$|ExecStart=/usr/bin/k1drived|' \
    "$source/systemd/k1drived.service" >"$unit"
grep -qx 'ExecStart=/usr/bin/k1drived' "$unit"

sed 's|^Exec=/bin/false$|Exec=/usr/bin/k1drived|' \
    "$source/dbus/io.github.kartas39.K1Drive.Daemon.service" >"$activation"
grep -qx 'Exec=/usr/bin/k1drived' "$activation"

sed 's|^Exec=k1drive$|Exec=/usr/bin/k1drive|' \
    "$source/applications/io.github.kartas39.K1Drive.desktop" >"$launcher"
grep -qx 'Exec=/usr/bin/k1drive' "$launcher"

chmod 0644 "$unit" "$activation" "$launcher"
