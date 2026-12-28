#!/bin/sh
# Points the AUR package at a published release: sets the version, fills in
# the checksums (downloading the release's files) and writes .SRCINFO.
#   packaging/aur/update.sh 0.2.4
# Needs makepkg and updpkgsums (pacman-contrib).
set -eu
version=${1:?usage: update.sh <version, e.g. 0.2.4>}
cd "$(dirname "$0")/screentone-bin"
sed -i -e "s/^pkgver=.*/pkgver=$version/" -e 's/^pkgrel=.*/pkgrel=1/' PKGBUILD
updpkgsums
makepkg --printsrcinfo > .SRCINFO
echo "screentone-bin is now at $version. Try it: (cd $(pwd) && makepkg -si)"
