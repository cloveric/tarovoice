#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

export -n SIGN_IDENTITY NOTARY_PROFILE
CONFIG="${1:-debug}"
if [[ "$CONFIG" != "debug" && "$CONFIG" != "release" ]]; then
  echo "用法: $0 [debug|release]" >&2
  exit 2
fi

echo "==> 编译 QingYuApp 与 qingyu-cli ($CONFIG)..."
swift build -c "$CONFIG" --product QingYuApp
swift build -c "$CONFIG" --product qingyu-cli

BIN_DIR="$(swift build -c "$CONFIG" --show-bin-path)"

APP_DIR="dist/QingYu.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
mkdir -p "$APP_DIR/Contents/Library/LaunchAgents"
cp scripts/com.tarobird.qingyu.local-asr.plist "$APP_DIR/Contents/Library/LaunchAgents/"

cp "$BIN_DIR/QingYuApp" "$APP_DIR/Contents/MacOS/QingYuApp"
cp "$BIN_DIR/qingyu-cli" "$ROOT/dist/qingyu-cli"
chmod +x "$APP_DIR/Contents/MacOS/QingYuApp" "$ROOT/dist/qingyu-cli"

# SwiftPM release binaries can retain absolute paths in the Mach-O debug map.
# Strip the copies before signing, keeping the build directory intact for debugging.
if [[ "$CONFIG" == "release" ]]; then
  xcrun strip -S "$APP_DIR/Contents/MacOS/QingYuApp" "$ROOT/dist/qingyu-cli"
  codesign --force --sign - "$ROOT/dist/qingyu-cli"
fi

if [[ -d "$BIN_DIR/QingYuIME_QingYuApp.bundle" ]]; then
  cp -R "$BIN_DIR/QingYuIME_QingYuApp.bundle" "$APP_DIR/Contents/Resources/"
fi
if [[ -f "$ROOT/Sources/QingYuApp/Resources/AppIcon.png" ]]; then
  cp "$ROOT/Sources/QingYuApp/Resources/AppIcon.png" "$APP_DIR/Contents/Resources/AppIcon.png"
fi

# macOS reads app names and privacy prompts from the main bundle.
for locale in zh-Hans en ja; do
  mkdir -p "$APP_DIR/Contents/Resources/$locale.lproj"
  cp "Sources/QingYuApp/Resources/$locale.lproj/InfoPlist.strings" "$APP_DIR/Contents/Resources/$locale.lproj/"
done

cat > "$APP_DIR/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh-Hans</string>
  <key>CFBundleLocalizations</key>
  <array><string>zh-Hans</string><string>en</string><string>ja</string></array>
  <key>CFBundleDisplayName</key>
  <string>清语输入法</string>
  <key>CFBundleExecutable</key>
  <string>QingYuApp</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.tarobird.qingyu</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>清语输入法</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.11.2</string>
  <key>CFBundleVersion</key>
  <string>41</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.productivity</string>
  <key>LSMinimumSystemVersion</key>
  <string>14.0</string>
  <key>LSUIElement</key>
  <false/>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>清语输入法仅在你主动触发语音输入时使用麦克风。默认仅发送至本机 127.0.0.1 语音识别服务；仅当你主动开启在线识别后，才会按你的选择发送至对应服务商，完成后立即清理临时录音。</string>
</dict>
</plist>
PLIST

# Generate AppIcon.icns. The small artwork has a larger silhouette and wider voice bars.
TMP_ICON="$(mktemp -d "$ROOT/.build/qingyu-icon.XXXXXX")"
trap 'rm -rf "$TMP_ICON"' EXIT
ICONSET="$TMP_ICON/AppIcon.iconset"
mkdir -p "$ICONSET"

MASTER_ICON="$ROOT/docs/assets/app-icon-macos.png"
SMALL_ICON="$ROOT/docs/assets/app-icon-macos-small.png"
[[ -f "$SMALL_ICON" ]] || SMALL_ICON="$MASTER_ICON"
if [[ -f "$MASTER_ICON" ]] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
  sips -z 16 16     "$SMALL_ICON" --out "$ICONSET/icon_16x16.png" >/dev/null
  sips -z 32 32     "$SMALL_ICON" --out "$ICONSET/icon_16x16@2x.png" >/dev/null
  sips -z 32 32     "$SMALL_ICON" --out "$ICONSET/icon_32x32.png" >/dev/null
  sips -z 64 64     "$MASTER_ICON" --out "$ICONSET/icon_32x32@2x.png" >/dev/null
  sips -z 128 128   "$MASTER_ICON" --out "$ICONSET/icon_128x128.png" >/dev/null
  sips -z 256 256   "$MASTER_ICON" --out "$ICONSET/icon_128x128@2x.png" >/dev/null
  sips -z 256 256   "$MASTER_ICON" --out "$ICONSET/icon_256x256.png" >/dev/null
  sips -z 512 512   "$MASTER_ICON" --out "$ICONSET/icon_256x256@2x.png" >/dev/null
  sips -z 512 512   "$MASTER_ICON" --out "$ICONSET/icon_512x512.png" >/dev/null
  cp "$MASTER_ICON" "$ICONSET/icon_512x512@2x.png"
  iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/AppIcon.icns"
elif "$APP_DIR/Contents/MacOS/QingYuApp" --render-icon "$ICONSET" && command -v iconutil >/dev/null 2>&1; then
  iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/AppIcon.icns" || true
fi

# Sign the app bundle.
# Default is ad-hoc (`-`) for local/CI builds. For public distribution, pass a
# Developer ID Application identity via `SIGN_IDENTITY="..."` (never hardcoded).
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
ENTITLEMENTS="$ROOT/scripts/QingYu.entitlements"

if [[ "$SIGN_IDENTITY" == "-" ]]; then
  codesign --force --deep --sign - "$APP_DIR"
else
  echo "==> 使用指定开发者证书签名（Hardened Runtime + Timestamp）..."
  if [[ -d "$APP_DIR/Contents/Resources/QingYuIME_QingYuApp.bundle" ]]; then
    codesign --force --sign "$SIGN_IDENTITY" --timestamp "$APP_DIR/Contents/Resources/QingYuIME_QingYuApp.bundle"
  fi
  # Signing the bundle signs its main executable and seals the resources.
  codesign --force --sign "$SIGN_IDENTITY" --options runtime --timestamp \
    --entitlements "$ENTITLEMENTS" \
    "$APP_DIR"
  codesign --verify --strict -R='anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists' "$APP_DIR"
fi

codesign --verify --deep --strict "$APP_DIR"

echo "==> 打包完成: $APP_DIR"
echo "    CLI 工具: dist/qingyu-cli"
