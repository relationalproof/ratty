"""Drive a real PTY or ConPTY through the Python ABI 1 binding."""
from contextlib import contextmanager
import os
import subprocess
import sys
import time

from ratty import Terminal, pty_replies


def child():
    if not sys.stdin.isatty() or not sys.stdout.isatty():
        raise RuntimeError("Expected terminal handles")
    print("RATTY_READY", flush=True)
    text = input()
    width, height = os.get_terminal_size()
    print(f"RATTY_GOT_{text}_{width}x{height}", flush=True)
    # Keep the terminal open until the host has inspected the final screen.
    input()


@contextmanager
def console():
    args = [sys.executable, "-B", __file__, "--child"]
    if sys.platform == "win32":
        from winpty import Backend, PTY
        pty = PTY(80, 24, backend=Backend.ConPTY)
        if not pty.spawn(args[0], cmdline=" " + subprocess.list2cmdline(args[1:])):
            raise RuntimeError("Cannot launch the ConPTY child")
        yield (lambda: pty.read().encode(), lambda b: pty.write(b.decode()), pty.set_size)
        # All reads are synchronous. There is no pending I/O to cancel here.
        deadline = time.monotonic() + 5
        while pty.isalive():
            if time.monotonic() > deadline:
                raise TimeoutError("ConPTY child did not exit")
            time.sleep(0.01)
        if pty.get_exitstatus() != 0:
            raise RuntimeError("ConPTY child failed")
        return

    import fcntl
    import select
    import struct
    import termios

    master, slave = os.openpty()

    def resize(cols, rows):
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def read():
        return os.read(master, 4096) if select.select([master], [], [], 0.2)[0] else b""

    try:
        resize(80, 24)
        with subprocess.Popen(args, stdin=slave, stdout=slave, stderr=slave) as proc:
            try:
                yield read, lambda b: os.write(master, b), resize
                if proc.wait(timeout=5):
                    raise RuntimeError("PTY child failed")
            finally:
                if proc.poll() is None:
                    proc.kill()
    finally:
        os.close(slave)
        os.close(master)


def test():
    with Terminal(80, 24) as term, console() as (read, write, resize):
        def wait_for(marker):
            deadline = time.monotonic() + 15
            while marker not in term.text():
                if time.monotonic() > deadline:
                    raise TimeoutError((marker, term.text()))
                data = read()
                if not data:
                    time.sleep(0.01)
                while data:
                    data = data[term.feed(data):]
                    for reply in pty_replies(term.events()):
                        write(reply)

        wait_for("RATTY_READY")
        resize(91, 28)
        term.resize(91, 28)
        enter = term.key(58)
        write(term.key(20, text="a", unshifted=97) + term.paste(b"bc") + enter)
        wait_for("RATTY_GOT_abc_91x28")
        write(enter)
    print("Live terminal input, paste, resize, and screen readback passed")


if __name__ == "__main__":
    if "--child" in sys.argv:
        child()
    else:
        test()
