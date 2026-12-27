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

#ifdef REYVEC_SOLID_QUAD
// Материал пикселя, уже посчитанный одним расчётом с рельефом по соседям в квадрате 2×2
// (solid_quad_prepare в raymarch_shade.slang). `ok` — годится: соседи на том же куске,
// на той же поверхности, и рисунок между ними плавный.
struct SolidQuad
{
    bool ok;
    uint at;
    SolidSurface surface;
};
static SolidQuad solid_quad;
#endif

// Точка мира `p` с нормалью `n` (пиксель — `px` метров) в осях куска, чья запись
// начинается со слова `at` буфера сцены (12 слов, solid_words). `along` — как лежит кусок.
SolidAt solid_piece_at(uint at, float3 p, float3 n, float px, out uint along)
{
    uint info = pc.scene[at + 10];
    along = (info >> 10) & 3;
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
    return a;
}

// Что видно в точке мира `p`: один расчёт, как solid::look библиотеки (рельеф — по двум
// пробам рядом). Для лучей краёв: их несколько на пиксель, они сами сглаживают рисунок.
SolidSurface solid_surface(uint at, float3 p, float3 n, float px)
{
    uint along;
    SolidAt a = solid_piece_at(at, p, n, px, along);
    SolidLook l = solid_look_once(a);
    SolidSurface s;
    s.albedo = l.albedo;
    s.normal = solid_from_piece(l.normal, along);
    s.rough = l.rough;
    s.metal = l.metal;
    return s;
}

// Один расчёт без рельефа: цвет и шероховатость в точке, нормаль — сама поверхность.
// Для лучей краёв (их несколько на пиксель, рельеф на ребре не виден) и отражений
// (отражение мягкое и мелкий рельеф в нём не разглядеть): втрое дешевле solid_surface.
SolidSurface solid_surface_flat(uint at, float3 p, float3 n, float px)
{
    uint along;
    SolidAt a = solid_piece_at(at, p, n, px, along);
    SolidRaw r = solid_raw(a, a.p);
    SolidSurface s;
    s.albedo = clamp(r.c, float3(0.003), float3(0.92));
    s.normal = n;
    s.rough = clamp(r.r, 0.04, 1.0);
    s.metal = solid_metalness(a);
    return s;
}

// Сглаженное внутри пикселя: три пробы треугольником по следу пикселя на поверхности,
// их среднее. Без этого тонкие кольца и пятна идут «лесенкой». Наклон рельефа — по тем
// же трём пробам (плоскость через их высоты), а не по своим пробам у каждой: три расчёта
// материала, как у одного solid_look библиотеки, а рельеф сам сглажен по размеру
// пикселя — вблизи мелкий, издали спокойный. (Было четыре пробы: на 5080 вблизи
// 2,4 мс освещения, 2026-12-27.)
// `ax`, `ay` — сдвиг точки к соседнему пикселю (как в shade_lit), `dir` — луч глаза.
SolidSurface solid_surface_filtered(uint at, float3 p, float3 n, float3 dir, float3 ax, float3 ay)
{
    // След пикселя на поверхности; на скользящем взгляде растягивается не больше чем
    // в пять раз, иначе пробы разъезжаются по всей грани.
    float facing = min(dot(n, dir), -0.2);
    ax -= dir * (dot(n, ax) / facing);
    ay -= dir * (dot(n, ay) / facing);
    // Совсем вплотную шаг не мельче, чем у библиотеки (0,12 мм на пробу): иначе разности
    // высот тонут в точности чисел.
    float foot = max(length(ax), length(ay));
    float grow = max(1.0, 0.0003 / max(foot, 1e-9));
    ax *= grow;
    ay *= grow;
    // Каждая проба отвечает за треть пикселя: мелочь гаснет на полпикселе, а не на трёх.
    uint along;
    SolidAt a = solid_piece_at(at, p, n, 0.5 * foot * grow, along);
    float3 pax = solid_to_piece(ax, along);
    float3 pay = solid_to_piece(ay, along);
    float3 albedo = float3(0.0);
    float rough = 0.0;
    float gx = 0.0;
    float gy = 0.0;
    [loop]
    for (uint i = 0; i < 3; i++)
    {
        // Вершины треугольника на круге радиусом 0,4 пикселя.
        float2 o = float2(i == 0 ? 0.0 : (i == 1 ? -0.3464 : 0.3464), i == 0 ? 0.4 : -0.2);
        SolidRaw r = solid_raw(a, a.p + pax * o.x + pay * o.y);
        albedo += clamp(r.c, float3(0.003), float3(0.92));
        rough += clamp(r.r, 0.04, 1.0);
        // Плоскость h = h0 + gx·ox + gy·oy: у этого треугольника Σox·oy = 0,
        // Σox² = Σoy² = 0,24.
        gx += r.h * o.x;
        gy += r.h * o.y;
    }
    gx /= 0.24;
    gy /= 0.24;
    // Наклон высоты по поверхности g: g·ax = gx, g·ay = gy (g в плоскости ax, ay).
    float aa = dot(ax, ax);
    float ab = dot(ax, ay);
    float bb = dot(ay, ay);
    float det = aa * bb - ab * ab;
    float3 g = det > 1e-20 ? (ax * (gx * bb - gy * ab) + ay * (gy * aa - gx * ab)) / det : float3(0.0);
    SolidSurface s;
    s.albedo = albedo / 3.0;
    s.normal = normalize(n - g);
    s.rough = rough / 3.0;
    s.metal = solid_metalness(a);
    return s;
}

#endif
