import os
import json, re, socket, time, urllib.parse, urllib.request, http.cookiejar

BASE = "http://127.0.0.1:11971"
HOST, PORT = "127.0.0.1", 11971
KEY = "<redacted: revoked audit credential>"
jar = http.cookiejar.CookieJar()
op = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))


def page(path):
    with op.open(BASE + path, timeout=20) as r:
        return r.status, r.read().decode("utf-8", "replace")


req = urllib.request.Request(BASE + "/login", data=urllib.parse.urlencode({"username": "audit1", "password": os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode(), method="POST")
for k, v in {"Content-Type": "application/x-www-form-urlencoded", "Origin": BASE, "Referer": BASE + "/login"}.items():
    req.add_header(k, v)
op.open(req).read()

body = json.dumps({"model": "acme-large", "messages": [{"role": "user", "content": "ping"}], "max_tokens": 8})


def fire(n):
    codes = {}
    for _ in range(n):
        s = socket.create_connection((HOST, PORT), timeout=20)
        payload = body.encode()
        head = (f"POST /v1/chat/completions HTTP/1.1\r\nHost: {HOST}:{PORT}\r\n"
                f"Authorization: Bearer {KEY}\r\nContent-Type: application/json\r\n"
                f"Content-Length: {len(payload)}\r\nConnection: close\r\n\r\n")
        s.sendall(head.encode() + payload)
        data = b""
        while True:
            c = s.recv(65536)
            if not c:
                break
            data += c
        s.close()
        code = int(data.split(b" ")[1])
        codes[code] = codes.get(code, 0) + 1
    return codes


for round_index in range(3):
    st, html = page("/my-account/requests")
    ids = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", html)
    link = re.search(r'href="(/my-account/requests\?after=[^"]+)"', html)
    print(f"round {round_index}: page-1 rows={len(ids)} next_link={bool(link)}")
    if link:
        st2, html2 = page(link.group(1))
        ids2 = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", html2)
        link2 = re.search(r'href="(/my-account/requests\?after=[^"]+)"', html2)
        print("  page 2 status:", st2, "rows:", len(ids2), "next:", bool(link2))
        print("  overlap page1/page2:", len(set(ids) & set(ids2)))
        print("  page2 id < page1 first id:", bool(ids2 and ids and ids2[0] < ids[0]))
        print("  page1 first:", ids[0] if ids else None, "page1 last:", ids[-1] if ids else None)
        print("  page2 first:", ids2[0] if ids2 else None, "page2 last:", ids2[-1] if ids2 else None)
        print("  page1 cursor link:", link.group(1))
        print("  page2 cursor link:", link2.group(1) if link2 else None)
        # tamper: point the cursor at another member's row space
        tampered = "/my-account/requests?after=2030-01-01%2000%3A00%3A00&id=999999999"
        st3, html3 = page(tampered)
        ids3 = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", html3)
        print("  tampered cursor rows:", len(ids3), "all belong to this member:", all(i in ids or i in ids2 for i in ids3))
        break
    time.sleep(66)
    print("  fired:", fire(25))
