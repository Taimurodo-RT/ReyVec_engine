// Сплошные материалы (решение 0028): цвет, рельеф и шероховатость по точке внутри куска,
// из формул Matsynth (include/matsynth/*.slang, лицензия MPL-2.0). Процессорный эталон —
// crates/reyvec-sdf/src/solid_material.rs (look_world); запись — solid_words там же.
// Источник материала — слово 10 записи (биты 12–15): Matsynth (0) или почвы Matsynth (1,
// Мт.5). Новый источник — ещё одна ветка в solid_any_raw (solid_look.slang), сцены не
// меняются.

#ifndef REYVEC_SOLID_MATERIAL
#define REYVEC_SOLID_MATERIAL

#include "solid_look.slang"

// Флаг материала MATERIAL_SOLID — в space.slang (его читает и march.slang).

// Вектор мира в оси куска (x — вдоль волокна, z — сквозь, +z — лицо), как piece_vector.
// Ось 3 — без поворота (почва, Мт.5: её формулы — в осях мира, y вверх).
float3 solid_to_piece(float3 v, uint along)
{
    if (along == 3)
        return v;
    if (along == 1)
        return float3(v.y, v.x, v.z);
    if (along == 2)
        return float3(v.z, v.x, v.y);
    return float3(v.x, v.z, v.y);
}

// Обратно, как world_vector.
float3 solid_from_piece(float3 v, uint along)
{
    if (along == 3)
        return v;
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

// В чьих осях кусок (Мт.2): мир → кусок `r · p + shift` (строки r0, r1, r2 — поворот без
// масштаба), полуразмер `half` в осях куска, случайное число `seed` (у детали смешано с
// её номером).
struct SolidFrame
{
    float3 r0;
    float3 r1;
    float3 r2;
    float3 shift;
    float3 half_;
    uint seed;
    uint along;
    uint face; // грань: своя (биты 8–9 слова 10) или выреза (17–18, Мт.3)
    // Пятна в точке (Мт.8, solid_stains): множитель цвета, мокрость, копоть, прибавка
    // шероховатости.
    float3 stain_color;
    float stain_wet;
    float stain_burn;
    float stain_rough;
};

// Целочисленный шум края пятна. Как solid_material::stain_hash.
float stain_hash(int x, int y, int z, uint seed)
{
    uint h = (uint(x) * 0x8da6b343u) ^ (uint(y) * 0xd8163841u) ^ (uint(z) * 0xcb1ab31fu) ^ (seed * 0x165667b1u);
    h ^= h >> 15;
    h *= 0x2c1b3c6du;
    h ^= h >> 12;
    h *= 0x297a2d39u;
    h ^= h >> 15;
    return float(h >> 8) / 16777216.0;
}

// Плавный шум 0…1 (решётка с шагом 1). Как solid_material::stain_noise.
float stain_noise(float3 q, uint seed)
{
    float3 fl = floor(q);
    float3 x = q - fl;
    float3 t = x * x * (3.0 - 2.0 * x);
    int3 c = int3(fl);
    float sum = 0.0;
    [unroll]
    for (int corner = 0; corner < 8; corner++)
    {
        int3 o = int3(corner & 1, (corner >> 1) & 1, (corner >> 2) & 1);
        float3 w3 = lerp(1.0 - t, t, float3(o));
        sum += w3.x * w3.y * w3.z * stain_hash(c.x + o.x, c.y + o.y, c.z + o.z, seed);
    }
    return sum;
}

// Пятна записи `at` в точке `local` (оси куска детали, как solid_material::stain_mix):
// слово 12 — сколько, за ним по 8 слов на пятно.
void solid_stains(inout SolidFrame f, uint at, float3 local)
{
    f.stain_color = float3(1.0);
    f.stain_wet = 0.0;
    f.stain_burn = 0.0;
    f.stain_rough = 0.0;
    uint count = min(pc.scene[at + 12], 8u);
    [loop]
    for (uint k = 0; k < count; k++)
    {
        uint w = at + 13 + k * 8;
        float3 c = float3(asfloat(pc.scene[w]), asfloat(pc.scene[w + 1]), asfloat(pc.scene[w + 2]));
        float r = max(asfloat(pc.scene[w + 3]), 1e-4);
        float3 rel = (local - c) / r;
        float d = length(rel);
        if (d > 1.4)
            continue;
        uint info = pc.scene[w + 4];
        uint seed = pc.scene[w + 5];
        float edge = 0.65 * stain_noise(rel * 2.5, seed) + 0.35 * stain_noise(rel * 6.5 + 17.0, seed ^ 0x9e37u);
        float amount = float((info >> 4) & 1023) / 1023.0;
        float wt = (1.0 - smoothstep(0.55, 1.0, d + 0.5 * (edge - 0.5))) * amount;
        uint kind = info & 15;
        if (kind == 0)
        {
            f.stain_wet = max(f.stain_wet, 0.9 * wt);
            f.stain_color *= 1.0 + (float3(0.42, 0.05, 0.04) - 1.0) * wt;
        }
        else if (kind == 1)
        {
            f.stain_rough += 0.25 * wt;
            f.stain_color *= 1.0 + (float3(0.55, 0.47, 0.38) - 1.0) * (0.85 * wt);
        }
        else if (kind == 2)
            f.stain_burn = max(f.stain_burn, wt);
        else if (kind == 3)
            f.stain_wet = max(f.stain_wet, wt);
        else
            f.stain_burn = max(f.stain_burn, wt * smoothstep(0.5, 0.75, d));
    }
    f.stain_rough = min(f.stain_rough, 0.5);
}

float3 solid_frame_vector(SolidFrame f, float3 v)
{
    return float3(dot(f.r0, v), dot(f.r1, v), dot(f.r2, v));
}

// Как solid_material::part_key.
uint solid_part_key(uint object, uint word)
{
    return (object * 0x9e3779b1u) ^ (word * 0x85ebca77u);
}

// Деталь, которая дала материал в точке мира `p` (on: Part): адрес слов её команды в
// буфере сцены (0xffffffff — не нашлась), предмет `winner` и грань выреза `cut` (Мт.3).
// Предмет — scene_pick (в режиме «треугольники» и среди заменителей для теней), деталь —
// sdf_object_part (у модели кирпичами — по списку кирпича).
uint solid_part_find(float3 p, out uint winner, out bool cut)
{
    cut = false;
    winner = SCENE_ALL;
    // Режим «треугольники» (Мт.4): формы рисуются сетками, а в буфере сцены остаются
    // заменителями для теней, лучу глаза не видны — второй круг ищет и среди них. Цикл,
    // а не два вызова: scene_pick встраивается в шейдер один раз (он большой).
    [loop]
    for (uint k = 0; k < 2; k++)
    {
        float second;
        float2 near = scene_pick(p, 0.02, k == 1, true, SCENE_ALL, winner, second);
        if (winner < min(pc.scene[0], MAX_OBJECTS) && abs(near.x) <= 0.01)
            break;
    }
    if (winner >= min(pc.scene[0], MAX_OBJECTS))
        return 0xffffffffu;
    uint w = pc.scene[1] + winner * OBJECT_WORDS;
    return sdf_object_part(pc.scene, pc.scene[w], min(pc.scene[w + 1], MAX_PROGRAM_WORDS),
                           (pc.scene[w + 2] & OBJECT_BRICKS) != 0, p, cut);
}

// Картинка «детали 3D» (raymarch_parts.slang): деталь точки пикселя, найденная заранее
// своим коротким проходом, — тяжёлому освещению не нужен поиск по сцене в каждом пикселе
// (на 5080 он втрое удорожал освещение сцены «материалы», 2026-12-27). x — адрес детали
// (0xffffffff — нет), y — предмет (биты 0–11), материал пикселя (12–23), вырез (31).
// Номер картинки плюс 1 — в старших 16 битах pc.gbuffer (parts_slot в space.slang).
// `solid_pixel` — пиксель, чья это точка (−1 — точка не середины пикселя: луч края,
// отражение); `solid_pixel_material` — материал точки, проверка, что ответ про неё.
static int2 solid_pixel = int2(-1, -1);
static uint solid_pixel_material = 0xffffffffu;

uint solid_parts_pack(uint winner, uint material, bool cut)
{
    return (winner & 0xfffu) | ((material & 0xfffu) << 12) | (cut ? 0x80000000u : 0u);
}

// Деталь в `p`: из картинки «детали 3D», если точка — пиксель с тем же материалом, иначе
// поиском (REYVEC_SOLID_PARTS — освещение, у него каждая точка — пиксель: поиска нет).
uint solid_part_at(float3 p, out uint winner, out bool cut)
{
    uint slot = parts_slot();
    if (slot != 0 && solid_pixel.x >= 0)
    {
        uint2 v = textures_u[slot - 1].Load(int3(solid_pixel, 0)).xy;
        if (((v.y >> 12) & 0xfffu) == solid_pixel_material)
        {
            winner = v.y & 0xfffu;
            cut = (v.y >> 31) != 0;
            return v.x;
        }
    }
#ifdef REYVEC_SOLID_PARTS
    winner = 0;
    cut = false;
    return 0xffffffffu;
#else
    return solid_part_find(p, winner, cut);
#endif
}

// Оси куска записи `at` в точке мира `p` (на поверхности). `on: World` — мир: сдвиг на
// середину. `on: Part` (бит 16 слова 10) — оси детали, которая дала материал в `p`:
// предмет — scene_pick (в режиме «треугольники» и среди заменителей для теней), деталь —
// sdf_object_part (у модели кирпичами — по списку кирпича), её поворот, сдвиг и масштаб —
// из слов команды (как shape3d::part_frame). Нулевой полуразмер записи — размер детали.
// Деталь не нашлась (точка вдали от формы: полигональная модель без заменителя) — мир.
// Точка на грани выреза (Мт.3) получает грань выреза записи (как solid_material::look_part).
SolidFrame solid_frame(uint at, float3 p)
{
    uint info = pc.scene[at + 10];
    SolidFrame f;
    f.along = (info >> 10) & 3;
    f.face = (info >> 8) & 3;
    float3 center = float3(asfloat(pc.scene[at]), asfloat(pc.scene[at + 1]), asfloat(pc.scene[at + 2]));
    f.r0 = float3(1.0, 0.0, 0.0);
    f.r1 = float3(0.0, 1.0, 0.0);
    f.r2 = float3(0.0, 0.0, 1.0);
    f.shift = -center;
    f.half_ = float3(asfloat(pc.scene[at + 3]), asfloat(pc.scene[at + 4]), asfloat(pc.scene[at + 5]));
    f.seed = pc.scene[at + 11];
    float3 part_half = float3(0.5);
    if (((info >> 16) & 1) != 0)
    {
        uint winner;
        bool cut;
        uint i = solid_part_at(p, winner, cut);
        if (i != 0xffffffffu)
        {
            uint start = pc.scene[pc.scene[1] + winner * OBJECT_WORDS];
            {
                if (cut)
                    f.face = (info >> 17) & 3;
                float scale = asfloat(pc.scene[i + 14]);
                f.r0 = float3(asfloat(pc.scene[i + 2]), asfloat(pc.scene[i + 3]), asfloat(pc.scene[i + 4])) * scale;
                f.r1 = float3(asfloat(pc.scene[i + 6]), asfloat(pc.scene[i + 7]), asfloat(pc.scene[i + 8])) * scale;
                f.r2 = float3(asfloat(pc.scene[i + 10]), asfloat(pc.scene[i + 11]), asfloat(pc.scene[i + 12])) * scale;
                f.shift = float3(asfloat(pc.scene[i + 5]), asfloat(pc.scene[i + 9]), asfloat(pc.scene[i + 13])) * scale - center;
                float4 a = float4(asfloat(pc.scene[i + 15]), asfloat(pc.scene[i + 16]), asfloat(pc.scene[i + 17]), asfloat(pc.scene[i + 18]));
                uint kind = (pc.scene[i] >> 8) & 0xff;
                if (kind == PRIM_SPHERE)
                    part_half = a.xxx;
                else if (kind == PRIM_BOX)
                    part_half = a.xyz;
                else if (kind == PRIM_CAPSULE)
                    part_half = float3(a.y, a.x + a.y, a.y);
                else if (kind == PRIM_CYLINDER)
                    part_half = a.yxy;
                else if (kind == PRIM_CONE)
                    part_half = float3(max(a.y, a.z), a.x, max(a.y, a.z));
                else if (kind == PRIM_TORUS)
                    part_half = float3(a.x + a.y, a.y, a.x + a.y);
                part_half *= scale;
                f.seed ^= solid_part_key(winner, i - start);
            }
        }
    }
    if (all(f.half_ == float3(0.0)))
        f.half_ = max(solid_to_piece(part_half, f.along), float3(1e-3));
    solid_stains(f, at, solid_frame_vector(f, p) + f.shift);
    return f;
}

// Нетронутая высота земли над (x, z) (Мт.5): по копии высот раздела земли (слово 30),
// без копии — нынешняя. Как TerrainRays::untouched_height. Всегда сама земля, не карта
// текущей воды (g_terrain_part не читается).
float terrain_untouched_height(float x, float z)
{
    uint base = pc.scene[15];
    uint copy = pc.scene[base + TERRAIN_UNTOUCHED];
    if (copy == 0)
        copy = pc.scene[base + TERRAIN_HEIGHTS];
    int w = int(pc.scene[base + TERRAIN_W]);
    int h = int(pc.scene[base + TERRAIN_H]);
    float s = asfloat(pc.scene[base + TERRAIN_STEP]);
    float fx = (x - asfloat(pc.scene[base + TERRAIN_OX])) / s;
    float fz = (z - asfloat(pc.scene[base + TERRAIN_OZ])) / s;
    float fi = floor(fx);
    float fj = floor(fz);
    float tx = fx - fi;
    float tz = fz - fj;
    float c4[4];
    [unroll]
    for (int k = 0; k < 4; k++)
    {
        int i = clamp(int(fi) + (k & 1), 0, w - 1);
        int j = clamp(int(fj) + (k >> 1), 0, h - 1);
        c4[k] = asfloat(pc.scene[base + copy + uint(j * w + i)]);
    }
    if (tx >= tz)
        return c4[0] + (c4[1] - c4[0]) * tx + (c4[3] - c4[1]) * tz;
    return c4[0] + (c4[2] - c4[0]) * tz + (c4[3] - c4[2]) * tx;
}

// Точка мира `p` с нормалью `n` (пиксель — `px` метров) в осях куска `f` записи `at`
// буфера сцены (12 слов, solid_words). `along` — как лежит кусок.
SolidAt solid_piece_at(SolidFrame f, uint at, float3 p, float3 n, float px, out uint along)
{
    uint info = pc.scene[at + 10];
    along = f.along;
    uint weather = pc.scene[at + 9];
    SolidAt a;
    a.p = solid_to_piece(solid_frame_vector(f, p) + f.shift, along);
    a.n = solid_to_piece(normalize(solid_frame_vector(f, n)), along);
    a.half_ = f.half_;
    a.tint = float3(asfloat(pc.scene[at + 6]), asfloat(pc.scene[at + 7]), asfloat(pc.scene[at + 8]));
    a.matter = info & 0xff;
    a.seed = f.seed;
    a.face = f.face;
    a.px = px;
    a.burn = max(float(weather & 1023) / 1023.0, f.stain_burn);
    a.wet = max(float((weather >> 10) & 1023) / 1023.0, f.stain_wet);
    a.wear = float((weather >> 20) & 1023) / 1023.0;
    if (((info >> 12) & 15) == 1)
    {
        // Почва (Мт.5): глубина под нетронутой поверхностью земли, покров — слово 6.
        a.matter |= SOLID_EARTH;
        a.half_ = float3(terrain_on() ? terrain_untouched_height(p.x, p.z) - p.y : 0.0, 0.0, 0.0);
        a.burn = a.tint.x;
    }
    return a;
}

// Один расчёт без рельефа: цвет и шероховатость в точке, нормаль — сама поверхность.
// Для лучей краёв (их несколько на пиксель, рельеф на ребре не виден) и отражений
// (отражение мягкое и мелкий рельеф в нём не разглядеть): втрое дешевле solid_look.
SolidSurface solid_surface_flat(uint at, float3 p, float3 n, float px)
{
    uint along;
    SolidFrame f = solid_frame(at, p);
    SolidAt a = solid_piece_at(f, at, p, n, px, along);
    SolidRaw r = solid_any_raw(a, a.p);
    SolidSurface s;
    s.albedo = clamp(r.c, float3(0.003), float3(0.92)) * f.stain_color;
    s.normal = n;
    s.rough = min(clamp(r.r, 0.04, 1.0) + f.stain_rough, 1.0);
    s.metal = solid_any_metalness(a);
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
    SolidFrame f = solid_frame(at, p);
    SolidAt a = solid_piece_at(f, at, p, n, 0.5 * foot * grow, along);
    float3 pax = solid_to_piece(solid_frame_vector(f, ax), along);
    float3 pay = solid_to_piece(solid_frame_vector(f, ay), along);
    float3 albedo = float3(0.0);
    float rough = 0.0;
    float gx = 0.0;
    float gy = 0.0;
    [loop]
    for (uint i = 0; i < 3; i++)
    {
        // Вершины треугольника на круге радиусом 0,4 пикселя.
        float2 o = float2(i == 0 ? 0.0 : (i == 1 ? -0.3464 : 0.3464), i == 0 ? 0.4 : -0.2);
        SolidRaw r = solid_any_raw(a, a.p + pax * o.x + pay * o.y);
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
    s.albedo = albedo / 3.0 * f.stain_color;
    s.normal = normalize(n - g);
    s.rough = min(rough / 3.0 + f.stain_rough, 1.0);
    s.metal = solid_any_metalness(a);
    return s;
}

#endif
