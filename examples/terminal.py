"""Plain text PTY viewer for Unix. Run with a command, or with an interactive shell."""
import errno
import fcntl
import os
import pty
import select
import signal
import struct
import sys
import termios
import tty
from contextlib import contextmanager

from ratty import Terminal, pty_replies


@contextmanager
def raw_input(enabled):
    if enabled:
        saved = termios.tcgetattr(0)
        tty.setraw(0)
    try:
        yield
    finally:
        if enabled:
            termios.tcsetattr(0, termios.TCSADRAIN, saved)


def write_all(fd, data):
    while data:
        data = data[os.write(fd, data):]


def run(command):
    interactive = os.isatty(0) and os.isatty(1)
    cols, rows = os.get_terminal_size() if interactive else (80, 24)
    if not command and not interactive:
        raise SystemExit("Pass a command when running without a terminal")
    command = command or [os.environ.get("SHELL", "/bin/sh")]
    pid, master = pty.fork()
    if not pid:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        os.environ["TERM"] = "xterm-256color"
        os.execvp(command[0], command)

    try:
        with Terminal(cols, rows, 1000) as term, raw_input(interactive):
            while True:
                ready = select.select([master, 0] if interactive else [master], [], [])[0]
                if 0 in ready:
                    data = os.read(0, 4096)
                    if not data or b"\x1d" in data:
                        os.kill(pid, signal.SIGHUP)
                        break
                    write_all(master, data)
                if master in ready:
                    try:
                        data = os.read(master, 4096)
                    except OSError as error:
                        if error.errno == errno.EIO:
                            break
                        raise
                    if not data:
                        break
                    while data:
                        data = data[term.feed(data):]
                        for reply in pty_replies(term.events()):
                            write_all(master, reply)
                    if interactive:
                        write_all(1, b"\x1b[H\x1b[2J" + term.text().replace("\n", "\r\n").encode())
            if not interactive:
                print(term.text().rstrip())
    finally:
        os.close(master)
        _, status = os.waitpid(pid, 0)
    return os.waitstatus_to_exitcode(status)


if __name__ == "__main__":
    raise SystemExit(run(sys.argv[1:]))
