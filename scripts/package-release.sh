#!/bin/sh
# 릴리스 압축 파일을 만든다. 실행 파일이 이미 빌드돼 있어야 한다.
#
# 사용법: scripts/package-release.sh linux|windows
#   linux    target/release의 prismic, prismic-launcher를 쓴다.
#   windows  scripts/build-windows.sh가 모은 target/windows-dist를 쓴다.
#   DIST_DIR 압축 파일을 둘 폴더(기본 target/dist)
set -eu

PLATFORM=${1:?"사용법: $0 linux|windows"}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DIST_DIR=${DIST_DIR:-$ROOT/target/dist}
cd "$ROOT"

VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\(.*\)"$/\1/p}' Cargo.toml)
NAME=prismic-$VERSION-$PLATFORM-x86_64
STAGE=$DIST_DIR/$NAME

rm -rf "$STAGE"
mkdir -p "$STAGE"

case "$PLATFORM" in
    linux)
        cp target/release/prismic target/release/prismic-launcher "$STAGE/"
        ;;
    windows)
        [ -d target/windows-dist ] || { echo "target/windows-dist가 없다. scripts/build-windows.sh를 먼저 실행한다" >&2; exit 1; }
        cp target/windows-dist/* "$STAGE/"
        if [ -n "${FFMPEG_DIR:-}" ]; then
            {
                echo "FFmpeg LGPL shared build from BtbN FFmpeg-Builds (https://github.com/BtbN/FFmpeg-Builds)"
                echo "libavcodec $(PKG_CONFIG_PATH="$FFMPEG_DIR/lib/pkgconfig" pkg-config --modversion libavcodec)"
            } > "$STAGE/FFMPEG-BUILD.txt"
        fi
        ;;
    *) echo "알 수 없는 플랫폼: $PLATFORM" >&2; exit 2 ;;
esac

# 코드가 Skins를 실행 파일 옆에서 찾는다. git은 빈 폴더를 담지 못해서 여기서 만든다.
mkdir "$STAGE/Skins"

cargo about generate about.hbs -o "$STAGE/THIRD-PARTY-LICENSES.html"
cp LICENSE THIRD-PARTY-NOTICES.md README*.md "$STAGE/"

cd "$DIST_DIR"
case "$PLATFORM" in
    linux) tar -czf "$NAME.tar.gz" "$NAME"; echo "$DIST_DIR/$NAME.tar.gz" ;;
    windows) zip -qr "$NAME.zip" "$NAME"; echo "$DIST_DIR/$NAME.zip" ;;
esac
