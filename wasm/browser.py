"""Read WebGL pixels in a real browser using the release files over loopback."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from shutil import which
from subprocess import check_output
from sys import argv
from tempfile import TemporaryDirectory
from threading import Thread

chrome = which("google-chrome") or which("chromium")
if not chrome:
    raise SystemExit("Install Google Chrome or Chromium")
handler = partial(SimpleHTTPRequestHandler, directory=Path(argv[1]))
with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, TemporaryDirectory() as profile:
    Thread(target=server.serve_forever, daemon=True).start()
    dom = check_output([
        chrome, "--headless", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
        "--virtual-time-budget=8000", "--dump-dom", f"--user-data-dir={profile}",
        f"http://127.0.0.1:{server.server_port}/demo.html?test",
    ], text=True, timeout=60)
    server.shutdown()
    if 'data-tested="passed"' not in dom:
        raise SystemExit(dom[:1800])
    print("WebGL 2 upload and erasure passed")
