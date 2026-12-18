#!/usr/bin/env bash
# Builds amd/build/playscope-amd.exe, the optional helper that reads AMD GPU tuning and FreeSync settings through AMD's ADLX SDK.
# AMD doesn't allow its SDK headers to be published, so they are fetched from AMD here and never committed.
# By running this you accept AMD's ADLX SDK licence, which is saved beside them.
set -euo pipefail
cd "$(dirname "$0")/.."
commit=32b5a740d42295c5dfe9026b9f52683da0f3af91
raw=https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/ADLX/$commit
sdk=amd/build/adlx
mkdir -p "$sdk"
[ -f "$sdk/LICENSE.pdf" ] || curl -fsSL --retry 3 -o "$sdk/LICENSE.pdf" "$raw/ADLX%20SDK%20License%20Agreement.pdf"
while read -r sha file; do
  [ -f "$sdk/$file" ] || curl -fsSL --retry 3 -o "$sdk/$file" "$raw/SDK/Include/$file"
  echo "$sha  $sdk/$file" | shasum -a 256 -c - >/dev/null || { rm -f "$sdk/$file"; echo "Wrong checksum: $file" >&2; exit 1; }
done <<'EOF'
018ffded29423302e5f489b8c8df62481c7c278bfbbfc87c8329d8513e80b740 IGPUManualFanTuning.h
a7fd218b772f7955d5e88fbb14ceae5f3a281be5bdc7bdb6ae0372fc36dbbd36 ADLX.h
ceddbbf3b1a2fe92c1614cc1fcef4d37a2d9d02668bfcef07f3596dde8e3b17f ADLXDefines.h
e19a1384ed226b9da29848e625dd122fb3cf29bbc208df62dd244947087ef63e ADLXStructures.h
7532d1dc988602f6593ee632855d23e3057a25dce1da1a11a038b1265bd8bdd4 ADLXVersion.h
cca43de0a038a381cb937944441a7de7809d14fe5c935353b2623330a26527d2 IChangedEvent.h
1274611f50ea00bde572332bc9e91b8e0a23e09d9f3644497bfa19913b86bd2b IDisplays.h
6a438bc174359d60cad21ec01ce2b5d7b81c5649ab4c8f5d128cd526e00c0a65 IDisplaySettings.h
2f38e038a12b000955d47345cbf33f5155eef874e7bdfe7431a1408080cde1f9 ICollections.h
a5cda3a440a7cf48e4aeb7fb1c21f468b26e9f10efeacf43a2f0418aabbd4f7d IGPUAutoTuning.h
67640c1d2c559e1444600bdeacd4cce9204675a84a129f16f4ee39469ba74cc1 IGPUManualGFXTuning.h
081d81e629134d553f2c748152ee3f9ef107370d5eb615f4e5b006bd5d137597 IGPUManualPowerTuning.h
8661a47eb9f37610d0c69ef22d2291c86a31fc5f6420f7156b775fac2becc290 IGPUManualVRAMTuning.h
77b4860d01ed37b505b99d968710aed3f68e795491bb1a096f530274946b028f IGPUPresetTuning.h
be772160c1d20586272a043eb7add050253c4e59c0ac96c0961fd74466d8270c IGPUTuning.h
7fe4d9874b2f0a2c4852b4516d49ef1f2006c0b814b22ee6d2d986ae13c2fbd0 ISystem.h
EOF
x86_64-w64-mingw32-g++ -std=c++11 -O2 -s -static -fno-exceptions -fno-rtti -Wno-attributes -Wno-overloaded-virtual -Wno-cast-function-type \
  -I amd/include -I "$sdk" amd/playscope-amd.cpp -o amd/build/playscope-amd.exe
echo amd/build/playscope-amd.exe
