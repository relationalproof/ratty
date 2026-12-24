"""Kitty relative placements that require version 5 across a host change."""


def placements():
    # A child binds to automatic ID 1 on image 8. A later named ID 1
    # shadows it for new requests without changing the existing binding.
    def put(ident, extra=""):
        return f"\x1b_Ga=T,i={ident},C=1,s=1,v=1{extra};YWJj/w==\x1b\\".encode()

    for screen, enter in (("primary", b""), ("alternate", b"\x1b[?1049h")):
        parent = enter + put(7) + b"\x1b[2;2H" + put(8) + put(9, ",P=8")
        named = b"\x1b[3;3H\x1b_Ga=p,i=8,p=1,C=1\x1b\\"
        for action, command in (("delete", b"a=d,d=i,i=8,p=1"), ("replace", b"a=p,i=8,p=1,C=1")):
            packet = b"\x1b_G" + command + b"\x1b\\"
            for cut in (1, 7, len(packet) - 1):
                yield (f"{screen}-{action}-{cut}", parent, named + packet[:cut],
                       packet[cut:] + b"\x1b_Ga=p,i=7,C=1\x1b\\")
