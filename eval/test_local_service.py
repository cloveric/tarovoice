"""The managed worker tested via an in-process socket pair. No TCP listener or model download."""
import importlib.util
import json
from pathlib import Path
import socket
import sys
import tempfile
import types
import unittest
from concurrent.futures import ThreadPoolExecutor
from unittest.mock import Mock, call, patch

spec = importlib.util.spec_from_file_location(
    "qingyu_local", Path(__file__).resolve().parents[1] / "Sources/QingYuApp/Resources/qingyu_local.py")
local = importlib.util.module_from_spec(spec)
spec.loader.exec_module(local)


def exchange(worker, path, payload=None, **headers):
    with ThreadPoolExecutor(max_workers=1) as executor:
        server = types.SimpleNamespace(worker=worker, executor=executor)
        a, b = socket.socketpair()
        with a, b:
            body = b"" if payload is None else json.dumps(payload).encode()
            method = "GET" if payload is None else "POST"
            headers.setdefault("Content-Type", "application/json")
            headers["Content-Length"] = len(body)
            head = "".join(f"{key}: {value}\r\n" for key, value in headers.items())
            a.sendall(f"{method} {path} HTTP/1.0\r\n{head}\r\n".encode() + body)
            a.shutdown(socket.SHUT_WR)
            local.Handler(b, ("127.0.0.1", 0), server)
            b.shutdown(socket.SHUT_WR)
            result = a.makefile("rb")
            with result:
                response, data = result.read().split(b"\r\n\r\n", 1)
            return int(response.split()[1]), data.decode()


class ResidentTests(unittest.TestCase):
    def test_word_list_reaches_the_model_but_never_the_text(self):
        def session(*replies):
            spoken = Mock(side_effect=[types.SimpleNamespace(text=t) for t in replies])
            return types.SimpleNamespace(transcribe=spoken)
        words = ["时砚", "青禾", "Skydive"]
        with tempfile.NamedTemporaryFile(suffix=".wav") as audio:
            def ask(session, **extra):
                worker = local.Worker("fixture")
                worker.session, worker.state = session, "ready"
                return exchange(worker, "/transcribe", {"path": audio.name, **extra})
            told = session("时砚负责 Skydive。")
            self.assertEqual(ask(told, words=words), (200, "时砚负责 Skydive。"))
            told.transcribe.assert_called_once_with(audio.name, context="时砚、青禾、Skydive")
            # A near silent recording can come back as the list itself.
            echo = session("时砚、青禾、Skydive", "嗯")
            self.assertEqual(ask(echo, words=words), (200, "嗯"))
            self.assertEqual(echo.transcribe.call_args, call(audio.name))
            # Two names on their own are a perfectly good answer.
            self.assertEqual(ask(session("时砚和青禾"), words=words), (200, "时砚和青禾"))
            for bad in (None, "时砚", [], [1, "", "x" * 41]):
                plain = session("好")
                self.assertEqual(ask(plain, words=bad), (200, "好"))
                plain.transcribe.assert_called_once_with(audio.name)
            old = types.SimpleNamespace(transcribe=lambda path: types.SimpleNamespace(text="旧版也能用"))
            self.assertEqual(ask(old, words=words), (200, "旧版也能用"))

    def test_release_error_does_not_end_service_or_prevent_reloading(self):
        mlx = Mock()
        mlx.clear_cache.side_effect = RuntimeError("fixture GPU failure")
        worker = local.Worker("model", load=Mock())
        with patch.dict(sys.modules, {"mlx.core": mlx}):
            for shared in ("absent", "absent", "ready"):
                worker.reconcile(shared)
            mlx.clear_cache.assert_called_once()
            self.assertEqual((worker.state, worker.session), ("standby", None))
            worker.reconcile("absent")
            worker.reconcile("absent")
        self.assertEqual((worker.state, worker.load.call_count), ("ready", 2))

    def test_tarobird_plain_health_identified_by_status_in_both_start_orders(self):
        connection = Mock()
        reply = connection.return_value.getresponse.return_value
        reply.status = 200
        status = b'{"format":1,"service":"tarobot-qwen3-asr","modelPresent":true,"activeRequests":1,"exiting":false}'
        reply.read.side_effect = [b"ok\n", status] * 3
        worker = local.Worker("fixture", Mock())
        for _ in range(2):
            worker.reconcile(local.shared_status(connection))
        worker.load.assert_not_called()
        worker.reconcile("absent")
        worker.reconcile("absent")
        self.assertEqual(worker.state, "ready")
        worker.reconcile(local.shared_status(connection))
        self.assertEqual(worker.state, "standby")
        self.assertIsNone(worker.session)
        self.assertEqual(connection.return_value.request.call_args_list,
                         [call("GET", "/health"), call("GET", "/status")] * 3)
        self.assertEqual(connection.return_value.close.call_count, 6)

    def test_tarobird_partial_failure_is_not_a_second_model_trigger(self):
        for code, body, expected in [
            (404, b'', "unconfirmed"), (302, b'', "unconfirmed"), (503, b'', "busy"),
            (200, b'not json', "unconfirmed"), (200, b'{"format":1,"service":"other"}', "unconfirmed"),
            (200, b'{"format":true,"service":"tarobot-qwen3-asr"}', "unconfirmed"),
            (200, b'{"format":1,"service":"tarobot-qwen3-asr","exiting":true}', "busy"),
            (200, b'{"format":1,"service":"tarobot-qwen3-asr","modelPresent":false}', "busy"),
            (200, TimeoutError(), "busy"), (200, ConnectionRefusedError(), "busy")
        ]:
            connection = Mock()
            first, second = Mock(status=200), Mock(status=code)
            first.read.return_value = b"ok"
            second.read.side_effect = [body]
            connection.return_value.getresponse.side_effect = [first, second]
            self.assertEqual(local.shared_status(connection), expected)
        conn = Mock()
        conn.return_value.getresponse.side_effect = local.http.client.RemoteDisconnected()
        self.assertEqual(local.shared_status(conn), "busy")

    def test_registered_tarobird_cold_start_and_bounded_fallback(self):
        load, starting = Mock(), Mock(return_value=True)
        worker = local.Worker("fixture", load, starting)
        with patch.object(local.time, "monotonic", return_value=1) as now:
            for _ in range(5):
                worker.reconcile("absent")
            starting.assert_called_once()
            load.assert_not_called()
            worker.reconcile("ready")
            self.assertEqual(worker.state, "standby")
            for _ in range(2):
                worker.reconcile("absent")
            now.return_value = 25
            worker.reconcile("absent")
            load.assert_called_once()
            self.assertEqual(worker.state, "ready")
        with patch.object(local.os.path, "isfile", return_value=False), patch.object(local.subprocess, "run") as command:
            self.assertFalse(local.tarobird_starting())
            command.assert_not_called()

    def test_shared_service_prevents_load_and_wins_after_recovery(self):
        load = Mock()
        worker = local.Worker("fixture", load)
        for state in ["ready", "absent", "ready", "busy", "busy", "absent"]:
            worker.reconcile(state)
        load.assert_not_called()
        worker.reconcile("absent")
        worker.reconcile("absent")
        load.assert_called_once()
        self.assertEqual(worker.state, "ready")
        worker.reconcile("ready")
        self.assertIsNone(worker.session)
        self.assertEqual(worker.state, "standby")
        self.assertFalse(json.loads(exchange(worker, "/health")[1])["ok"])

    def test_shared_probe(self):
        connection = Mock()
        reply = connection.return_value.getresponse.return_value
        for code, body, expected in [(200, b'{"ok":true,"model":"Qwen3-ASR-0.6B"}', "ready"),
                                     (200, b'{"ok":true,"model":"SenseVoiceSmall-int8"}', "ready"),
                                     (200, b'{"ok":true,"model":"sherpa-onnx-sense-voice-zh-en"}', "ready"),
                                     (200, b'{"ok":true,"model":"Paraformer-zh-small-int8"}', "ready"),
                                     (200, b'{"ok":true,"model":"other"}', "unconfirmed"),
                                     (200, b'{"ok":false}', "busy"), (503, b'', "busy"),
                                     (200, b'{"ok":true}', "unconfirmed"), (200, b'{}', "foreign"),
                                     (302, b'', "foreign"), (200, b'html', "foreign")]:
            reply.status, reply.read.return_value = code, body
            self.assertEqual(local.shared_status(connection), expected)
        for error, state in [(ConnectionRefusedError(), "absent"), (TimeoutError(), "busy")]:
            connection.return_value.request.side_effect = error
            self.assertEqual(local.shared_status(connection), state)

    def test_health_and_transcription(self):
        session = Mock()
        session.transcribe.return_value.text = "  明天下午三点开会。 "
        worker = local.Worker("fixture", lambda _: session)
        payload = {"path": str(Path(__file__).resolve())}
        self.assertEqual(exchange(worker, "/transcribe", payload)[0], 503)
        worker.reconcile("absent")
        worker.reconcile("absent")
        code, data = exchange(worker, "/health")
        self.assertEqual(code, 200)
        self.assertEqual(json.loads(data), {"service": "qingyu-local-v1", "model": "Qwen3-ASR-0.6B",
                                           "ok": True, "state": "ready"})
        self.assertEqual(exchange(worker, "/transcribe", payload), (200, "明天下午三点开会。"))
        self.assertEqual(exchange(worker, "/transcribe", {})[0], 400)
        self.assertEqual(exchange(worker, "/transcribe", payload, **{"Content-Type": "text/plain"})[0], 400)
        session.transcribe.return_value.text = " "
        self.assertEqual(exchange(worker, "/transcribe", payload)[0], 422)
        session.transcribe.side_effect = ValueError("private path")
        self.assertEqual(exchange(worker, "/transcribe", payload), (500, "transcription failed"))

    def test_load_failure_has_backoff(self):
        load = Mock(side_effect=ValueError("bad weights"))
        worker = local.Worker("fixture", load)
        for _ in range(5):
            worker.reconcile("absent")
        load.assert_called_once()
        self.assertEqual(worker.state, "failed")
        self.assertFalse(json.loads(exchange(worker, "/health")[1])["ok"])

    def test_no_load_when_resident_port_taken(self):
        with patch.object(local, "ThreadingHTTPServer", side_effect=OSError("in use")) as server, \
                patch.object(local, "Worker") as worker:
            with self.assertRaises(OSError):
                local.serve("fixture")
            server.assert_called_once_with(("127.0.0.1", 18412), local.Handler)
            worker.assert_not_called()
