#!/bin/bash
# Capture the corrected M043 open-tail panel and the M038 author panel
# from a rebuilt binary against the seeded capture database.
set -u
set -o pipefail

REPO="/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f"
OUT="$REPO/artifacts/m035-visual"
BASE="http://127.0.0.1:11891"
HS="$HOME/Library/Caches/ms-playwright/chromium_headless_shell-1254/chrome-headless-shell-mac-arm64/chrome-headless-shell"
TARGET="/tmp/eggpool-w7"
BIN="$TARGET/debug/eggpool"
DB="$OUT/home/.local/share/eggpool/usage.sqlite3"

cd "$REPO" || exit 1

echo "== build =="
CARGO_TARGET_DIR="$TARGET" cargo build --manifest-path rust/Cargo.toml --bin eggpool || exit 1
test -x "$BIN" || { echo "binary missing at $BIN"; exit 1; }

echo "== apply open tail =="
/opt/local/bin/sqlite3 "$DB" < "$OUT/opentail.sql" || exit 1

export XDG_DATA_HOME="$OUT/home/.local/share"
export XDG_STATE_HOME="$OUT/home/.local/state"
export XDG_CONFIG_HOME="$OUT/home/.config"
export EGGPOOL_CONFIG="$OUT/config.toml"

echo "== serve =="
"$BIN" stop >"$OUT/stop-opentail.log" 2>&1
sleep 1
bash "$OUT/serve.sh" >"$OUT/serve-opentail.log" 2>&1
ready=0
for _ in $(seq 1 80); do
  code=$(curl -sS -o /dev/null -w "%{http_code}" --max-time 2 "$BASE/site" 2>/dev/null || echo 000)
  if [ "$code" = "200" ]; then ready=1; break; fi
  sleep 0.25
done
if [ "$ready" != "1" ]; then
  echo "server never answered 200 on /site"; tail -30 "$OUT/serve-opentail.log"; exit 1
fi

mkdir -p "$OUT/shots" "$OUT/pages" "$OUT/tall"

echo "== html =="
for p in "stats?period=30d" "stats?period=7d"; do
  name=$(echo "$p" | sed "s#[/?=&]#-#g")
  code=$(curl -sS -o "$OUT/pages/site-$name-opentail.html" -w "%{http_code}" "$BASE/site/$p")
  echo "captured /site/$p -> $code"
  grep -o "at least[^<]*" "$OUT/pages/site-$name-opentail.html" | head -3
  grep -o "Estimated p[0-9]*[^<]*" "$OUT/pages/site-$name-opentail.html" | head -4
done

echo "== screenshots =="
shot() {
  local name="$1" url="$2" w="$3" h="$4"
  "$HS" --disable-gpu --no-sandbox --hide-scrollbars \
    --user-data-dir=/tmp/eggpool-capture-opentail --window-size=$w,$h \
    --virtual-time-budget=4000 \
    --screenshot="$OUT/shots/$name.png" "$url" >/dev/null 2>&1
  echo "$name -> $(ls -l "$OUT/shots/$name.png" 2>/dev/null | awk "{print \$5}") bytes"
}
shot "opentail-30d-1440" "$BASE/site/stats?period=30d" 1440 1400
shot "opentail-30d-390"  "$BASE/site/stats?period=30d" 390 1400

echo "== tall =="
tall() {
  local name="$1" url="$2" w="$3" h="$4"
  "$HS" --disable-gpu --no-sandbox --hide-scrollbars \
    --user-data-dir=/tmp/eggpool-capture-opentail-tall --window-size=$w,$h \
    --virtual-time-budget=4000 \
    --screenshot="$OUT/tall/$name.png" "$url" >/dev/null 2>&1
  echo "$name -> $(ls -l "$OUT/tall/$name.png" 2>/dev/null | awk "{print \$5}") bytes"
}
tall "opentail-30d-1440-tall" "$BASE/site/stats?period=30d" 1440 6200
tall "opentail-30d-390-tall"  "$BASE/site/stats?period=30d" 390 7600
tall "opentail-7d-1440-tall"  "$BASE/site/stats?period=7d"  1440 6200

echo "== stop =="
"$BIN" stop >"$OUT/stop-opentail.log" 2>&1
echo "done"