// Сцена «3D» в уменьшенном разрешении (7.14): растягивает освещённую картинку
// (raymarch_shade.slang в проходе «освещение 3D») на весь кадр в проходе «сцена».
//
// Только по одному кадру, без накопления по времени: кубическая кривая Катмулла — Рома
// по 4×4 точкам маленькой картинки (резче простого смешивания соседей). Чтобы не читать
// 16 точек, она собрана из пяти чтений со сглаживающим сэмплером (7.15: так делают в
// играх; угловые четыре точки с малым весом отброшены). Такая кривая на резком перепаде
// даёт светлую или тёмную кайму, поэтому итог зажат между самым тёмным и самым светлым
// из четырёх ближайших точек.
// Картинка — pc.target, размер кадра — pc.height и pc.aspect (space_push в demo.rs).
//
// Прямой вывод (7.20а): если в кадре нет ничего, кроме «3D» (2.5D-вид уровня), этот же
// шейдер рисует прямо в окно в проходе «вывод» — без картинки сцены с MSAA, её сведения
// и ещё одного копирования. Тогда стоит SPACE_FLAG_DITHER (шум как в present.slang). При
// разрешении 3D 100 % этот шейдер не нужен: окно красит raymarch_shade.slang.

#include "include/space.slang"
#include "include/dither.slang"
#include "include/tonemap.slang"
#include "include/fsr1.slang"

// Свечение (8.16): картинка ореола ярких мест (bloom_up.slang) — в поле `cone` констант,
// сила — GLOW_STRENGTH, как у present.slang. Вместе с ним яркость выше белого мягко
// сводится к белому.
static const uint UPSCALE_FLAG_GLOW = 256;
static const float GLOW_STRENGTH = 0.08;
// Растяжение FSR 1 (EASU, include/fsr1.slang) вместо кривой Катмулла — Рома.
static const uint UPSCALE_FLAG_FSR1 = 512;
// С ним ещё резкость RCAS (Гр.2); сила — 0,2 ступени ослабления, как в примере AMD
// (rcas_strength(0.2) в crates/reyvec-gpu/src/fsr1.rs).
static const uint UPSCALE_FLAG_RCAS = 1024;
static const float RCAS_STRENGTH = 0.870550563; // 2^-0.2

float4 finish(float3 c, float2 position)
{
    if ((pc.flags & UPSCALE_FLAG_GLOW) != 0)
    {
        float2 uv = position / float2(pc.height * pc.aspect, pc.height);
        c = tonemap(c + textures[pc.cone].SampleLevel(samplers[0], uv, 0.0).rgb * GLOW_STRENGTH);
    }
    if ((pc.flags & SPACE_FLAG_DITHER) != 0)
        c = dither(c, position);
    return float4(c, 1.0);
}

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    Texture2D small = textures[pc.target];
    uint w, h;
    small.GetDimensions(w, h);
    float2 size = float2(w, h);
    float2 full = float2(pc.height * pc.aspect, pc.height);
    if ((pc.flags & UPSCALE_FLAG_FSR1) != 0)
    {
        uint2 dst = uint2(full + 0.5);
        uint2 ip = uint2(input.position.xy);
        float3 c = (pc.flags & UPSCALE_FLAG_RCAS) != 0
                       ? fsr_easu_rcas(small, ip, uint2(w, h), dst, RCAS_STRENGTH)
                       : fsr_easu(small, ip, uint2(w, h), dst);
        return finish(c, input.position.xy);
    }
    // Центр пикселя кадра в точках маленькой картинки.
    float2 at = input.position.xy * size / full;
    float2 center = floor(at - 0.5) + 0.5; // центр точки слева сверху от него
    float2 f = at - center;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    // Две средние точки — одним сглаженным чтением между ними.
    float2 w12 = w1 + w2;
    float2 t0 = (center - 1.0) / size;
    float2 t3 = (center + 2.0) / size;
    float2 t12 = (center + w2 / w12) / size;
    SamplerState s = samplers[0];
    float3 sum = small.SampleLevel(s, float2(t12.x, t0.y), 0.0).rgb * (w12.x * w0.y)
        + small.SampleLevel(s, float2(t0.x, t12.y), 0.0).rgb * (w0.x * w12.y)
        + small.SampleLevel(s, t12, 0.0).rgb * (w12.x * w12.y)
        + small.SampleLevel(s, float2(t3.x, t12.y), 0.0).rgb * (w3.x * w12.y)
        + small.SampleLevel(s, float2(t12.x, t3.y), 0.0).rgb * (w12.x * w3.y);
    float weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    sum /= weight;
    // Четыре ближайшие точки: пределы против каймы.
    int2 base = int2(center - 0.5);
    int2 last = int2(w, h) - 1;
    float3 lo = 1e30;
    float3 hi = -1e30;
    for (int k = 0; k < 4; k++)
    {
        int2 q = clamp(base + int2(k & 1, k >> 1), int2(0, 0), last);
        float3 c = small.Load(int3(q, 0)).rgb;
        lo = min(lo, c);
        hi = max(hi, c);
    }
    return finish(clamp(sum, lo, hi), input.position.xy);
}
