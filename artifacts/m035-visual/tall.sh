#!/bin/bash
# Tall captures so the lower panels of the new surface are visible.
set -u
OUT="/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f/artifacts/m035-visual"
HS="$HOME/Library/Caches/ms-playwright/chromium_headless_shell-1254/chrome-headless-shell-mac-arm64/chrome-headless-shell"
BASE="http://127.0.0.1:11891"
mkdir -p "$OUT/tall"
cap() {
  local name="$1" url="$2" w="$3" h="$4"
  "$HS" --disable-gpu --no-sandbox --hide-scrollbars \
    --user-data-dir=/tmp/eggpool-capture-tall --window-size=$w,$h \
    --virtual-time-budget=4000 \
    --screenshot="$OUT/tall/$name.png" "$url" >/dev/null 2>&1
  echo "$name -> $(ls -l "$OUT/tall/$name.png" 2>/dev/null | awk '{print $5}') bytes"
}
cap "stats-24h-1440-tall" "$BASE/site/stats?period=24h" 1440 5200
cap "stats-24h-390-tall" "$BASE/site/stats?period=24h" 390 5200
cap "compare-1440-tall" "$BASE/site/models/compare" 1440 3200
cap "compare-390-tall" "$BASE/site/models/compare" 390 3600
cap "model-390-tall" "$BASE/site/models/glm-5.3-flash" 390 3200
