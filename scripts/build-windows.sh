#!/bin/sh
# Linux에서 Windows(x86_64-pc-windows-gnu)용 실행 파일을 빌드하고, 실행에 필요한 DLL과 함께 모은다.
# 환경 설정은 docs/adr/0022-windows-wasapi-and-raw-input.md.
#
# 사용법: scripts/build-windows.sh [--debug]
#   FFMPEG_DIR   Windows용 FFmpeg LGPL 공유 빌드 위치(기본 ~/.local/share/prismic-cross/ffmpeg)
#   MINGW_BIN    mingw SDL3.dll이 있는 폴더(기본 /usr/x86_64-w64-mingw32/sys-root/mingw/bin)
#   OUT_DIR      결과를 모을 폴더(기본 target/windows-dist)
set -eu

TARGET=x86_64-pc-windows-gnu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
FFMPEG_DIR=${FFMPEG_DIR:-$HOME/.local/share/prismic-cross/ffmpeg}
MINGW_BIN=${MINGW_BIN:-/usr/x86_64-w64-mingw32/sys-root/mingw/bin}
OUT_DIR=${OUT_DIR:-$ROOT/target/windows-dist}
PROFILE=release
PROFILE_FLAG=--release

case "${1:-}" in
    --debug) PROFILE=debug; PROFILE_FLAG= ;;
    "") ;;
    *) echo "알 수 없는 인자: $1" >&2; exit 2 ;;
esac

[ -d "$FFMPEG_DIR/lib/pkgconfig" ] || { echo "FFmpeg를 찾을 수 없다: $FFMPEG_DIR (FFMPEG_DIR로 지정)" >&2; exit 1; }
[ -f "$MINGW_BIN/SDL3.dll" ] || { echo "SDL3.dll을 찾을 수 없다: $MINGW_BIN (MINGW_BIN으로 지정)" >&2; exit 1; }

export PKG_CONFIG_PATH_x86_64_pc_windows_gnu="$FFMPEG_DIR/lib/pkgconfig"

cd "$ROOT"
# shellcheck disable=SC2086
cargo build $PROFILE_FLAG --target "$TARGET" -p prismic -p prismic-launcher

BUILD_DIR=$ROOT/target/$TARGET/$PROFILE
rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"
cp "$BUILD_DIR/prismic.exe" "$BUILD_DIR/prismic-launcher.exe" "$OUT_DIR/"

# 실행 파일이 직접·간접으로 요구하는 DLL 중 SDL3와 FFmpeg 것만 복사한다(mingw 런타임은 정적으로 묶여 필요 없다).
find_dll() {
    for dir in "$FFMPEG_DIR/bin" "$MINGW_BIN"; do
        [ -f "$dir/$1" ] && { echo "$dir/$1"; return 0; }
    done
    return 1
}
pending=$(x86_64-w64-mingw32-objdump -p "$OUT_DIR/prismic.exe" | awk '/DLL Name:/ {print $3}')
while [ -n "$pending" ]; do
    next=
    for name in $pending; do
        [ -f "$OUT_DIR/$name" ] && continue
        src=$(find_dll "$name") || continue
        cp "$src" "$OUT_DIR/$name"
        next="$next $(x86_64-w64-mingw32-objdump -p "$src" | awk '/DLL Name:/ {print $3}')"
    done
    pending=$next
done

echo "완료: $OUT_DIR"
ls "$OUT_DIR"
