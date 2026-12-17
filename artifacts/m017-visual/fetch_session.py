import os
import http.client, urllib.parse, json

connection = http.client.HTTPConnection("127.0.0.1", 11887, timeout=10)
body = urllib.parse.urlencode({"username": "admin", "password": os.environ["EGGPOOL_AUDIT_PASSWORD"]}).encode()
connection.request(
    "POST",
    "/login",
    body,
    {"Content-Type": "application/x-www-form-urlencoded", "Origin": "http://127.0.0.1:11887"},
)
response = connection.getresponse()
response.read()
headers = response.getheaders()
cookies = [value.split(";")[0] for name, value in headers if name.lower() == "set-cookie"]
print(json.dumps({"status": response.status, "cookies": cookies}))
