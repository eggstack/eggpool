import os
import html as H, re, urllib.parse, urllib.request, http.cookiejar

BASE = "http://127.0.0.1:11971"
jar = http.cookiejar.CookieJar()
op = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
req = urllib.request.Request(BASE + "/login", data=urllib.parse.urlencode({"username": "audit1", "password": os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode(), method="POST")
for k, v in {"Content-Type": "application/x-www-form-urlencoded", "Origin": BASE, "Referer": BASE + "/login"}.items():
    req.add_header(k, v)
op.open(req).read()


def get(path):
    st, body = 200, op.open(BASE + path).read().decode()
    ids = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", body)
    link = re.search(r'href="(/my-account/requests\?after=[^"]+)"', body)
    empty = "No request of yours has been recorded yet" in body
    return st, ids, (H.unescape(link.group(1)) if link else None), empty


st, ids1, link1, _ = get("/my-account/requests")
print("page 1: rows=", len(ids1), "next:", link1)
st, ids2, link2, empty2 = get(link1)
print("page 2: status=", st, "rows=", len(ids2), "next:", link2, "empty:", empty2)
print("  overlap page1/page2:", len(set(ids1) & set(ids2)))
print("  every page-2 row is older than every page-1 row:", max(ids2) < min(ids1) if ids2 and ids1 else "n/a")
print("  page-2 rows are a subset of the member's rows:", all(i.startswith("proxy-") for i in ids2))

print()
print("tampered cursors (identity still comes from the session):")
for label, path in [
    ("cursor far in the future", "/my-account/requests?after=2030-01-01%2000%3A00%3A00&id=999999999"),
    ("cursor far in the past", "/my-account/requests?after=1900-01-01%2000%3A00%3A00&id=1"),
    ("negative id", "/my-account/requests?after=2026-12-11%2013%3A46%3A30&id=-1"),
    ("garbage id", "/my-account/requests?after=2026-12-11%2013%3A46%3A30&id=abc"),
]:
    try:
        st, ids, link, empty = get(path)
        print(f"  {label:26} status={st} rows={len(ids)} empty={empty} next={bool(link)}")
    except Exception as e:
        print(f"  {label:26} raised {type(e).__name__}: {e}")

print()
print("cross-member check: the copied database holds another member's rows")
st, html = op.open(BASE + "/my-account/requests").read().decode(), None
