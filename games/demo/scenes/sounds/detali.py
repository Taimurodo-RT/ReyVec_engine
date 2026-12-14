"""Звуки деталей демо (Дм.8з), собственные (CC0): шипы и решётка.

Запуск из этой папки: python detali.py — перезапишет shipy.wav и reshetka.wav.
"""
import math
import random
import struct
import wave

RATE = 22050


def write(name, samples):
    peak = max(1e-6, max(abs(s) for s in samples))
    with wave.open(name, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(s / peak * 0.8 * 32767)) for s in samples))


def shipy():
    """Шипы выскочили: короткий металлический свист и щелчок."""
    rnd = random.Random(3)
    out = []
    n = int(RATE * 0.22)
    for i in range(n):
        t = i / RATE
        env = math.exp(-t * 22.0)
        ring = math.sin(2 * math.pi * 2400 * t) * 0.5 + math.sin(2 * math.pi * 3700 * t) * 0.3
        hiss = rnd.uniform(-1, 1) * math.exp(-t * 60.0)
        out.append(env * ring + 0.6 * hiss)
    return out


def reshetka():
    """Решётка поднимается: скрежет цепи и тяжёлый стук в конце."""
    rnd = random.Random(5)
    out = []
    n = int(RATE * 0.9)
    lp = 0.0
    for i in range(n):
        t = i / RATE
        grind = rnd.uniform(-1, 1)
        lp += (grind - lp) * 0.15
        rattle = 1.0 if (int(t * 28) % 2 == 0) else 0.4
        body = lp * rattle * min(1.0, t * 10) * (1.0 if t < 0.7 else math.exp(-(t - 0.7) * 30))
        thud = 0.0
        if t > 0.7:
            u = t - 0.7
            thud = math.sin(2 * math.pi * 90 * u) * math.exp(-u * 18) * 1.5
        out.append(body + thud)
    return out


write("shipy.wav", shipy())
write("reshetka.wav", reshetka())
