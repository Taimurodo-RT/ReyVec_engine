// Карты теней ламп (7.9б, 2.5D-вид уровня треугольниками): те же треугольники, что в
// проходе «полигоны 3D» (mesh3d.slang), но глазами лампы. Лампы стоят перед уровнем и
// светят на него, поэтому каждой хватает одной карты с широким углом (не куба из шести).
// Карты лежат рядом в одной картинке: лампа k — квадрат k по горизонтали, рисуется с
// экземпляром k. В точке — расстояние от лампы до ближней поверхности (R32F); «тени 3D»
// (include/shadow3d.slang, map_shadow) сравнивают с ним расстояние до своей точки.
// Солнце (8.20в, режим «треугольники» 3D) — квадраты сразу после ламп (ближний кусок
// взгляда и дальний), прямоугольная проекция вдоль солнца; в точке — глубина от солнца,
// −(точка · SUN).
// Мк.1: точки, прозрачные по вырезу материала (листья), в карту не пишутся.

#define SPACE_OWN_VERTEX
#include "include/space.slang"


struct ShadowOut
{
    float4 position : SV_Position;
    float3 world : WORLD;
    nointerpolation uint lamp : LAMP;
    // Материал и точка текстуры (Мк.1): прозрачное по вырезу тени не бросает.
    nointerpolation uint material : MATERIAL;
    float2 uv : TEXCOORD;
};

ShadowOut hidden(uint lamp)
{
    ShadowOut o;
    o.position = float4(0.0, 0.0, -1.0, 1.0);
    o.world = float3(0.0, 0.0, 0.0);
    o.lamp = lamp;
    o.material = 0;
    o.uv = float2(0.0, 0.0);
    return o;
}

// Число половинной точности из 16 бит (как half_bits в mesh3d.slang).
float shadow_half(uint h)
{
    float sign = (h & 0x8000u) != 0 ? -1.0 : 1.0;
    uint e = (h >> 10) & 0x1fu;
    uint m = h & 0x3ffu;
    if (e == 0)
        return sign * float(m) * (1.0 / 16777216.0);
    if (e == 31)
        return sign * 65504.0;
    return sign * asfloat(((e + 112u) << 23) | (m << 13));
}

// Экземпляр: старшие биты (с 20-го) — квадрат карты (лампа; квадрат после ламп — солнце,
// 8.20в), младшие — место сетки из формы (0 — модели, вершины из раздела моделей; с битом
// MODEL_INSTANCE — место модели из файла на видеокарте, С.9е).
[shader("vertex")]
ShadowOut vs_main(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    uint at = pc.scene[7];
    uint lamp = instance >> 20;
    uint shape = instance & 0xfffffu;
    uint lamps = min(pc.scene[at + 1], SHADOW_LAMPS);
    bool sun = lamp >= lamps;
    // Карты солнца — квадраты сразу после ламп, по одной на кусок взгляда (ближняя первой).
    uint cascade = lamp - lamps;
    if (sun && cascade >= min(pc.scene[at + MESH_SUN], SUN_CASCADES))
        return hidden(lamp);
    float3 p;
    uint material = 0;
    uint uv = 0;
    if ((shape & MODEL_INSTANCE) != 0)
    {
        float3 normal;
        if (!model_point(at, vertex, shape, p, normal, material, uv))
            return hidden(lamp);
    }
    else if (shape > 0)
    {
        float3 normal;
        if (!shape_point(at, vertex, shape, p, normal, material))
            return hidden(lamp);
    }
    else
    {
        if (vertex >= pc.scene[at])
            return hidden(lamp);
        uint v = at + MESH_HEADER_WORDS + vertex * MESH_VERTEX_WORDS;
        p = float3(asfloat(pc.scene[v]), asfloat(pc.scene[v + 1]), asfloat(pc.scene[v + 2]));
        uint word = pc.scene[v + 3];
        material = (word & 0x80000000u) != 0 ? uint(unpack_mesh(uint2(0u, word)).y) : word;
        uv = pc.scene[v + 4];
    }
    uint m = sun ? at + MESH_SUN_PROJ + cascade * 16 : at + MESH_SHADOW_PROJ + lamp * 16;
    float4 clip = float4(0.0, 0.0, 0.0, 0.0);
    for (uint c = 0; c < 4; c++)
    {
        float4 column = float4(asfloat(pc.scene[m + 4 * c]), asfloat(pc.scene[m + 4 * c + 1]),
                               asfloat(pc.scene[m + 4 * c + 2]), asfloat(pc.scene[m + 4 * c + 3]));
        clip += column * (c < 3 ? p[c] : 1.0);
    }
    ShadowOut o;
    o.position = float4(clip.x, -clip.y, clip.z, clip.w);
    o.world = p;
    o.lamp = lamp;
    o.material = material;
    o.uv = float2(shadow_half(uv & 0xffff), shadow_half(uv >> 16));
    return o;
}

// Лампа — расстояние от неё; солнце — глубина от солнца −(точка · SUN): у обоих меньше —
// ближе к свету, пустое место карты — 1e9.
[shader("fragment")]
float4 fs_main(ShadowOut input) : SV_Target
{
    uint at = pc.scene[7];
    // Вырез по прозрачности (Мк.1): прозрачные точки листа свет пропускают. Уровень
    // текстуры — по наклону точки текстуры в карте, как в проходе «полигоны 3D».
    float2 dx = ddx(input.uv), dy = ddy(input.uv);
    uint m = pc.scene[2] + min(input.material, max(pc.scene[3], 1) - 1) * MATERIAL_WORDS;
    uint flags = pc.scene[m + 3];
    uint cut = (flags >> MATERIAL_CUTOUT_SHIFT) & 0xffu;
    if (cut != 0 && (flags & MATERIAL_TEXTURED) != 0)
    {
        uint slot = NonUniformResourceIndex(pc.scene[m + 5]);
        float a = textures[slot].SampleGrad(field_sampler, input.uv, dx, dy).a;
        if (!cutout_keeps(a, cut))
            discard;
    }
    if (input.lamp >= min(pc.scene[at + 1], SHADOW_LAMPS))
        return float4(-dot(input.world, SUN), 0.0, 0.0, 0.0);
    Lamp l = read_lamp(input.lamp);
    float d = length(input.world - l.at);
    // Сцена «3D» (8.20в2): шарик-лампочка вокруг лампы (форма с сеткой) не заслоняет свою
    // же лампу — ближе 35 см к ней ничего не рисуется, как луч тени не доходит до лампы
    // 35 см (shadow_part). Иначе вся карта — шарик, и в ней всё в тени.
    if ((pc.scene[11] & SCENE_LAMP_MAPS_DOWN) != 0 && d < LAMP_SHADOW_GAP)
        discard;
    return float4(d, 0.0, 0.0, 0.0);
}
