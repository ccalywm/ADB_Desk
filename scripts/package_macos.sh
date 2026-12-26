#!/usr/bin/env bash
# ADB Desk macOS 正式版打包脚本：生成标准 .app（无终端窗口、含真实二进制与图标）。
# 用法：bash scripts/package_macos.sh
# 产物：dist/ADB Desk.app，双击 .app 或 `open "dist/ADB Desk.app"` 启动。
#
# 说明（用户 2026-12-25）：
# 1) 图标由仓库根目录 icon.jpg 用 macOS 自带 sips + iconutil 生成 AppIcon.icns；
# 2) Contents/MacOS 下直接放真实 Mach-O 二进制（CFBundleExecutable=adb-desk），
#    不放 shell 包装脚本——否则 Finder 启动 .app 时会附带终端窗口；
# 3) 内置 tools/scrcpy 复制到 Contents/MacOS/tools（运行时按 exe 同级查找）。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APP_NAME="ADB Desk"
BUNDLE_ID="com.itc.adbdesk"
BIN_NAME="adb-desk"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
[ -n "$VERSION" ] || VERSION="1.0.0"

echo "==> cargo build --release"
cargo build --release

DIST="$ROOT/dist"
APP="$DIST/$APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

# 真实可执行文件直接作为 CFBundleExecutable
cp "$ROOT/target/release/$BIN_NAME" "$APP/Contents/MacOS/$BIN_NAME"
chmod +x "$APP/Contents/MacOS/$BIN_NAME"

# 自带工具（build.rs 解压到 target/release/tools）
if [ -d "$ROOT/target/release/tools" ]; then
  cp -R "$ROOT/target/release/tools" "$APP/Contents/MacOS/tools"
fi

# 由 icon.jpg 生成 AppIcon.icns
ICON_SRC="$ROOT/icon.jpg"
if [ -f "$ICON_SRC" ]; then
  ICONSET="$DIST/AppIcon.iconset"
  rm -rf "$ICONSET"
  mkdir -p "$ICONSET"
  for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
  rm -rf "$ICONSET"
else
  echo "警告：未找到 $ICON_SRC，跳过 AppIcon.icns 生成"
fi

# 标准 APPL 应用包标记文件
printf 'APPL????' > "$APP/Contents/PkgInfo"

# 标准 APPL 应用包 Info.plist（不设置 LSUIElement，保留 Dock 与菜单栏）
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>zh_CN</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>${BIN_NAME}</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>10.15</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

# ---- 代码签名（修复「文件已损坏」） ----
# 先清除扩展属性（quarantine 等）再签名，避免签完后再改文件属性。
xattr -cr "$APP" 2>/dev/null || true

# 1) 逐个 ad-hoc 签名内置 tools 中所有 Mach-O（adb / scrcpy 等）：
#    `codesign --deep` 对 Contents/MacOS/tools 这类非标准嵌套目录可能漏签，
#    导致整包校验失败，macOS 提示「文件已损坏」。
if [ -d "$APP/Contents/MacOS/tools" ]; then
  while IFS= read -r -d '' f; do
    if file "$f" 2>/dev/null | grep -q "Mach-O"; then
      codesign --force --sign - --timestamp=none "$f" >/dev/null
    fi
  done < <(find "$APP/Contents/MacOS/tools" -type f -print0)
fi

# 2) 主程序与整个 bundle 签名；不再静默吞掉失败
codesign --force --sign - --timestamp=none "$APP/Contents/MacOS/$BIN_NAME"
if ! codesign --force --deep --sign - --timestamp=none "$APP"; then
  echo "警告：codesign --deep 失败，尝试对主包单独重签..."
  codesign --force --sign - --timestamp=none "$APP"
fi

# 3) 严格校验签名；失败立即报错退出（不产出看似正常但会被判损坏的包）
if ! codesign --verify --deep --strict --verbose=2 "$APP"; then
  echo "错误：代码签名校验失败，请把以上 codesign 报错内容反馈给开发者。"
  exit 1
fi

# 4) 再次清除 quarantine（只清隔离属性，不动签名相关扩展属性）
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true

echo "已生成：$APP"
echo "请用 Finder 双击 .app 或执行：open \"$APP\"（不要直接运行 Contents/MacOS/$BIN_NAME）"
echo "说明：本包为本地 ad-hoc 签名（未做 Apple 公证）。"
echo "      若把 .app 压缩/通过网络传到其他 Mac 后首次打开提示「已损坏」或「无法验证开发者」，"
echo "      在本机终端执行：xattr -dr com.apple.quarantine \"/Applications/ADB Desk.app\""
echo "      （或右键 .app → 打开；不要删除应用）。"
