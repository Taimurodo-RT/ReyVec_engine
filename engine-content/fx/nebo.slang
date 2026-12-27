// Небо: переход от зенита к горизонту, солнце и облака, которые несёт ветер. Солнце ниже
// горизонта — закат и ночь со звёздами.
// @name "Небо"
// @param sun "Высота солнца" -0.3..1 = 0.6
// @param clouds "Облачность" 0..1 = 0.45
// @param wind "Ветер" 0..2 = 0.3
// @param sun_x "Солнце вбок" 0..1 = 0.72
// @color tint "Цвет неба" #3D7FD9
//
// Полка движка, Эф.1. Цвет неба днём — цвет из настройки; у горизонта он светлее, на
// закате (солнце низко) — оранжевее, ночью тёмный.

float4 effect(float2 uv, float2 size, float time)
{
    float aspect = size.x / max(size.y, 1.0);
    float h = 1.0 - uv.y; // 0 — горизонт внизу блока
    float day = saturate(sun * 2.0 + 0.3);
    float dusk = saturate(1.0 - abs(sun - 0.05) * 4.0);

    float3 night = float3(0.004, 0.006, 0.02);
    float3 zenith = lerp(night, tint, day);
    float3 horizon = lerp(night * 2.0, lerp(tint, float3(0.85, 0.9, 1.0), 0.6), day);
    horizon = lerp(horizon, float3(1.0, 0.42, 0.15), dusk * 0.8);
    float3 color = lerp(horizon, zenith, pow(saturate(h), 0.6));

    // Солнце: диск и свет вокруг.
    float2 sp = float2(sun_x * aspect, 0.1 + sun * 0.75);
    float2 d = float2(uv.x * aspect, h) - sp;
    float r = length(d);
    float3 sun_color = lerp(float3(1.0, 0.55, 0.25), float3(1.0, 0.97, 0.9), day);
    color += sun_color * (smoothstep(0.045, 0.04, r) * 3.0 + exp(-r * 6.0) * 0.5) * saturate(sun * 5.0 + 1.0);

    // Звёзды ночью.
    float2 cell = floor(uv * size / 3.0);
    float star = step(0.997, fx_hash12(cell)) * (0.5 + 0.5 * sin(time * 2.0 + fx_hash12(cell + 7.0) * 30.0));
    color += star * (1.0 - day) * 0.8 * saturate(h * 3.0);

    // Облака: слоистый шум, сплюснутый по высоте, ветер двигает его вбок.
    float2 cp = float2(uv.x * aspect * 1.5 + time * wind * 0.05, h * 4.0);
    float n = fx_fbm(cp * float2(1.0, 2.0) + fx_fbm(cp * 0.5 - time * wind * 0.02, 3), 5);
    float cover = smoothstep(1.0 - clouds, 1.0 - clouds + 0.35, n) * saturate(h * 4.0);
    float3 cloud_lit = lerp(float3(0.06, 0.06, 0.09), lerp(float3(1.0, 0.6, 0.4), float3(1.0, 1.0, 1.0), day), saturate(day + dusk));
    float3 cloud = cloud_lit * (0.7 + 0.4 * n);
    color = lerp(color, cloud, cover * 0.9);
    return float4(color, 1.0);
}
