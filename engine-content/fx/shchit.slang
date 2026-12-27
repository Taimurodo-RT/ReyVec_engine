// Щит: пузырь из шестиугольников, ярче к краю, по нему бегут волны. Снаружи прозрачно.
// @name "Щит"
// @param strength "Сила" 0..1.5 = 1
// @param cell "Шестиугольников" 4..40 = 14
// @param pulse "Волны" 0..4 = 1.5
// @param hit "Удар" 0..1 = 0
// @color tint "Цвет" #3AC8FF
//
// Полка движка, Эф.1. «Удар» — вспышка по всему щиту (её можно дать из данных игры:
// hit: game.hero.hurt). Приём: расстояние до краёв шестиугольной сетки, край пузыря ярче
// (как стекло под углом).

// Положительный остаток: в отличие от fmod, и для отрицательных.
float2 wrap(float2 x, float2 y)
{
    return x - y * floor(x / y);
}

// Расстояние от точки до края своего шестиугольника (0 — на краю, 0,5 — в середине).
float hex_edge(float2 p)
{
    float2 s = float2(1.0, 1.7320508);
    float2 a = wrap(p, s) - s * 0.5;
    float2 b = wrap(p - s * 0.5, s) - s * 0.5;
    float2 g = abs(dot(a, a) < dot(b, b) ? a : b);
    float d = max(dot(g, normalize(s)), g.x);
    return 0.5 - d;
}

float4 effect(float2 uv, float2 size, float time)
{
    float m = min(size.x, size.y);
    float2 p = (uv - 0.5) * size / max(m, 1.0) / 0.46;
    float r = length(p);
    float px = 2.0 / max(m, 1.0) / 0.46;
    float bubble = 1.0 - smoothstep(1.0 - px, 1.0 + px, r);
    if (bubble <= 0.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    // Шарик: середина ближе, сетка по краю сжимается.
    float z = sqrt(max(1.0 - r * r, 0.0));
    float2 q = p / (0.6 + 0.4 * z);
    float edge = hex_edge(q * cell * 0.5);
    float lines = 1.0 - smoothstep(0.0, 0.06, edge);
    float rim = pow(1.0 - z, 3.0);
    float wave = 0.5 + 0.5 * sin(r * 14.0 - time * pulse * 3.0);
    float flash = hit * (0.6 + 0.4 * sin(time * 40.0));

    float a = 0.08 + 0.7 * rim + lines * (0.15 + 0.35 * wave) + flash * 0.5;
    float3 color = lerp(tint, float3(1.0, 1.0, 1.0), saturate(rim * 0.6 + lines * wave * 0.3 + flash));
    return float4(color, saturate(a * strength) * bubble);
}
