"""Resident QingYu worker. The app starts this only via its own login agent."""
import gc
import http.client
import json
import os
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SHARED = ("127.0.0.1", 8412)
RESIDENT = ("127.0.0.1", 18412)


def shared_get(connect, route):
    conn = connect(*SHARED, timeout=3)
    try:
        conn.request("GET", route)
        reply = conn.getresponse()
        return reply.status, reply.read(65536) if reply.status == 200 else b""
    finally:
        conn.close()


def shared_status(connect=http.client.HTTPConnection):
    """Keep this probe in sync with LocalQwenASRClient. Don't race a busy server."""
    try:
        code, body = shared_get(connect, "/health")
        if code >= 500 or code == 429:
            return "busy"
        if code != 200:
            return "foreign"
        if body.strip() == b"ok":
            try:
                code, data = shared_get(connect, "/status")
            except (OSError, http.client.HTTPException):
                return "busy"
            if code >= 500 or code == 429:
                return "busy"
            if code != 200:
                return "unconfirmed"
            try:
                info = json.loads(data)
            except ValueError:
                return "unconfirmed"
            if not (isinstance(info, dict) and info.get("service") == "tarobot-qwen3-asr"
                    and type(info.get("format")) is int and info["format"] == 1):
                return "unconfirmed"
            if info.get("exiting") is True or info.get("modelPresent") is False:
                return "busy"
            return "ready"
        info = json.loads(body)
        if not isinstance(info, dict):
            return "foreign"
        if info.get("ok") is False:
            return "busy"
        model = info.get("model")
        if info.get("ok") is True and isinstance(model, str):
            model = model.strip().lower()
            if model and (info.get("service") == "qingyu-local-v1" or ("qwen" in model and "asr" in model)
                          or "sensevoice" in model.replace("-", "").replace("_", "") or "paraformer" in model):
                return "ready"
        if info.get("ok") is True:
            return "unconfirmed"
        return "foreign"
    except ConnectionRefusedError:
        return "absent"
    except http.client.RemoteDisconnected:
        # Also a BadStatusLine, but common during a managed service restart.
        return "busy"
    except (ValueError, http.client.BadStatusLine):
        return "foreign"
    except (OSError, http.client.HTTPException):
        return "busy"


def load_model(path):
    from mlx_qwen3_asr import Session
    return Session(model=path)


def tarobird_starting():
    """The standard TaroBird job loads weights *before* binding its socket."""
    if not os.path.isfile(os.path.expanduser("~/Library/LaunchAgents/com.tarobot.qwen3-asr.plist")):
        return False
    try:
        job = f"gui/{os.getuid()}/com.tarobot.qwen3-asr"
        return subprocess.run(["/bin/launchctl", "print", job], timeout=1,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def read_with_words(transcribe, path, words):
    """The owner's names help the model spell them. In a near silent recording it may just read the list back,
    so a result that is mostly list is recognised again without it."""
    if not words:
        return transcribe(path)
    try:
        text = transcribe(path, context="、".join(words))
    except TypeError:  # An older package without this option.
        return transcribe(path)
    rest, found = getattr(text, "text", text), 0
    if not isinstance(rest, str):
        return text
    size = sum(map(str.isalnum, rest))
    for word in sorted(words, key=len, reverse=True):
        found += word in rest
        rest = rest.replace(word, "")
    if found > 2 and sum(map(str.isalnum, rest)) * 3 < size:
        return transcribe(path)
    return text


def clean_words(value):
    """Optional and never worth failing a dictation for."""
    if not isinstance(value, list):
        return []
    return [w for w in value if isinstance(w, str) and 0 < len(w) <= 40][:60]


class Worker:
    """Keep all MLX calls on one thread. GET /health stays responsive during inference."""
    def __init__(self, path, load=load_model, starting=None):
        self.path, self.load = path, load
        self.starting = starting
        self.session = None
        self.state = "standby"
        self.free_checks = 0
        self.retry_after = 0

    def reconcile(self, shared):
        if shared not in ("absent", "foreign"):
            self.free_checks = 0
            if shared == "ready":
                self.retry_after = 0
                self.state = "standby"
                if self.session is None:
                    return
                self.session = None
                gc.collect()
                mlx = sys.modules.get("mlx.core")
                # Best effort. An error here would escape reconcile().result() and end the server.
                try:
                    if hasattr(mlx, "clear_cache"):
                        mlx.clear_cache()
                except (RuntimeError, OSError):
                    pass
            return
        self.free_checks += 1
        if self.free_checks < 2 or self.session is not None or time.monotonic() < self.retry_after:
            return
        # Check launchd just once per outage, never on the transcription path.
        # Keep probing 8412 during a cold start, with a bounded fallback if it fails.
        if shared == "absent" and self.free_checks == 2 and self.starting and self.starting():
            self.retry_after = time.monotonic() + 18
            return
        self.retry_after = 0
        self.state = "loading"
        try:
            self.session = self.load(self.path)
            self.state = "ready"
        except Exception:
            self.state = "failed"
            self.retry_after = time.monotonic() + 60

    def transcribe(self, path, words=()):
        if self.session is None:
            return None
        return read_with_words(self.session.transcribe, path, words).text.strip()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send_result(self, status, body, content_type="text/plain"):
        payload = body.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", content_type + "; charset=utf-8")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        if self.path != "/health":
            return self.send_result(404, "not found")
        state = self.server.worker.state
        self.send_result(200, json.dumps({"service": "qingyu-local-v1", "model": "Qwen3-ASR-0.6B",
                                          "ok": state == "ready", "state": state}), "application/json")

    def do_POST(self):
        if self.path != "/transcribe":
            return self.send_result(404, "not found")
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if self.headers.get_content_type() != "application/json" or not 0 < length <= 65536:
                raise ValueError
            request = json.loads(self.rfile.read(length))
            path, words = request["path"], clean_words(request.get("words"))
            if not isinstance(path, str) or not os.path.isabs(path) or not os.path.isfile(path):
                raise ValueError
        except (ValueError, KeyError, TypeError, OSError):
            return self.send_result(400, "invalid audio path")
        if self.server.worker.state != "ready":
            return self.send_result(503, "model not ready")
        try:
            text = self.server.executor.submit(self.server.worker.transcribe, path, words).result()
        except Exception:
            return self.send_result(500, "transcription failed")
        if text is None:
            return self.send_result(503, "model not ready")
        self.send_result(200 if text else 422, text or "empty transcript")


def serve(path):
    # Claim only the dedicated port, before importing MLX. Never signal the owner of either socket.
    with ThreadingHTTPServer(RESIDENT, Handler) as server, ThreadPoolExecutor(max_workers=1) as executor:
        server.worker, server.executor = Worker(path, starting=tarobird_starting), executor
        threading.Thread(target=server.serve_forever, daemon=True).start()
        while True:
            # Network probes must never block the inference queue.
            executor.submit(server.worker.reconcile, shared_status()).result()
            time.sleep(2 if server.worker.state == "standby" else 6)


if __name__ == "__main__":
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    serve(sys.argv[1])
