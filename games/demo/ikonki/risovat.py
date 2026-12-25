# Временные значки предметов демо (Жн.2): пиксельный рисунок 16×16.
# Настоящие значки Романа кладутся сюда же под теми же именами.
# Запуск: python risovat.py (нужен Pillow).
from PIL import Image

KRISTALL = [
    "................",
    ".......o........",
    "......oLo.......",
    ".....oLWPo......",
    "....oLWPPPo.....",
    "...oLWPPPPDo....",
    "..oLLPPPPPDDo...",
    "..oLPPPPPPPDo...",
    "..oLPPPPPPPDo...",
    "...oLPPPPPDo....",
    "....oLPPPDo.....",
    ".....oLPDo......",
    "......oDo.......",
    ".......o........",
    "................",
    "................",
]
COLORS = {
    ".": (0, 0, 0, 0),
    "o": (74, 22, 58, 255),
    "L": (255, 196, 236, 255),
    "W": (255, 255, 255, 255),
    "P": (240, 120, 200, 255),
    "D": (170, 60, 140, 255),
}


def draw(rows, name):
    img = Image.new("RGBA", (16, 16))
    for y, row in enumerate(rows):
        for x, c in enumerate(row):
            img.putpixel((x, y), COLORS[c])
    img.save(name)


if __name__ == "__main__":
    draw(KRISTALL, "kristall.png")
