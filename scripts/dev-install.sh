#!/bin/sh
# Builds everything and installs it for the current user under ~/.local: a development
# build, with the dev-tools feature — the token export (`k1drivectl dev
# export-access-token`, `io.github.kartas39.K1Drive.TokenExport`) that the stress tests and the test-account
# harness need. The released package has neither. The daemon needs `fusermount3` (fuse3); the
# window builds against fontconfig and freetype (`fontconfig-devel`, `freetype-devel`).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
prefix="$HOME/.local"
config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"

cargo build --release --manifest-path "$root/Cargo.toml" -p k1drived -p k1drivectl \
    --features dev-tools
install -Dm755 "$root/target/release/k1drived" "$prefix/bin/k1drived"
install -Dm755 "$root/target/release/k1drivectl" "$prefix/bin/k1drivectl"
install -Dm644 "$root/packaging/systemd/k1drived.service" "$config_home/systemd/user/k1drived.service"
install -Dm644 "$root/packaging/dbus/io.github.kartas39.K1Drive.Daemon.service" "$data_home/dbus-1/services/io.github.kartas39.K1Drive.Daemon.service"

# The window.
cargo build --release --manifest-path "$root/Cargo.toml" -p k1drive-window
install -Dm755 "$root/target/release/k1drive" "$prefix/bin/k1drive"
launcher="$data_home/applications/io.github.kartas39.K1Drive.desktop"
mkdir -p "$(dirname "$launcher")"
sed "s|^Exec=k1drive\$|Exec=$prefix/bin/k1drive|" "$root/packaging/applications/io.github.kartas39.K1Drive.desktop" >"$launcher"
grep -qxF "Exec=$prefix/bin/k1drive" "$launcher"

systemctl --user daemon-reload
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null
systemctl --user try-restart k1drived.service

echo "Installed. Open K1Drive from the application launcher, or run: $prefix/bin/k1drive"
