#!/bin/sh
# 사용법: video.sh <skin.pskin> <출력.mp4> <시작 ms> <끝 ms> [key=value …]
# 1280x720, 30fps. 시각마다 따로 찍으므로 구간을 나눠 동시에 돌린다.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
skin=$1 out=$2 from_ms=$3 to_ms=$4
shift 4
jobs=4
frames=$(mktemp -d)
trap 'rm -rf "$frames"' EXIT
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$here/../../target}" cargo build --quiet --manifest-path "$here/Cargo.toml"
pids=
for job in $(seq 0 $((jobs - 1))); do
    shots=$(awk -v a="$from_ms" -v b="$to_ms" -v j="$job" -v n="$jobs" 'BEGIN {
        total = int((b - a) * 30 / 1000); size = int((total + n - 1) / n)
        for (i = j * size; i < (j + 1) * size && i < total; i++) { printf "%s%d", sep, a + i * 1000 / 30; sep = "," }
    }')
    [ -n "$shots" ] || continue
    "$here/preview.sh" "$skin" "$frames/$job-" 1280 720 "$shots" "$@" >/dev/null &
    pids="$pids $!"
done
for pid in $pids; do wait "$pid"; done
# READY 앞은 음수라 이름순이 시간순이 아니다. 시각으로 정렬해 번호를 다시 붙인다.
index=0
for file in $(cd "$frames" && ls | sed 's/^\([0-9]*\)-\(-*[0-9]*\)\.png$/\2 &/' | sort -n | cut -d' ' -f2); do
    mv "$frames/$file" "$frames/$(printf 'f%05d.png' "$index")"
    index=$((index + 1))
done
ffmpeg -y -loglevel error -framerate 30 -i "$frames/f%05d.png" -c:v libx264 -crf 20 -pix_fmt yuv420p "$out"
echo "$out: $index frames"
