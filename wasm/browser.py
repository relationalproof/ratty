"""Read WebGL pixels in a real browser using the release files over loopback."""
import argparse
import html
import json
import re
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from shutil import which
from subprocess import check_output
from tempfile import TemporaryDirectory
from threading import Thread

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
handler = partial(SimpleHTTPRequestHandler, directory=args.site)
with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, TemporaryDirectory() as profile:
    Thread(target=server.serve_forever, daemon=True).start()
    dom = check_output([
        chrome, "--headless", *flags,
        "--virtual-time-budget=8000", "--dump-dom", f"--user-data-dir={profile}",
        f"http://127.0.0.1:{server.server_port}/demo.html?test",
    ], text=True, timeout=60)
    server.shutdown()
    if 'data-tested="passed"' not in dom:
        raise SystemExit(dom[:1800])
    renderer = html.unescape(re.search(r'data-renderer="([^"]*)"', dom)[1])
    if args.hardware and (not re.search("Vulkan", renderer, re.I) or
                          re.search("SwiftShader|llvmpipe|lavapipe|software|WARP|softpipe|CPU", renderer, re.I)):
        raise SystemExit(f"Hardware Vulkan required, got {renderer}")
    print("WebGL 2 upload and erasure passed on", renderer)
    if args.report:
        result = dict(renderer=renderer, browser=check_output([chrome, "--version"], text=True).strip(),
                      pixels=576 * 288, checks=["partial upload", "erasure", "full refresh", "RGBA comparison"])
        args.report.write_text(json.dumps(result, indent=2) + "\n")
