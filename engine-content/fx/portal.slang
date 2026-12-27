// Портал: светящееся кольцо и закрученная воронка внутри. Снаружи прозрачно.
// @name "Портал"
// @param radius "Размер" 0.1..0.5 = 0.32
// @param spin "Вращение" -4..4 = 1.2
// @param thickness "Толщина кольца" 0.01..0.2 = 0.05
// @param glow "Свечение" 0..3 = 1.4
// @color tint "Цвет" #6A4BFF
//
// Полка движка, Эф.1. Приём: полярные координаты (угол и расстояние до середины), угол
// закручивается тем сильнее, чем ближе к середине; шум берётся по точке на круге, чтобы
// не было шва.

float4 effect(float2 uv, float2 size, float time)
{
    float m = min(size.x, size.y);
    float2 p = (uv - 0.5) * size / max(m, 1.0);
    float r = length(p);
    float a = atan2(p.y, p.x);

    float twist = a + spin * time + 1.2 / (r + 0.08);
    float2 ring_point = float2(cos(twist), sin(twist));
    float swirl = fx_fbm(ring_point * 1.8 + r * 7.0, 4);

    float inside = 1.0 - smoothstep(radius - 0.01, radius + 0.005, r);
    float d = (r - radius) / max(thickness, 1e-3);
    float ring = exp(-d * d);
    // Искры по краю: шум по углу, едет вместе с кольцом.
    float sparks = pow(fx_noise(float2(a * 6.0 + spin * time * 2.0, time)), 6.0) * exp(-abs(d) * 0.6);

    float3 deep = tint * (0.08 + 0.5 * swirl * swirl);
    float centre = exp(-r * r / max(radius * radius * 0.08, 1e-4));
    float3 inner = deep + lerp(tint, float3(1.0, 1.0, 1.0), 0.5) * centre * 0.6;
    float3 rim = lerp(tint, float3(1.0, 1.0, 1.0), saturate(ring * ring)) * (ring + sparks * 2.0);
    float3 color = inner * inside + rim * glow;
    float alpha = saturate(max(inside * 0.95, (ring + sparks) * glow));
    return float4(color / max(alpha, 1e-3), alpha);
}
