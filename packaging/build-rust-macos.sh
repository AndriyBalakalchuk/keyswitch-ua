#!/usr/bin/env bash
# Build the macOS application bundle for KeySwitch UA from the Rust workspace,
# supporting native or cross-architecture builds (arm64 / x86_64) via Apple's universal SDK.
#
# Usage: packaging/build-rust-macos.sh [output-directory] [arm64|x86_64]
set -euo pipefail

project_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
output_dir="${1:-$project_dir/dist}"
architecture="${2:-$(uname -m)}"
case "$architecture" in
    arm64)  rust_target="aarch64-apple-darwin" ;;
    x86_64) rust_target="x86_64-apple-darwin" ;;
    *)
        printf 'Unsupported macOS architecture: %s (expected arm64 or x86_64)\n' "$architecture" >&2
        exit 1
        ;;
esac

version="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$project_dir/Cargo.toml" | head -n 1)"
minimum_macos="13.0"
sign_identity="${KEYSWITCH_SIGN_IDENTITY:-}"
sign_keychain="${KEYSWITCH_SIGN_KEYCHAIN:-}"
bundle_identifier="io.github.andriybalakalchuk.KeySwitchUA"
app_name="KeySwitch"
display_name="KeySwitch UA"
native_output="$output_dir/macos-native-$architecture"
bundle="$native_output/$app_name.app"

# shellcheck source=packaging/macos-signing.sh
source "$project_dir/packaging/macos-signing.sh"

if [[ "$(uname -s)" != "Darwin" ]]; then
    printf 'This build runs on macOS only.\n' >&2
    exit 1
fi

export MACOSX_DEPLOYMENT_TARGET="$minimum_macos"
cargo build --release --locked -p ks-mac --target "$rust_target" --manifest-path "$project_dir/Cargo.toml"

rm -rf "$native_output"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources/resources" "$bundle/Contents/Resources/licenses"
cp "$project_dir/target/$rust_target/release/$app_name" "$bundle/Contents/MacOS/$app_name"
strip -x "$bundle/Contents/MacOS/$app_name"
cp "$project_dir"/resources/keyswitch*.svg "$bundle/Contents/Resources/resources/"
cp "$project_dir/packaging/macos/AppIcon.icns" "$bundle/Contents/Resources/AppIcon.icns"
cp "$project_dir/LICENSE" "$bundle/Contents/Resources/licenses/LICENSE.KeySwitch.txt"
if [[ -f "$project_dir/packaging/third-party-licenses/macos.txt" ]]; then
    cp "$project_dir/packaging/third-party-licenses/macos.txt" "$bundle/Contents/Resources/licenses/third-party-rust.txt"
fi

cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDisplayName</key><string>$display_name</string>
    <key>CFBundleExecutable</key><string>$app_name</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleIdentifier</key><string>$bundle_identifier</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>$display_name</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>$minimum_macos</string>
    <key>LSMultipleInstancesProhibited</key><true/>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>GNU GPL-3.0-or-later</string>
</dict>
</plist>
PLIST
plutil -lint "$bundle/Contents/Info.plist" >/dev/null

built_for="$(otool -l "$bundle/Contents/MacOS/$app_name" | awk '/cmd LC_BUILD_VERSION/ { b = 1 } b && $1 == "minos" { print $2; exit }')"
if [[ "$(printf '%s\n%s\n' "$built_for" "$minimum_macos" | sort -V | tail -n 1)" != "$minimum_macos" ]]; then
    printf 'The bundle needs macOS %s, newer than %s.\n' "$built_for" "$minimum_macos" >&2
    exit 1
fi

# Signing. macOS keeps the Accessibility permission for the designated requirement of the program, so every build must
# carry the same one, or each update asks for the permission again:
#   - with an identity (KEYSWITCH_SIGN_IDENTITY: a Developer ID or the self-signed "KeySwitch UA Signing" certificate,
#     see packaging/macos-signing-certificate.sh), the requirement names the bundle identifier and the certificate;
#   - without one, the bundle is signed ad hoc with a requirement that names the bundle identifier only. An ad hoc
#     signature with no requirement of its own would be bound to the hash of this very build.
if [[ -n "$sign_identity" ]]; then
    keychain_arguments=()
    [[ -n "$sign_keychain" ]] && keychain_arguments+=(--keychain "$sign_keychain")
    timestamp_arguments=(--timestamp=none)
    # Only Apple's certificates get a secure timestamp, and notarization needs one.
    [[ "$sign_identity" == "Developer ID Application:"* ]] && timestamp_arguments=(--timestamp)
    run_signing codesign --force --options runtime "${timestamp_arguments[@]}" \
        ${keychain_arguments[@]+"${keychain_arguments[@]}"} \
        --sign "$sign_identity" "$bundle"
else
    codesign --force --sign - -r="designated => identifier \"$bundle_identifier\"" "$bundle"
fi
codesign --verify --strict --deep --verbose=2 "$bundle"
codesign -d -r- "$bundle" 2>&1 | sed -n 's/^designated => /Requirement: /p'

archive="$output_dir/${app_name}-${version}-macos-${architecture}.zip"
rm -f "$archive"
ditto -c -k --keepParent "$bundle" "$archive"

printf '\nBundle:  %s (%s)\n' "$bundle" "$(du -sh "$bundle" | cut -f1)"
printf 'Archive: %s (%s, %s)\n' "$archive" "$architecture" "$(du -h "$archive" | cut -f1)"
if [[ -n "$sign_identity" ]]; then
    printf 'Signed:  %s with %s\n' "$(codesign -dv "$bundle" 2>&1 | sed -n 's/^Identifier=//p')" "$sign_identity"
else
    printf 'Signed:  ad hoc (no KEYSWITCH_SIGN_IDENTITY); the requirement names the bundle identifier only\n'
fi
