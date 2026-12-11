"""Временные портреты для разговоров демо (Дм.5): лица 16×16 пикселей, увеличенные в 8 раз.

Рисует формулами, без сторонних библиотек, в тех же цветах, что герой (geroy/risovat.py).
Свой портрет персонажа — файл `<id персонажа>.png` в этой папке и строчка `.when` в
story.rui (рамка «portrait»). Настоящие картинки Романа кладут сюда же под теми же именами.

Запуск из этой папки: python risovat.py
"""

import struct
import zlib

N, K = 16, 8  # клеток в лице, пикселей в клетке

BACK = (28, 34, 30, 255)
SKIN = (240, 200, 160, 255)
SHADE = (205, 160, 125, 255)
EYE = (30, 25, 25, 255)
HAIR = (90, 60, 40, 255)
COAT = (60, 120, 90, 255)
SCARF = (200, 70, 50, 255)
GREY = (175, 175, 168, 255)
HAT = (70, 95, 55, 255)
BAND = (150, 110, 60, 255)
SHADOW = (60, 70, 64, 255)
APRON = (120, 80, 50, 255)
SHIRT = (150, 60, 45, 255)


def png(path, w, h, rows):
    raw = b"".join(b"\x00" + bytes(c for px in row for c in px) for row in rows)

    def chunk(kind, data):
        c = kind + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    head = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def face(paint):
    grid = [[BACK] * N for _ in range(N)]

    def box(x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                grid[y][x] = c

    paint(box)
    rows = []
    for y in range(N * K):
        rows.append([grid[y // K][x // K] for x in range(N * K)])
    return rows


def geroy(box):
    box(2, 13, 13, 15, COAT)  # плечи
    box(4, 12, 11, 13, SCARF)  # шарф
    box(4, 4, 11, 11, SKIN)  # лицо
    box(4, 10, 11, 11, SHADE)
    box(3, 2, 12, 4, HAIR)  # волосы
    box(3, 5, 3, 8, HAIR)
    box(12, 5, 12, 7, HAIR)
    box(6, 7, 6, 7, EYE)
    box(9, 7, 9, 7, EYE)


def lesnik(box):
    box(2, 13, 13, 15, COAT)
    box(4, 5, 11, 10, SKIN)
    box(4, 9, 11, 13, GREY)  # борода
    box(6, 10, 9, 10, SHADE)  # рот в бороде
    box(2, 3, 13, 4, HAT)  # поля шляпы
    box(4, 0, 11, 3, HAT)  # тулья
    box(4, 3, 11, 3, BAND)
    box(6, 7, 6, 7, EYE)
    box(9, 7, 9, 7, EYE)
    box(5, 6, 6, 6, GREY)  # брови
    box(9, 6, 10, 6, GREY)


def master(box):
    # Старый мастер из «Кузни»: лысый, седые бакенбарды и усы, кожаный фартук.
    box(2, 13, 13, 15, SHIRT)
    box(5, 13, 10, 15, APRON)
    box(4, 3, 11, 11, SKIN)
    box(5, 2, 10, 2, SKIN)  # лысина
    box(4, 10, 11, 11, SHADE)
    box(3, 5, 4, 10, GREY)  # бакенбарды
    box(11, 5, 12, 10, GREY)
    box(6, 9, 9, 9, GREY)  # усы
    box(5, 6, 6, 6, GREY)  # брови
    box(9, 6, 10, 6, GREY)
    box(6, 7, 6, 7, EYE)
    box(9, 7, 9, 7, EYE)


def kto(box):
    # Кто-то без своего портрета: тёмный силуэт.
    box(2, 12, 13, 15, SHADOW)
    box(4, 3, 11, 11, SHADOW)
    box(5, 2, 10, 2, SHADOW)


for name, paint in [("geroy", geroy), ("lesnik", lesnik), ("master", master), ("kto", kto)]:
    png(f"{name}.png", N * K, N * K, face(paint))
