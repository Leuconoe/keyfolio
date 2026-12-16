#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ $(uname -s) != Darwin ]]; then
  echo "macOS와 Xcode 명령줄 도구가 필요합니다." >&2
  exit 1
fi

version=$(cargo metadata --locked --no-deps --format-version 1 |
  python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "keyfolio"))')
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "macOS 번들 버전 형식을 확인하세요. $version" >&2
  exit 1
fi

# 두 실행 파일과 번들에 같은 배포 대상을 사용한다.
plist=scripts/macos/Info.plist
MACOSX_DEPLOYMENT_TARGET=$(/usr/bin/plutil -extract LSMinimumSystemVersion raw -o - "$plist")
export MACOSX_DEPLOYMENT_TARGET
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --release --bin keyfolio \
  --target aarch64-apple-darwin --target x86_64-apple-darwin

# 기존 빌드 폴더나 개인 데이터가 배포 파일에 섞이지 않도록 매번 새 번들을 만든다.
mkdir -p target/dist
work=$(mktemp -d "$PWD/target/macos.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
app="$work/Keyfolio.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" "$work/Keyfolio.iconset"
cp "$plist" "$contents/Info.plist"
for field in CFBundleVersion CFBundleShortVersionString; do
  /usr/bin/plutil -replace "$field" -string "$version" "$contents/Info.plist"
done
/usr/bin/plutil -lint "$contents/Info.plist"
cp assets/Pretendard-LICENSE.txt "$contents/Resources/"
xcrun swift scripts/macos/icon.swift "$work/Keyfolio.iconset"
/usr/bin/iconutil -c icns "$work/Keyfolio.iconset" -o "$contents/Resources/Keyfolio.icns"

xcrun lipo -create target/{aarch64,x86_64}-apple-darwin/release/keyfolio \
  -output "$contents/MacOS/keyfolio"
chmod 755 "$contents/MacOS/keyfolio"
# 로컬 서명만 적용한다. Developer ID 서명과 Apple 공증은 별도 절차다.
/usr/bin/codesign --force --sign - --timestamp=none "$app"
/usr/bin/codesign --verify --deep --strict --all-architectures "$app"

archive="Keyfolio-v$version-macos-universal.zip"
/usr/bin/ditto -c -k --norsrc --keepParent "$app" "$work/$archive"
/usr/bin/ditto -x -k "$work/$archive" "$work/check"
unpacked="$work/check/Keyfolio.app"
binary="$unpacked/Contents/MacOS/keyfolio"
test -x "$binary"
xcrun lipo "$binary" -verify_arch arm64 x86_64
xcrun lipo "$binary" -info
/usr/bin/codesign --verify --deep --strict --all-architectures "$unpacked"
mv "$work/$archive" "target/dist/$archive"
shasum -a 256 "target/dist/$archive"
