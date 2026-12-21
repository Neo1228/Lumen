#!/usr/bin/env python3
"""Loopback OpenAI-compatible streaming server for the runtime end-to-end check.

Listens on 127.0.0.1 with an ephemeral port, writes the port to --port-file, logs each
chat-completions request body as one JSON line to --log, and answers with a fixed marker
stream so the test can confirm that a sent message reached the provider and came back to
the transcript.
"""

import argparse
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOCK = threading.Lock()


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    reply = "E2E_REPLY_OK"
    log_path = ""
    verbose = False

    def log_message(self, fmt, *args):  # noqa: A003 - BaseHTTPRequestHandler hook
        if self.verbose:
            sys.stderr.write("fake_provider: " + (fmt % args) + "\n")

    def _json(self, status, payload):
        body = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _record(self, entry):
        with LOCK, open(self.log_path, "a", encoding="utf-8") as out:
            out.write(json.dumps(entry) + "\n")
            out.flush()

    def do_GET(self):  # noqa: N802 - BaseHTTPRequestHandler hook
        if self.path.rstrip("/").endswith("/models"):
            self._json(200, {"object": "list", "data": []})
            return
        self._json(404, {"error": {"message": "not found"}})

    def do_POST(self):  # noqa: N802 - BaseHTTPRequestHandler hook
        length = int(self.headers.get("Content-Length", "0") or "0")
        raw = self.rfile.read(length)
        try:
            parsed = json.loads(raw.decode("utf-8")) if raw else {}
        except Exception:
            parsed = {}
        self._record({
            "path": self.path,
            "model": parsed.get("model"),
            "stream": parsed.get("stream"),
            "messages": parsed.get("messages", []),
            "authorization": "Bearer" in (self.headers.get("Authorization") or ""),
        })

        if not self.path.rstrip("/").endswith("/chat/completions"):
            self._json(404, {"error": {"message": "not found"}})
            return

        created = int(time.time())
        model = parsed.get("model") or "lumen-e2e"
        chunks = [
            {
                "id": "chatcmpl-e2e",
                "object": "chat.completion.chunk",
                "created": created,
                "model": model,
                "choices": [{
                    "index": 0,
                    "delta": {"role": "assistant", "content": self.reply},
                    "finish_reason": None,
                }],
            },
            {
                "id": "chatcmpl-e2e",
                "object": "chat.completion.chunk",
                "created": created,
                "model": model,
                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            },
            {
                "id": "chatcmpl-e2e",
                "object": "chat.completion.chunk",
                "created": created,
                "model": model,
                "choices": [],
                "usage": {"prompt_tokens": 12, "completion_tokens": 3, "total_tokens": 15},
            },
        ]
        body = "".join("data: " + json.dumps(chunk) + "\n\n" for chunk in chunks)
        body += "data: [DONE]\n\n"
        data = body.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        self.wfile.flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port-file", required=True)
    parser.add_argument("--log", required=True)
    parser.add_argument("--reply", default="E2E_REPLY_OK")
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()

    Handler.reply = args.reply
    Handler.log_path = args.log
    Handler.verbose = args.verbose
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.daemon_threads = True
    port = server.server_address[1]
    tmp = args.port_file + ".tmp"
    with open(tmp, "w", encoding="utf-8") as out:
        out.write(str(port))
    os.replace(tmp, args.port_file)
    try:
        server.serve_forever(poll_interval=0.2)
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
