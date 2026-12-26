// Сплошные материалы (решение 0028): цвет, рельеф и шероховатость по точке внутри куска,
// из формул Matsynth (include/matsynth/*.slang, лицензия MPL-2.0). Процессорный эталон —
// crates/reyvec-sdf/src/solid_material.rs (look_world); запись — solid_words там же.
// Источник материала — слово 10 записи (биты 12–15): сейчас один, Matsynth (0). Новый
// источник — ещё одна ветка в solid_surface, сцены не меняются.

#ifndef REYVEC_SOLID_MATERIAL
#define REYVEC_SOLID_MATERIAL

#include "solid_look.slang"

// Флаг материала MATERIAL_SOLID — в space.slang (его читает и march.slang).

// Вектор мира в оси куска (x — вдоль волокна, z — сквозь, +z — лицо), как piece_vector.
float3 solid_to_piece(float3 v, uint along)
{
    if (along == 1)
        return float3(v.y, v.x, v.z);
    if (along == 2)
        return float3(v.z, v.x, v.y);
    return float3(v.x, v.z, v.y);
}

// Обратно, как world_vector.
float3 solid_from_piece(float3 v, uint along)
{
    if (along == 1)
        return float3(v.y, v.x, v.z);
    if (along == 2)
        return float3(v.y, v.z, v.x);
    return float3(v.x, v.z, v.y);
}

struct SolidSurface
{
    float3 albedo; // линейный; у голого металла — цвет отражения
    float3 normal; // с мелким рельефом, в осях мира
    float rough;
    float metal;
};

// Что видно в точке мира `p` с нормалью `n` (пиксель — `px` метров) у куска, чья
// запись начинается со слова `at` буфера сцены (12 слов, solid_words).
SolidSurface solid_surface(uint at, float3 p, float3 n, float px)
{
    uint info = pc.scene[at + 10];
    uint along = (info >> 10) & 3;
    float3 center = float3(asfloat(pc.scene[at]), asfloat(pc.scene[at + 1]), asfloat(pc.scene[at + 2]));
    uint weather = pc.scene[at + 9];
    SolidAt a;
    a.p = solid_to_piece(p - center, along);
    a.n = solid_to_piece(n, along);
    a.half_ = float3(asfloat(pc.scene[at + 3]), asfloat(pc.scene[at + 4]), asfloat(pc.scene[at + 5]));
    a.tint = float3(asfloat(pc.scene[at + 6]), asfloat(pc.scene[at + 7]), asfloat(pc.scene[at + 8]));
    a.matter = info & 0xff;
    a.seed = pc.scene[at + 11];
    a.face = (info >> 8) & 3;
    a.px = px;
    a.burn = float(weather & 1023) / 1023.0;
    a.wet = float((weather >> 10) & 1023) / 1023.0;
    a.wear = float((weather >> 20) & 1023) / 1023.0;
    SolidLook l = solid_look_once(a);
    SolidSurface s;
    s.albedo = l.albedo;
    s.normal = solid_from_piece(l.normal, along);
    s.rough = l.rough;
    s.metal = l.metal;
    return s;
}

// То же, но сглаженное внутри пикселя: четыре пробы по следу пикселя на поверхности
// (повёрнутая решётка, как у MSAA 4×), их среднее. Без этого тонкие кольца и пятна
// рвутся «лесенкой», а мелочь мельче трёх пикселей просто гасла и картинка мылилась.
// `ax`, `ay` — сдвиг точки к соседнему пикселю (как в shade_lit), `dir` — луч глаза.
SolidSurface solid_surface_filtered(uint at, float3 p, float3 n, float3 dir, float3 ax, float3 ay)
{
    // След пикселя на поверхности; на скользящем взгляде растягивается не больше чем
    // в пять раз, иначе пробы разъезжаются по всей грани.
    float facing = min(dot(n, dir), -0.2);
    ax -= dir * (dot(n, ax) / facing);
    ay -= dir * (dot(n, ay) / facing);
    // Каждая проба отвечает за четверть пикселя: мелочь гаснет на полпикселе, а не на трёх.
    float px = 0.5 * max(length(ax), length(ay));
    float3 albedo = float3(0.0);
    float3 normal = float3(0.0);
    float rough = 0.0;
    float metal = 0.0;
    [loop]
    for (uint i = 0; i < 4; i++)
    {
        float2 o = float2(i == 0 ? -0.375 : (i == 1 ? 0.125 : (i == 2 ? 0.375 : -0.125)),
                          i == 0 ? -0.125 : (i == 1 ? -0.375 : (i == 2 ? 0.125 : 0.375)));
        SolidSurface s = solid_surface(at, p + ax * o.x + ay * o.y, n, px);
        albedo += s.albedo;
        normal += s.normal;
        rough += s.rough;
        metal += s.metal;
    }
    SolidSurface out_;
    out_.albedo = albedo * 0.25;
    out_.normal = normalize(normal);
    out_.rough = rough * 0.25;
    out_.metal = metal * 0.25;
    return out_;
}

#endif
