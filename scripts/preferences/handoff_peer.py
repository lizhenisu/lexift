"""Four controlled DeepL requests. Gates retire requests 1 and 3 explicitly.

Only the native fixture starts the local peer. --check is pure: no sockets,
files, children, clipboard, keyboard input, or host configuration.
"""
import hashlib
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from socketserver import TCPServer
import sys
import threading
import time


SEEDS = frozenset("Seed-" + p + end for p in ("", "shezhi", "设置") for end in ("", "\n"))
SAMPLES = ({"  测试 β🚀  "}, SEEDS, {"Replay"}, {"Replay"})
ANSWERS = ("旧选区", "已核对 A", "旧副本", "已核对 C")
ORDER = (1, 2, 4, 3)
HELD = {1, 3}


def only_unique(fields):
    result = dict(fields)
    if len(result) != len(fields):
        raise ValueError
    return result


def request(index, raw):
    # For auto detection DeepL requires source_lang to be omitted.
    payload = json.loads(raw, object_pairs_hook=only_unique)
    if not 1 <= index <= len(SAMPLES) or not isinstance(payload, dict):
        raise ValueError
    if set(payload) != {"text", "target_lang"} or payload["target_lang"] != "ZH-HANS":
        raise ValueError
    texts = payload["text"]
    if (not isinstance(texts, list) or len(texts) != 1 or not isinstance(texts[0], str)
            or texts[0] not in SAMPLES[index - 1]):
        raise ValueError
    return dict(index=index, status=200, source="AUTO", target="ZH-HANS",
                input=hashlib.sha256(texts[0].encode()).hexdigest())


def terminal(index, state):
    return dict(index=index, held=index in HELD, state=state)


def valid(rows):
    return (tuple(row["index"] for row in rows) == ORDER and all(
        row["state"] == "written" or row["state"] == "closed" and row["index"] in HELD
        for row in rows))


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        peer = self.server
        with peer.lock:
            peer.started += 1
            index = peer.started
            try:
                if (self.client_address[0] != "127.0.0.1" or self.path != "/v2/translate"
                        or self.headers.get_all("Authorization") != ["DeepL-Auth-Key lexift-local-fixture:fx"]
                        or self.headers.get_all("Content-Type") != ["application/json"]
                        or "Transfer-Encoding" in self.headers):
                    raise ValueError
                length, = self.headers.get_all("Content-Length", [])
                size = int(length)
                if not 0 < size <= 512:
                    raise ValueError
                row = request(index, self.rfile.read(size))
            except (ValueError, OSError):
                row = dict(index=index, status=400)
            print(json.dumps(row), file=peer.received, flush=True)
        state = "rejected"
        if row["status"] != 200:
            self.send_error(400)
        elif index in HELD and not peer.release(index):
            state = "timeout"
        else:
            body = json.dumps({"translations": [{
                "text": ANSWERS[index - 1], "detected_source_language": "EN"
            }]}).encode()
            try:
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                state = "written"
            except OSError:
                state = "closed"
        with peer.lock:
            row = terminal(index, state)
            peer.results.append(row)
            print(json.dumps(row), file=peer.sent, flush=True)


class Peer(ThreadingHTTPServer):
    daemon_threads = False

    def __init__(self, received, sent):
        self.received, self.sent = received, sent
        self.lock = threading.Lock()
        self.stopping = threading.Event()
        self.started = self.connections = 0
        self.results = []
        super().__init__(("127.0.0.1", 0), Handler)

    def server_bind(self):
        # Skip HTTPServer's reverse host lookup, even on loopback.
        TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address

    def process_request(self, sock, address):
        # HTTP/1.0 closes every connection. Reject excess connections before
        # allocating more threads, and fail the final count on any extra.
        self.connections += 1
        if self.connections > 4:
            self.shutdown_request(sock)
            return
        sock.settimeout(1)
        super().process_request(sock, address)

    def handle_error(self, *args):
        self.stopping.set()

    def release(self, index):
        marker = Path(f"release-{index}")
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline and not self.stopping.wait(.012):
            if marker.is_file():
                return not marker.is_symlink() and marker.stat().st_size == 0
        return False


def run():
    with (open("requests.jsonl", "x", encoding="utf8") as received,
          open("responses.jsonl", "x", encoding="utf8") as sent):
        with Peer(received, sent) as peer:
            runner = threading.Thread(target=peer.serve_forever, args=(.04,))
            runner.start()
            try:
                print(peer.server_port, flush=True)
                sys.stdin.buffer.read(1)
            finally:
                peer.stopping.set()
                peer.shutdown()
                runner.join()
        return peer.started == peer.connections == 4 and valid(peer.results)


def check():
    def body(sample):
        return json.dumps({"text": [sample], "target_lang": "ZH-HANS"})

    for i, samples in enumerate(SAMPLES, 1):
        for sample in samples:
            row = request(i, body(sample))
            assert row["index"] == i and row["input"] == hashlib.sha256(sample.encode()).hexdigest()
            assert set(row) == {"index", "status", "input", "source", "target"}
    for i, raw in [(0, body("Replay")), (5, body("Replay")), (1, body("Replay")),
                   (2, body("Seed-other")), (4, body("Replay").replace("ZH-HANS", "EN-US")),
                   (4, '{"text":["Replay"],"text":["Replay"],"target_lang":"ZH-HANS"}'),
                   (3, '{"text":["Replay"],"source_lang":"EN","target_lang":"ZH-HANS"}'),
                   (4, '{"text":["Replay","Replay"],"target_lang":"ZH-HANS"}')]:
        try:
            request(i, raw)
        except ValueError:
            continue
        raise AssertionError("unrecognized payload accepted")
    ok = [terminal(i, "closed" if i in HELD else "written") for i in ORDER]
    assert valid(ok) and valid([terminal(i, "written") for i in ORDER])
    assert not valid(ok[::-1]) and not valid(ok[1:]) and not valid(ok + ok[:1])
    assert not valid([terminal(i, "closed" if i == 2 else "written") for i in ORDER])
    assert not valid([*ok[:-1], terminal(3, "timeout")])
    print("Pure request and terminal controls passed. No transport exercised.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"] and __debug__:
        check()
    elif sys.argv[1:] == ["--handoff"]:
        raise SystemExit(0 if run() else 1)
    else:
        raise SystemExit(2)
