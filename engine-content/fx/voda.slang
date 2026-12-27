// Вода сверху: дно бассейна, по которому бегут светлые сетки бликов (каустика).
// @name "Вода"
// @param scale "Размер бликов" 1..12 = 5
// @param speed "Скорость" 0..3 = 0.8
// @param light "Свет" 0..2 = 1
// @param depth "Глубина" 0..1 = 0.4
// @color tint "Цвет" #1E8FB0
//
// Полка движка, Эф.1. Приём: два слоя клеток Вороного едут навстречу; светлые линии —
// там, где точка почти одинаково далека от двух соседних центров (край клетки).

float caustic(float2 p)
{
    float2 c = fx_cells(p);
    return exp(-(c.y - c.x) * 9.0);
}

float4 effect(float2 uv, float2 size, float time)
{
    float aspect = size.x / max(size.y, 1.0);
    float2 p = float2(uv.x * aspect, uv.y) * scale;
    float t = time * speed;
    float2 warp = float2(fx_noise(p * 0.7 + t * 0.3), fx_noise(p * 0.7 - t * 0.3 + 4.0)) - 0.5;
    float a = caustic(p + warp * 0.8 + float2(t * 0.25, t * 0.15));
    float b = caustic(p * 1.3 - warp * 0.6 + float2(-t * 0.2, t * 0.3) + 7.0);
    float lines = a * 0.6 + b * 0.5 + a * b * 1.5;

    float3 deep = tint * (0.25 + 0.35 * (1.0 - depth));
    float3 shine = lerp(tint, float3(0.9, 1.0, 1.0), 0.7);
    float3 color = deep + shine * lines * light * (1.0 - 0.6 * depth);
    // Рябь на поверхности чуть темнит и светлит пятнами.
    color *= 0.85 + 0.3 * fx_fbm(p * 0.5 + t * 0.2, 3);
    return float4(color, 1.0);
}
