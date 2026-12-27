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
from probes import COLS, ENGINES, ROWS, differences, session

CYCLES = int(os.environ.get("RATTY_TUI_CYCLES", "4"))
if not 1 <= CYCLES <= 10000:
    raise ValueError("Expected 1 to 10000 TUI cycles")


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
    @contextmanager
    def paired_host(self, master):
        # Forward each reply only once. Compare all blocks from the same PTY,
        # including intermediate redraws, mode changes, and host input bytes.
        with host("ratty", master) as t, session("ghostty") as peer:
            exchange = t.exchange

            def checked(block, **options):
                result = exchange(block, **options)
                self.assertTrue(result[2] == peer(block, **options)[2],
                                block if isinstance(block, tuple) else block[:100])
                return result

            t.exchange = checked
            yield t

    def test_editor_cycles(self):
        command = "call setline(1, map(range(1, 300), 'printf(\"Row %03d\", v:val)'))"
        with editor(command, "set noshowmode noruler laststatus=0") as master, self.paired_host(master) as t:
            self.assertIn("Row 001", text(t.pump()))
            for i in range(CYCLES):
                with self.subTest(cycle=i):
                    row = 1 + (i * 83) % 300
                    target = f"Row {row:03d}"
                    if i % 4 == 0:
                        t.pump(resize=(78, 20) if i % 8 == 0 else (103, 32))
                    label = f"edit-{i} 界 "
                    paste = t.encode(b"P" + label.encode())
                    self.assertTrue(paste.startswith(b"\x1b[200~"))
                    t.pump(f"{row}G0i".encode(), quiet=0.1)
                    result = t.pump(paste, quiet=0.1)
                    edited = "".join(cell[0] for cell in result.frame["cells"])
                    self.assertIn(label + target, edited)
                    undone = text(t.pump(t.encode(key(120)) + b"0u", quiet=0.1))
                    self.assertIn(target, undone)
                    self.assertNotIn(label, undone)

    def test_pager_cycles(self):
        with pager(False) as master, self.paired_host(master) as t:
            self.assertIn("Line 001", text(t.pump(quiet=0.4)))
            first = 1
            for i in range(CYCLES):
                with self.subTest(cycle=i):
                    down = i % 64 < 32
                    first += 1 if down else -1
                    moved = t.pump(t.encode(key(75 if down else 78)), quiet=0.1)
                    self.assertTrue(text(moved).startswith(f"Line {first:03d}"))

    def test_shell_cycles(self):
        with interactive_shell() as master, self.paired_host(master) as t:
            self.assertIn("ratty>", text(t.pump()))
            for i in range(CYCLES):
                with self.subTest(cycle=i):
                    # Produce a unique marker that cannot match the echoed command.
                    command = f"printf 'row-%04d\\n' {i}".encode()
                    keys = t.encode(b"P" + command, key(58))
                    self.assertTrue(keys.startswith(b"\x1b[200~"))
                    screen = text(t.pump(keys, quiet=0.1))
                    self.assertIn(f"row-{i:04d}", screen)
                    self.assertTrue(screen.rstrip().endswith("ratty>"))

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
