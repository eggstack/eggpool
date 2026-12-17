#!/bin/bash
set -u
BASE="http://127.0.0.1:11877"
OUT="/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f/artifacts/m015-visual"
JAR="$OUT/cookies.txt"
CSRF=$(awk '/eggpool_csrf/ {print $7}' "$JAR")

echo "== console edit: currency label =="
curl -s -o /dev/null -w "  POST /admin/site/state -> %{http_code}\n" -b "$JAR" -X POST "$BASE/admin/site/state" \
  -H "Origin: $BASE" -H "Referer: $BASE/admin/site" \
  --data-urlencode "currency_label=USD" --data-urlencode "csrf=$CSRF"
curl -s "$BASE/site/pricing" -o "$OUT/phase2-pricing.html"
echo "  pricing shows '2.9 USD': $(grep -c '2.9 USD' "$OUT/phase2-pricing.html")"

echo "== READ 1 (cold cache) =="
curl -s -o "$OUT/stats-read1.html" -w "  http %{http_code}\n" "$BASE/site/stats"
python3 - "$OUT/stats-read1.html" <<'PY'
import re,sys
h=open(sys.argv[1]).read()
for k in ['Requests','Successes','Errors','Input tokens','Output tokens',
          'Average latency (ms)','p50 time to first token (ms)','p99 time to first token (ms)',
          'Tokens per second','Distinct models','visual-alpha-1','visual-beta-2']:
    print(f"  has {k!r}: {k in h}")
bad=['m015live-sentinel-provider','M015LIVE-SENTINEL-ERROR','M015LIVE-SENTINEL-UPSTREAM-REQ',
     'm015live-proxy-','987654321','visual-check','sentinel','SENTINEL']
for b in bad:
    n=h.count(b)
    print(f"  forbidden {b!r}: {'LEAK' if n else 'absent'}")
vals=re.findall(r'<dt>([^<]*)</dt><dd>([^<]*)</dd>',h)
print("  totals:", ", ".join(f"{k}={v}" for k,v in vals))
PY

echo "== insert late model rows, then READ 2 (warm cache) =="
sqlite3 "$OUT/home/.local/share/eggpool/usage.sqlite3" < "$OUT/late.sql"
curl -s -o "$OUT/stats-read2.html" -w "  http %{http_code}\n" "$BASE/site/stats"
echo "  read2 contains late model visual-gamma-3: $(grep -c 'visual-gamma-3' "$OUT/stats-read2.html") (expect 0 = cached)"

echo "== sleep 62s (cache TTL + budget window expire) =="
sleep 62
echo "== READ 3 (fresh snapshot) =="
curl -s -o "$OUT/stats-read3.html" -w "  http %{http_code}\n" "$BASE/site/stats"
echo "  read3 contains visual-gamma-3: $(grep -c 'visual-gamma-3' "$OUT/stats-read3.html") (expect >0 = refreshed)"
echo "  read2 == read3 bytes: $(cmp -s "$OUT/stats-read2.html" "$OUT/stats-read3.html" && echo yes || echo no)"
