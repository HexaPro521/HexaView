#!/bin/sh
# Makes dist/HexaView-macos.dmg, for both Apple and Intel processors. Run it on a Mac, from the project folder.
set -e
export MACOSX_DEPLOYMENT_TARGET=11.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
root=target/package
app=$root/dmg/HexaView.app
rm -rf "$root"
mkdir -p dist "$app/Contents/MacOS" "$app/Contents/Resources" "$root/icon.iconset"
lipo -create -output "$app/Contents/MacOS/hexaview" target/aarch64-apple-darwin/release/hexaview target/x86_64-apple-darwin/release/hexaview
for n in 16 32 128 256 512; do
    cargo run -q --release --target "$(rustc -vV | sed -n 's/^host: //p')" --example icon -- $n "$root/icon.iconset/icon_${n}x$n.png"
    cargo run -q --release --target "$(rustc -vV | sed -n 's/^host: //p')" --example icon -- $((n * 2)) "$root/icon.iconset/icon_${n}x$n@2x.png"
done
iconutil -c icns -o "$app/Contents/Resources/hexaview.icns" "$root/icon.iconset"
cat > "$app/Contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>HexaView</string>
<key>CFBundleIdentifier</key><string>io.github.hexapro521.hexaview</string>
<key>CFBundleExecutable</key><string>hexaview</string>
<key>CFBundleIconFile</key><string>hexaview</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>File</string>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
<key>LSItemContentTypes</key><array><string>public.data</string><string>public.folder</string></array>
</dict></array>
</dict></plist>
END
plutil -lint "$app/Contents/Info.plist"
# Signed for this machine only. Without an Apple developer account, Gatekeeper asks before the first start.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications "$root/dmg/Applications"
hdiutil create -quiet -ov -volname HexaView -srcfolder "$root/dmg" -format UDZO dist/HexaView-macos.dmg
ls -l dist
