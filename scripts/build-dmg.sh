#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="${1:-0.11.0}"
ARCH="$(uname -m)"
APP_PATH="dist/QingYu.app"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
export -n SIGN_IDENTITY NOTARY_PROFILE

# Reject invalid release combinations before touching existing artifacts.
if [[ -n "$NOTARY_PROFILE" && "$SIGN_IDENTITY" == "-" ]]; then
  echo "公证须指定 Developer ID Application 证书" >&2
  exit 1
fi
if [[ $# -gt 2 || ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "用法: $0 [版本号] [--rebuild|--reuse-app]" >&2
  exit 2
fi
case "${2:-}" in
  --reuse-app)
    if [[ "$SIGN_IDENTITY" != "-" || ! -d "$APP_PATH" ]]; then
      echo "仅本地打包可复用已构建的应用，开发者签名须重新构建" >&2
      exit 2
    fi
    ;;
  ""|--rebuild) SIGN_IDENTITY="$SIGN_IDENTITY" "$ROOT/scripts/build-app.sh" release ;;
  *) echo "未知打包选项" >&2; exit 2 ;;
esac

codesign --verify --deep --strict "$APP_PATH"
if [[ "$(plutil -extract CFBundleShortVersionString raw "$APP_PATH/Contents/Info.plist")" != "$VERSION" ]]; then
  echo "DMG 版本与应用版本不一致，请先重新构建对应版本" >&2
  exit 1
fi

DMG_NAME="QingYu-v${VERSION}-${ARCH}.dmg"
# Publish atomically only after all requested checks, including notarization.
FINAL_PATH="$ROOT/dist/$DMG_NAME"
WORK_DIR="$(mktemp -d "dist/.qingyu-dmg.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT
STAGE_DIR="$WORK_DIR/contents"
mkdir "$STAGE_DIR"
DMG_PATH="$WORK_DIR/$DMG_NAME"

submit_for_notarization() {
  local artifact="$1"
  xcrun notarytool submit "$artifact" --keychain-profile "$NOTARY_PROFILE" --wait \
    --output-format plist > "$WORK_DIR/notary.plist"
  if [[ "$(plutil -extract status raw "$WORK_DIR/notary.plist")" != "Accepted" ]]; then
    echo "公证未获通过，未发布新镜像" >&2
    exit 1
  fi
}

cp -R "$APP_PATH" "$STAGE_DIR/QingYu.app"
if [[ -n "$NOTARY_PROFILE" ]]; then
  echo "==> 提交应用公证并装订票据..."
  ditto -c -k --keepParent "$STAGE_DIR/QingYu.app" "$WORK_DIR/QingYu.zip"
  submit_for_notarization "$WORK_DIR/QingYu.zip"
  xcrun stapler staple "$STAGE_DIR/QingYu.app"
  xcrun stapler validate "$STAGE_DIR/QingYu.app"
fi
ln -s /Applications "$STAGE_DIR/Applications"

cat > "$STAGE_DIR/安装说明.txt" <<'TXT'
清语输入法 (QingYu · TaroVoice) 安装说明
========================================

1. 将「QingYu.app」拖入右侧的「Applications（应用程序）」文件夹。
2. 在「应用程序」中双击打开「清语输入法」。
   - 若提示「无法验证开发者」（本地/开源自签构建常见提示）：
     右键点击 QingYu.app → 选择「打开」→ 再次点击「打开」，
     或在「系统设置 → 隐私与安全性」底部点击「仍要打开」。
3. 首次打开会弹出 3 步快速上手向导：
   - 第 1 步：选「本机识别」复用现有服务，或为 Paraformer（省内存）、SenseVoice、X-ASR（中英流式）或千问复制安装提示词。也可使用自己的密钥连接在线服务。
   - 第 2 步：选择快捷键（默认 ⌥ Space，带右 Ctrl 的键盘还可选双击），按需允许「麦克风」和「辅助功能（自动上屏）」权限；也可以先跳过，以后在「权限与隐私」里再开。
   - 第 3 步：开始说话！

详细文档与在线 API Key 获取指引：
https://github.com/cloveric/tarovoice
TXT

echo "==> 正在制作 DMG: $DMG_NAME ..."
hdiutil create \
  -volname "清语输入法 ${VERSION}" \
  -srcfolder "$STAGE_DIR" \
  -ov \
  -format UDZO \
  -imagekey zlib-level=9 \
  "$DMG_PATH" >/dev/null

if [[ "$SIGN_IDENTITY" != "-" ]]; then
  echo "==> 使用开发者证书签名 DMG..."
  codesign --force --sign "$SIGN_IDENTITY" --timestamp "$DMG_PATH"
  codesign --verify --strict -R='anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists' "$DMG_PATH"
fi

if [[ -n "$NOTARY_PROFILE" ]]; then
  echo "==> 提交 Apple 公证..."
  submit_for_notarization "$DMG_PATH"
  echo "==> 装订公证票据（staple）..."
  xcrun stapler staple "$DMG_PATH"
  xcrun stapler validate "$DMG_PATH"
  spctl -a -t open --context context:primary-signature "$DMG_PATH"
fi

if ! hdiutil verify "$DMG_PATH" >/dev/null 2>&1; then
  echo "镜像校验失败，未发布新镜像" >&2
  exit 1
fi
SHA="$(shasum -a 256 "$DMG_PATH" | awk '{print $1}')"
mv -f "$DMG_PATH" "$FINAL_PATH"
echo "==> 打包完成: $DMG_NAME ($(du -h "$FINAL_PATH" | awk '{print $1}'))"
echo "    SHA-256: $SHA"
