#!/bin/bash
# Builds dist/Margin.app for Apple silicon and Intel, and packs it as dist/Margin-macos.zip.
# Runs on a Mac with Rust and Xcode's command line tools.
#
# MACOS_CERT_P12 (base64) and MACOS_CERT_PASSWORD: the certificate to sign with. Without them the app is
# signed "ad hoc": it runs, but macOS forgets its Accessibility permission with every new build.
# See docs/signing.md.
set -euo pipefail
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=13.0
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
targets=(aarch64-apple-darwin x86_64-apple-darwin)
binaries=()
for t in "${targets[@]}"; do
  cargo build --release --locked --target "$t"
  binaries+=("target/$t/release/margin")
done

app=dist/Margin.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/margin" "${binaries[@]}"
sed "s/VERSION/$version/" mac/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

icons=$(mktemp -d)/Margin.iconset
mkdir -p "$icons"
for size in 16 32 128 256; do
  sips -z $size $size docs/images/logo.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) docs/images/logo.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Margin.icns"

identity=-
if [ -n "${MACOS_CERT_P12:-}" ]; then
  # a keychain of its own, gone when the script ends
  keys=$(mktemp -d)
  trap 'security delete-keychain "$keys/sign.keychain-db" 2>/dev/null; rm -rf "$keys"' EXIT
  pass=$(openssl rand -hex 16)
  printf %s "$MACOS_CERT_P12" | base64 --decode > "$keys/cert.p12"
  security create-keychain -p "$pass" "$keys/sign.keychain-db"
  security unlock-keychain -p "$pass" "$keys/sign.keychain-db"
  security import "$keys/cert.p12" -k "$keys/sign.keychain-db" -P "${MACOS_CERT_PASSWORD:-}" -T /usr/bin/codesign
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pass" "$keys/sign.keychain-db" >/dev/null
  security list-keychains -d user -s "$keys/sign.keychain-db" $(security list-keychains -d user | tr -d '"')
  identity=$(security find-identity -p codesigning "$keys/sign.keychain-db" | sed -n 's/^ *1) \([0-9A-F]*\) .*/\1/p' | head -n 1)
  [ -n "$identity" ] || { echo "no signing identity in MACOS_CERT_P12"; exit 1; }
fi
codesign --force --sign "$identity" "$app"
codesign --verify --strict --verbose=2 "$app"
codesign --display --requirements - "$app"

(cd dist && rm -f Margin-macos.zip && ditto -c -k --keepParent Margin.app Margin-macos.zip \
  && shasum -a 256 Margin-macos.zip > Margin-macos.zip.sha256)
ls -l dist
