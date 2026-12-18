#!/usr/bin/env bash
# Draws the Windows app's windows on this Mac and saves them as PNGs in the folder given, to check a design
# without a Windows PC. ARTWORK may contain finals.jpg and cod.jpg (posters) and finals-icon.jpg and cod-icon.jpg (square icons).
# Needs: brew install cmake molten-vk vulkan-loader. Fonts differ from Windows.
set -euo pipefail
out=$(mkdir -p "${1:?Usage: preview-ui.sh FOLDER [ARTWORK]}" && cd "$1" && pwd)
art=${2:+$(cd "$2" && pwd)}
cd "$(dirname "$0")/.."
cmake -S raven-src -B raven-src/build-mac -DCMAKE_BUILD_TYPE=Release -DRAVEN_BUILD_EXAMPLES=OFF -DRAVEN_BUILD_TESTS=OFF \
  -DRAVEN_BUILD_TOOLS=OFF -DRAVEN_BUILD_WEB=OFF >/dev/null
cmake --build raven-src/build-mac --parallel 4 >/dev/null
RAVEN_LIB_DIR="$PWD/raven-src/build-mac" RAVEN_STATIC=1 cargo run --quiet --manifest-path app/preview/Cargo.toml -- "$out" ${art:+"$art"}
for f in "$out"/*.tga; do sips -s format png "$f" --out "${f%.tga}.png" >/dev/null; rm "$f"; done
echo "$out"
