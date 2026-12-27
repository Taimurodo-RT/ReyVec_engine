// Космос: звёзды разной яркости, мерцают, за ними цветная туманность. Для фонов меню.
// @name "Космос"
// @param stars "Звёзды" 0..1 = 0.6
// @param twinkle "Мерцание" 0..2 = 1
// @param nebula "Туманность" 0..1.5 = 0.8
// @param drift "Полёт" 0..1 = 0.1
// @color tint "Цвет туманности" #7A3CFF
//
// Полка движка, Эф.1. Звёзды — по одной в клетке сетки (есть или нет — по случайному
// числу клетки), три слоя сеток разного размера летят с разной скоростью.

// Слой звёзд: клетки по `cell_px` пикселей окна, звезда — точка в 1,5 пикселя с ореолом.
float star_layer(float2 px, float cell_px, float density, float time, float tw)
{
    float2 p = px / cell_px;
    float2 cell = floor(p);
    float2 f = frac(p) - 0.5;
    float present = step(1.0 - density * 0.25, fx_hash12(cell));
    float2 at = (fx_hash22(cell + 3.1) - 0.5) * 0.7;
    float d = length(f - at) * cell_px; // в пикселях
    float blink = 1.0 - tw * 0.5 * (0.5 + 0.5 * sin(time * (1.0 + 3.0 * fx_hash12(cell + 9.0)) + fx_hash12(cell) * 50.0));
    return present * blink * (smoothstep(1.6, 0.0, d) + 0.3 * exp(-d / 1.2));
}

float4 effect(float2 uv, float2 size, float time)
{
    float m = min(size.x, size.y);
    float2 p = (uv - 0.5) * size / max(m, 1.0);
    float t = time * drift;

    float2 np = p * 1.6 + float2(t * 0.3, 0.0);
    float2 warp = float2(fx_fbm(np + 2.0, 4), fx_fbm(np + 8.0, 4));
    float n = fx_fbm(np + warp * 1.8, 5);
    float3 hsv = fx_to_hsv(tint);
    float3 second = fx_linear(fx_hsv(frac(hsv.x + 0.12), hsv.y, hsv.z));
    float3 cloud = lerp(tint, second, warp.x) * pow(n, 3.0) * 2.2 * nebula;
    float3 color = float3(0.003, 0.003, 0.008) + cloud;

    float scale = max(size.y / 1080.0, 0.5);
    float2 px = uv * size;
    float s = 0.0;
    s += star_layer(px + float2(t * 30.0, 0.0), 24.0 * scale, stars, time, twinkle) * 0.5;
    s += star_layer(px + float2(t * 60.0 + 500.0, 0.0), 45.0 * scale, stars, time, twinkle) * 0.8;
    s += star_layer(px + float2(t * 110.0 + 900.0, 0.0), 80.0 * scale, stars * 0.6, time, twinkle) * 1.2;
    color += s * float3(0.9, 0.95, 1.0);
    return float4(color, 1.0);
}
