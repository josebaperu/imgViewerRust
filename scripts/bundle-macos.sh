#!/bin/zsh
# Build a release binary and wrap it as dist/ImgViewer.app.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release

APP="dist/ImgViewer.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp target/release/imgviewer "$APP/Contents/MacOS/ImgViewer"
chmod +x "$APP/Contents/MacOS/ImgViewer"

ICONSET="dist/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
python3 scripts/make_icon.py "dist/icon-1024.png"
sips -z 16 16 dist/icon-1024.png --out "$ICONSET/icon_16x16.png" >/dev/null
sips -z 32 32 dist/icon-1024.png --out "$ICONSET/icon_16x16@2x.png" >/dev/null
sips -z 32 32 dist/icon-1024.png --out "$ICONSET/icon_32x32.png" >/dev/null
sips -z 64 64 dist/icon-1024.png --out "$ICONSET/icon_32x32@2x.png" >/dev/null
sips -z 128 128 dist/icon-1024.png --out "$ICONSET/icon_128x128.png" >/dev/null
sips -z 256 256 dist/icon-1024.png --out "$ICONSET/icon_128x128@2x.png" >/dev/null
sips -z 256 256 dist/icon-1024.png --out "$ICONSET/icon_256x256.png" >/dev/null
sips -z 512 512 dist/icon-1024.png --out "$ICONSET/icon_256x256@2x.png" >/dev/null
sips -z 512 512 dist/icon-1024.png --out "$ICONSET/icon_512x512.png" >/dev/null
cp dist/icon-1024.png "$ICONSET/icon_512x512@2x.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET" dist/icon-1024.png

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>ImgViewer</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.josebaperu.imgviewer</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>ImgViewer</string>
  <key>CFBundleDisplayName</key>
  <string>ImgViewer</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0.4</string>
  <key>CFBundleVersion</key>
  <string>5</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.photography</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>JPEG image</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.jpeg</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>jpg</string>
        <string>jpeg</string>
        <string>jpe</string>
        <string>jfif</string>
      </array>
      <key>CFBundleTypeMIMETypes</key>
      <array>
        <string>image/jpeg</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Image</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.image</string>
        <string>public.png</string>
        <string>public.heic</string>
        <string>public.heif</string>
        <string>public.tiff</string>
        <string>com.compuserve.gif</string>
        <string>org.webmproject.webp</string>
        <string>com.microsoft.bmp</string>
        <string>public.avif</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>png</string>
        <string>gif</string>
        <string>webp</string>
        <string>bmp</string>
        <string>tif</string>
        <string>tiff</string>
        <string>heic</string>
        <string>heif</string>
        <string>avif</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

printf 'APPL????' > "$APP/Contents/PkgInfo"
codesign --force --deep --sign - "$APP"
echo "Built $APP"
