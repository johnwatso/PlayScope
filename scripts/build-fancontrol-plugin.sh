#!/usr/bin/env bash
# Builds FanControl.PlayScope.dll against a pinned FanControl.Plugins.dll reference.
# Needs the .NET SDK (8.0 or newer). FanControl.Plugins.dll is only used at compile time and never redistributed.
set -euo pipefail
cd "$(dirname "$0")/.."

fc_ver="V289"
fc_zip="FanControl_289_net_4_8.zip"
fc_url="https://github.com/Rem0o/FanControl.Releases/releases/download/${fc_ver}/${fc_zip}"
fc_sha="a73cacf3002895ccb9dd6d9f2345842b3d36e014cf625908b039aef71ee2a8ca"

cache="fancontrol-plugin/build/downloads"
lib="fancontrol-plugin/lib"
out="fancontrol-plugin/build"
mkdir -p "$cache" "$lib" "$out"

if [ ! -f "$lib/FanControl.Plugins.dll" ]; then
  [ -f "$cache/$fc_zip" ] || curl -fsSL --retry 3 -o "$cache/$fc_zip" "$fc_url"
  echo "$fc_sha  $cache/$fc_zip" | shasum -a 256 -c - >/dev/null || {
    rm -f "$cache/$fc_zip"
    echo "Wrong checksum: $fc_url" >&2
    exit 1
  }
  unzip -qoj "$cache/$fc_zip" FanControl.Plugins.dll -d "$lib"
fi

test -f "$lib/FanControl.Plugins.dll"

dotnet build fancontrol-plugin/FanControl.PlayScope.csproj \
  -c Release \
  -p:FanControlPluginsDll="$PWD/$lib/FanControl.Plugins.dll" \
  -o "$out"

test -f "$out/FanControl.PlayScope.dll"
# Never leave the reference DLL beside the built plugin.
rm -f "$out/FanControl.Plugins.dll" "$out/FanControl.Plugins.xml"
echo "$out/FanControl.PlayScope.dll"
