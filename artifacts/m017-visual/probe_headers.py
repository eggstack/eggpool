import http.client

PATHS = ["/site","/site/stats","/site/docs","/site/docs/quickstart","/site/docs/api",
         "/site/docs/clients","/site/docs/models","/site/docs/limits",
         "/site/docs/troubleshooting","/site/pricing","/site/about","/site/register"]
WANT = ["content-security-policy","x-content-type-options","referrer-policy","x-frame-options"]

conn = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
rows = []
for p in PATHS:
    conn.request("GET", p)
    r = conn.getresponse(); r.read()
    h = {k.lower(): v for k, v in r.getheaders()}
    present = {w: h.get(w) for w in WANT}
    missing = [w for w in WANT if not h.get(w)]
    rows.append((p, r.status, missing, present))
conn.close()

print("route                       status  missing headers")
for p, st, missing, present in rows:
    print("%-27s %-6s %s" % (p, st, ",".join(missing) if missing else "none"))

print()
allmissing = sorted({m for _, _, ms, _ in rows for m in ms})
print("routes checked:", len(rows))
print("any route missing any of the four headers:", allmissing if allmissing else "no")
print()
print("sample header set from /site:")
for w in WANT:
    print("  %-26s = %s" % (w, rows[0][3][w]))
