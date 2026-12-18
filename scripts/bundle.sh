#!/bin/sh
# Builds Norma and makes it a macOS app: target/release/Norma.app.
#
#   scripts/bundle.sh              # build target/release/Norma.app
#   scripts/bundle.sh --install    # and copy it to /Applications
#
# The app is the release binary, an Info.plist and the icon as .icns (made
# from assets/icon/norma.png), signed ad hoc: it opens on this Mac. To give
# it to others it would need a Developer ID signature and notarization.
# macOS only (sips, iconutil, codesign).

set -eu

repo=$(cd "$(dirname "$0")/.." && pwd -P)
install=
if [ "${1-}" = "--install" ]; then
    install=1
fi

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -n 1)

echo "bundle: building…"
(cd "$repo" && cargo build --release)

app="$repo/target/release/Norma.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$repo/target/release/norma" "$app/Contents/MacOS/norma"

# The icon, every size macOS asks an .icns for, from the 1024 pixel one.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
iconset="$work/norma.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
    sips -z $size $size "$repo/assets/icon/norma.png" \
        --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) "$repo/assets/icon/norma.png" \
        --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/norma.icns"

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Norma</string>
    <key>CFBundleDisplayName</key><string>Norma</string>
    <key>CFBundleIdentifier</key><string>dev.norma.editor</string>
    <key>CFBundleExecutable</key><string>norma</string>
    <key>CFBundleIconFile</key><string>norma</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

codesign --force --sign - "$app"
echo "bundle: made $app"

if [ -n "$install" ]; then
    rm -rf /Applications/Norma.app
    cp -R "$app" /Applications/
    echo "bundle: installed /Applications/Norma.app"
fi
