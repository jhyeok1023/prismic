#!/bin/sh
# 화면이 없는 곳에서 skin-preview를 돌린다. 인자는 README.md에 있다.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$here/../../target}"
cargo build --quiet --manifest-path "$here/Cargo.toml"
# lvp는 GPU 없이 도는 Vulkan 드라이버다. 다른 GPU로 보려면 VK_LOADER_DRIVERS_SELECT를 준다.
VK_LOADER_DRIVERS_SELECT="${VK_LOADER_DRIVERS_SELECT:-*lvp*}" \
    xvfb-run -a -s "-screen 0 3840x2160x24" "$CARGO_TARGET_DIR/debug/skin-preview" "$@"
