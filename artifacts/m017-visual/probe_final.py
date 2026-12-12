import os
import http.client, re, urllib.parse

# 1. local instance: operator session still gets the overview.
c = http.client.HTTPConnection("127.0.0.1", 11888, timeout=10)
body = urllib.parse.urlencode({"username":"admin","password":os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode()
c.request("POST","/login",body,{"Content-Type":"application/x-www-form-urlencoded"})
r = c.getresponse(); r.read()
cookie = r.getheader("set-cookie") or ""
sid = cookie.split(";")[0]
print("local login status=%s cookie=%s" % (r.status, "yes" if sid else "no"))
c.request("GET","/",headers={"Cookie":sid})
r2 = c.getresponse(); b = r2.read()
print("local GET / with session -> status=%s dashboard-content=%s title-overview=%s"
      % (r2.status, b'dashboard-content' in b, b'<title>Overview</title>' in b))
c.request("GET","/site/docs/quickstart",headers={"Cookie":sid})
r3 = c.getresponse(); b3 = r3.read()
print("local GET /site/docs/quickstart with session -> status=%s site-docs=%s"
      % (r3.status, b'site-docs' in b3))
c.close()

# 2. stricter external-subresource check on the live public pages.
print()
PATHS = ["/site","/site/stats","/site/docs","/site/docs/quickstart","/site/docs/api",
         "/site/docs/clients","/site/docs/models","/site/docs/limits","/site/docs/troubleshooting",
         "/site/pricing","/site/about","/site/register"]
c = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
bad = 0
for p in PATHS:
    c.request("GET", p)
    r = c.getresponse(); b = r.read()
    subres = re.findall(rb'<(?:script|img|iframe|object|embed|source|track)[^>]*>', b, re.I)
    stylesheet = re.findall(rb'<link[^>]*rel=["\']?stylesheet', b, re.I)
    cssurl = re.findall(rb'url\(\s*["\']?https?://', b, re.I)
    anchors = re.findall(rb'href="(https?://[^"]+)"', b)
    inline_js = re.findall(rb'javascript:', b, re.I)
    ok = not subres and not stylesheet and not cssurl and not inline_js
    if not ok: bad += 1
    print("%-30s %s subres=%d stylesheet=%d css-url=%d inline-js=%d anchors=%s"
          % (p, "OK" if ok else "FAIL", len(subres), len(stylesheet), len(cssurl), len(inline_js),
             [a.decode() for a in anchors]))
c.close()
print("pages failing the subresource check: %d" % bad)
