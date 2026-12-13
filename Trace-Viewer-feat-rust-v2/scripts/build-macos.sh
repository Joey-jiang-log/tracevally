#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="$ROOT/dist"
PACKAGE_DMG=0
OFFLINE_FLAG="--offline"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dmg)
      PACKAGE_DMG=1
      shift
      ;;
    --online)
      OFFLINE_FLAG=""
      shift
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    *)
      OUT_DIR="$1"
      shift
      ;;
  esac
done

APP_NAME="Trace Valley"
APP="$OUT_DIR/${APP_NAME}.app"
BUILD_NUMBER="${TRACE_VALLEY_BUILD_NUMBER:-3}"
VERSION="${TRACE_VALLEY_VERSION:-0.2.0}"
# Oldest macOS the app runs on; without -target, swiftc builds for the build Mac's own version.
MIN_MACOS="13.0"

# A DMG goes to other people's Macs, so it carries Apple Silicon and Intel code; a plain dev build stays native.
if [[ "$PACKAGE_DMG" -eq 1 ]]; then ARCHS=(arm64 x86_64); else ARCHS=("$(uname -m)"); fi
rust_triple() { [[ "$1" == arm64 ]] && echo aarch64-apple-darwin || echo x86_64-apple-darwin; }
# Where cargo leaves a binary: one folder per chip for a DMG build, the usual target/release otherwise.
rust_out() {
  if [[ "$PACKAGE_DMG" -eq 1 ]]; then echo "$ROOT/target/$(rust_triple "$1")/release/$2"; else echo "$ROOT/target/release/$2"; fi
}

echo "==> Building Rust release binaries (trace-server + recall-cli) for ${ARCHS[*]}..."
# Panic messages name source paths; keep the builder's home folder out of shipped binaries.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~"
# Rust's own default for Intel is macOS 10.12, whose older load command the minos check below can't read.
export MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS"
CARGO="${CARGO:-$(command -v cargo || echo "$HOME/.cargo/bin/cargo")}"
cargo_build() { "$CARGO" build --release ${OFFLINE_FLAG:+"$OFFLINE_FLAG"} --manifest-path "$ROOT/Cargo.toml" --bins "$@"; }
if [[ "$PACKAGE_DMG" -eq 1 ]]; then
  # The Intel target needs `rustup target add x86_64-apple-darwin` once; cargo names that command if it's missing.
  for arch in "${ARCHS[@]}"; do cargo_build --target "$(rust_triple "$arch")"; done
else
  cargo_build
fi

echo "==> Generating native macOS HIG AppIcon.icns..."
mkdir -p /tmp/swift-module-cache "$OUT_DIR"
ICON_WORK="$(mktemp -d /tmp/trace-valley-icon.XXXXXX)"
trap 'rm -rf "$ICON_WORK"' EXIT

swiftc -O \
  -module-cache-path /tmp/swift-module-cache \
  -framework AppKit -framework CoreGraphics \
  "$ROOT/apps/desktop/macos/generate_icon.swift" \
  -o "$ICON_WORK/generate_icon"

"$ICON_WORK/generate_icon" "$ICON_WORK/AppIcon.iconset" \
  --icns "$ICON_WORK/AppIcon.icns" \
  --icon-sheet /tmp/trace-valley-icon-sheet.png \
  --mascot-sheet /tmp/trace-valley-mascot-sheet.png

if /usr/bin/iconutil -c icns "$ICON_WORK/AppIcon.iconset" -o "$ICON_WORK/AppIcon.iconutil.icns" 2>/dev/null; then
  mv "$ICON_WORK/AppIcon.iconutil.icns" "$ICON_WORK/AppIcon.icns"
fi

echo "==> Assembling standalone macOS app bundle (${APP_NAME}.app)..."
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

SHELL_SLICES=()
for arch in "${ARCHS[@]}"; do
  swiftc -O -parse-as-library \
    -target "${arch}-apple-macos${MIN_MACOS}" \
    -module-cache-path /tmp/swift-module-cache \
    -framework AppKit -framework WebKit -framework CoreGraphics -framework ServiceManagement -framework UserNotifications \
    "$ROOT/apps/desktop/macos/TraceValleyApp.swift" \
    "$ROOT/apps/desktop/macos/LiveSessions.swift" \
    -o "$ICON_WORK/shell-$arch"
  SHELL_SLICES+=("$ICON_WORK/shell-$arch")
done
lipo -create "${SHELL_SLICES[@]}" -output "$APP/Contents/MacOS/${APP_NAME}"

cp "$ICON_WORK/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
for name in trace-server recall-cli; do
  slices=()
  for arch in "${ARCHS[@]}"; do slices+=("$(rust_out "$arch" "$name")"); done
  lipo -create "${slices[@]}" -output "$APP/Contents/Resources/$name"
done
chmod +x "$APP/Contents/Resources/trace-server" "$APP/Contents/Resources/recall-cli"

for bin in "$APP/Contents/MacOS/${APP_NAME}" "$APP/Contents/Resources/trace-server" "$APP/Contents/Resources/recall-cli"; do
  for arch in "${ARCHS[@]}"; do
    # vtool fails when a chip's slice is missing, which stops the build here.
    minos="$(vtool -arch "$arch" -show-build "$bin" | awk '$1 == "minos" { print $2 }')"
    if [[ -z "$minos" || "$(printf '%s\n' "$minos" "$MIN_MACOS" | sort -V | tail -1)" != "$MIN_MACOS" ]]; then
      echo "error: ${bin##*/} ($arch) needs macOS ${minos:-unknown}, but the app promises macOS ${MIN_MACOS}" >&2
      exit 1
    fi
  done
done

# Shown under macOS's "Trace Valley wants to access files in <folder>" prompt. It comes from the AI CLIs the
# server starts (they look at skill folders, which may link into these folders) or from installing config/skills
# into a project there. The last sentence was measured 2026-12-12 for Codex and Claude with the three folders
# blocked; Gemini was not tested, so it is not named.
FOLDER_WHY="用 AI 判断、整理时，Trace Valley 会启动你电脑上的 Codex 或 Claude，它们可能会读到放在这里的技能；往这里的项目里装配置或技能也要用到。不允许的话，AI 判断照常能用。"

cat > "$APP/Contents/Info.plist" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>CFBundleDisplayName</key><string>${APP_NAME}</string>
  <key>CFBundleExecutable</key><string>${APP_NAME}</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIdentifier</key><string>com.tracevalley.desktop</string>
  <key>CFBundleName</key><string>${APP_NAME}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${BUILD_NUMBER}</string>
  <key>LSMinimumSystemVersion</key><string>${MIN_MACOS}</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key>
  <dict><key>NSAllowsLocalNetworking</key><true/></dict>
  <key>NSDesktopFolderUsageDescription</key><string>${FOLDER_WHY}</string>
  <key>NSDocumentsFolderUsageDescription</key><string>${FOLDER_WHY}</string>
  <key>NSDownloadsFolderUsageDescription</key><string>${FOLDER_WHY}</string>
  <key>NSAppleEventsUsageDescription</key><string>点击桌宠会话时，Trace Valley 需要切换到终端或 iTerm2 中对应的会话标签页。</string>
</dict>
</plist>
EOF

plutil -lint "$APP/Contents/Info.plist" >/dev/null
codesign --force --deep --sign - "$APP"

echo "==> Built standalone macOS app:"
du -sh "$APP"
echo "    $APP"

if [[ "$PACKAGE_DMG" -eq 1 ]]; then
  echo "==> Packaging TraceValley-macOS.dmg and TraceValley-macOS.zip..."
  DMG_PATH="$OUT_DIR/TraceValley-macOS.dmg"
  ZIP_PATH="$OUT_DIR/TraceValley-macOS.zip"
  STAGING="$ICON_WORK/dmg-stage"
  mkdir -p "$STAGING"
  cp -R "$APP" "$STAGING/"
  ln -s /Applications "$STAGING/Applications"
  # The app is signed ad hoc, not notarized, so macOS blocks its first open on another Mac. This says how to get past it.
  cat > "$STAGING/打不开先看这里.txt" << 'NOTE'
怎么打开 Trace Valley

1. 把 Trace Valley 拖进旁边的「应用程序」文件夹。
2. 双击打开。第一次 macOS 会拦一下，说无法验证这个 App：因为它还没在苹果那里做公证，不是坏了。点「完成」。
3. 打开「系统设置」→「隐私与安全性」，往下翻到提到 Trace Valley 的那一行，点「仍要打开」，再输入开机密码。以后就能直接打开了。

不想点设置的话，也可以在「终端」里运行这一行，效果一样：
xattr -dr com.apple.quarantine "/Applications/Trace Valley.app"

它读的是你用 Claude Code、Codex 等 AI 编程工具留在这台电脑上的记录。
想让 AI 帮你判断每件事做没做成，需要电脑上装好并登录 Codex、Claude Code 或 Gemini 的命令行；判断时，相关记录会经由它们发给对应的 AI 服务。
NOTE
  rm -f "$DMG_PATH" "$ZIP_PATH" "$OUT_DIR/SHA256SUMS.txt"

  hdiutil create \
    -volname "$APP_NAME" \
    -srcfolder "$STAGING" \
    -ov -format UDZO \
    "$DMG_PATH" >/dev/null

  ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP_PATH"
  (cd "$OUT_DIR" && shasum -a 256 "TraceValley-macOS.dmg" "TraceValley-macOS.zip" > SHA256SUMS.txt)
  ls -lh "$DMG_PATH" "$ZIP_PATH" "$OUT_DIR/SHA256SUMS.txt"
fi
