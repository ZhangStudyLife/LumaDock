#!/bin/bash
set -euo pipefail
version=${1:?version}
binary=${2:-target/release/lumadock}
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
mkdir -p release "$root/DEBIAN" "$root/usr/share/applications" "$root/usr/share/doc/lumadock"
install -Dm755 "$binary" "$root/usr/bin/lumadock"
install -Dm644 luma.png "$root/usr/share/pixmaps/lumadock.png"
cp -R LICENSE LICENSE-liquid-glass licenses "$root/usr/share/doc/lumadock/"
renderer='libwebkit2gtk-4.1-0 (>= 2.36), libjavascriptcoregtk-4.1-0 (>= 2.36),'
if [[ "${LUMA_NATIVE_GPU:-}" == 1 ]]; then
  renderer='libegl1, libgl1,'
fi
cat >"$root/DEBIAN/control" <<CONTROL
Package: lumadock
Version: $version
Section: x11
Priority: optional
Architecture: amd64
Maintainer: ZhangStudyLife <174326754+ZhangStudyLife@users.noreply.github.com>
Depends: $renderer libgtk-3-0 | libgtk-3-0t64, libc6 (>= 2.35), libgcc-s1, libdbus-1-3, libpulse0, libgdk-pixbuf-2.0-0, libpangocairo-1.0-0, libpango-1.0-0, libcairo2, libglib2.0-0, libx11-6, pulseaudio-utils, xdg-utils, libglib2.0-bin, pkexec | policykit-1
Recommends: playerctl, network-manager, bluez, brightnessctl, ddcutil, power-profiles-daemon, zenity, wmctrl, gnome-screenshot, gnome-calculator, libnotify-bin
Description: Luma Dock for X11
 Native desktop dock and top panel for Ubuntu.
CONTROL
cat >"$root/usr/share/applications/lumadock.desktop" <<'ENTRY'
[Desktop Entry]
Name=Luma Dock
Exec=/usr/bin/lumadock
Icon=lumadock
Type=Application
Categories=Utility;
Terminal=false
ENTRY
dpkg-deb --root-owner-group --build "$root" "release/lumadock_${version}_amd64.deb"
