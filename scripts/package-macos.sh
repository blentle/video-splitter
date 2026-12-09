#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
profile=${VIDEO_SPLITTER_PROFILE:-release}
output_profile=$profile
if [[ "$profile" == dev ]]; then output_profile=debug; fi
output="${1:-dist/Video Splitter.app}"
if [[ -e "$output" ]]; then
    printf '构建目标已存在，请指定一个新的路径。\n' >&2
    exit 1
fi
target_dir=${CARGO_TARGET_DIR:-target}
cargo build --locked --profile "$profile" --target aarch64-apple-darwin
cargo build --locked --profile "$profile" --target x86_64-apple-darwin
mkdir -p "$(dirname "$output")"
staging=$(mktemp -d "$(dirname "$output")/.video-splitter.XXXXXX")
trap 'rm -rf "$staging"' EXIT
mkdir -p "$staging/Video Splitter.app/Contents/MacOS"
contents="$staging/Video Splitter.app/Contents"
xcrun lipo -create "$target_dir/aarch64-apple-darwin/$output_profile/video-splitter" "$target_dir/x86_64-apple-darwin/$output_profile/video-splitter" -output "$contents/MacOS/Video Splitter"
cat > "$contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDisplayName</key><string>Video Splitter</string>
    <key>CFBundleName</key><string>Video Splitter</string>
    <key>CFBundleExecutable</key><string>Video Splitter</string>
    <key>CFBundleIdentifier</key><string>com.blentle.video-splitter</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$staging/Video Splitter.app"
mv "$staging/Video Splitter.app" "$output"
xcrun lipo -archs "$output/Contents/MacOS/Video Splitter"
