// Огонь снизу вверх: языки пламени по всей ширине блока, у основания жарче и светлее.
// @name "Огонь"
// @param height "Высота" 0.2..1.5 = 0.75
// @param speed "Скорость" 0..4 = 1.6
// @param swirl "Вихри" 0..2 = 1
// @param brightness "Яркость" 0.2..3 = 1.1
// @color tint "Цвет" #FF6A1A
//
// Полка движка, Эф.1. В экране: .background(shader("engine:/fx/ogon.slang", height: 1)).
// Приём: слоистый шум, который едет вверх, искажён другим шумом (вихри); высота пламени —
// «жар» минус высота точки. Прошлых кадров эффект не помнит.

float4 effect(float2 uv, float2 size, float time)
{
    float aspect = size.x / max(size.y, 1.0);
    float y = 1.0 - uv.y; // 0 внизу
    float2 p = float2(uv.x * aspect, y);
    float t = time * speed;

    // Вихри: шум сдвигает точку, в которой берётся основной шум.
    float2 q = float2(p.x * 3.0, p.y * 2.2 - t);
    float2 warp = float2(fx_fbm(q + float2(0.0, 0.3 * t), 4), fx_fbm(q + float2(5.2, 1.3), 4));
    float n = fx_fbm(q * 1.4 + swirl * 1.6 * (warp - 0.5), 5);

    // Языки разной высоты: своя высота у каждого места по ширине, медленно меняется.
    float tongue = 0.45 + 0.9 * fx_fbm(float2(p.x * 2.2, t * 0.25), 3);
    float heat = 1.0 - y / max(height * tongue, 0.05) + (n - 0.5) * 1.3;
    heat = saturate(heat);
    heat = heat * heat * (3.0 - 2.0 * heat);

    // От тёмно-красного края через цвет пламени к светлой середине: светлое — только
    // в самых жарких местах, внизу и в середине языков.
    float3 edge = tint * float3(0.45, 0.12, 0.05);
    float3 core = lerp(tint, float3(1.0, 0.82, 0.35), 0.7);
    float3 color = lerp(edge, tint, smoothstep(0.05, 0.5, heat));
    float hot = smoothstep(0.8, 1.0, heat) * (0.5 + 0.5 * n);
    color = lerp(color, core, hot);
    float alpha = smoothstep(0.02, 0.3, heat);
    return float4(color * brightness, alpha);
}
