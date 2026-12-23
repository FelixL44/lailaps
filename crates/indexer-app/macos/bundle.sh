#!/bin/sh
# Builds "Indexer Pur.app" for this Mac into the folder $1.
# SIGN_ID: signing identity; "-" = unsigned (ad hoc). With a real one, macOS keeps the Keychain and
# folder permissions across rebuilds; unsigned builds are asked again every time.
set -eu
cd "$(dirname "$0")/../../.."
plutil -lint -s crates/indexer-app/macos/Info.plist
cargo build --release -p indexer-cli
cargo build --release -p indexer-app --features tauri/custom-protocol

app="$1/Indexer Pur.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/geonames"
cp crates/indexer-app/macos/Info.plist "$app/Contents/"
cp target/release/indexer-pur target/release/indexer-pur-app "$app/Contents/MacOS/"
cp assets/geonames/cities15000_enriched.tsv.gz "$app/Contents/Resources/geonames/"

icons=$(mktemp -d)/icon.iconset
mkdir "$icons"
for s in 16 32 128 256 512; do
	sips -z $s $s crates/indexer-app/icons/icon.png --out "$icons/icon_${s}x$s.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/icon.icns"
rm -r "$(dirname "$icons")"

id=${SIGN_ID:-$(security find-identity -v -p codesigning | awk '/Developer ID Application|Apple Development/ {print $2; exit}')}
codesign --force --sign "${id:--}" "$app/Contents/MacOS/indexer-pur"
codesign --force --sign "${id:--}" "$app"
codesign --verify --strict "$app"
echo "==> $app"
