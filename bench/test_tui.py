"""Drive live terminal applications through the negotiated input encoders."""
from contextlib import contextmanager
import fcntl
import os
from pathlib import Path
import pty
import subprocess
import tempfile
import termios
import unittest

from input_check import key
from negotiation import host
from nvim_capture import editor
from probes import COLS, ENGINES, ROWS, differences


def text(view):
    return "".join(c[0] or " " for c in view.frame["cells"])


@contextmanager
def pager(multiplex):
    """Give less a terminal and isolate the optional tmux server."""
    with tempfile.TemporaryDirectory() as home:
        env = dict(PATH=os.environ["PATH"], HOME=home, TERM="xterm-256color", SHELL="/bin/sh",
                   LANG="C.UTF-8", TMUX_TMPDIR=home, LESSHISTFILE="-")
        Path(home, "rows").write_text("".join(f"Line {i:03d}\n" for i in range(1, 201)))
        args = ["less", "-Ppager", "rows"]
        tmux = ["tmux", "-L", "ratty", "-f", "/dev/null"]
        if multiplex:
            args = tmux + ["new-session", "-s", "ratty", *args]
        master, slave = pty.openpty()
        try:
            termios.tcsetwinsize(slave, (ROWS, COLS))
            with subprocess.Popen(args, cwd=home, env=env, stdin=slave, stdout=slave,
                                  stderr=slave, start_new_session=True) as process:
                try:
                    yield master
                finally:
                    if multiplex:
                        subprocess.run(tmux + ["kill-server"], cwd=home, env=env,
                                       capture_output=True, timeout=5)
                    process.kill()
        finally:
            os.close(master)
            os.close(slave)


def controlling_terminal():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


@contextmanager
def interactive_shell():
    """Start Bash with a private home and a controlling terminal for fzf."""
    with tempfile.TemporaryDirectory() as home:
        env = dict(PATH=os.environ["PATH"], HOME=home, TERM="xterm-256color", LANG="C.UTF-8",
                   PS1=r"\[\e]133;A\a\]ratty> \[\e]133;B\a\]", HISTFILE="/dev/null")
        Path(home, "choices").write_text("Alpha\nBravo\nCharlie\n")
        master, slave = pty.openpty()
        try:
            termios.tcsetwinsize(slave, (ROWS, COLS))
            with subprocess.Popen(["bash", "--noprofile", "--norc", "-i"], cwd=home, env=env,
                                  stdin=slave, stdout=slave, stderr=slave,
                                  preexec_fn=controlling_terminal) as process:
                try:
                    yield master
                finally:
                    process.kill()
        finally:
            os.close(master)
            os.close(slave)


class TestTui(unittest.TestCase):
    def test_readline(self):
        screens = []
        for engine in ENGINES:
            with interactive_shell() as master, host(engine, master) as t:
                self.assertIn("ratty>", text(t.pump()))
                t.pump(t.encode(b"Pecho Raty"))
                t.pump(t.encode(key(76)))
                result = t.pump(t.encode(key(39, text="t", base=116), key(58)))
                self.assertIn("Ratty", text(result)[COLS:])
                screens.append(text(result))
        self.assertEqual(*screens)

    def test_fzf(self):
        results = []
        for engine in ENGINES:
            with interactive_shell() as master, host(engine, master) as t:
                t.pump()
                command = b"Pfzf --reverse --no-sort --no-mouse < choices"
                initial = t.pump(t.encode(command, key(58)), quiet=0.5)
                self.assertIn("Charlie", text(initial))
                filtered = t.pump(t.encode(key(21, text="b", base=98)))
                self.assertIn("Bravo", text(filtered))
                self.assertNotIn("Charlie", text(filtered))
                result = t.pump(t.encode(key(58)), quiet=0.5)
                self.assertIn("Bravo", text(result))
                self.assertIn("ratty>", text(result)[COLS:])
                results.append(text(result))
        self.assertEqual(*results)

    def test_editor(self):
        results = {}
        for engine in ENGINES:
            with editor("call setline(1, 'abc')") as master, host(engine, master) as t:
                first = t.pump()
                self.assertIn("abc", text(first))
                insert = t.encode(key(28, text="i", base=105))
                self.assertEqual(insert, b"i")
                t.pump(insert)
                paste = t.encode(b"PHello")
                self.assertEqual(paste, b"\x1b[200~Hello\x1b[201~")
                pasted = t.pump(paste)
                self.assertIn("Helloabc", text(pasted))
                move = t.encode(key(76))
                self.assertTrue(move)
                t.pump(move)
                typed = t.pump(t.encode(key(43, text="x", base=120)))
                self.assertIn("Hellxoabc", text(typed))
                results[engine] = (move, typed.frame)
        self.assertEqual(results["ratty"][0], results["ghostty"][0])
        self.assertEqual(differences(results["ratty"][1], results["ghostty"][1]), {})

    def check_pager(self, multiplex):
        results = {}
        for engine in ENGINES:
            with pager(multiplex) as master, host(engine, master) as t:
                initial = t.pump(quiet=0.4)
                self.assertIn("Line 001", text(initial))
                down = t.encode(key(75))
                self.assertIn(down, (b"\x1b[B", b"\x1bOB"))
                moved = t.pump(down)
                self.assertNotIn("Line 001", text(moved))
                self.assertIn("Line 002", text(moved))
                page = t.encode(key(73))
                self.assertEqual(page, b"\x1b[6~")
                scrolled = t.pump(page)
                self.assertNotIn("Line 002", text(scrolled))
                self.assertIn("Line 030", text(scrolled))
                # The tmux status line may contain a clock or hostname.
                results[engine] = (down, page, text(scrolled)[:COLS * 20])
        self.assertEqual(results["ratty"], results["ghostty"])

    def test_less(self):
        self.check_pager(False)

    def test_tmux(self):
        self.check_pager(True)


if __name__ == "__main__":
    unittest.main()
