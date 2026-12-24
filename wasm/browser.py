"""Read WebGL pixels in a real browser using the release files over loopback."""
import argparse
import json
import re
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from shutil import which
from subprocess import Popen, TimeoutExpired, check_output
from tempfile import TemporaryDirectory
from threading import Event, Thread

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("site", type=Path)
parser.add_argument("--hardware", action="store_true", help="Require a hardware Vulkan renderer")
parser.add_argument("--report", type=Path)
args = parser.parse_args()
flags = (["--use-angle=vulkan", "--enable-features=Vulkan", "--enable-gpu", "--disable-software-rasterizer"]
         if args.hardware else ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"])
chrome = which("google-chrome") or which("chromium")
if not chrome:
    raise SystemExit("Install Google Chrome or Chromium")


class Handler(SimpleHTTPRequestHandler):
    def do_POST(self):
        try:
            size = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self.send_error(400)
            return
        if self.path != "/result" or not 0 < size <= 8192:
            self.send_error(400)
            return
        self.server.result = self.rfile.read(size)
        self.send_response(204)
        self.end_headers()
        self.server.done.set()


# Chrome can exhaust its virtual time budget while WebAssembly compilation
# is still running. Wait for the page's pixel comparisons in real time.
handler = partial(Handler, directory=args.site)
with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, TemporaryDirectory() as profile:
    server.done = Event()
    Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/demo.html?test#report"
    with Popen([chrome, "--headless", *flags, f"--user-data-dir={profile}", url]) as browser:
        try:
            for _ in range(60):
                if server.done.wait(1):
                    break
                if browser.poll() is not None:
                    raise SystemExit(f"Chrome exited before reporting results ({browser.returncode})")
            else:
                raise SystemExit("Timed out waiting for WebGL pixel comparisons")
        finally:
            browser.terminate()
            try:
                browser.wait(timeout=5)
            except TimeoutExpired:
                browser.kill()
            server.shutdown()
    report = json.loads(server.result)
    if report.get("tested") != "passed":
        raise SystemExit(f"WebGL test failed: {report.get('status')}")
    renderer = report["renderer"]
    if args.hardware and (not re.search("Vulkan", renderer, re.I) or
                          re.search("SwiftShader|llvmpipe|lavapipe|software|WARP|softpipe|CPU", renderer, re.I)):
        raise SystemExit(f"Hardware Vulkan required, got {renderer}")
    print("WebGL 2 upload and erasure passed on", renderer)
    if args.report:
        result = dict(renderer=renderer, browser=check_output([chrome, "--version"], text=True).strip(),
                      pixels=576 * 288, checks=["partial upload", "erasure", "full refresh", "RGBA comparison"])
        args.report.write_text(json.dumps(result, indent=2) + "\n")
