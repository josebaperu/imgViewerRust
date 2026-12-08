#!/usr/bin/env python3
"""Draw a simple app icon PNG with the standard library."""

import struct
import sys
import zlib

SIZE = 1024


def chunk(kind: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(kind + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)


def png(size: int, rgba: bytes) -> bytes:
    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"".join(
        [
            b"\x89PNG\r\n\x1a\n",
            chunk(b"IHDR", ihdr),
            chunk(b"IDAT", zlib.compress(bytes(raw), 9)),
            chunk(b"IEND", b""),
        ]
    )


def set_px(buf: bytearray, size: int, x: int, y: int, color: tuple[int, int, int, int]) -> None:
    if 0 <= x < size and 0 <= y < size:
        i = (y * size + x) * 4
        buf[i : i + 4] = bytes(color)


def fill_rounded(buf: bytearray, size: int, radius: int, color: tuple[int, int, int, int]) -> None:
    r2 = radius * radius
    for y in range(size):
        for x in range(size):
            dx = 0
            dy = 0
            if x < radius and y < radius:
                dx, dy = radius - x, radius - y
            elif x >= size - radius and y < radius:
                dx, dy = x - (size - radius - 1), radius - y
            elif x < radius and y >= size - radius:
                dx, dy = radius - x, y - (size - radius - 1)
            elif x >= size - radius and y >= size - radius:
                dx, dy = x - (size - radius - 1), y - (size - radius - 1)
            if dx * dx + dy * dy <= r2:
                set_px(buf, size, x, y, color)


def fill_circle(buf: bytearray, size: int, cx: int, cy: int, radius: int, color: tuple[int, int, int, int]) -> None:
    r2 = radius * radius
    for y in range(cy - radius, cy + radius + 1):
        for x in range(cx - radius, cx + radius + 1):
            if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r2:
                set_px(buf, size, x, y, color)


def fill_tri(buf: bytearray, size: int, points: list[tuple[int, int]], color: tuple[int, int, int, int]) -> None:
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    min_x, max_x = max(min(xs), 0), min(max(xs), size - 1)
    min_y, max_y = max(min(ys), 0), min(max(ys), size - 1)

    def edge(a, b, p):
        return (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])

    a, b, c = points
    for y in range(min_y, max_y + 1):
        for x in range(min_x, max_x + 1):
            p = (x, y)
            w0 = edge(b, c, p)
            w1 = edge(c, a, p)
            w2 = edge(a, b, p)
            if (w0 >= 0 and w1 >= 0 and w2 >= 0) or (w0 <= 0 and w1 <= 0 and w2 <= 0):
                set_px(buf, size, x, y, color)


def main() -> None:
    out = sys.argv[1] if len(sys.argv) > 1 else "icon-1024.png"
    buf = bytearray(SIZE * SIZE * 4)
    fill_rounded(buf, SIZE, 180, (28, 28, 32, 255))
    fill_circle(buf, SIZE, 700, 280, 90, (242, 196, 92, 255))
    fill_tri(buf, SIZE, [(160, 760), (470, 420), (760, 760)], (92, 168, 214, 255))
    fill_tri(buf, SIZE, [(420, 760), (700, 500), (900, 760)], (54, 120, 168, 255))
    with open(out, "wb") as handle:
        handle.write(png(SIZE, bytes(buf)))


if __name__ == "__main__":
    main()
