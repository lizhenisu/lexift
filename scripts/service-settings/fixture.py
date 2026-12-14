"""Bounded numeric-loopback Ollama fixture. Request contents never leave memory."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import sys
import time
from threading import Event, Thread


MODELS = ("local-one", "local-two", "embed-only")
counts = dict(tags=0, show=0, one=0, two=0, rejected=0, translated=0, streamed=0, interrupted=0)
release = Event()
release.set()
mode = "normal"


class Endpoint(HTTPServer):
    request_queue_size = 4
    allow_reuse_address = False

    def handle_error(self, request, client_address):
        counts["rejected"] += 1

    def get_request(self):
        stream, address = super().get_request()
        stream.settimeout(4)
        return stream, address


def valid_probe(value):
    return (
        value.get("model") in MODELS[:2]
        and value.get("stream") is False
        and value.get("messages") == [
            {"role": "system", "content": "Reply with only OK."},
            {"role": "user", "content": "Hello"},
        ]
    )


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, value, status=200):
        try:
            payload = json.dumps(value).encode("utf8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
        except (ConnectionError, TimeoutError):
            pass  # The client can cancel a probe while a response is held.

    def reject(self):
        counts["rejected"] += 1
        self.reply({}, 400)

    def do_GET(self):
        if self.path != "/api/tags" or self.headers.get("Authorization"):
            return self.reject()
        counts["tags"] += 1
        visible = MODELS[1:] if mode == "offline" else MODELS
        self.reply({"models": [{"name": item} for item in visible]})

    def do_POST(self):
        size = int(self.headers.get("Content-Length", 0))
        if not 0 < size <= 2048 or self.headers.get("Authorization"):
            return self.reject()
        value = json.loads(self.rfile.read(size))
        if self.path == "/api/show" and value.get("model") in MODELS:
            counts["show"] += 1
            if value["model"] == "embed-only":
                return self.reply({"capabilities": ["embedding"]})
            return self.reply({"capabilities": ["completion"], "thinking": {"values": [False, True]}})
        if self.path == "/api/chat" and value.get("messages", [{}])[0] == {
            "role": "system", "content": "Translate to Simplified Chinese."
        }:
            messages = value.get("messages")
            if (len(messages) != 2 or messages[1].get("role") != "user"
                    or not self.headers.get("x-lexift-fixture")):
                return self.reject()
            sample = messages[1].get("content")
            if (value.get("model") == "local-one" and value.get("stream") is False
                    and sample == "Complete" and value.get("options", {}).get("temperature") == 0.65):
                counts["translated"] += 1
                return self.reply({"done": True, "done_reason": "stop",
                                   "message": {"role": "assistant", "content": "完整结果"}})
            if value.get("model") != "local-two" or value.get("stream") is not True or sample not in ("Stream", "Broken"):
                return self.reject()
            counts["streamed" if sample == "Stream" else "interrupted"] += 1
            self.send_response(200)
            self.send_header("Content-Type", "application/x-ndjson")
            self.end_headers()
            parts = ["一段", "完整", "的译文。"]
            try:
                for n, part in enumerate(parts):
                    finish = sample == "Stream" and n == 2
                    chunk = {"done": finish, "message": {"role": "assistant", "content": part, "thinking": "hidden"}}
                    if finish:
                        chunk["done_reason"] = "stop"
                    self.wfile.write((json.dumps(chunk, ensure_ascii=False) + "\n").encode("utf8"))
                    self.wfile.flush()
                    if n != 2:
                        time.sleep(0.61)
            except (TimeoutError, ConnectionError):
                pass
            return
        if self.path != "/api/chat" or not valid_probe(value):
            return self.reject()
        model = value["model"]
        counts["one" if model == "local-one" else "two"] += 1
        if mode == "partial" and model == "local-one":
            return self.reply({}, 503)
        if mode == "hold" and not release.wait(8):
            return self.reject()
        self.reply({"done": True, "done_reason": "stop", "message": {"role": "assistant", "content": "OK"}})


def serve():
    global mode
    with Endpoint(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, args=(0.1,), daemon=True)
        thread.start()
        print(server.server_address[1], flush=True)
        try:
            for command in sys.stdin:
                command = command.strip()
                if command == "quit":
                    break
                if command in ("normal", "partial", "hold", "offline"):
                    mode = command
                    if command == "hold":
                        release.clear()
                    else:
                        release.set()
                elif command != "stats":
                    raise ValueError
                print(json.dumps(counts), flush=True)
        finally:
            release.set()
            server.shutdown()
            thread.join(2)


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        sample = dict(model="local-one", stream=False, messages=[
            dict(role="system", content="Reply with only OK."),
            dict(role="user", content="Hello"),
        ])
        assert valid_probe(sample)
        assert not valid_probe(dict(sample, messages=[]))
        assert not valid_probe(dict(sample, model="embed-only"))
        assert not valid_probe(dict(sample, stream=True))
    elif sys.argv[1:] == ["--serve"]:
        serve()
    else:
        sys.exit(2)
