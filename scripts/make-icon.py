#!/usr/bin/env python3
"""Draws app/playscope.ico: the green target that icon_rgba() in app/src/main.rs draws for the tray, at every size Windows uses."""
import pathlib
import struct
import zlib

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
GREEN, DARK = (0x3D, 0xD6, 0x8C), (0x12, 0x14, 0x19)


def pixels(n):
    """RGBA rows. Distances are those of the 32 pixel icon, with smooth edges."""
    scale = n / 32
    def within(d, radius):
        return min(max((radius * scale - d) + 0.5, 0), 1)
    for y in range(n):
        row = bytearray()
        for x in range(n):
            d = ((x + 0.5 - n / 2) ** 2 + (y + 0.5 - n / 2) ** 2) ** 0.5
            dark = within(d, 6) + within(d, 11) - within(d, 9)
            row += bytes(round(g + (k - g) * dark) for g, k in zip(GREEN, DARK)) + bytes([round(255 * within(d, 15.5))])
        yield bytes(row)


def png(n):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"".join(b"\0" + r for r in pixels(n)), 9)) + chunk(b"IEND", b""))


def bmp(n):
    """What Windows expects below 256 pixels: BGRA from the bottom up, then an empty mask."""
    rows = [b"".join(bytes((r[i + 2], r[i + 1], r[i], r[i + 3])) for i in range(0, len(r), 4)) for r in pixels(n)]
    return struct.pack("<IiiHHIIiiII", 40, n, n * 2, 1, 32, 0, 0, 0, 0, 0, 0) + b"".join(reversed(rows)) + bytes((n + 31) // 32 * 4 * n)


images = [png(n) if n == 256 else bmp(n) for n in SIZES]
out, offset = struct.pack("<HHH", 0, 1, len(SIZES)), 6 + 16 * len(SIZES)
for n, image in zip(SIZES, images):
    out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(image), offset)
    offset += len(image)
(pathlib.Path(__file__).parent.parent / "app/playscope.ico").write_bytes(out + b"".join(images))
