#!/bin/bash
set -u
BASE="http://127.0.0.1:11877"
OUT="/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f/artifacts/m015-visual"
JAR="$OUT/cookies.txt"
CSRF=$(awk '/eggpool_csrf/ {print $7}' "$JAR")
echo "csrf_token_present=$([ -n "$CSRF" ] && echo yes || echo no)"

post() {
  local path="$1"; shift
  curl -s -o /dev/null -w "  POST $path -> %{http_code} %{redirect_url}\n" -b "$JAR" -X POST "$BASE$path" \
    -H "Origin: $BASE" -H "Referer: $BASE/admin/site" "$@"
}

echo "== console edits =="
post /admin/site/state --data-urlencode "stats_enabled=1" --data-urlencode "csrf=$CSRF"
post /admin/site/state --data-urlencode "brand_name=Acme Inference Cloud" --data-urlencode "csrf=$CSRF"
post /admin/site/page --data-urlencode "slug=about" \
  --data-urlencode "title=About this deployment" \
  --data-urlencode "subtitle=Who runs it and what it is for" \
  --data-urlencode "body=We run Acme Inference Cloud for small teams.

We serve a single endpoint in front of several upstream providers. <b>No tracking</b>, no reselling of your prompts, and no shared credentials." \
  --data-urlencode "enabled=1" --data-urlencode "csrf=$CSRF"
post /admin/plans/listing --data-urlencode "plan_id=visual-pro" --data-urlencode "listed=1" --data-urlencode "csrf=$CSRF"

echo "== next public renders =="
curl -s "$BASE/site" -o "$OUT/after-home.html"
curl -s "$BASE/site/about" -o "$OUT/after-about.html"
curl -s "$BASE/site/pricing" -o "$OUT/after-pricing.html"

echo "home brand override:  $(grep -c 'Acme Inference Cloud' "$OUT/after-home.html") occurrence(s)"
echo "home old brand:       $(grep -c '>Acme Inference<' "$OUT/after-home.html") occurrence(s)"
echo "about title:          $(grep -c 'About this deployment' "$OUT/after-about.html") occurrence(s)"
echo "about body text:      $(grep -c 'We run Acme Inference Cloud for small teams' "$OUT/after-about.html") occurrence(s)"
echo "about escaped html:   $(grep -c '&lt;b&gt;No tracking&lt;/b&gt;' "$OUT/after-about.html") occurrence(s)"
echo "about raw html leak:  $(grep -c '<b>No tracking</b>' "$OUT/after-about.html") occurrence(s)"
echo "pricing plan name:    $(grep -c 'Visual Pro' "$OUT/after-pricing.html") occurrence(s)"
echo "pricing plan price:   $(grep -c '29' "$OUT/after-pricing.html") occurrence(s)"
