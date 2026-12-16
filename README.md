# K1Drive

A OneDrive and Google Drive client for Linux with Files On-Demand, as on Windows.

Your OneDrive or Google Drive shows up as an ordinary folder. Every file is there with its real size, but it
takes no space until you open it: then it downloads by itself. You can keep any file or folder on
this computer, or free up its space again. It works on KDE Plasma, GNOME and other desktops. In
Dolphin, KDE's file manager, every file shows whether it is downloaded, and its menu keeps it on
this computer or frees its space.

| Status | Issues | Account Settings |
| --- | --- | --- |
| ![Status page](docs/screenshots/status.png) | ![Issues page](docs/screenshots/issues.png) | ![Account Settings page](docs/screenshots/account-settings.png) |

## Features

- **Files on demand.** A file downloads when a program opens it.
- **Keep on this device** or **Free up space**, for any file or folder.
- **Two-way sync or read-only**, chosen for each account.
- **Several accounts**, OneDrive personal or work and school, and Google Drive, each with its own
  folder.
- **No lost changes.** A file changed in two places is kept twice.
- **A window and a tray icon**: what is moving, what needs your attention, and why.
- **Dolphin emblems and menu**:
  <img src="dolphin/icons/online-only.svg" width="18" alt="online only">
  <img src="dolphin/icons/locally-available.svg" width="18" alt="downloaded">
  <img src="dolphin/icons/kept-on-device.svg" width="18" alt="always kept">
  <img src="dolphin/icons/syncing.svg" width="18" alt="syncing">
  <img src="dolphin/icons/upload-blocked.svg" width="18" alt="cannot upload">
  ([what they mean](docs/user-guide.md#dolphin)).
- **Earlier versions of a file** in OneDrive: see them and restore one, in Dolphin or from the
  command line.
- **Previews without downloading**: thumbnails of photos, videos and documents come from the
  cloud.
- **Pause** for a few hours, or by itself on a metered connection or on battery.
- **The command line**: `k1drivectl` does everything the window does.
- **Nothing runs as root.**

## Not supported

- Folders other people shared with you, even when added to your files. They are not shown.
- The Personal Vault and OneNote notebooks. They are not shown.
- Google Drive's shared drives. Google Docs, Sheets and Slides are links that open them in the
  browser.
- Choosing which folders to sync. Everything is in the folder, and only what you open downloads.

## Install

K1Drive is in beta. Packages are built for Debian 12 and 13, Ubuntu 26.04 and 26.10, openSUSE
Tumbleweed and Leap 16, and Fedora 44 and 45, on x86_64 and arm64.

Add K1Drive's package repository and install. The system's updates then bring every release.
The first time, dnf and zypper show K1Drive's key and ask whether to trust it: answer yes only
if its fingerprint is `145E 4B52 8FDC 2ED9 8ADF 58EE C379 20A8 9213 8E88` (zypper: `a`, trust
always).

```
# Fedora
sudo dnf install dnf5-plugins
sudo dnf config-manager addrepo --from-repofile=https://kartas39.github.io/k1drive/rpm/k1drive.repo
sudo dnf install k1drive k1drive-kde

# openSUSE
sudo zypper addrepo --refresh https://kartas39.github.io/k1drive/rpm/k1drive.repo
sudo zypper install k1drive k1drive-kde
```

Debian and Ubuntu: download K1Drive's key first, and look at its fingerprint.

```
wget -qO ~/k1drive.asc https://kartas39.github.io/k1drive/k1drive.asc
gpg --show-keys ~/k1drive.asc
```

The fingerprint it prints must be `145E4B528FDC2ED98ADF58EEC37920A892138E88`. If it is not, delete
`~/k1drive.asc` and stop. Then put the key where apt takes it, add the repository and install:

```
sudo install -m 644 ~/k1drive.asc /etc/apt/keyrings/k1drive.asc
rm ~/k1drive.asc
sudo wget -qO /etc/apt/sources.list.d/k1drive.sources https://kartas39.github.io/k1drive/deb/k1drive.sources
sudo apt update
sudo apt install k1drive k1drive-kde
```

Without Dolphin, and on Debian 12, install `k1drive` alone. On a server, or another machine
without a desktop, install `k1drived` alone, the service and `k1drivectl`: see
[Without a desktop](docs/user-guide.md#without-a-desktop).

On Arch Linux, Fedora Silverblue and Kinoite, Bazzite, SteamOS and other distributions with glibc
2.36 or newer, K1Drive installs for your user from an AppImage, with no root: download
`K1Drive-x86_64.AppImage` (or `-aarch64`) from the
[release page](https://github.com/kartas39/k1drive/releases/latest), make it executable and run
it. It needs `fuse3`, and a systemd user session.

Open **K1Drive** from the launcher, choose read-only or two-way sync, sign in, and choose an
empty folder. The packages on the
[release page](https://github.com/kartas39/k1drive/releases/latest), upgrading and removing:
see the [user guide](docs/user-guide.md#install).

## Documentation

- [User guide](docs/user-guide.md): install, everyday use, Dolphin, known problems.
- [Command line](docs/command-line.md): `k1drivectl`.
- [Your own app registration](docs/app-registration.md): when your organization allows only apps
  it approved, or you want an app registration of your own.
- [Your app registration for Google Drive](docs/google-app-registration.md): made once, before
  adding a Google Drive.
- [SECURITY.md](SECURITY.md): what runs with which rights, your credentials, reporting a
  vulnerability.
- For contributors: [CONTRIBUTING.md](CONTRIBUTING.md), [Developing](docs/developing.md),
  [Design](docs/design/README.md).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
