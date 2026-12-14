"""Loopback only. Print the port and bounded request metadata, never input text."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
import json
import sys
import threading
import time


class Translation(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def do_POST(self):
        if (
            self.path != "/v2/translate"
            or self.client_address[0] != "127.0.0.1"
            or self.headers.get("Authorization") != "DeepL-Auth-Key lexift-local-fixture:fx"
            or self.headers.get("Content-Type") != "application/json"
        ):
            self.send_error(403)
            return
        try:
            length = int(self.headers["Content-Length"])
            assert 0 < length <= 128 * 1024
            req = json.loads(self.rfile.read(length))
            assert set(req) <= {"text", "source_lang", "target_lang"}
            text, = req["text"]
            source = req.get("source_lang", "AUTO")
            target = req["target_lang"]
            assert source in "AUTO EN ZH JA KO DE FR ES IT PT".split()
            assert target in "ZH-HANS ZH-HANT EN-US EN-GB JA KO DE FR ES IT PT-PT PT-BR".split()
            assert text.strip()
        except (AssertionError, ValueError, KeyError, TypeError):
            self.send_error(400)
            return
        status = 429 if text.startswith("Quota") else 200
        if text.startswith("Delay"):
            time.sleep(0.035)
        record = {
            "input": hashlib.sha256(text.encode()).hexdigest(),
            "source": source,
            "target": target,
            "status": status,
        }
        with lock:
            with open("requests.jsonl", "a", encoding="utf8") as log:
                log.write(json.dumps(record) + "\n")
        if text.startswith("Delay"):
            time.sleep(1.4)
        answer = {
            "Hello world": "你好，世界。",
            "Welcome": "欢迎",
            "Delay": "过期请求",
            "Ready": "准备就绪",
            "  测试 β🚀  ": "选区译文",
            "SEL-7K3-ABCD": "选区内容",
            "CLIP-8M4-ABCDEFGHI": "剪贴板内容",
        }.get(text, "已完成")
        if text.startswith("Long"):
            answer = "\n\n".join(
                f"{i}. 清晨的阳光穿过树叶，窗台上的书页随风翻动。"
                "行人停在桥边，看第一班渡船缓缓离岸。" for i in range(1, 25)
            )
        if target == "EN-US":
            answer = "Good morning."
        body = json.dumps({"translations": [
            {"text": answer, "detected_source_language": "EN"}
        ]}, ensure_ascii=False).encode()
        try:
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass


lock = threading.Lock()
with ThreadingHTTPServer(("127.0.0.1", 0), Translation) as server:
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print(server.server_port, flush=True)
    sys.stdin.buffer.read(1)
    server.shutdown()
