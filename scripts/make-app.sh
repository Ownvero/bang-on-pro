#!/bin/bash
# Builds and installs a Bang On Pro app from source for the local user.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
APP=${1:-"$HOME/Applications/Bang On Pro.app"}
BUILD=${BOE_BUILD_DIR:-"$ROOT/.build"}
if [[ $(uname -s) != Darwin ]]; then
  echo 'Building the app requires macOS 14 or later with the Xcode Command Line Tools.' >&2
  exit 1
fi
if [[ $(/usr/bin/sw_vers -productVersion | cut -d. -f1) -lt 14 ]]; then
  echo 'Building the app requires macOS 14 or later.' >&2
  exit 1
fi
if [[ "$APP" != /*.app ]]; then
  echo 'Pass an absolute .app destination path.' >&2
  exit 1
fi
for TOOL in swift npm node; do
  if ! command -v "$TOOL" >/dev/null; then
    echo "Required tool missing: $TOOL (see README.md)." >&2
    exit 1
  fi
done
if [[ $(node -p 'process.versions.node.split(".")[0]') -lt 22 ]]; then
  echo 'Packaging requires Node.js 22 or later.' >&2
  exit 1
fi

VERSION=$(cat "$ROOT/VERSION")
if [[ ! "$VERSION" =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-(alpha|beta|rc)\.([0-9]+))?$ ]]; then
  echo 'Invalid VERSION. Use MAJOR.MINOR.PATCH or append -alpha.N, -beta.N, or -rc.N.' >&2
  exit 1
fi
SHORT_VERSION=${BASH_REMATCH[1]}
BUILD_VERSION=${BASH_REMATCH[1]}
case ${BASH_REMATCH[3]-} in
  alpha) BUILD_VERSION+=a${BASH_REMATCH[4]} ;;
  beta) BUILD_VERSION+=b${BASH_REMATCH[4]} ;;
  rc) BUILD_VERSION+=fc${BASH_REMATCH[4]} ;;
esac

PARENT=$(dirname "$APP")
if [[ -e "$APP" || -L "$APP" ]]; then
  if [[ -L "$APP" ]] || [[ $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist" 2>/dev/null) != com.bangon.editor ]]; then
    echo "Refusing to replace a different app or symlink at $APP." >&2
    exit 1
  fi
fi
mkdir -p "$PARENT"
STAGING=$(mktemp -d "$PARENT/.bang-on-pro.XXXXXXXX")
STAGED_APP="$STAGING/Bang On Pro.app"
PREVIOUS_APP="$STAGING/previous.app"
cleanup() {
  if [[ -d "$PREVIOUS_APP" && ! -e "$APP" ]]; then
    if ! mv "$PREVIOUS_APP" "$APP"; then
      echo "Could not restore the previous app. It is still at $PREVIOUS_APP." >&2
      return
    fi
  fi
  rm -rf -- "$STAGING"
}
trap cleanup EXIT

cd "$ROOT"
swift build -c release --scratch-path "$BUILD" --product BangOnEditor
BIN_DIR=$(swift build -c release --scratch-path "$BUILD" --show-bin-path)
mkdir -p "$STAGED_APP/Contents/MacOS" "$STAGED_APP/Contents/Resources/Notices"
cp "$BIN_DIR/BangOnEditor" "$STAGED_APP/Contents/MacOS/BangOnEditor"
"$ROOT/scripts/fetch-hyperframes-runtime.sh" "$STAGED_APP/Contents/Resources"
cp "$ROOT/Resources/AppIcon.icns" "$STAGED_APP/Contents/Resources/AppIcon.icns"
cp "$ROOT"/Resources/Notices/*.txt "$ROOT/LICENSE" "$ROOT/THIRD_PARTY_NOTICES.md" "$STAGED_APP/Contents/Resources/Notices/"
cat > "$STAGED_APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Bang On Pro</string>
  <key>CFBundleDisplayName</key><string>Bang On Pro</string>
  <key>CFBundleIdentifier</key><string>com.bangon.editor</string>
  <key>CFBundleExecutable</key><string>BangOnEditor</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$SHORT_VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD_VERSION</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict></plist>
PLIST
/usr/bin/plutil -lint "$STAGED_APP/Contents/Info.plist"
# Sign only the locally built app. Public binary distribution requires Developer ID and notarisation.
/usr/bin/codesign --force --sign - "$STAGED_APP"
/usr/bin/codesign --verify --strict "$STAGED_APP"
if [[ -e "$APP" ]]; then
  mv "$APP" "$PREVIOUS_APP"
fi
mv "$STAGED_APP" "$APP"

# Optional local Shotcraft assets supplied by the user.
if [[ -n ${SHOTCRAFT_SRC:-} && -f "$SHOTCRAFT_SRC/catalog.json" ]]; then
  SHOTCRAFT_DEST="$HOME/Library/Application Support/BangOnEditor/Shotcraft"
  mkdir -p "$SHOTCRAFT_DEST"
  rsync -a --ignore-existing --exclude '._*' --exclude '_legacy' "$SHOTCRAFT_SRC/" "$SHOTCRAFT_DEST/"
fi
printf '%s\n' "$APP"
