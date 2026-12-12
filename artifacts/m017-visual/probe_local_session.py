import http.client, urllib.parse

def login(port, user, pw):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    body = urllib.parse.urlencode({"username":user,"password":pw}).encode()
    c.request("POST","/login",body,
              {"Content-Type":"application/x-www-form-urlencoded",
               "Origin":"http://127.0.0.1:%d" % port,
               "Referer":"http://127.0.0.1:%d/login" % port})
    r = c.getresponse(); r.read()
    cookie = r.getheader("set-cookie") or ""
    print("login status=%s cookie=%s" % (r.status, "yes" if cookie.split(";")[0] else "no"))
    return c, cookie.split(";")[0]

c, sid = login(11888, "admin", "m017local-local-password")
if sid:
    for p, label in [("/", "apex"), ("/site", "public site"), ("/site/docs/quickstart", "docs topic")]:
        c.request("GET", p, headers={"Cookie":sid})
        r = c.getresponse(); b = r.read()
        print("  local GET %-24s -> %s dashboard=%s site-shell=%s site-docs=%s"
              % (p, r.status, b'dashboard-content' in b, b'site-shell' in b, b'site-docs' in b))
c.close()
