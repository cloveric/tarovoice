#!/usr/bin/env bash
# Offline staging only. Never use the release DMG or overwrite the project's dist/.
set -euo pipefail
umask 077
unset SIGN_IDENTITY NOTARY_PROFILE
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p .build
STAGE="$(mktemp -d "$ROOT/.build/store-check.XXXXXX")"
echo "预检目录 $STAGE"
mkdir -p "$STAGE"/{tmp,scripts,docs/assets}
export TMPDIR="$STAGE/tmp/" QINGYU_DATA_DIR="$STAGE/test-data"

swiftc -parse-as-library -swift-version 6 scripts/store/NativeCommitProbe.swift -o "$STAGE/native-probe"
"$STAGE/native-probe"

# Stage the current sources, including the uncommitted UI, without credentials or personal data.
cp Package.swift "$STAGE/"
cp scripts/build-app.sh scripts/com.tarobird.qingyu.local-asr.plist "$STAGE/scripts/"
cp docs/assets/app-icon-macos{,-small}.png "$STAGE/docs/assets/"
ditto Sources "$STAGE/Sources"
ditto Tests "$STAGE/Tests"
cd "$STAGE"
SIGN_IDENTITY=- ./scripts/build-app.sh release
APP=dist/QingYu.app
INFO="$APP/Contents/Info.plist"
plutil -lint "$INFO"
test -s "$APP/Contents/Resources/AppIcon.icns"
for key in CFBundleIdentifier CFBundleShortVersionString CFBundleVersion NSMicrophoneUsageDescription LSApplicationCategoryType; do
    test -n "$(plutil -extract "$key" raw -o - "$INFO")"
done

# Render only the isolated, ad hoc standalone binary, never the sandbox probe.
"$APP/Contents/MacOS/QingYuApp" --render-previews "$STAGE/previews"
for name in sandbox lexicon engines; do
    file="previews/store-draft-$name.png"
    sips -g pixelWidth -g pixelHeight "$file" > "$STAGE/size.txt"
    grep -q 'pixelWidth: 2560$' "$STAGE/size.txt"
    grep -q 'pixelHeight: 1600$' "$STAGE/size.txt"
done

PROBE="SandboxProbe.app"
ditto "$APP" "$PROBE"
ENTITLEMENTS="$ROOT/scripts/store/QingYu.entitlements"
plutil -lint "$ENTITLEMENTS"
codesign --force --sign - --timestamp=none --options runtime --entitlements "$ENTITLEMENTS" "$PROBE"
codesign --verify --deep --strict "$PROBE"
codesign -d --entitlements - --xml "$PROBE" > probe.plist
for key in app-sandbox device.audio-input network.client files.user-selected.read-write; do
    test "$(/usr/libexec/PlistBuddy -c "Print :com.apple.security.$key" probe.plist)" = true
done

nm -u "$PROBE/Contents/MacOS/QingYuApp" > imports.txt
{
    echo "已检查本地 release 构建、图标、截图尺寸和沙盒临时签名。未启动沙盒副本。"
    echo "上架状态为待验证，禁止将此目录用作送审包。"
    if grep -Eq '(_AXUIElement|_AXIsProcessTrusted|_CGEventPost)' imports.txt; then
        echo "阻塞项：当前二进制仍依赖辅助功能或模拟按键，需要验证并分离跨应用上屏路径。"
    fi
    if grep -q 'addGlobalMonitorForEvents' Sources/QingYuApp/HotkeyManager.swift; then
        echo "待验证：右 Option 监听和普通组合键需要分别在沙盒内实测。"
    fi
    echo "还需验证首次识别、权限、文件访问、数据迁移和隐私声明。"
} | tee STORE-STATUS.txt
