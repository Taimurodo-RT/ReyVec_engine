"""Заглушка голоса для примера (Зв.5): «бормотание» по формуле, не запись человека.

Запуск: python3 assets/sounds/voice/voice.py && ffmpeg -y -i /tmp/privet.wav -c:a libvorbis -q:a 4 assets/sounds/voice/uchenik/privet.ogg
"""
import math
import random
import struct
import wave

RATE = 48_000
random.seed(7)
out = []
t = 0.0
# Слоги: тон гуляет около 220 Гц, две «гласные» полосы, короткие паузы между слогами.
for syllable in range(11):
    length = random.uniform(0.11, 0.2)
    pitch = 220.0 * random.uniform(0.85, 1.3)
    f1, f2 = random.choice([(700, 1200), (400, 2000), (500, 900), (300, 2300)])
    n = int(length * RATE)
    for i in range(n):
        x = i / n
        env = math.sin(math.pi * x) ** 0.7
        p = pitch * (1.0 + 0.06 * math.sin(2 * math.pi * x))
        t += p / RATE
        saw = 2.0 * (t % 1.0) - 1.0
        tone = (
            0.5 * math.sin(2 * math.pi * t)
            + 0.3 * math.sin(2 * math.pi * t * round(f1 / pitch))
            + 0.2 * math.sin(2 * math.pi * t * round(f2 / pitch))
            + 0.08 * saw
        )
        out.append(0.45 * env * tone)
    out.extend([0.0] * int(random.uniform(0.03, 0.09) * RATE))

with wave.open("/tmp/privet.wav", "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(RATE)
    w.writeframes(b"".join(struct.pack("<h", int(max(-1.0, min(1.0, s)) * 32767)) for s in out))
