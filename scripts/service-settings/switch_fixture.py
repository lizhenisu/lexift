"""Two local translation protocols for the pinned-window regression.

Only the synthetic phrase used by switch-provider.ps1 is accepted. Never
record headers or text. The check mode never opens a network socket.
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import sys
import threading

MODELS = ("local-one", "local-two", "embed-only")
AUTH = "DeepL-Auth-Key lexift-local-fixture:fx"
SAMPLE = "Switch"
COUNTS = dict(tags=0, show=0, streamed=0, deepl=0, rejected=0)
RESUME = threading.Event()


def request(method, path, data, auth, marker):
    if method == "POST" and path == "/v2/translate":
        if (auth == AUTH and not marker and
                data == {"text": [SAMPLE], "target_lang": "ZH-HANS"}):
            return "deepl"
        return None
    if auth or not marker or not marker.startswith("controlled-header-"):
        return None
    if method == "GET" and path == "/api/tags" and data is None:
        return "tags"
    if method != "POST" or not isinstance(data, dict):
        return None
    if path == "/api/show" and set(data) == {"model"} and data["model"] in MODELS:
        return "show"
    if (path == "/api/chat" and data.get("model") == "local-two" and
            data.get("stream") is True and data.get("think") is False and
            "tools" not in data and "previous_response_id" not in data):
        messages = data.get("messages")
        if (isinstance(messages, list) and len(messages) == 2 and
                messages[0].get("role") == "system" and
                "Simplified Chinese" in messages[0].get("content", "") and
                messages[1] == {"role": "user", "content": SAMPLE}):
            return "streamed"
    return None


class Peer(HTTPServer):
    request_queue_size = 4
    allow_reuse_address = False

    def handle_error(self, request, client_address):
        COUNTS["rejected"] += 1

    def get_request(self):
        sock, client = super().get_request()
        sock.settimeout(4)
        return sock, client


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def handle_sample(self):
        n = int(self.headers.get("Content-Length", "0"))
        if self.client_address[0] != "127.0.0.1" or not 0 <= n <= 2048:
            raise ValueError("invalid fixture request")
        data = json.loads(self.rfile.read(n)) if n else None
        kind = request(self.command, self.path, data, self.headers.get("Authorization"),
                       self.headers.get("x-lexift-fixture"))
        if not kind:
            COUNTS["rejected"] += 1
            self.send_error(400)
            return
        COUNTS[kind] += 1
        if kind == "streamed":
            self.send_response(200)
            self.send_header("Content-Type", "application/x-ndjson")
            self.end_headers()
            for final, content in [(False, "旧服务"), (True, "已完成")]:
                if final and not RESUME.wait(30):
                    raise TimeoutError("generation did not resume")
                chunk = {"message": {"role": "assistant", "content": content}, "done": final}
                if final:
                    chunk["done_reason"] = "stop"
                self.wfile.write((json.dumps(chunk) + "\n").encode("utf-8"))
                self.wfile.flush()
            return
        if kind == "deepl":
            answer = {"translations": [{"detected_source_language": "EN", "text": "新服务已完成"}]}
        elif kind == "tags":
            answer = {"models": [{"name": model} for model in MODELS]}
        elif data["model"] == "embed-only":
            answer = {"capabilities": ["embedding"]}
        else:
            answer = {"capabilities": ["completion"], "thinking": {"values": [False, True]}}
        payload = json.dumps(answer).encode("utf8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    do_GET = handle_sample
    do_POST = handle_sample


def serve():
    with Peer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, args=(0.1,), daemon=True)
        thread.start()
        print(server.server_address[1], flush=True)
        try:
            for line in sys.stdin:
                command = line.strip()
                if command == "quit":
                    break
                if command == "normal":
                    RESUME.set()
                elif command == "hold":
                    RESUME.clear()
                elif command != "stats":
                    raise ValueError("unknown command")
                print(json.dumps(COUNTS), flush=True)
        finally:
            RESUME.set()
            server.shutdown()
            thread.join(2)


def check():
    marker = "controlled-header-local"
    valid = {"model": "local-two", "think": False, "stream": True,
             "messages": [{"role": "system", "content": "Translate to Simplified Chinese."},
                          {"role": "user", "content": SAMPLE}]}
    deep = {"text": [SAMPLE], "target_lang": "ZH-HANS"}
    assert request("POST", "/v2/translate", deep, AUTH, None) == "deepl"
    assert request("POST", "/api/chat", valid, None, marker) == "streamed"
    assert request("GET", "/api/tags", None, None, marker) == "tags"
    assert request("POST", "/api/show", {"model": "local-two"}, None, marker) == "show"
    for case in ({**valid, "stream": False}, {**valid, "model": "other"},
                 {**valid, "tools": []}, {**valid, "messages": []}):
        assert request("POST", "/api/chat", case, None, marker) is None
    assert request("POST", "/api/chat", valid, AUTH, marker) is None
    assert request("POST", "/api/chat", valid, None, None) is None
    assert request("POST", "/v2/translate", deep, AUTH, marker) is None
    assert request("POST", "/v2/translate", deep, None, None) is None
    assert request("POST", "/v2/translate", {**deep, "text": ["other"]}, AUTH, None) is None


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        check()
    elif sys.argv[1:] == ["--serve"]:
        serve()
    else:
        raise SystemExit("expected --check or --serve")
