import http.client, json

PATHS = [
    "/", "/site", "/site/stats", "/site/docs", "/site/docs/quickstart",
    "/site/docs/api", "/site/docs/clients", "/site/docs/models",
    "/site/docs/limits", "/site/docs/troubleshooting",
    "/site/pricing", "/site/about", "/site/register",
]

def probe(port, label):
    print("=== %s (port %d) ===" % (label, port))
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    for p in PATHS:
        conn.request("GET", p)
        r = conn.getresponse()
        body = r.read()
        loc = r.getheader("location") or ""
        ctype = r.getheader("content-type") or ""
        site = b"site-shell" in body
        docs = b"site-docs" in body
        script_tag = b"<script" in body
        print("%-28s %s  loc=%-18s ctype=%-24s site-shell=%s site-docs=%s script=%s bytes=%d"
              % (p, r.status, loc, ctype.split(";")[0], site, docs, script_tag, len(body)))
    conn.close()
    print()

probe(11888, "local profile")
