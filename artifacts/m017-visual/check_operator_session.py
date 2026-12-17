import os
import http.client, urllib.parse
c = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
body = urllib.parse.urlencode({"username": "admin", "password": os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode()
c.request("POST", "/login", body, {"Content-Type": "application/x-www-form-urlencoded", "Origin": "http://127.0.0.1:11887"})
r = c.getresponse()
print("login_status", r.status, "location", r.getheader("location"))
cookie = r.getheader("set-cookie") or ""
sid = cookie.split(";")[0]
c2 = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
c2.request("GET", "/", headers={"Cookie": sid})
r2 = c2.getresponse()
body2 = r2.read().decode("utf-8", "replace")
print("root_as_operator", r2.status, "dashboard_present", "dashboard-content" in body2)
c3 = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
c3.request("GET", "/admin/site", headers={"Cookie": sid})
r3 = c3.getresponse()
print("site_editor_status", r3.status)