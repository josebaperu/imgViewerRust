#!/usr/bin/env python3
"""Draw Image Viewer.app icon sizes into an iconset directory."""

import struct
import sys
import zlib
from pathlib import Path


def write_png(path: Path, size: int, rgba):
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y])
    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def draw(size: int) -> list:
    rows = []
    for y in range(size):
        row = bytearray()
        for x in range(size):
            row.extend(pixel(x, y, size))
        rows.append(row)
    return rows


def pixel(x: int, y: int, size: int):
    # Full-bleed artwork. macOS applies the icon mask.
    t = y / max(size - 1, 1)
    r = int(36 + (83 - 36) * t)
    g = int(92 + (156 - 92) * t)
    b = int(196 + (232 - 196) * t)
    color = [r, g, b, 255]

    def sx(value):
        return int(value * size / 1024)

    # Sun.
    cx, cy, rad = sx(300), sx(280), sx(92)
    dx, dy = x - cx, y - cy
    if dx * dx + dy * dy <= rad * rad:
        return (255, 214, 92, 255)

    # Picture card.
    left, top, right, bottom = sx(220), sx(250), sx(804), sx(760)
    radius = sx(72)
    if in_round_rect(x, y, left, top, right, bottom, radius):
        color = [246, 246, 244, 255]
        # Inner photo.
        inset = sx(36)
        il, it, ir, ib = left + inset, top + inset, right - inset, bottom - inset
        if in_round_rect(x, y, il, it, ir, ib, sx(40)):
            sky = y < it + (ib - it) * 0.55
            color = [53, 132, 228, 255] if sky else [70, 140, 96, 255]
            sun_x, sun_y, sun_r = il + sx(90), it + sx(80), sx(36)
            sdx, sdy = x - sun_x, y - sun_y
            if sdx * sdx + sdy * sdy <= sun_r * sun_r:
                color = [255, 214, 92, 255]
            # Mountain.
            peak_y = it + (ib - it) * 0.42
            base_y = ib - sx(8)
            mid = (il + ir) / 2
            half = (ir - il) / 2
            if half > 0 and base_y > peak_y:
                rise = abs(x - mid) / half
                mountain = peak_y + rise * (base_y - peak_y)
                if peak_y <= y <= base_y and y >= mountain and il <= x <= ir:
                    color = [238, 238, 236, 255]
    return tuple(color)


def in_round_rect(x, y, left, top, right, bottom, radius):
    if x < left or y < top or x > right or y > bottom:
        return False
    if left + radius <= x <= right - radius or top + radius <= y <= bottom - radius:
        return True
    cx = left + radius if x < left + radius else right - radius
    cy = top + radius if y < top + radius else bottom - radius
    dx, dy = x - cx, y - cy
    return dx * dx + dy * dy <= radius * radius


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    sizes = {
        "icon_16x16.png": 16,
        "icon_16x16@2x.png": 32,
        "icon_32x32.png": 32,
        "icon_32x32@2x.png": 64,
        "icon_128x128.png": 128,
        "icon_128x128@2x.png": 256,
        "icon_256x256.png": 256,
        "icon_256x256@2x.png": 512,
        "icon_512x512.png": 512,
        "icon_512x512@2x.png": 1024,
    }
    for name, size in sizes.items():
        write_png(out / name, size, draw(size))


if __name__ == "__main__":
    main()
