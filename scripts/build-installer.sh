#!/usr/bin/env bash
# Packs playscope.exe, PresentMon and LibreHardwareMonitor into dist/PlayScope-Setup.exe.
# Run scripts/build-windows.sh and scripts/build-amd.sh first. Needs makensis (Debian: nsis, Homebrew: makensis).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
cache=installer/build/downloads
payload=$PWD/installer/build/payload
rm -rf "$payload"
mkdir -p "$cache" "$payload/lhm" "$payload/licenses" dist

# Every download is pinned to an exact file. Changing a version means changing its checksum.
fetch() { # name sha256 url
  [ -f "$cache/$1" ] || curl -fsSL --retry 3 -o "$cache/$1" "$3"
  echo "$2  $cache/$1" | shasum -a 256 -c - >/dev/null || { rm -f "$cache/$1"; echo "Wrong checksum: $3" >&2; exit 1; }
}
pm=https://github.com/GameTechDev/PresentMon
lhm=https://github.com/LibreHardwareMonitor/LibreHardwareMonitor
raw=https://raw.githubusercontent.com
fetch PresentMon.exe b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af "$pm/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe"
fetch lhm.zip 086d9f1b5a99e643edc2cfaaac16051685b551e4c5ac0b32a57c58c0e529c001 "$lhm/releases/download/v0.9.6/LibreHardwareMonitor.zip"
fetch PresentMon-LICENSE.txt 4c949341b1893c8c6ad82f7fb4eedf622cd1fd9c22a9af8f19b2dac19d1947b6 "$raw/GameTechDev/PresentMon/v2.6.0/LICENSE.txt"
fetch PresentMon-THIRD-PARTY.txt e039937f1a2fc2eb8f24a25b4229551a5a8056026d2da878507e20269eb56267 "$raw/GameTechDev/PresentMon/v2.6.0/THIRD_PARTY.txt"
fetch LibreHardwareMonitor-LICENSE.txt 1f256ecad192880510e84ad60474eab7589218784b9a50bc7ceee34c2b91f1d5 "$raw/LibreHardwareMonitor/LibreHardwareMonitor/v0.9.6/LICENSE"
fetch LibreHardwareMonitor-THIRD-PARTY-NOTICES.txt a60d5ee62f4d700caff38566f42874d554b8b530437c72804fb28b958cfbda9b "$raw/LibreHardwareMonitor/LibreHardwareMonitor/v0.9.6/THIRD-PARTY-NOTICES.txt"

fetch winsparkle.zip 6037df37fc263bd1650a1c4949681a9d40ffe991d01f35892a406cb5d103c976 "https://github.com/vslavik/winsparkle/releases/download/v0.9.4/WinSparkle-0.9.4.zip"

cp app/target/x86_64-pc-windows-gnu/release/playscope.exe "$cache/PresentMon.exe" "$payload/"
# The sensor library and what it loads, without LibreHardwareMonitor's own program and its charts.
unzip -qo "$cache/lhm.zip" '*.dll' -x '*/*' Aga.Controls.dll 'OxyPlot*' Microsoft.Win32.TaskScheduler.dll System.CodeDom.dll -d "$payload/lhm"
test -f "$payload/lhm/LibreHardwareMonitorLib.dll"
unzip -qoj "$cache/winsparkle.zip" WinSparkle-0.9.4/x64/Release/WinSparkle.dll -d "$payload"
unzip -qojp "$cache/winsparkle.zip" WinSparkle-0.9.4/COPYING WinSparkle-0.9.4/COPYING.expat > "$payload/licenses/WinSparkle-LICENSE.txt"
cp "$cache"/*.txt installer/THIRD-PARTY.txt "$payload/licenses/"
cp amd/build/playscope-amd.exe "$payload/"
cp LICENSE "$payload/licenses/PlayScope-LICENSE.txt"
for part in compose motion shapes; do cp "app/smooth/$part/LICENSE-MIT" "$payload/licenses"/"Smooth-$part-LICENSE.txt"; done
cp raven-src/LICENSE "$payload/licenses/Raven-LICENSE"
cp raven-src/NOTICE raven-src/THIRD_PARTY.md "$payload/licenses/"
(cd raven-src && find third_party -type f \( -iname 'LICENSE*' -o -iname 'COPYING*' \) -print0) | while IFS= read -r -d '' file; do
  mkdir -p "$payload/licenses/$(dirname "$file")"
  cp "raven-src/$file" "$payload/licenses/$file"
done

# makensis crashes on macOS without a UTF-8 locale.
LC_ALL=C.UTF-8 makensis -V2 -WX -DVERSION="$version" -DPAYLOAD="$payload" -DOUT="$PWD/dist/PlayScope-Setup.exe" installer/playscope.nsi
echo "dist/PlayScope-Setup.exe ($version)"
