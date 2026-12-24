#!/bin/zsh
# Build a release binary, wrap it into dist/飞鸿.app (with icon), then stage an unsigned
# distribution folder (helper script + instructions), zip it, and build a cover-layout DMG
# (background with drag arrow + Applications shortcut) via dmgbuild.
set -euo pipefail
cd "${0:A:h}/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
APP="dist/飞鸿.app"
STAGE="dist/飞鸿-${VERSION}-macOS"
ZIP="dist/Feihong-${VERSION}-macOS.zip"
DMG="dist/Feihong-${VERSION}-macOS.dmg"

cargo build --release

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/feihong "$APP/Contents/MacOS/feihong"
cp assets/icon.icns "$APP/Contents/Resources/icon.icns"
# SIL OFL requires the font licences to travel with the binary that embeds the subsets.
mkdir -p "$APP/Contents/Resources/licenses"
cp assets/fonts/licenses/*.txt "$APP/Contents/Resources/licenses/"
cp assets/fonts/README.md "$APP/Contents/Resources/licenses/FONTS-README.md"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>飞鸿</string>
  <key>CFBundleDisplayName</key><string>飞鸿</string>
  <key>CFBundleIdentifier</key><string>com.feihong.menubar</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>feihong</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>LSUIElement</key><true/>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc sign only: no Developer ID / notarization, so downloads need the quarantine
# removal described in docs/INSTALL.md.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

# ---- staging folder (zip contents) -------------------------------------------------
rm -rf "$STAGE" "$ZIP" "$DMG"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/飞鸿.app"
cp packaging/安装说明.txt "$STAGE/安装说明.txt"
cp packaging/安装飞鸿.command "$STAGE/安装飞鸿.command"
chmod +x "$STAGE/安装飞鸿.command"
codesign --force --deep --sign - "$STAGE/飞鸿.app" >/dev/null 2>&1 || true

# Python's zipfile writes UTF-8 flagged names (so 安装飞鸿.command survives on any unzip tool)
# and preserves executable bits; no __MACOSX/__fork litter.
python3 - "$STAGE" "$ZIP" <<'PY'
import os, sys, zipfile
stage, out = sys.argv[1], sys.argv[2]
base = os.path.basename(stage.rstrip("/"))
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for dirpath, dirnames, filenames in os.walk(stage):
        dirnames[:] = sorted(d for d in dirnames if not d.startswith(".") and d != "__MACOSX")
        for name in sorted(filenames):
            if name.startswith("."):
                continue
            path = os.path.join(dirpath, name)
            arc = base + "/" + os.path.relpath(path, stage)
            z.write(path, arc)
PY

# ---- cover-layout DMG --------------------------------------------------------------
# dmgbuild writes the Finder layout (.DS_Store) itself, so no Finder automation is needed.
# If uv/dmgbuild is unavailable, fall back to a plain hdiutil image of the staging folder.
if command -v uv >/dev/null 2>&1 && uvx --quiet --from dmgbuild dmgbuild --help >/dev/null 2>&1; then
  uvx --quiet --from dmgbuild dmgbuild -s packaging/dmg-settings.py "飞鸿 ${VERSION}" "$DMG" \
    -Droot="$PWD" -Dapp="$STAGE/飞鸿.app" -Dcommand="$STAGE/安装飞鸿.command" -Dreadme="$STAGE/安装说明.txt" >/dev/null \
    && echo "built $DMG (cover)" \
    || { echo "warning: dmgbuild failed; falling back to plain dmg" >&2; rm -f "$DMG"; }
fi
if [[ ! -f "$DMG" ]]; then
  hdiutil create -volname "飞鸿 ${VERSION}" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null 2>&1 || {
    echo "warning: dmg creation failed; zip is still available" >&2
    rm -f "$DMG"
  }
  [[ -f "$DMG" ]] && echo "built $DMG (plain)"
fi

echo "built $APP"
echo "built $STAGE"
echo "built $ZIP"
