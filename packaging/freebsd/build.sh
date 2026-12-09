#!/bin/sh
# Builds, checks and packages Oval X on FreeBSD: build.sh <version> <output dir>
set -eu
version=$1
src=$(pwd)
mkdir -p "$2"
out=$(realpath "$2")
id=io.github.xxkuroikenshixx.oval

cd next/oval
cargo build --release --locked
cargo test --release --locked
cd "$src"

work=$(mktemp -d)
root=$work/root/usr/local
install -d "$root/bin" "$root/share/applications" "$root/share/icons/hicolor/512x512/apps"
install -m755 next/oval/target/release/oval "$root/bin/oval"
install -m644 packaging/linux/oval.desktop "$root/share/applications/$id.desktop"
install -m644 icons/icon.png "$root/share/icons/hicolor/512x512/apps/$id.png"
cat > "$work/+MANIFEST" <<MANIFEST
name: oval
version: "$version"
origin: multimedia/oval
comment: "Round video downloader"
desc: "Videos, audio, whole channels and live streams."
maintainer: "111004221+xXKuroiKenshiXx@users.noreply.github.com"
www: "https://github.com/xXKuroiKenshiXx/Oval"
prefix: /usr/local
licenses: [MIT]
deps: {
  yt-dlp: {origin: "www/yt-dlp", version: "0"},
  ffmpeg: {origin: "multimedia/ffmpeg", version: "0"},
  fontconfig: {origin: "x11-fonts/fontconfig", version: "0"},
  libxkbcommon: {origin: "x11/libxkbcommon", version: "0"},
  mesa-libs: {origin: "graphics/mesa-libs", version: "0"},
  libX11: {origin: "x11/libX11", version: "0"},
  libXcursor: {origin: "x11/libXcursor", version: "0"},
  libXrandr: {origin: "x11/libXrandr", version: "0"},
  libXi: {origin: "x11/libXi", version: "0"}
}
MANIFEST
(cd "$work/root" && find usr -type f | sed 's|^usr/local/||') > "$work/plist"
pkg create -M "$work/+MANIFEST" -p "$work/plist" -r "$work/root" -o "$out"
