#!/usr/bin/env bash
# Rebuilds web/static/echarts.min.js with only the charts and components the dashboard uses (web/echarts/entry.js).
# Run it after changing that list or the ECharts version in web/echarts/package.json. Needs Node.js.
set -euo pipefail
cd "$(dirname "$0")/../web/echarts"
npm ci --no-audit --no-fund --silent
version=$(node -p 'require("echarts/package.json").version')
banner="/*! Apache ECharts $version, Apache License 2.0, https://echarts.apache.org. Built from web/echarts/entry.js. */"
npx --no-install esbuild entry.js --bundle --minify --format=iife --target=es2020 --legal-comments=none \
  --banner:js="$banner" --outfile=../static/echarts.min.js
ls -l ../static/echarts.min.js
