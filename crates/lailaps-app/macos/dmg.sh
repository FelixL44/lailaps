#!/bin/sh
# Builds target/dmg/Lailaps-<version>.dmg for the download: signed, checked by Apple (notarized) and stapled.
# NOTARY_PROFILE: keychain profile of `xcrun notarytool store-credentials`. Without it: a test DMG, not for others.
set -eu
cd "$(dirname "$0")/../../.."
out=target/dmg
rm -rf "$out"
mkdir -p "$out/content"
# Its build script does not notice a changed MACOSX_DEPLOYMENT_TARGET (.cargo/config.toml).
cargo clean --release -p llama-cpp-sys-2
crates/lailaps-app/macos/bundle.sh "$out/content"
app="$out/content/Lailaps.app"

for b in lailaps lailaps-app; do
	min=$(vtool -show-build "$app/Contents/MacOS/$b" | awk '/minos/ {print $2}')
	[ "$min" = "$(plutil -extract LSMinimumSystemVersion raw "$app/Contents/Info.plist")" ] ||
		{ echo "$b is built for macOS $min, not for the version in Info.plist."; exit 1; }
done

dmg="$out/Lailaps-$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist").dmg"
ln -s /Applications "$out/content/Applications"
hdiutil create -quiet -volname Lailaps -srcfolder "$out/content" -fs HFS+ -format ULMO "$dmg"

if [ -z "${NOTARY_PROFILE:-}" ]; then
	echo "==> $dmg (test only: not notarized, NOTARY_PROFILE is missing)"
	exit 0
fi
codesign --sign "${SIGN_ID:-Developer ID Application}" --timestamp "$dmg"
# The accelerated upload timed out twice, the plain one works.
xcrun notarytool submit "$dmg" --keychain-profile "$NOTARY_PROFILE" --no-s3-acceleration --wait
xcrun stapler staple "$dmg"
spctl --assess --type open --context context:primary-signature -v "$dmg"
echo "==> $dmg"
