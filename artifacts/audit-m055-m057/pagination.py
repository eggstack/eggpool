import os
import html as H, json, re, socket, time, urllib.parse, urllib.request, http.cookiejar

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

st, html = page("/my-account/clients")
blocks = re.findall(r'<pre class="site-code"><code>(.*?)</code></pre>', html, re.S)
targets = ["opencode", "claude-code", "aider", "codex", "qwen-code", "kilo", "continue", "cline", "roo-code", "goose", "openhands"]
print("=== per-target snippet shape (member model acme-large) ===")
for t, b in zip(targets, blocks):
    text = H.unescape(b)
    print(f"{t:12} names-model={('acme-large' in text)!s:5} env={('EGGPOOL_API_KEY' in text)!s:5} origin={('127.0.0.1:11971' in text)!s:5} len={len(text)}")

print()
print("=== pagination: generate rows ===")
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


print("burst 1:", fire(30))
time.sleep(66)
print("burst 2:", fire(30))

st, html = page("/my-account/requests")
ids1 = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", html)
link = re.search(r'href="(/my-account/requests\?after=[^"]+)"', html)
print()
print("page 1 rows:", len(ids1), "| unique:", len(set(ids1)))
print("next link:", link.group(1) if link else None)
if link:
    st2, html2 = page(link.group(1))
    ids2 = re.findall(r"<td>(proxy-[a-z0-9-]+)</td>", html2)
    print("page 2 status:", st2, "| rows:", len(ids2))
    print("page 1 and page 2 overlap:", len(set(ids1) & set(ids2)))
    print("page 2 ids are older than page 1 first id:", (ids2[:1] and ids1[:1] and ids2[0] < ids1[0]) if ids1 and ids2 else "n/a")
    link2 = re.search(r'href="(/my-account/requests\?after=[^"]+)"', html2)
    print("page 2 next link:", link2.group(1) if link2 else None)
