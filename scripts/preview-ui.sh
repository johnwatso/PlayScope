#!/usr/bin/env bash
# Draws the Windows app's windows on this Mac or Linux computer and saves them as PNGs in the folder given, to check a design
# without a Windows PC. ARTWORK may contain finals.jpg and cod.jpg (posters) and finals-icon.jpg and cod-icon.jpg (square icons).
# Mac: brew install cmake molten-vk vulkan-loader
# Debian/Ubuntu: sudo apt-get install cmake gcc libx11-dev xvfb xauth libvulkan1 mesa-vulkan-drivers imagemagick
# Fonts differ from Windows.
set -euo pipefail
out=$(mkdir -p "${1:?Usage: preview-ui.sh FOLDER [ARTWORK]}" && cd "$1" && pwd)
art=${2:+$(cd "$2" && pwd)}
cd "$(dirname "$0")/.."
build=raven-src/build-mac
[ "$(uname)" = Darwin ] || build=raven-src/build-linux
cmake -S raven-src -B "$build" -DCMAKE_BUILD_TYPE=Release -DRAVEN_BUILD_EXAMPLES=OFF -DRAVEN_BUILD_TESTS=OFF \
  -DRAVEN_BUILD_TOOLS=OFF -DRAVEN_BUILD_WEB=OFF >/dev/null
cmake --build "$build" --parallel 4 >/dev/null
export RAVEN_LIB_DIR="$PWD/$build" RAVEN_STATIC=1
if [ "$(uname)" = Darwin ]; then
  cargo run --quiet --manifest-path app/preview/Cargo.toml -- "$out" ${art:+"$art"}
  for f in "$out"/*.tga; do sips -s format png "$f" --out "${f%.tga}.png" >/dev/null; rm "$f"; done
else
  cargo build --quiet --locked --manifest-path app/preview/Cargo.toml
  # Draw on a screen of its own, in software where Mesa has it, so the pictures don't depend on the desktop or graphics card.
  for driver in /usr/share/vulkan/icd.d/lvp_icd*.json; do [ ! -f "$driver" ] || export VK_DRIVER_FILES="$driver"; done
  env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1920x1200x24" \
    "${CARGO_TARGET_DIR:-app/preview/target}/debug/playscope-preview" "$out" ${art:+"$art"}
  for f in "$out"/*.tga; do convert "$f" "${f%.tga}.png"; rm "$f"; done
fi
echo "$out"
