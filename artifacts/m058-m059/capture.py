"""Capture M058 and M059 on a live operator-public instance.

The instance declares a public origin that carries a path prefix, so the
member's configuration renders the normalised API root of that origin and
the member's base-URL root is the root above the prefix. The same instance
answers the response-identifier questions: a success, a streamed success,
and a refusal after admission each carry both names with equal values, and
a refusal produced before the handler carries neither.
"""

import http.cookiejar
import json
import os
import re
import socket
import urllib.error
import urllib.parse
import urllib.request

HOST, PORT = "127.0.0.1", 11971
BASE = "http://127.0.0.1:11971"
DECLARED = "http://127.0.0.1:11971/prefix/v1"
DECLARED_ROOT = "http://127.0.0.1:11971/prefix"
OUT = os.path.dirname(os.path.abspath(__file__))
KEY = "<redacted: revoked audit credential>"
PASSWORD = os.environ["EGGPOOL_AUDIT_PASSWORD"]
USERNAME = "audit1"
MEMBER_HEADER = "x-eggpool-request-id"
ALIAS_HEADER = "x-proxy-request-id"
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


def header_values(head_text, name):
    values = []
    for line in head_text.split("\r\n")[1:]:
        if ":" in line and line.split(":", 1)[0].strip().lower() == name:
            values.append(line.split(":", 1)[1].strip())
    return values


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
LAN = re.compile(r"(?:192\.168\.|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[01])\.)")

print("=== M059: the two names on every post-admission response ===")
body = json.dumps({"model": "acme-large", "messages": [{"role": "user", "content": "ping"}], "max_tokens": 32})
auth = {"Authorization": "Bearer " + KEY}
st, head, b = raw("POST", "/v1/chat/completions", body, auth)
finite_member = header_value(head, MEMBER_HEADER)
finite_alias = header_value(head, ALIAS_HEADER)
check("a finite success carries both names", bool(finite_member and finite_alias), f"status={st}")
check("a finite success carries equal values", finite_member == finite_alias, f"{finite_member} vs {finite_alias}")
check("a finite success carries the alias once", len(header_values(head, ALIAS_HEADER)) == 1, str(header_values(head, ALIAS_HEADER)))

sbody = json.dumps({"model": "acme-large", "messages": [{"role": "user", "content": "ping"}], "stream": True, "max_tokens": 32})
st2, head2, b2 = raw("POST", "/v1/chat/completions", sbody, auth)
stream_member = header_value(head2, MEMBER_HEADER)
stream_alias = header_value(head2, ALIAS_HEADER)
check("a streamed success carries both names", bool(stream_member and stream_alias), f"status={st2}")
check("a streamed success carries equal values", stream_member == stream_alias, f"{stream_member} vs {stream_alias}")

refusal_body = json.dumps({"model": "no-such-model", "messages": [{"role": "user", "content": "ping"}], "max_tokens": 32})
st3, head3, b3 = raw("POST", "/v1/chat/completions", refusal_body, auth)
refusal_member = header_value(head3, MEMBER_HEADER)
refusal_alias = header_value(head3, ALIAS_HEADER)
check("a refusal after admission carries both names", bool(refusal_member and refusal_alias), f"status={st3}")
check("a refusal after admission carries equal values", refusal_member == refusal_alias, f"{refusal_member} vs {refusal_alias}")

st4, head4, b4 = raw("POST", "/v1/chat/completions", body, {})
check("a refusal before the handler carries neither name",
      header_value(head4, MEMBER_HEADER) is None and header_value(head4, ALIAS_HEADER) is None,
      f"status={st4}")

st5, head5, b5 = raw("POST", "/v1/chat/completions", body,
                     {**auth, MEMBER_HEADER: "client-supplied-fake-id", ALIAS_HEADER: "client-supplied-fake-id",
                      "x-request-id": "client-trace-id-42"})
check("a client-supplied copy of either name does not replace the reported value",
      header_value(head5, MEMBER_HEADER) not in (None, "client-supplied-fake-id"),
      f"reported={header_value(head5, MEMBER_HEADER)}")
check("the client's own x-request-id is not echoed in the response", header_value(head5, "x-request-id") is None)

print()
print("=== M059: the upstream never received either name ===")
log = open(os.path.join(OUT, "upstream.log")).read()
header_lines = [l for l in log.splitlines() if l.startswith("HEADERS ")]
check("the upstream never received x-eggpool-request-id", all("x-eggpool-request-id" not in l.lower() for l in header_lines), f"{len(header_lines)} upstream POSTs")
check("the upstream never received x-proxy-request-id", all("x-proxy-request-id" not in l.lower() for l in header_lines), f"{len(header_lines)} upstream POSTs")
check("the upstream never received the client-supplied identifier", "client-supplied-fake-id" not in log)

print()
print("=== M058: the member's configurations on a prefix-bearing origin ===")
st, html = page("/login", data=urllib.parse.urlencode({"username": USERNAME, "password": PASSWORD}).encode(),
                headers={**FORM, "Origin": BASE, "Referer": BASE + "/login"})
check("the member signed in", st == 200, f"status={st}")

st, html = page("/my-account/clients")
check("the client index renders", st == 200, f"status={st}")
blocks = re.findall(r'<pre class="site-code"><code>(.*?)</code></pre>', html, re.S)
check("the index renders eleven configurations", len(blocks) == 11, f"count={len(blocks)}")
check("every configuration names the declared origin's API root",
      all(DECLARED in blk for blk in blocks), f"{sum(DECLARED in blk for blk in blocks)}/11")
check("every configuration names the environment variable",
      all("EGGPOOL_API_KEY" in blk for blk in blocks), f"{sum('EGGPOOL_API_KEY' in blk for blk in blocks)}/11")
joined = "\n".join(blocks)
check("no configuration names a LAN address", not LAN.search(joined), str(LAN.findall(joined)))
leaks = [p for p in ("sk-", "epk1_", "Bearer ", KEY) if p in joined]
check("no configuration carries a resolved credential", not leaks, f"leaks={leaks}")
check("the configuration names the member's own model", "acme-large" in joined)
check("the page is script-free", "<script" not in html.lower())

print()
print("=== M058: the chooser's query value ===")
st, target_html = page("/my-account/clients/codex")
check("a target page renders", st == 200, f"status={st}")
links = re.findall(r'href="(/my-account/clients/[a-z-]+\?model=[^"]*)"', target_html)
check("the chooser links each model", bool(links), str(links[:4]))
check("the chooser's query value is encoded", all("&" not in l.split("?model=")[1] for l in links), str(links[:4]))
check("the chooser encodes the reserved-character model",
      any("model-a%26b" in l for l in links), str(links[:6]))
check("the chooser carries no raw reserved character in its query",
      not any("?model=model-a&b" in l for l in links), str(links[:6]))
check("the chooser's link text names the model once",
      "model-a&amp;b" in target_html and "model-a&amp;amp;b" not in target_html,
      "the model is escaped exactly once")

st, resolved_html = page("/my-account/clients/codex?model=model-a%26b")
check("the chooser's link resolves", st == 200, f"status={st}")
check("the resolved page names the model the member chose",
      "This configuration names the model model-a&amp;b." in resolved_html,
      "the resolved page names the chosen model")
check("the resolved page escapes the model exactly once",
      "model-a&amp;amp;b" not in resolved_html, "the model is escaped once")

print()
print("=== M059: the identifier on the response is the identifier the log shows ===")
st, html = page("/my-account/requests")
check("the request log renders", st == 200, f"status={st}")
check("the log shows the response's identifier", finite_member and finite_member in html, f"id={finite_member}")
without_style = re.sub(r"<style[^>]*>.*?</style>", "", html, flags=re.S)
forbidden = ["client_ip", "provider_id", "account_id", "upstream_request_id", "error_message",
             "error_detail", "thinking_trace_json", "raw_usage_json", "request_shape_hash",
             "stable_prefix_hash", "acme-upstream", "primary"]
found = [f for f in forbidden if f in without_style]
check("the log carries no forbidden column or upstream identifier", not found, f"found={found}")

print()
print("=== the capture's own numbers ===")
print("declared origin        :", DECLARED)
print("declared origin root   :", DECLARED_ROOT)
print("finite  x-eggpool-request-id:", finite_member, "| x-proxy-request-id:", finite_alias)
print("stream  x-eggpool-request-id:", stream_member, "| x-proxy-request-id:", stream_alias)
print("refusal x-eggpool-request-id:", refusal_member, "| x-proxy-request-id:", refusal_alias)
print("refusal before the handler carried:", header_value(head4, MEMBER_HEADER), header_value(head4, ALIAS_HEADER))

print()
print("=== summary ===")
fails = [r for r in results if not r[1]]
print(f"{len(results) - len(fails)} passed, {len(fails)} failed")
for f in fails:
    print("  FAILED:", f[0], "|", str(f[2])[:300])
raise SystemExit(1 if fails else 0)
