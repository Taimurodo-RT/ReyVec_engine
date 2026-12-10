"""Временный герой демо (Дм.1в): листы кадров PNG, по листу на движение.

Рисует простую пиксельную фигурку формулами, без сторонних библиотек. Когда будут
настоящие листы Романа, их кладут сюда же под теми же именами (или правят geroy.rsprite).

Запуск из этой папки: python risovat.py
"""

import math
import struct
import zlib

W, H = 32, 48  # кадр, пикселей

SKIN = (240, 200, 160, 255)
HAIR = (90, 60, 40, 255)
COAT = (60, 120, 90, 255)
SCARF = (200, 70, 50, 255)
PANTS = (50, 60, 90, 255)
BOOT = (40, 30, 25, 255)
HURT = (255, 90, 90, 255)


def png(path, w, h, rows):
    raw = b"".join(b"\x00" + bytes(c for px in row for c in px) for row in rows)

    def chunk(kind, data):
        c = kind + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    head = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


class Frame:
    def __init__(self):
        self.px = [[(0, 0, 0, 0)] * W for _ in range(H)]

    def put(self, x, y, c):
        # y от низа кадра вверх
        x, y = int(round(x)), int(round(y))
        if 0 <= x < W and 0 <= y < H:
            self.px[H - 1 - y][x] = c

    def rect(self, x0, y0, x1, y1, c):
        for y in range(int(y0), int(y1)):
            for x in range(int(x0), int(x1)):
                self.put(x, y, c)

    def line(self, a, b, c, thick=2):
        n = int(max(abs(b[0] - a[0]), abs(b[1] - a[1])) * 2) + 1
        for i in range(n + 1):
            t = i / n
            x = a[0] + (b[0] - a[0]) * t
            y = a[1] + (b[1] - a[1]) * t
            for dx in range(thick):
                for dy in range(thick):
                    self.put(x + dx - thick // 2, y + dy - thick // 2, c)

    def disc(self, cx, cy, r, c):
        for y in range(int(cy - r - 1), int(cy + r + 2)):
            for x in range(int(cx - r - 1), int(cx + r + 2)):
                if (x - cx) ** 2 + (y - cy) ** 2 <= r * r:
                    self.put(x, y, c)


def hero(legs=(0.0, 0.0), arms=(0.0, 0.0), lift=0.0, lean=0.0, tint=None, strike=False):
    """Фигурка смотрит вправо. legs/arms — углы (градусы) от вертикали вперёд."""
    f = Frame()
    col = (lambda c: tint) if tint else (lambda c: c)
    hip = (16 + lean * 0.3, 16 + lift)
    neck = (16 + lean, 31 + lift)
    for k, a in enumerate(legs):
        r = math.radians(a)
        knee = (hip[0] + math.sin(r) * 7, hip[1] - math.cos(r) * 7)
        foot = (knee[0] + math.sin(r * 0.5) * 7, knee[1] - math.cos(r * 0.5) * 7)
        f.line(hip, knee, col(PANTS), 3)
        f.line(knee, foot, col(PANTS), 3)
        f.rect(foot[0] - 1, foot[1] - 1, foot[0] + 4, foot[1] + 1, col(BOOT))
    f.line(hip, neck, col(COAT), 6)
    f.rect(neck[0] - 3, neck[1] - 2, neck[0] + 4, neck[1] + 1, col(SCARF))
    f.line((neck[0] - 3, neck[1] - 1), (neck[0] - 7, neck[1] - 5 + lift * 0.3), col(SCARF), 2)
    f.disc(neck[0] + 1, neck[1] + 6, 5, col(SKIN))
    f.rect(neck[0] - 4, neck[1] + 8, neck[0] + 6, neck[1] + 12, col(HAIR))
    f.put(neck[0] + 4, neck[1] + 6, (20, 20, 30, 255))
    shoulder = (neck[0], neck[1] - 2)
    for a in arms:
        r = math.radians(a)
        hand = (shoulder[0] + math.sin(r) * 10, shoulder[1] - math.cos(r) * 10)
        f.line(shoulder, hand, col(COAT), 3)
        f.disc(hand[0], hand[1], 1.5, col(SKIN))
    if strike:
        f.line((shoulder[0] + 10, shoulder[1] + 2), (shoulder[0] + 16, shoulder[1] + 8), (230, 230, 240, 255), 2)
    return f


def sheet(name, frames):
    rows = []
    for y in range(H):
        row = []
        for f in frames:
            row.extend(f.px[y])
        rows.append(row)
    png(name, W * len(frames), H, rows)


def main():
    sheet("stoit.png", [hero(lift=-(k % 2), arms=(-5, 5)) for k in range(4)])
    run = []
    for k in range(8):
        s = math.sin(k / 8 * math.tau)
        run.append(hero(legs=(35 * s, -35 * s), arms=(-40 * s, 40 * s), lift=abs(s), lean=2))
    sheet("bezhit.png", run)
    sheet("pryzhok.png", [hero(legs=(30, -10), arms=(-120, 150), lift=2), hero(legs=(40, 5), arms=(-140, 160), lift=3)])
    sheet("padaet.png", [hero(legs=(10, -20), arms=(-160, 160)), hero(legs=(15, -25), arms=(-170, 170))])
    sheet("ryvok.png", [hero(legs=(60, -40), arms=(-80, -70), lean=5) for _ in range(3)])
    sheet("byot.png", [hero(arms=(-30, 30)), hero(arms=(60, 30), lean=1), hero(arms=(95, 30), lean=2, strike=True), hero(arms=(70, 30), lean=1)])
    sheet("uron.png", [hero(tint=HURT, lean=-3), hero(lean=-2), hero(tint=HURT, lean=-1)])
    sheet("povergen.png", [hero(lean=-3), hero(lean=-6, lift=-2), hero(lean=-9, lift=-4, tint=HURT), hero(lean=-10, lift=-5, tint=HURT)])


if __name__ == "__main__":
    main()
