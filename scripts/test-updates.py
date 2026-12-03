"""Updates through the real WinSparkle.dll, on Windows: test-updates.py WinSparkle.dll

Serves a feed made by appcast.py and signed with a throwaway key. WinSparkle must accept the signed installer and refuse
one that was changed after signing. Each case is its own process, because WinSparkle can only be set up once.
"""
import ctypes
import http.server
import re
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import appcast


def case(dll, tampered: bool):
    work = Path(tempfile.mkdtemp())
    key, setup = work / "key.pem", work / "PlayScope-Setup.exe"
    appcast.openssl("genpkey", "-algorithm", "ed25519", "-out", key)
    setup.write_bytes(b"MZ" + bytes(range(256)) * 64)
    signature = appcast.sign(key, setup)
    served = setup.read_bytes()
    if tampered:
        served = served[:-1] + b"!"

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            print("  request", self.path, flush=True)

        def do_GET(self):
            url = f"http://127.0.0.1:{web.server_port}/PlayScope-Setup.exe"
            body = served if self.path.endswith(".exe") else appcast.feed("99.0.0", url, signature, len(served), "<p>Test</p>").encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            self.log_message()

    web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=web.serve_forever, daemon=True).start()

    ws = ctypes.CDLL(dll)
    # The key built into the app must be one WinSparkle accepts.
    real = re.search(r'PUBLIC_KEY: &str = "(.+?)"', (appcast.changelog.ROOT / "app/src/updates.rs").read_text(encoding="utf-8")).group(1)
    assert ws.win_sparkle_set_eddsa_public_key(real.encode()) == 1, "WinSparkle rejected the app's public key"
    assert ws.win_sparkle_set_eddsa_public_key(appcast.public_key(key).encode()) == 1

    done, result = threading.Event(), []

    @ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_wchar_p)
    def run_installer(path):
        result.append("accepted" if Path(path).read_bytes() == served else "wrong file")
        done.set()
        return 1

    @ctypes.CFUNCTYPE(None)
    def error():
        result.append("refused")
        done.set()

    ws.win_sparkle_set_user_run_installer_callback(run_installer)
    ws.win_sparkle_set_error_callback(error)
    ws.win_sparkle_set_app_details("PlayScope", "PlayScope update test", "0.0.1")
    ws.win_sparkle_set_appcast_url(f"http://127.0.0.1:{web.server_port}/appcast.xml".encode())
    ws.win_sparkle_set_automatic_check_for_updates(0)
    ws.win_sparkle_init()
    ws.win_sparkle_check_update_with_ui_and_install()
    done.wait(60)
    print("  result", result, flush=True)
    # WinSparkle's window may still be open, so leave without waiting for it.
    import os
    os._exit(0 if result == (["refused"] if tampered else ["accepted"]) else 1)


if __name__ == "__main__":
    if len(sys.argv) == 3:
        case(sys.argv[1], sys.argv[2] == "tampered")
    for name in ("signed", "tampered"):
        print(f"{name} installer:", flush=True)
        if subprocess.run([sys.executable, __file__, str(Path(sys.argv[1]).resolve()), name], timeout=120).returncode:
            sys.exit(f"Failed: {name} installer")
    print("ok: signed updates are accepted and changed ones are refused")
