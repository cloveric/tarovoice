"""Resident QingYu worker for Windows. The app launches this directly with CREATE_NO_WINDOW."""
import gc
import http.client
import json
import os
import socket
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
        return "busy"
    except (ValueError, http.client.BadStatusLine):
        return "foreign"
    except (OSError, http.client.HTTPException):
        return "busy"


class _QwenASRSess:
    def __init__(self, path):
        import torch
        from qwen_asr import Qwen3ASRModel

        device = "cuda:0" if torch.cuda.is_available() else "cpu"
        dtype = torch.bfloat16 if device.startswith("cuda") and torch.cuda.is_bf16_supported() else (
            torch.float16 if device.startswith("cuda") else torch.float32
        )
        # qwen-asr defaults to max_new_tokens=512, which truncates multi-minute dictation;
        # match the macOS MLX backend default (4096).
        self._model = Qwen3ASRModel.from_pretrained(
            path, dtype=dtype, device_map=device, max_new_tokens=4096
        )

    def transcribe(self, path, context=""):
        extra = {"context": context} if context else {}
        results = self._model.transcribe(audio=path, language=None, **extra)
        if isinstance(results, list) and results:
            first = results[0]
            text = getattr(first, "text", None)
            if isinstance(text, str):
                return text.strip()
            if isinstance(first, dict):
                return str(first.get("text", "")).strip()
        if hasattr(results, "text") and isinstance(results.text, str):
            return results.text.strip()
        return str(results or "").strip()


class _TransformersSess:
    def __init__(self, path):
        import torch
        from transformers import pipeline

        device = 0 if torch.cuda.is_available() else -1
        dtype = torch.float16 if device == 0 else torch.float32
        self._pipe = pipeline(
            "automatic-speech-recognition",
            model=path,
            device=device,
            torch_dtype=dtype,
            trust_remote_code=False,
        )

    def transcribe(self, path):
        out = self._pipe(path)
        if isinstance(out, dict):
            return str(out.get("text", "")).strip()
        return str(out or "").strip()


def load_model(path):
    try:
        return _QwenASRSess(path)
    except ImportError:
        return _TransformersSess(path)


def tarobird_starting():
    """No launchd equivalent on Windows; the worker simply probes 8412 twice."""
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
    """Keep all inference calls on one thread. GET /health stays responsive during inference."""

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
                torch = sys.modules.get("torch")
                # Releasing cached VRAM is best effort. A driver error here used
                # to escape reconcile().result() and shut down the HTTP server.
                try:
                    if torch is not None and hasattr(torch, "cuda") and torch.cuda.is_available():
                        torch.cuda.empty_cache()
                except (RuntimeError, OSError):
                    pass
            return
        self.free_checks += 1
        if self.free_checks < 2 or self.session is not None or time.monotonic() < self.retry_after:
            return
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
        result = read_with_words(self.session.transcribe, path, words)
        if hasattr(result, "text") and isinstance(result.text, str):
            return result.text.strip()
        return str(result or "").strip()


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
        self.send_result(
            200,
            json.dumps({
                "service": "qingyu-local-v1",
                "model": "Qwen3-ASR-0.6B",
                "ok": state == "ready",
                "state": state,
            }),
            "application/json",
        )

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


class Server(ThreadingHTTPServer):
    """Windows lets a second process share a port bound with SO_REUSEADDR, which is the default here.
    Two workers would each load the model, and "stop" would only end one of them."""
    allow_reuse_address = os.name != "nt"

    def server_bind(self):
        if os.name == "nt":
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()


def publish_worker_pid(script, local_app_data):
    """Logon starts Python directly. Only the managed copy owns agent.pid."""
    if not local_app_data:
        return
    root = os.path.join(local_app_data, "QingYuIME", "LocalASR")
    if os.path.normcase(os.path.abspath(os.path.dirname(script))) != os.path.normcase(os.path.abspath(root)):
        return
    target = os.path.join(root, "agent.pid")
    pid = str(os.getpid())
    temp = target + "." + pid + ".tmp"
    try:
        with open(temp, "w", encoding="ascii") as output:
            output.write(pid)
        os.replace(temp, target)
    except OSError:
        # A locked PID file must not take down an already-bound service.
        try:
            os.remove(temp)
        except OSError:
            pass


def serve(path):
    with Server(RESIDENT, Handler) as server, ThreadPoolExecutor(max_workers=1) as executor:
        publish_worker_pid(__file__, os.environ.get("LOCALAPPDATA"))
        server.worker = Worker(path, starting=tarobird_starting)
        server.executor = executor
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            while True:
                executor.submit(server.worker.reconcile, shared_status()).result()
                time.sleep(2 if server.worker.state == "standby" else 6)
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.stderr.write("Usage: qingyu_local_win.py <model-dir>\n")
        sys.exit(2)
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    os.environ["MODELSCOPE_CACHE_ONLY"] = "1"
    serve(sys.argv[1])
