import os
import http.client, re, urllib.parse

DOCS = ["/site/docs/quickstart","/site/docs/api","/site/docs/clients","/site/docs/models","/site/docs/limits","/site/docs/troubleshooting"]
PATHS = ["/site","/site/stats","/site/docs"] + DOCS + ["/site/pricing","/site/about","/site/register","/site/docs/unknown","/site/unknown"]

def get(conn, path):
    conn.request("GET", path)
    r = conn.getresponse()
    body = r.read()
    return r.status, dict(r.getheaders()), body

print("=== operator-public instance (11887) ===")
conn = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
for p in PATHS:
    st, h, body = get(conn, p)
    csp = h.get("Content-Security-Policy") or h.get("content-security-policy") or ""
    ext = re.findall(rb'(?:src|href)="(https?://[^"]+)"', body)
    print("%-30s %s  csp=%-6s script=%-5s ext=%d bytes=%d" % (
        p, st, "yes" if csp else "no", b"<script" in body, len(ext), len(body)))
    if p in ("/site", "/site/stats"):
        print("      csp: %s" % csp)
        print("      ext refs: %s" % ext)
conn.close()

print()
print("=== local instance operator session (11888) ===")
c = http.client.HTTPConnection("127.0.0.1", 11888, timeout=10)
body = urllib.parse.urlencode({"username":"admin","password":os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode()
c.request("POST","/login",body,{"Content-Type":"application/x-www-form-urlencoded"})
r = c.getresponse(); r.read()
cookie = c.getheader("set-cookie") or ""
print("login status=%s set-cookie=%s" % (r.status, cookie.split(";")[0][:40]))
sid = cookie.split(";")[0]
st, h, b = get(c, "/")
print("GET / with session -> status=%s dashboard=%s overview=%s" % (
    st, b'dashboard-content' in b, b'<title>Overview</title>' in b))
st2, h2, b2 = get(c, "/site")
print("GET /site with session -> status=%s site-shell=%s" % (st2, b'site-shell' in b))
c.close()
