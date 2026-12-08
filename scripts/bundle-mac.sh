#!/bin/bash
# Build dist/Image Viewer.app, a double-clickable Mac application.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

# This machine's default MacOSX 27 SDK cannot be linked by the installed ld.
sdk26="/Library/Developer/CommandLineTools/SDKs/MacOSX26.5.sdk"
if [[ -d "$sdk26" ]]; then
  export SDKROOT="$sdk26"
fi

cargo build --release

app="$root/dist/Image Viewer.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/release/imgviewer" "$app/Contents/MacOS/imgviewer"
cp "$root/macos/Info.plist" "$app/Contents/Info.plist"
iconset="$(mktemp -d)/AppIcon.iconset"
python3 "$root/scripts/make_icon.py" "$iconset"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$iconset")"
printf 'APPL????' > "$app/Contents/PkgInfo"
chmod +x "$app/Contents/MacOS/imgviewer"
codesign --force --sign - "$app"
echo "Built $app"
