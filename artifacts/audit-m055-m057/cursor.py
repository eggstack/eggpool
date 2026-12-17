import os
import re, urllib.parse, urllib.request, http.cookiejar

BASE = "http://127.0.0.1:11971"
jar = http.cookiejar.CookieJar()
op = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
req = urllib.request.Request(BASE + "/login", data=urllib.parse.urlencode({"username": "audit1", "password": os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode(), method="POST")
for k, v in {"Content-Type": "application/x-www-form-urlencoded", "Origin": BASE, "Referer": BASE + "/login"}.items():
    req.add_header(k, v)
op.open(req).read()

st, html = op.open(BASE + "/my-account/requests").read().decode() and (200, op.open(BASE + "/my-account/requests").read().decode())
page1 = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", html)
print("page1 rows:", len(page1), "first:", page1[0], "last:", page1[-1])

variants = {
    "emitted link (+ for space)": "/my-account/requests?after=2026-12-11+13%3A46%3A30&id=24",
    "percent-encoded space": "/my-account/requests?after=2026-12-11%2013%3A46%3A30&id=24",
    "literal colon": "/my-account/requests?after=2026-12-11%2013:46:30&id=24",
    "no cursor": "/my-account/requests",
}
for label, path in variants.items():
    st, body = (200, op.open(BASE + path).read().decode())
    ids = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", body)
    link = re.search(r'href="(/my-account/requests\?after=[^"]+)"', body)
    same = ids == page1
    print(f"{label:32} rows={len(ids):3} identical_to_page1={same} next_link={link.group(1) if link else None}")
