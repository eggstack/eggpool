import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG = open('/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f/artifacts/audit-m055-m057/upstream.log', "w", buffering=1)


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def _json(self, status, payload):
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        LOG.write("GET " + self.path + "\n")
        if self.path.rstrip("/").endswith("/models"):
            self._json(200, {"object": "list", "data": [{"id": "acme-large", "object": "model"}]})
        else:
            self._json(404, {"error": {"message": "not found"}})

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length).decode("utf-8", "replace")
        LOG.write("POST " + self.path + " " + raw[:200] + "\n")
        LOG.write("HEADERS " + json.dumps(dict(self.headers.items())) + "\n")
        try:
            request = json.loads(raw) if raw else {}
        except Exception:
            request = {}
        model = request.get("model") or "acme-large"
        if request.get("stream"):
            chunk = "data: " + json.dumps({
                "id": "chatcmpl-mock-0002",
                "object": "chat.completion.chunk",
                "created": 1765000000,
                "model": model,
                "choices": [{"index": 0, "delta": {"content": "pong"}, "finish_reason": None}],
            }) + "\n\n"
            done = "data: [DONE]\n\n"
            payload = (chunk + done).encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        self._json(200, {
            "id": "chatcmpl-mock-0001",
            "object": "chat.completion",
            "created": 1765000000,
            "model": model,
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "pong from the mock upstream"},
                "finish_reason": "stop",
            }],
            "usage": {"prompt_tokens": 12, "completion_tokens": 8, "total_tokens": 20},
        })


ThreadingHTTPServer(("127.0.0.1", 11972), H).serve_forever()
