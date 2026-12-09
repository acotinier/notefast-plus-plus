"""Génère l'icône de Notefast++ (sans dépendance : PNG écrit à la main avec zlib).

Sorties : icon.ico (exe, plusieurs tailles), icon.png (README), icon_64.rgba (fenêtre).
Usage : python assets/make_icon.py
"""
import math
import struct
import zlib
from pathlib import Path

HERE = Path(__file__).parent
TOP = (56, 189, 248)     # bleu ciel
BOTTOM = (99, 102, 241)  # indigo


def seg_dist(px, py, ax, ay, bx, by):
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    return math.hypot(px - (ax + t * dx), py - (ay + t * dy))


def render(n):
    """RGBA n×n, anticrénelé par sur-échantillonnage 4×4."""
    out = bytearray()
    ss = 4
    r = 0.22  # rayon des coins (fraction)
    w = 0.085  # demi-épaisseur des traits du N
    # « N » : deux montants et la diagonale, centrés.
    segs = [(0.30, 0.72, 0.30, 0.28), (0.30, 0.28, 0.70, 0.72), (0.70, 0.72, 0.70, 0.28)]
    for y in range(n):
        for x in range(n):
            cover = glyph = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    u = (x + (sx + 0.5) / ss) / n
                    v = (y + (sy + 0.5) / ss) / n
                    # carré arrondi
                    qx = max(abs(u - 0.5) - (0.5 - r) + 0.02, 0.0)
                    qy = max(abs(v - 0.5) - (0.5 - r) + 0.02, 0.0)
                    if math.hypot(qx, qy) <= r:
                        cover += 1
                        if min(seg_dist(u, v, *s) for s in segs) <= w:
                            glyph += 1
            k = ss * ss
            a = cover / k
            g = glyph / max(cover, 1)
            t = y / max(n - 1, 1)
            base = [BOTTOM[i] * t + TOP[i] * (1 - t) for i in range(3)]
            col = [round(base[i] * (1 - g) + 255 * g) for i in range(3)]
            out += bytes(col + [round(a * 255)])
    return bytes(out)


def png(n, rgba):
    raw = b"".join(b"\x00" + rgba[y * n * 4:(y + 1) * n * 4] for y in range(n))

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def ico(images):
    head = struct.pack("<HHH", 0, 1, len(images))
    off = 6 + 16 * len(images)
    dirs, data = b"", b""
    for n, p in images:
        dirs += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(p), off + len(data))
        data += p
    return head + dirs + data


if __name__ == "__main__":
    sizes = [16, 24, 32, 48, 64, 128, 256]
    imgs = {n: render(n) for n in sizes}
    (HERE / "icon.ico").write_bytes(ico([(n, png(n, imgs[n])) for n in sizes]))
    (HERE / "icon.png").write_bytes(png(256, imgs[256]))
    (HERE / "icon_64.rgba").write_bytes(imgs[64])
    print("ok")
