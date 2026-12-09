#!/bin/sh
# Void Linux package (.xbps) of the release build. Runs inside a Void
# container:  build.sh <OvalX linux tar.gz> <version> <output dir>
set -eu
tarball=$(realpath "$1")
version=$2
out=$(realpath "$3")

xbps-install -Syu xbps > /dev/null
xbps-install -Sy tar gzip > /dev/null

work=$(mktemp -d)
cd "$work"
mkdir root
tar -xzf "$tarball" -C root

xbps-create -A x86_64 \
  -n "oval-${version}_1" \
  -s "Round video downloader" \
  -l MIT \
  -H https://github.com/xXKuroiKenshiXx/Oval \
  -m "xXKuroiKenshiXx <111004221+xXKuroiKenshiXx@users.noreply.github.com>" \
  -D "fontconfig>=0 libxkbcommon>=0 libxkbcommon-x11>=0 libX11>=0 libXcursor>=0 libXrandr>=0 libXi>=0 libglvnd>=0 wayland>=0 hicolor-icon-theme>=0 xdg-utils>=0" \
  root
mv ./*.xbps "$out/"
