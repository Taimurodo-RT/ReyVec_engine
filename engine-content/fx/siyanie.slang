// Северное сияние: светлые занавесы колышутся над тёмным небом, вверх расходятся лучи.
// @name "Северное сияние"
// @param waves "Изгибы" 1..6 = 3
// @param speed "Скорость" 0..2 = 0.4
// @param height "Высота лучей" 0.1..0.8 = 0.35
// @param brightness "Яркость" 0..3 = 1.3
// @color tint "Цвет" #31FFA0
//
// Полка движка, Эф.1. Три занавеса: у каждого нижний край — волна с шумом, вверх от
// края свет гаснет, по ширине — тонкие лучи из шума, вытянутого по высоте.

float4 effect(float2 uv, float2 size, float time)
{
    float aspect = size.x / max(size.y, 1.0);
    float x = uv.x * aspect;
    float y = 1.0 - uv.y;
    float t = time * speed;

    float3 color = lerp(float3(0.002, 0.004, 0.015), float3(0.01, 0.02, 0.06), y);
    float3 hsv = fx_to_hsv(tint);
    float3 top = fx_linear(fx_hsv(frac(hsv.x + 0.18), hsv.y, hsv.z));
    for (int i = 0; i < 3; i++)
    {
        float fi = float(i);
        float base = 0.35 + 0.12 * fi
            + 0.08 * sin(x * waves * 0.7 + t * (1.0 + 0.3 * fi) + fi * 2.1)
            + 0.12 * (fx_fbm(float2(x * 1.2 + t * 0.2, fi * 5.0), 4) - 0.5);
        float above = y - base;
        float curtain = above > 0.0 ? exp(-above / max(height, 0.02)) : exp(above * 60.0);
        float rays = 0.4 + 0.9 * fx_noise(float2(x * 45.0 + fi * 13.0, t * 0.8 + y * 0.6));
        float3 c = lerp(tint, top, saturate(above / max(height, 0.02)));
        color += c * curtain * rays * (0.55 - 0.12 * fi) * brightness;
    }
    // Тусклые звёзды.
    float2 cell = floor(uv * size / 3.0);
    color += step(0.998, fx_hash12(cell)) * 0.4 * y;
    return float4(color, 1.0);
}
