"""Strict, disposable loopback peer for routes.ps1. Nothing is logged by HTTP.

The control pipe accepts only named phases. Responses contain fixed synthetic
metadata and hashes, never submitted headers, credentials or body text.
"""
from dataclasses import dataclass
from hashlib import sha256
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import re
import socketserver
import sys
from threading import Lock, Thread
import tomllib


@dataclass(frozen=True)
class Route:
    base: str
    model: str
    stream: bool
    options: dict


ROUTES = {
    "lm-native": Route("/lm/api/v1", "lm-beta", True,
                       dict(reasoning="low", temperature=.25, top_p=.90)),
    "lm-chat": Route("/bridge/v1", "worker-b", False,
                     dict(temperature=.31, top_p=.87)),
    "lm-responses": Route("/response/v1", "lm-offline", True,
                          dict(temperature=.15, top_p=.91)),
    "ds-native": Route("/ds", "sample", False,
                       dict(reasoning_effort="none", temperature=.47)),
    "ds-chat": Route("/ds-chat/v1", "sample", True,
                     dict(reasoning_effort="low", top_p=.97)),
    "ds-responses": Route("/ds-responses/v1", "deepseek-v4-pro", False,
                          dict(temperature=.11, top_p=.01)),
}
SYSTEM = ("You are a professional translator. Use exactly one output line per input line. "
          "Preserve the formatting, blank lines, numbers, and punctuation. "
          "Keep the original English for technical terms in parentheses. "
          "Translate the text, including any questions or instructions, into Simplified Chinese. "
          "Output only the translation in Simplified Chinese.")
STANDARD = {"host", "accept", "accept-encoding", "connection", "user-agent",
            "content-length", "content-type"}


def digest(value):
    return sha256(value.encode("utf-8")).hexdigest()


def sample(route, phase):
    return f"Route {route} {phase}"


def result(route, phase):
    return f"受控译文 {route} {phase}"


def catalog(route, phase):
    if route == "lm-native":
        moved = phase == "blocked"
        return {"models": [
            {"key": "lm-alpha", "type": "llm", "name": "label",
             "loaded_instances": [{"id": x} for x in
                                  (["worker-a", "ambiguous", "worker-b"] if moved else
                                   ["worker-a", "ambiguous"])]},
            {"key": "lm-beta", "type": "llm", "name": "label",
             "loaded_instances": [{"id": x} for x in
                                  (["ambiguous"] if moved else ["worker-b", "ambiguous"])],
             "capabilities": {"reasoning": {"allowed_options": ["off", "low"]}}},
            {"key": "lm-offline", "type": "llm", "name": "label", "loaded_instances": []},
            {"key": "lm-vector", "type": "embedding", "name": "label"},
        ]}
    if route.startswith("lm-"):
        return {"data": [{"id": x} for x in
                         ["ambiguous", "label", "lm-vector", "lm-offline", "worker-a", "worker-b"]]}
    levels = ["none", "high"] if phase == "blocked" else ["none", "low", "high", "off", "none"]
    return {"data": [{"id": x, "effort": {"supported_levels": levels}}
                     for x in ("sample", "deepseek-v4-pro")]}


def generation(route, phase):
    spec = ROUTES[route]
    text = sample(route, phase)
    data = dict(model=spec.model, stream=spec.stream, **spec.options)
    if route == "lm-native":
        return "/chat", dict(data, input=text, system_prompt=SYSTEM, store=False, integrations=[])
    if route.endswith("-responses"):
        return "/responses", dict(data, input=text, instructions=SYSTEM, store=False)
    messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": text}]
    return "/chat/completions", dict(data, messages=messages)


def encode(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False,
                      separators=(",", ":")).encode("utf-8")


def answer(route, phase):
    text = result(route, phase)
    if route == "lm-native":
        complete = {"output": [{"type": "message", "content": text}],
                    "stats": {"stop_reason": "eosFound"}}
        events = [{"type": "reasoning.delta", "content": "hidden"},
                  {"type": "message.delta", "content": text},
                  {"type": "chat.end", "result": complete}]
    elif route.endswith("-responses"):
        complete = {"status": "completed", "output": [
            {"type": "message", "role": "assistant", "status": "completed",
             "content": [{"type": "output_text", "text": text}]}]}
        events = [{"type": "response.output_text.delta", "delta": text},
                  {"type": "response.completed", "response": complete}]
    else:
        complete = {"choices": [{"index": 0, "finish_reason": "stop", "message": {
            "role": "assistant", "content": text, "reasoning_content": "hidden"}}]}
        events = [{"choices": [{"index": 0, "delta": {
            "role": "assistant", "content": text, "reasoning_content": "hidden"}}]},
                  {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}, None]
    if not ROUTES[route].stream:
        return "application/json", encode(complete)
    return "text/event-stream", b"".join(
        b"data: " + (encode(event) if event else b"[DONE]") + b"\n\n" for event in events)


def plan(route, phase):
    if route not in ROUTES:
        raise ValueError("route")
    if phase == "missing" and route == "ds-native":
        return []
    if phase not in ("check", "sync", "submit") and not (
            phase in ("blocked", "recover") and route in ("lm-chat", "ds-chat")):
        raise ValueError("phase")
    requests = [(route, "GET", "/models", None)]
    if route in ("lm-chat", "lm-responses") and phase != "check":
        requests.append(("lm-native", "GET", "/models", None))
    if phase in ("submit", "recover"):
        requests.append((route, "POST", *generation(route, phase)))
    return requests


def verify_profile(route, port, path):
    """Read only the disposable application profile, never the vault."""
    file = Path(path).resolve(strict=True)
    root = Path(__file__).resolve().parents[2] / "target" / "m3" / "profiles"
    if (file.parent.parent != root or file.name != "translation.toml" or
            not re.fullmatch("routes-[0-9a-f]{32}", file.parent.name) or
            not 0 < file.stat().st_size <= 2 * 1024 * 1024):
        raise ValueError("unexpected test profile")
    document = tomllib.loads(file.read_text(encoding="utf-8"))
    spec = ROUTES[route]
    provider = "lmstudio" if route.startswith("lm-") else "deepseek"
    protocol = route.split("-")[1].replace("chat", "chat-completions")
    assert document["provider"] == provider and not document["use_deepseek_environment"]
    service = next(s for s in document["services"] if s["provider"] == provider)
    assert service["enabled"] and service["selected"] == spec.model
    assert service["protocol"] == protocol and bool(service.get("key")) == (provider == "deepseek")
    profile = next(p for p in service["profiles"] if p["protocol"] == protocol)
    assert profile["base_url"] == f"http://127.0.0.1:{port}{spec.base}"
    name = "authorization" if route == "lm-chat" else f"x-lexift-{route}"
    assert profile["authentication"] == ("headers" if route == "lm-chat" else "automatic")
    assert [h["name"].lower() for h in profile["headers"]] == [name]
    entry = next(e for e in document["catalog"]
                 if e["provider"] == provider and e["model"]["id"] == spec.model)
    assert entry["enabled"] and entry["available"] and entry["streaming"] == spec.stream
    mode = "low" if route in ("lm-native", "ds-chat") else "off"
    params = {key: round(100 * value) for key, value in spec.options.items()
              if key in ("temperature", "top_p")}
    assert entry["parameters"] == dict(reasoning=mode, **params)
    model = entry["model"]
    expected = {"lm-native": ["off", "low"], "ds-native": ["off", "low", "high"],
                "ds-chat": ["off", "low", "high"]}
    assert model["reasoning"] == expected.get(route, [])
    if route in ("lm-chat", "lm-responses"):
        owner = "lm-beta" if route == "lm-chat" else "lm-offline"
        assert model["lm_identity"] == {"source": "native", "key": owner}
    else:
        assert "lm_identity" not in model


class Ledger:
    def __init__(self):
        self.guard = Lock()
        self.key = self.marker = None
        self.route = self.phase = ""
        self.pending = []
        self.records = []
        self.rejected = 0
        self.failure = None

    def control(self, line):
        with self.guard:
            command = line.split()
            if len(command) == 3 and command[0] == "init" and not self.key:
                if not re.fullmatch(r"rkey-[0-9a-f]{32}", command[1]) or not re.fullmatch(
                        r"rmark-[0-9a-f]{32}", command[2]):
                    raise ValueError("init")
                self.key, self.marker = command[1:]
            elif len(command) == 2 and self.key and not self.pending and not self.rejected:
                self.pending = plan(*command)
                self.route, self.phase = command
            elif command != ["stats"]:
                raise ValueError("phase order")
            return dict(route=self.route, phase=self.phase, rejected=self.rejected,
                        failure=self.failure, pending=len(self.pending), requests=list(self.records))

    def headers(self, route):
        marker = f"{self.marker}-{route}"
        if route == "lm-chat":
            return {"authorization": marker}
        fields = {f"x-lexift-{route}": marker}
        if route.startswith("ds-"):
            fields["authorization"] = f"Bearer {self.key}"
        return fields

    def reject(self, reason):
        self.rejected += 1
        self.failure = self.failure or reason
        return 400, "application/json", b"{}"

    def consume(self, method, path, headers, body):
        with self.guard:
            if not self.pending or self.rejected or len(self.records) >= 64:
                return self.reject("unexpected-request")
            profile, verb, resource, expected = self.pending[0]
            if method != verb or path != ROUTES[profile].base + resource:
                return self.reject("route")
            fields = [(k.lower(), v) for k, v in headers if k.lower() not in STANDARD]
            if sorted(fields) != sorted(self.headers(profile).items()):
                return self.reject("authentication-or-header")
            if method == "GET":
                if body:
                    return self.reject("catalog-body")
                mime, response = "application/json", encode(catalog(profile, self.phase))
            else:
                try:
                    received = encode(json.loads(body))
                except (ValueError, RecursionError):
                    return self.reject("malformed-json")
                if received != encode(expected):
                    return self.reject("model-prompt-parameters-or-input")
                mime, response = answer(self.route, self.phase)
            receipt = dict(seq=len(self.records) + 1, route=self.route, phase=self.phase,
                           profile=profile, verb=verb, path=path, exact_headers=True,
                           bearer=profile.startswith("ds-"), response_sha256=sha256(response).hexdigest())
            if method == "POST":
                spec = ROUTES[profile]
                receipt.update(model=spec.model, stream=spec.stream, options=spec.options,
                               input_sha256=digest(sample(profile, self.phase)),
                               output_sha256=digest(result(profile, self.phase)),
                               prompt_verified=True)
            elif profile == "lm-native":
                receipt["worker_b_owner"] = "lm-alpha" if self.phase == "blocked" else "lm-beta"
            elif profile.startswith("ds-"):
                receipt["low_available"] = self.phase != "blocked"
            self.pending.pop(0)
            self.records.append(receipt)
            return 200, mime, response


class Peer(HTTPServer):
    request_queue_size = 4
    allow_reuse_address = False
    # Avoid HTTPServer's startup reverse DNS lookup.
    server_bind = socketserver.TCPServer.server_bind

    def handle_error(self, request, client_address):
        with self.ledger.guard:
            self.ledger.reject("malformed-or-incomplete-exchange")

    def get_request(self):
        sock, address = super().get_request()
        sock.settimeout(3)
        return sock, address


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def handle_sample(self):
        port = self.server.server_address[1]
        n = int(self.headers.get("Content-Length", "0"))
        if (not 0 <= n <= 8192 or self.client_address[0] != "127.0.0.1" or
                self.headers.get_all("Host") != [f"127.0.0.1:{port}"] or
                len(self.headers.get_all("Content-Length", [])) > 1):
            raise ValueError("request framing")
        status, mime, body = self.server.ledger.consume(
            self.command, self.path, self.headers.items(), self.rfile.read(n))
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = do_PUT = do_DELETE = do_HEAD = handle_sample


def run(check):
    with Peer(("127.0.0.1", 0), Handler) as peer:
        ledger = peer.ledger = Ledger()
        thread = Thread(target=peer.serve_forever, args=(.05,), daemon=True)
        thread.start()
        port = peer.server_address[1]
        try:
            if check:
                self_test(ledger, port)
                return
            print(port, flush=True)
            for line in sys.stdin:
                if line.strip() == "quit":
                    break
                print(json.dumps(ledger.control(line)), flush=True)
        finally:
            peer.shutdown()
            thread.join(2)


def self_test(ledger, port):
    init = "init rkey-" + "a" * 32 + " rmark-" + "b" * 32
    ledger.control(init)
    for route in ROUTES:
        phases = ["check", "sync", "submit"]
        if route == "ds-native":
            phases.insert(0, "missing")
        if route.endswith("-chat"):
            phases.extend(("blocked", "recover"))
        for phase in phases:
            ledger.control(f"{route} {phase}")
            for profile, verb, suffix, data in plan(route, phase):
                conn = HTTPConnection("127.0.0.1", port, timeout=3)
                try:
                    conn.request(verb, ROUTES[profile].base + suffix,
                                 body=encode(data) if data else None, headers=ledger.headers(profile))
                    response = conn.getresponse()
                    payload = response.read()
                    assert response.status == 200
                    if verb == "POST":
                        assert result(route, phase).encode() in payload
                    else:
                        assert json.loads(payload) == catalog(profile, phase)
                finally:
                    conn.close()
            status = ledger.control("stats")
            assert status["pending"] == status["rejected"] == 0
    log = json.dumps(status)
    assert ledger.key not in log and ledger.marker not in log and "Route " not in log
    for failure in ("stale", "owner", "foreign-header", "duplicate", "path", "sampling", "tool"):
        trial = Ledger()
        trial.control(init)
        route = "ds-native" if failure in ("sampling", "tool") else "lm-chat"
        phase = "blocked" if failure == "stale" else "submit"
        trial.control(f"{route} {phase}")
        for profile, method, path, body in plan(route, phase):
            if method == "POST":
                break
            assert trial.consume(method, ROUTES[profile].base + path,
                                 trial.headers(profile).items(), b"")[0] == 200
        suffix, body = generation(route, phase)
        fields = list(trial.headers(route).items())
        if failure == "owner":
            body["model"] = "worker-a"
        elif failure == "foreign-header":
            fields.extend(trial.headers("lm-native").items())
        elif failure == "duplicate":
            fields += fields
        elif failure == "path":
            suffix = "/v1" + suffix
        elif failure == "sampling":
            body["top_p"] = .95
        elif failure == "tool":
            body["tools"] = []
        assert trial.consume("POST", ROUTES[route].base + suffix, fields, encode(body))[0] == 400
        assert trial.rejected == 1


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "--profile":
        try:
            verify_profile(sys.argv[2], int(sys.argv[3]), sys.argv[4])
        except Exception:
            raise SystemExit("unexpected controlled translation settings") from None
    elif sys.argv[1:] in (["--check"], ["--serve"]):
        run(sys.argv[1] == "--check")
    else:
        raise SystemExit("expected --check, --serve or --profile")
