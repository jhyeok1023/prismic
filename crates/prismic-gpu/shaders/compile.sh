#!/bin/sh
# .vert/.frag를 고친 뒤 실행해 .spv를 다시 만든다. glslc(shaderc)가 필요하다.
set -eu
cd "$(dirname "$0")"
glslc -O sprite.vert -o sprite.vert.spv
glslc -O sprite.frag -o sprite.frag.spv
