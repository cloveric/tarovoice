"""Exercise the Windows worker without binding a port, reading a model or loading torch."""
import importlib.util
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location(
    "qingyu_local_win", Path(__file__).resolve().parents[1] / "windows/assets/qingyu_local_win.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class WindowsWorkerTests(unittest.TestCase):
    def test_release_error_does_not_end_service_or_prevent_reloading(self):
        torch = Mock()
        torch.cuda.is_available.return_value = True
        torch.cuda.empty_cache.side_effect = RuntimeError("fixture GPU failure")
        service = worker.Worker("model", load=Mock())
        with patch.dict(sys.modules, torch=torch):
            service.reconcile("absent")
            service.reconcile("absent")
            self.assertEqual(service.state, "ready")
            service.reconcile("ready")
            torch.cuda.empty_cache.assert_called_once()
            self.assertEqual(service.state, "standby")
            self.assertIsNone(service.session)
            service.reconcile("absent")
            service.reconcile("absent")
            self.assertEqual(service.state, "ready")
            self.assertEqual(service.load.call_count, 2)

    def test_word_list_is_optional_for_the_model(self):
        service = worker.Worker("model")
        service.session = Mock()
        service.session.transcribe.return_value = "时砚负责"
        self.assertEqual(service.transcribe("a.wav", ["时砚"]), "时砚负责")
        service.session.transcribe.assert_called_once_with("a.wav", context="时砚")
        model = Mock()
        model.transcribe.return_value = [Mock(text=" 好 ")]
        session = worker._QwenASRSess.__new__(worker._QwenASRSess)
        session._model = model
        self.assertEqual((session.transcribe("a.wav"), session.transcribe("a.wav", context="时砚")), ("好", "好"))
        self.assertEqual([c.kwargs for c in model.transcribe.call_args_list],
                         [{"audio": "a.wav", "language": None}, {"audio": "a.wav", "language": None, "context": "时砚"}])
        # The fallback model has no such option.
        plain = Mock(spec=["transcribe"])
        plain.transcribe = lambda path: "好"
        self.assertEqual(worker.read_with_words(plain.transcribe, "a.wav", ["时砚"]), "好")

    def test_only_managed_worker_publishes_its_pid_after_binding(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            root = base / "QingYuIME" / "LocalASR"
            root.mkdir(parents=True)
            pid = root / "agent.pid"
            pid.write_text("1234")
            worker.publish_worker_pid(base / "copy.py", folder)
            self.assertEqual(pid.read_text(), "1234")
            with patch.object(worker, "__file__", str(root / "qingyu_local_win.py")), \
                    patch.dict(os.environ, LOCALAPPDATA=folder), \
                    patch.object(worker, "Server", side_effect=OSError("occupied")):
                with self.assertRaises(OSError):
                    worker.serve("model")
            self.assertEqual(pid.read_text(), "1234")
            with patch.object(worker, "__file__", str(root / "qingyu_local_win.py")), \
                    patch.dict(os.environ, LOCALAPPDATA=folder), \
                    patch.object(worker, "Server"), \
                    patch.object(worker.threading, "Thread"), \
                    patch.object(worker, "shared_status", side_effect=KeyboardInterrupt):
                worker.serve("model")
            self.assertEqual(pid.read_text(), str(os.getpid()))
            self.assertFalse(list(root.glob("*.tmp")))

    def test_port_is_exclusive_on_windows(self):
        server = worker.Server.__new__(worker.Server)
        server.socket = Mock()
        with patch.object(worker.os, "name", "nt"), \
                patch.object(worker.socket, "SO_EXCLUSIVEADDRUSE", -5, create=True), \
                patch.object(worker.ThreadingHTTPServer, "server_bind") as bind:
            server.server_bind()
        server.socket.setsockopt.assert_called_once_with(worker.socket.SOL_SOCKET, -5, 1)
        bind.assert_called_once_with()

    def test_locked_pid_file_preserves_old_file_and_cleans_up(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / "QingYuIME" / "LocalASR"
            root.mkdir(parents=True)
            pid = root / "agent.pid"
            pid.write_text("1234")
            with patch.object(os, "replace", side_effect=PermissionError):
                worker.publish_worker_pid(root / "qingyu_local_win.py", folder)
            self.assertEqual(pid.read_text(), "1234")
            self.assertFalse(list(root.glob("*.tmp")))
