#!/usr/bin/env python3
"""Minimal OpenAI-shaped mock upstream for the M017 visual instance."""
import json
import os
import http.server
import socketserver

MODELS = ["glm-5.3-flash", "kimi-k3", "longcat-2.0", "deepseek-v4.1-flash"]
FAILING_MODEL = "deepseek-v4.1-flash"


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def _json(self, obj, code=200):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _sse(self, model):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()

        def emit_raw(text):
            raw = text.encode()
            self.wfile.write(hex(len(raw))[2:].encode() + b"\r\n" + raw + b"\r\n")

        def emit(payload):
            emit_raw("data: " + json.dumps(payload) + "\n\n")

        emit({"id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 1700000000,
              "model": model,
              "choices": [{"index": 0, "delta": {"role": "assistant", "content": "Mock reply."},
                           "finish_reason": None}]})
        emit({"id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 1700000000,
              "model": model,
              "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
              "usage": {"prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18}})
        emit_raw("data: [DONE]\n\n")
        self.wfile.write(b"0\r\n\r\n")

    def do_GET(self):
        if self.path.rstrip("/").endswith("/models"):
            self._json({"object": "list",
                        "data": [{"id": m, "object": "model", "owned_by": "mock"} for m in MODELS]})
        else:
            self._json({"object": "list", "data": []})

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b"{}"
        try:
            request = json.loads(raw or b"{}")
        except Exception:
            request = {}
        model = request.get("model") or MODELS[0]
        if model == FAILING_MODEL:
            self._json({"error": {"message": "mock upstream failure", "type": "server_error"}}, 500)
            return
        if request.get("stream"):
            self._sse(model)
            return
        self._json({"id": "chatcmpl-mock", "object": "chat.completion", "created": 1700000000,
                    "model": model,
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": "Mock reply."},
                                 "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18}})


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


if __name__ == "__main__":
    with Server(("127.0.0.1", int(os.environ.get("MOCK_PORT", "11998"))), Handler) as httpd:
        httpd.serve_forever()
