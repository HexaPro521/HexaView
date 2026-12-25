#!/bin/sh
# Makes dist/HexaView-linux-x64.deb and dist/HexaView-linux-x64.tar.gz. Run it on Linux, from the project folder.
# For 32-bit systems: package/linux.sh x86 (Intel, AMD) or package/linux.sh armv7 (such as a Raspberry Pi).
# That also needs cargo-zigbuild, zig, "rustup target add" for the target below, and SYSROOT:
# a folder with libasound2-dev for that processor, unpacked with "dpkg-deb -x".
# Needs: cargo, dpkg-deb, and the package libasound2-dev (alsa-lib-devel on Fedora).
set -e
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${CARGO_TARGET_DIR:-target}
case ${1:-} in
    "") arch=$(dpkg --print-architecture) name=$(dpkg --print-architecture | sed 's/amd64/x64/') bin=$out/release ;;
    x86) arch=i386 name=x86 target=i686-unknown-linux-gnu lib=i386-linux-gnu ;;
    armv7) arch=armhf name=armv7 target=armv7-unknown-linux-gnueabihf lib=arm-linux-gnueabihf ;;
    *) echo "use: $0 [x86|armv7]" >&2; exit 1 ;;
esac
name=HexaView-linux-$name
if [ -n "${target:-}" ]; then
    lib=${SYSROOT:?a folder with libasound2-dev for $arch}/usr/lib/$lib
    # zig builds for glibc 2.35, like the 64-bit version.
    PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR=$SYSROOT PKG_CONFIG_LIBDIR=$lib/pkgconfig PKG_CONFIG_PATH= \
        RUSTFLAGS="-L $lib" cargo zigbuild --release --bin hexaview --target "$target.2.35"
    bin=$out/$target/release
else
    cargo build --release
fi
root=$out/package
rm -rf "$root"
mkdir -p dist "$root/deb/DEBIAN" "$root/deb/usr/bin" "$root/deb/usr/share/applications" "$root/tar/HexaView"

install -m 755 "$bin/hexaview" "$root/deb/usr/bin/hexaview"
install -m 644 package/hexaview.desktop "$root/deb/usr/share/applications/hexaview.desktop"
for n in 48 128 256; do
    d=$root/deb/usr/share/icons/hicolor/${n}x$n/apps
    mkdir -p "$d"
    cargo run -q --release --example icon -- $n "$d/hexaview.png"
done
cat > "$root/deb/DEBIAN/control" <<END
Package: hexaview
Version: $version
Architecture: $arch
Maintainer: HexaView <noreply@github.com>
Installed-Size: $(du -sk "$root/deb/usr" | cut -f1)
Depends: libc6 (>= 2.35), libasound2 | libasound2t64, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libgl1, libegl1
Recommends: ffmpeg, libarchive-tools, pipewire-alsa | libasound2-plugins, xdg-desktop-portal, xdg-utils
Section: utils
Priority: optional
Description: One viewer for every kind of file
 Pictures, video, music, PDF, Office documents, spreadsheets, databases,
 text and code, archives, fonts, 3D models and programs.
END
dpkg-deb --root-owner-group --build "$root/deb" "dist/$name.deb"

cp "$bin/hexaview" "$root/tar/HexaView/"
cat > "$root/tar/HexaView/README.txt" <<END
HexaView $version for Linux

Start it with ./hexaview from any folder. To list it in the app menu and under
"Open with", use the ... menu inside the app.

Needs glibc 2.35 or newer. Video, HEIC, AVIF and JPEG XL need the package "ffmpeg".
7z, RAR and ISO need the package "libarchive-tools" (Debian, Ubuntu) or "bsdtar" (Fedora).
END
tar -C "$root/tar" --owner=0 --group=0 -czf "dist/$name.tar.gz" HexaView
ls -l dist
