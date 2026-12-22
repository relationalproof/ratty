"""Run a live PTY with a persistent terminal probe and feed back its replies."""
from contextlib import contextmanager
from dataclasses import dataclass
import os
import select
import termios
import time

from probes import COLS, ROWS, decode, replies, session, validate_geometry


@dataclass
class Exchange:
    output: bytes
    replies: bytes
    frame: dict


class PtyHost:
    """One host owns the master. Only PTY writes travel back to the child."""

    def __init__(self, master, exchange):
        self.master = master
        self.exchange = exchange
        self.cols, self.rows = COLS, ROWS

    def encode(self, *events):
        """Encode each host event using the modes from the latest checkpoint."""
        return b"".join(self.exchange(event, host_input=True)[2] for event in events)

    def pump(self, keys=b"", *, resize=None, quiet=0.25, timeout=5, limit=1 << 20):
        """Return one checkpoint after all writes drain and output settles."""
        deadline = time.monotonic() + timeout
        pending = bytearray(keys)
        output, sent, events = bytearray(), bytearray(), bytearray()
        frame = None

        def process(block):
            nonlocal frame
            frame = decode(self.exchange(block)[2], cols=self.cols, rows=self.rows)
            trace = frame["events"]
            events.extend(trace)
            for reply in replies(trace):
                pending.extend(reply)
                sent.extend(reply)

        if resize is not None:
            validate_geometry(resize)
            cols, rows = resize[:2]
            termios.tcsetwinsize(self.master, (rows, cols))
            self.cols, self.rows = cols, rows
            process(resize)

        while True:
            if len(keys) + len(output) + len(sent) > limit:
                raise ValueError("PTY exchange exceeded the byte limit")
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("PTY exchange did not settle")
            idle = frame is not None and not pending
            delay = min(quiet, remaining) if idle else remaining
            readable, writable, _ = select.select(
                [self.master], [self.master] if pending else [], [], delay)
            if not readable and not writable and idle and delay == quiet:
                frame["events"] = bytes(events)
                return Exchange(bytes(output), bytes(sent), frame)
            if writable:
                try:
                    n = os.write(self.master, pending)
                    del pending[:n]
                except BlockingIOError:
                    pass
            if readable:
                try:
                    data = os.read(self.master, 65536)
                except BlockingIOError:
                    continue
                if not data:
                    raise EOFError("PTY closed")
                output.extend(data)
                process(data)


@contextmanager
def host(engine, master):
    """Borrow the master and restore its blocking mode on exit."""
    with session(engine) as exchange:
        blocking = os.get_blocking(master)
        os.set_blocking(master, False)
        try:
            yield PtyHost(master, exchange)
        finally:
            os.set_blocking(master, blocking)
