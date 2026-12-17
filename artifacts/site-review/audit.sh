#!/bin/bash
set -u
HS="$HOME/Library/Caches/ms-playwright/chromium_headless_shell-1254/chrome-headless-shell-mac-arm64/chrome-headless-shell"
BASE="http://127.0.0.1:11887"
OUT="artifacts/site-review"
mkdir -p "$OUT/pages" "$OUT/shots"
PAGES="/site /site/pricing /site/stats /site/about /site/faq /site/terms /site/privacy /site/quickstart /site/docs /site/docs/quickstart /site/register /login"
for p in $PAGES; do
  name=$(echo "$p" | sed 's#^/##; s#/#-#g')
  [ -z "$name" ] && name=root
  curl -sS "$BASE$p" -o "$OUT/pages/$name.html"
  python3 - "$OUT/pages/$name.html" <<'PY'
import sys
path = sys.argv[1]
html = open(path, encoding="utf-8").read()
audit = """
<script>
window.addEventListener('load', function () {
  var vw = window.innerWidth;
  var doc = document.documentElement;
  var offenders = [];
  var scrollables = [];
  var all = document.querySelectorAll('body *');
  for (var i = 0; i < all.length; i++) {
    var el = all[i];
    var r = el.getBoundingClientRect();
    if (r.width > 0 && r.right > vw + 1) {
      offenders.push({tag: el.tagName.toLowerCase(), cls: (el.className || '').toString().slice(0,60), right: Math.round(r.right), w: Math.round(r.width)});
    }
    if (el.scrollWidth > el.clientWidth + 1 && el.clientWidth > 0) {
      scrollables.push({tag: el.tagName.toLowerCase(), cls: (el.className || '').toString().slice(0,60), sw: el.scrollWidth, cw: el.clientWidth});
    }
  }
  var small = [];
  var taps = document.querySelectorAll('a, button, input, select');
  for (var j = 0; j < taps.length; j++) {
    var t = taps[j];
    var b = t.getBoundingClientRect();
    if (b.width > 0 && b.height > 0 && b.height < 40) {
      small.push({tag: t.tagName.toLowerCase(), text: (t.textContent || '').trim().slice(0,30), h: Math.round(b.height)});
    }
  }
  var payload = {vw: vw, scrollWidth: doc.scrollWidth, clientWidth: doc.clientWidth,
                 overflow: Math.max(0, doc.scrollWidth - doc.clientWidth),
                 offenders: offenders.slice(0, 12), scrollables: scrollables.slice(0, 12),
                 smallTargets: small.length, smallSamples: small.slice(0, 8)};
  var pre = document.createElement('pre');
  pre.id = 'audit-result';
  pre.textContent = JSON.stringify(payload);
  document.body.appendChild(pre);
});
</script>
"""
html = html.replace("</body>", audit + "</body>")
open(path, "w", encoding="utf-8").write(html)
PY
  for w in 1440 1024 768 390 360 320; do
    "$HS" --disable-gpu --no-sandbox --hide-scrollbars --user-data-dir=/tmp/eggpool-audit --window-size=$w,900 --virtual-time-budget=2500 --dump-dom "file://$PWD/$OUT/pages/$name.html" 2>/dev/null \
      | python3 -c "import sys,re,json; t=sys.stdin.read(); m=re.search(r'<pre id=\"audit-result\">(.*?)</pre>', t, re.S); print(json.dumps({'page':'$p','width':$w,**(json.loads(m.group(1)) if m else {'error':'no-result'})}))"
  done
done
