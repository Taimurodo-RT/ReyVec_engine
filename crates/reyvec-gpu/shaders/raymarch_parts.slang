// Проход «детали 3D» (сплошные материалы on: Part, 0028): для каждого пикселя, чья точка
// буфера геометрии — сплошной материал на детали предмета, заранее находит эту деталь
// (solid_part_find: предмет по сцене, деталь по его программе). Раньше это делало само
// освещение в каждом пикселе: поиск по сцене в большом шейдере освещения втрое удорожал
// его на 5080 (сцена «материалы», 1,2 → 4,7 мс, 2026-12-27). Здесь шейдер маленький,
// поиск тот же. Освещение и края читают ответ (solid_part_at в solid_material.slang).
//
// Результат — R32G32_UINT: x — адрес слов детали в буфере сцены (0xffffffff — нет),
// y — solid_parts_pack (предмет, материал пикселя, вырез).

#define REYVEC_SOLID 1

[[vk::binding(2, 0)]] [format("rg32ui")] RWTexture2D<uint2> images[];

#include "include/space.slang"
#include "include/solid_material.slang"

// Файл обязан иметь пару для рисования (build.rs собирает её у всех шейдеров); здесь
// она не используется.
[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    return float4(0.0, 0.0, 0.0, 0.0);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint w, h;
    images[pc.target].GetDimensions(w, h);
    if (id.x >= w || id.y >= h)
        return;
    float4 g = gbuffer_load(int2(id.xy));
    uint part = 0xffffffffu;
    uint winner = 0;
    bool cut = false;
    uint material = 0xfffu;
    if (g.x >= 0.0)
    {
        material = min(uint(g.y + 0.5), max(pc.scene[3], 1) - 1);
        uint m = pc.scene[2] + material * MATERIAL_WORDS;
        if ((pc.scene[m + 3] & MATERIAL_SOLID) != 0 && ((pc.scene[pc.scene[m + 5] + 10] >> 16) & 1) != 0)
        {
            // Та же точка, что у освещения (raymarch_shade.slang, solid_quad_prepare).
            float2 screen = float2((float(id.x) + 0.5) / float(w) * 2.0 - 1.0, 1.0 - (float(id.y) + 0.5) / float(h) * 2.0);
            Ray ray = screen_ray(screen);
            part = solid_part_find(ray.origin + ray.dir * g.x, winner, cut);
        }
    }
    images[pc.target][id.xy] = uint2(part, solid_parts_pack(winner, material, cut));
}
