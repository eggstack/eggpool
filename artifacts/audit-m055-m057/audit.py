import http.cookiejar, json, os, re, socket, urllib.parse, urllib.request, urllib.error

HOST, PORT = "127.0.0.1", 11971
BASE = "http://127.0.0.1:11971"
OUT = os.path.dirname(os.path.abspath(__file__))
KEY = "<redacted: revoked audit credential>"
PASSWORD = os.environ["EGGPOOL_AUDIT_PASSWORD"]
USERNAME = "audit1"
results = []


def check(name, ok, detail=""):
    results.append((name, bool(ok), detail))
    print(("PASS " if ok else "FAIL ") + name + (" :: " + str(detail)[:400] if detail else ""))


def raw(method, path, body=None, headers=None):
    s = socket.create_connection((HOST, PORT), timeout=20)
    hdrs = dict(headers or {})
    payload = body.encode() if isinstance(body, str) else (body or b"")
    if payload:
        hdrs.setdefault("Content-Type", "application/json")
        hdrs["Content-Length"] = str(len(payload))
    req = f"{method} {path} HTTP/1.1\r\nHost: {HOST}:{PORT}\r\n"
    for k, v in hdrs.items():
        req += f"{k}: {v}\r\n"
    req += "Connection: close\r\n\r\n"
    s.sendall(req.encode() + payload)
    buf = b""
    while b"\r\n\r\n" not in buf:
        chunk = s.recv(4096)
        if not chunk:
            break
        buf += chunk
    head, sep, rest = buf.partition(b"\r\n\r\n")
    head_text = head.decode("latin-1")
    status = int(head_text.split(" ", 2)[1]) if head_text else 0
    while True:
        chunk = s.recv(65536)
        if not chunk:
            break
        rest += chunk
    s.close()
    return status, head_text, rest


def header_value(head_text, name):
    for line in head_text.split("\r\n")[1:]:
        if ":" in line and line.split(":", 1)[0].strip().lower() == name:
            return line.split(":", 1)[1].strip()
    return None


jar = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))


def page(path, data=None, headers=None):
    req = urllib.request.Request(BASE + path, data=data, method="POST" if data else "GET")
    for k, v in (headers or {}).items():
        req.add_header(k, v)
    try:
        with opener.open(req, timeout=20) as resp:
            return resp.status, resp.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", "replace")


FORM = {"Content-Type": "application/x-www-form-urlencoded"}

print("=== M057: response header ===")
body = json.dumps({"model": "acme-large", "messages": [{"role": "user", "content": "ping"}], "max_tokens": 32})
auth = {"Authorization": "Bearer " + KEY}
st, head, b = raw("POST", "/v1/chat/completions", body, auth)
rid = header_value(head, "x-eggpool-request-id")
proxy_hdr = header_value(head, "x-proxy-request-id")
check("finite 200 carries x-eggpool-request-id", st == 200 and rid, f"status={st} id={rid}")
check("finite body does not carry the header", b"x-eggpool-request-id" not in b)

sbody = json.dumps({"model": "acme-large", "messages": [{"role": "user", "content": "ping"}], "stream": True, "max_tokens": 32})
st2, head2, b2 = raw("POST", "/v1/chat/completions", sbody, auth)
rid2 = header_value(head2, "x-eggpool-request-id")
proxy_hdr2 = header_value(head2, "x-proxy-request-id")
check("streamed 200 carries the header in the header block", st2 == 200 and rid2, f"status={st2} id={rid2}")
check("streamed header precedes the body", b"x-eggpool-request-id" not in b2 and b"data:" in b2)

st3, head3, b3 = raw("POST", "/v1/chat/completions", body, {})
check("pre-admission 401 carries no header", st3 == 401 and header_value(head3, "x-eggpool-request-id") is None, f"status={st3}")

st4, head4, b4 = raw("POST", "/v1/chat/completions", body, {**auth, "x-eggpool-request-id": "client-supplied-fake-id", "x-request-id": "client-trace-id-42"})
rid4 = header_value(head4, "x-eggpool-request-id")
check("client-supplied x-eggpool-request-id does not replace the reported value", rid4 and rid4 != "client-supplied-fake-id", f"reported={rid4}")
check("client x-request-id is not echoed in the response", header_value(head4, "x-request-id") is None)

st5, head5, b5 = raw("POST", "/v1/chat/completions", json.dumps({"model": "no-such-model", "messages": [{"role": "user", "content": "ping"}], "max_tokens": 32}), auth)
ref_egg = header_value(head5, "x-eggpool-request-id")
ref_proxy = header_value(head5, "x-proxy-request-id")
check("post-admission refusal carries the new header", st5 in (400, 429, 503) and ref_egg, f"status={st5} id={ref_egg}")
check("post-admission refusal carries NO pre-existing x-proxy-request-id", ref_proxy is None, f"x-proxy-request-id={ref_proxy}")

print()
print("=== the pre-existing identifier header on successes ===")
print("finite  x-eggpool-request-id:", rid, "| x-proxy-request-id:", proxy_hdr)
print("stream  x-eggpool-request-id:", rid2, "| x-proxy-request-id:", proxy_hdr2)
check("a finite success already carried x-proxy-request-id with the same value", proxy_hdr == rid, f"proxy={proxy_hdr} new={rid}")
check("a streamed success already carried x-proxy-request-id with the same value", proxy_hdr2 == rid2, f"proxy={proxy_hdr2} new={rid2}")

print()
print("=== upstream received headers ===")
log = open(os.path.join(OUT, "upstream.log")).read()
header_lines = [l for l in log.splitlines() if l.startswith("HEADERS ")]
check("upstream never received x-eggpool-request-id", all("x-eggpool-request-id" not in l.lower() for l in header_lines), f"{len(header_lines)} upstream POSTs")
up_xrid = []
for l in header_lines:
    try:
        d = json.loads(l[len("HEADERS "):])
    except Exception:
        continue
    for k, v in d.items():
        if k.lower() == "x-request-id":
            up_xrid.append(v)
check("upstream x-request-id values are the instance own ids", all(v and v.startswith("proxy-") for v in up_xrid), f"values={up_xrid}")
check("upstream x-request-id is not the client trace id", "client-trace-id-42" not in log)

print()
print("=== member session ===")
st, html = page("/login", data=urllib.parse.urlencode({"username": USERNAME, "password": PASSWORD}).encode(), headers={**FORM, "Origin": BASE, "Referer": BASE + "/login"})
check("member sign-in accepted", st == 200, f"status={st}")

print()
print("=== M055: member client configuration ===")
st, html = page("/my-account/clients")
check("client index renders for the member", st == 200, f"status={st}")
blocks = re.findall(r'<pre class="site-code"><code>(.*?)</code></pre>', html, re.S)
check("the index renders eleven configurations", len(blocks) == 11, f"count={len(blocks)}")
joined = "\n".join(blocks)
check("every configuration names the declared public origin", all("127.0.0.1:11971" in blk for blk in blocks), f"{sum('127.0.0.1:11971' in blk for blk in blocks)}/11")
check("every configuration names EGGPOOL_API_KEY", all("EGGPOOL_API_KEY" in blk for blk in blocks), f"{sum('EGGPOOL_API_KEY' in blk for blk in blocks)}/11")
leaks = [p for p in ("sk-", "epk1_", "Bearer ", KEY) if p in joined]
check("no configuration carries a resolved credential", not leaks, f"leaks={leaks}")
check("the configuration names the member authorized model", "acme-large" in joined)
targets = ["opencode", "claude-code", "aider", "codex", "qwen-code", "kilo", "continue", "cline", "roo-code", "goose", "openhands"]
codes = {t: page(f"/my-account/clients/{t}")[0] for t in targets}
check("every target page renders", all(v == 200 for v in codes.values()), str(codes))
check("an unknown target answers 404", page("/my-account/clients/not-a-target")[0] == 404)
check("the index links each target", all(f"/my-account/clients/{t}" in html for t in targets))
check("the client page is script-free", "<script" not in html.lower())

print()
print("=== M057: member request log ===")
st, html = page("/my-account/requests")
check("request log renders for the member", st == 200, f"status={st}")
check("the log shows the identifier the response carried", rid and rid in html, f"id={rid}")
without_style = re.sub(r"<style[^>]*>.*?</style>", "", html, flags=re.S)
forbidden = ["client_ip", "provider_id", "account_id", "upstream_request_id", "error_message", "error_detail",
             "thinking_trace_json", "raw_usage_json", "request_shape_hash", "stable_prefix_hash", "acme-upstream", "primary"]
found = [f for f in forbidden if f in without_style]
check("the log carries no forbidden column or upstream identifier", not found, f"found={found}")
labels = re.findall(r"<td>([^<]*)</td>", without_style)
check("the log shows the credential label", any("audit" in l for l in labels), str(labels[:24]))
check("another member rows never appear", "review client" not in without_style, "member1 label leaked")
check("the member navigation carries the new destinations", "/my-account/clients" in html and "/my-account/requests" in html)
check("the log page is script-free", "<script" not in html.lower())

print()
print("=== summary ===")
fails = [r for r in results if not r[1]]
print(f"{len(results) - len(fails)} passed, {len(fails)} failed")
for f in fails:
    print("  FAILED:", f[0], "|", str(f[2])[:300])
