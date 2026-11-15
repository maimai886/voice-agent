#!/bin/zsh
# 打包 Mac 版：編譯兩個執行檔（光球、設定視窗），組成 dist/voice-agent.app。
# 編譯照規定放低優先權：最多 4 個工作、nice 19。
set -e
cd "$(dirname "$0")"
source "$HOME/.cargo/env"
export CMAKE="$PWD/.tools/venv/bin/cmake"
JOBS=2
if [ "$(uptime | sed -E 's/.*load averages?: ([0-9.]+).*/\1/' | cut -d. -f1)" -lt 6 ]; then JOBS=4; fi
CARGO_BUILD_JOBS=$JOBS nice -n 19 cargo build --release --workspace

APP="dist/voice-agent.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/voice-agent target/release/voice-agent-settings "$APP/Contents/MacOS/"

# 圖示
ICONSET="$(mktemp -d)/orb.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/orb.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/orb.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/orb.icns"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>voice-agent</string>
  <key>CFBundleDisplayName</key><string>voice-agent</string>
  <key>CFBundleIdentifier</key><string>com.voicecoder.native</string>
  <key>CFBundleExecutable</key><string>voice-agent</string>
  <key>CFBundleIconFile</key><string>orb</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.2.0</string>
  <key>CFBundleVersion</key><string>0.2.0</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>voice-agent 要聽你講話。聲音只在這台電腦上轉成文字，不會上傳。</string>
  <key>NSAppleEventsUsageDescription</key><string>「傳送到終端機」和「打開專案」要叫「終端機」幫你輸入指令。</string>
</dict>
</plist>
PLIST

# 沒有開發者憑證：用臨時簽章（ad-hoc）。「指定需求」只認識別碼，不認檔案內容的雜湊，
# 這樣重新編譯後，系統的輔助使用權限還認得是同一個 App（識別碼不要改）。
ID=com.voicecoder.native
codesign --force --sign - --identifier "$ID.settings" -r="designated => identifier \"$ID.settings\"" "$APP/Contents/MacOS/voice-agent-settings"
codesign --force --sign - --identifier "$ID" -r="designated => identifier \"$ID\"" "$APP"
codesign -d -r- "$APP" 2>&1 | grep designated
du -sh "$APP"
echo "打包好了：$PWD/$APP"
