"""Capture a temporary Neovim session without reading user files or configuration."""
from contextlib import contextmanager
import os
import pty
import select
import subprocess
import tempfile
import termios
import time

from probes import COLS, ROWS, ROOT

NVIM = ROOT / "build/public/nvim-linux-x86_64/bin/nvim"


def read_frame(fd, *, ending=b""):
    """Wait for a quiet interval following the requested terminal marker."""
    deadline = time.monotonic() + 5
    data = bytearray()
    while time.monotonic() < deadline:
        if select.select([fd], [], [], 0.25)[0]:
            data.extend(os.read(fd, 65536))
        elif data and data.endswith(ending):
            return bytes(data)
    raise TimeoutError("Neovim did not finish drawing")


@contextmanager
def editor(*commands):
    with tempfile.TemporaryDirectory() as home:
        env = dict(PATH=os.environ["PATH"], HOME=home, TERM="xterm-256color", LANG="C.UTF-8")
        args = [NVIM, "--clean", "-n", "-i", "NONE"]
        for command in commands:
            args.extend(["-c", command])
        master, slave = pty.openpty()
        try:
            termios.tcsetwinsize(slave, (ROWS, COLS))
            with subprocess.Popen(args, env=env, cwd=home, stdin=slave, stdout=slave, stderr=slave) as p:
                try:
                    yield master
                finally:
                    p.kill()
        finally:
            os.close(slave)
            os.close(master)


def capture():
    with editor("call setline(1, map(range(1, 120), 'printf(\"Row %03d\", v:val)'))") as master:
        stream = read_frame(master)
        if b"Row 001" not in stream:
            raise RuntimeError("Missing initial editor text")
        frames = {"open": stream}
        for name, keys in [("edit", b"12G0iRatty \x1b"), ("scroll", b"90Gzz")]:
            os.write(master, keys)
            stream += read_frame(master)
            frames[name] = stream
        return frames
