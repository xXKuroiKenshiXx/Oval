#!/bin/sh
# Makes the tar.gz, .deb, .rpm and AppImage of Oval X from a built binary.
#   build.sh <oval binary> <version> <output dir>
# The tar.gz is what the Arch, Void and Flatpak packages are made of.
set -eu
bin=$(realpath "$1")
version=$2
mkdir -p "$3"
out=$(realpath "$3")
src=$(cd "$(dirname "$0")/../.." && pwd)
id=io.github.xxkuroikenshixx.oval
work=$(mktemp -d)
root=$work/root

install -Dm755 "$bin" "$root/usr/bin/oval"
install -Dm644 "$src/packaging/linux/oval.desktop" "$root/usr/share/applications/$id.desktop"
install -Dm644 "$src/packaging/linux/$id.metainfo.xml" "$root/usr/share/metainfo/$id.metainfo.xml"
install -Dm644 "$src/icons/32x32.png" "$root/usr/share/icons/hicolor/32x32/apps/$id.png"
install -Dm644 "$src/icons/128x128.png" "$root/usr/share/icons/hicolor/128x128/apps/$id.png"
install -Dm644 "$src/icons/icon.png" "$root/usr/share/icons/hicolor/512x512/apps/$id.png"
install -Dm644 "$src/LICENSE" "$root/usr/share/licenses/oval/LICENSE"

tar --owner=0 --group=0 -czf "$out/OvalX-$version-linux-x86_64.tar.gz" -C "$root" usr

# Debian, Ubuntu, Mint
mkdir -p "$work/deb/DEBIAN"
cp -a "$root/usr" "$work/deb/"
cat > "$work/deb/DEBIAN/control" <<CONTROL
Package: oval
Version: $version
Architecture: amd64
Maintainer: xXKuroiKenshiXx <111004221+xXKuroiKenshiXx@users.noreply.github.com>
Depends: libc6, libfontconfig1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libxcursor1, libxrandr2, libxi6, libgl1, libegl1, libwayland-client0, xdg-utils
Recommends: ffmpeg, pulseaudio-utils
Section: video
Priority: optional
Homepage: https://github.com/xXKuroiKenshiXx/Oval
Description: Round video downloader
 Videos, audio, whole channels and live streams.
CONTROL
dpkg-deb --root-owner-group --build "$work/deb" "$out/OvalX-$version-amd64.deb"

# Fedora, openSUSE
cat > "$work/oval.spec" <<SPEC
%define _build_id_links none
%define debug_package %{nil}
%define __strip /bin/true
Name: oval
Version: $version
Release: 1
Summary: Round video downloader
License: MIT
URL: https://github.com/xXKuroiKenshiXx/Oval
AutoReqProv: no
Requires: fontconfig, libxkbcommon, libxkbcommon-x11, libX11, libXcursor, libXrandr, libXi, libglvnd-glx, libglvnd-egl, libwayland-client, xdg-utils
%description
Videos, audio, whole channels and live streams.
%install
cp -a $root/usr %{buildroot}/
%files
/usr/bin/oval
/usr/share/applications/$id.desktop
/usr/share/metainfo/$id.metainfo.xml
/usr/share/icons/hicolor/*/apps/$id.png
/usr/share/licenses/oval/LICENSE
SPEC
rpmbuild -bb --quiet --define "_topdir $work/rpm" "$work/oval.spec"
cp "$work"/rpm/RPMS/x86_64/*.rpm "$out/OvalX-$version-x86_64.rpm"

# Any distribution
app=$work/OvalX.AppDir
mkdir -p "$app"
cp -a "$root/usr" "$app/"
cp "$root/usr/share/applications/$id.desktop" "$app/"
cp "$src/icons/icon.png" "$app/$id.png"
ln -s usr/bin/oval "$app/AppRun"
curl -fsSL -o "$work/appimagetool" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x "$work/appimagetool"
ARCH=x86_64 "$work/appimagetool" --appimage-extract-and-run --no-appstream "$app" "$out/OvalX-$version-x86_64.AppImage"
rm -rf "$work"
