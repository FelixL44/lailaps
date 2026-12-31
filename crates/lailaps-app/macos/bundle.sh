#!/bin/sh
# Builds "Lailaps.app" for this Mac into the folder $1.
# SIGN_ID: signing identity; "-" = unsigned (ad hoc). With a real one, macOS keeps the Keychain and
# folder permissions across rebuilds; unsigned builds are asked again every time.
set -eu
cd "$(dirname "$0")/../../.."
plutil -lint -s crates/lailaps-app/macos/Info.plist
cargo build --release -p lailaps-cli
cargo build --release -p lailaps-app --features tauri/custom-protocol

app="$1/Lailaps.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/geonames"
cp crates/lailaps-app/macos/Info.plist "$app/Contents/"
cp target/release/lailaps target/release/lailaps-app "$app/Contents/MacOS/"
cp assets/geonames/cities15000_enriched.tsv.gz assets/geonames/ATTRIBUTION.md "$app/Contents/Resources/geonames/"
cp LICENSE "$app/Contents/Resources/"
python3 crates/lailaps-app/macos/licenses.py >"$app/Contents/Resources/THIRD_PARTY_LICENSES.txt"

icons=$(mktemp -d)/icon.iconset
mkdir "$icons"
for s in 16 32 128 256 512; do
	sips -z $s $s crates/lailaps-app/icons/icon.png --out "$icons/icon_${s}x$s.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/icon.icns"
rm -r "$(dirname "$icons")"

id=${SIGN_ID:-$(security find-identity -v -p codesigning | awk '/Developer ID Application|Apple Development/ {print $2; exit}')}
# Apple only notarizes the hardened runtime. It needs the entitlements for the Photos library and the Photos app.
for f in "$app/Contents/MacOS/lailaps" "$app"; do
	codesign --force --options runtime --entitlements crates/lailaps-app/macos/entitlements.plist --sign "${id:--}" "$f"
done
codesign --verify --strict "$app"
echo "==> $app"
