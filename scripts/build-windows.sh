#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cmake -S raven-src -B raven-src/build-win -DCMAKE_SYSTEM_NAME=Windows \
  -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc \
  -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++ \
  -DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres \
  -DCMAKE_BUILD_TYPE=Release \
  -DRAVEN_BUILD_EXAMPLES=OFF -DRAVEN_BUILD_TESTS=OFF \
  -DRAVEN_BUILD_TOOLS=OFF -DRAVEN_BUILD_WEB=OFF
cmake --build raven-src/build-win --parallel 2
export RAVEN_LIB_DIR="$PWD/raven-src/build-win"
export RAVEN_STATIC=1
cd app
cargo build --locked --release --target x86_64-pc-windows-gnu "$@"
