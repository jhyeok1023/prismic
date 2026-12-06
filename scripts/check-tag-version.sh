#!/bin/sh
# 태그(vX.Y.Z)와 [workspace.package] version이 같은지 확인한다.
#
# 사용법: scripts/check-tag-version.sh v1.0.0
set -eu

TAG=${1:?"사용법: $0 vX.Y.Z"}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\(.*\)"$/\1/p}' "$ROOT/Cargo.toml")

[ -n "$VERSION" ] || { echo "Cargo.toml에서 workspace 버전을 찾지 못했다" >&2; exit 1; }
[ "$TAG" = "v$VERSION" ] || { echo "태그 $TAG와 Cargo.toml 버전 $VERSION이 다르다" >&2; exit 1; }
