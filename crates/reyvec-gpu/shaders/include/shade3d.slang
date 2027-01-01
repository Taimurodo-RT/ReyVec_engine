// Освещение точки сцены «3D» (этапы 7.3–7.4): общее для прохода «сцена»
// (raymarch_shade.slang) и краёв форм (7.6о, raymarch_edges.slang). Перед подключением
// должен быть подключён space.slang (с ним приходит и список картинок `textures[]`).
// Буфер геометрии — `gbuffer_load` (pc.gbuffer, space.slang), тени — `textures[shadow_slot()]`,
// цвет текстур полигонов — mesh_tint (mesh.slang, 8.14б2).

#include "mesh.slang"
// Небо сцены (Кр.2): свет солнца и неба из файла сцены.
#include "sky.slang"
// Пробы света (Кр.3): свет неба и отражённый свет из сетки проб.
#include "probes.slang"
// Рельеф по карте высот (Кр.1): мостовая.
#include "relief.slang"
// Сплошные материалы (0028) — только в варианте raymarch_shade_solid.slang: их код
// большой, и в общем шейдере он замедлял сборку и кадр всех сцен.
#ifdef REYVEC_SOLID
#include "solid_material.slang"
#endif
// Край тени моделей в полном разрешении (Тр.1в) — только в варианте освещения с ray query
// (raymarch_shade_rt.slang), когда тени моделей идут через RT-ядра.
#ifdef SPACE_RAY_QUERY
#include "model_rays.slang"
#endif

// Доля дымки на расстоянии `t`: даль уходит в цвет неба. Дальность — слово 14 заголовка
// сцены (поле `haze` файла сцены, м), 0 — обычная 63 м (как прежнее exp(−0,00025·t²)).
float haze_at(float t)
{
    float reach = asfloat(pc.scene[14]);
    if (reach <= 0.0)
        reach = 63.2456;
    float x = t / reach;
    return saturate(1.0 - exp(-x * x));
}

// Небо: к горизонту светлее. У сцены с небом (Кр.2) — по формуле неба, без диска солнца.
float3 sky(float3 dir)
{
    if (sky_on())
        return sky_radiance(dir);
    float t = saturate(dir.y * 0.5 + 0.5);
    return lerp(float3(0.30, 0.32, 0.36), float3(0.05, 0.09, 0.18), t);
}

// Небо за сценой: с диском солнца, если у сцены есть небо, и уже с переходом к белому.
float3 sky_behind(float3 dir)
{
    if (sky_on())
        return sky_aces(sky_radiance(dir) + sky_sun_disk(dir));
    return sky(dir);
}

// Линии сетки на полу: доля пикселя, закрытая линией шириной `width` метров через
// каждые `step` метров; `fw` — сколько метров в пикселе.
float grid(float2 p, float step, float width, float2 fw)
{
    float2 d = abs(frac(p / step + 0.5) - 0.5) * step;
    float2 cover = saturate(1.0 - (d - width * 0.5) / max(fw, 1e-5));
    return max(cover.x, cover.y);
}

static const uint MATERIAL_GRID = 1;
// Свет снизу: отражённый от освещённого пола (7.11). Без него низ форм, смотрящий в пол,
// не получал света вовсе и у пола выходил чёрной полосой.
static const float3 GROUND = float3(0.12, 0.12, 0.13);

// Вес точки теней `hp` (половинный размер) для пикселя с глубиной `t` и нормалью `n`:
// `bilinear` — вес по расстоянию, дальше сходство по глубине и стороне. 0 — небо.
// `gsize` — размер буфера геометрии.
float shadow_weight(int2 hp, float bilinear, float t, float3 n, int2 gsize)
{
    float4 g = gbuffer_load(min(hp * 2, gsize - 1));
    if (g.x < 0.0)
        return 0.0;
    float depth = saturate(1.0 - abs(g.x - t) / (0.02 * t + 0.05));
    float facing = saturate(dot(oct_decode(g.zw), n));
    facing *= facing;
    facing *= facing;
    return bilinear * depth * facing;
}

// Сколько веса набирают четыре ближайшие точки теней для пикселя `px` (то же `similar`,
// что у upsampled_shadows_checked, но только по буферу геометрии: картинка теней не
// нужна). `half_size` — размер картинки теней. По нему проход «края 3D: поиск» (7.19а)
// заранее делит края на надёжные и ненадёжные.
float shadow_similarity(int2 px, float t, float3 n, int2 half_size)
{
    int2 gsize = gbuffer_size();
    int2 base = px >> 1;
    float2 f = float2(px & 1) * 0.5;
    float total = 0.0;
    for (uint k = 0; k < 4; k++)
    {
        int2 o = int2(k & 1, k >> 1);
        int2 hp = min(base + o, half_size - 1);
        float bilinear = (o.x == 1 ? f.x : 1.0 - f.x) * (o.y == 1 ? f.y : 1.0 - f.y);
        if (bilinear <= 0.0)
            continue;
        total += shadow_weight(hp, bilinear, t, n, gsize);
    }
    return total;
}

#ifdef SPACE_RAY_QUERY
// Точка поверхности пикселя кадра `px` с расстоянием `t` вдоль его луча.
float3 pixel_point(int2 px, float t, int2 gsize)
{
    float2 c = float2(px) + 0.5;
    float2 screen = float2(c.x / float(gsize.x) * 2.0 - 1.0, 1.0 - c.y / float(gsize.y) * 2.0);
    Ray ray = screen_ray(screen);
    return ray.origin + ray.dir * t;
}

// Закрыта ли точка `p` (нормаль `n`, расстояние от глаза `t`) от солнца моделью под
// RT-ядрами: тот же луч, что в shadow_part_forms (подъём над поверхностью, 30 м).
bool model_sun_blocked(float3 p, float3 n, float t)
{
    return model_rays_blocked(p + n * (0.01 + 0.002 * t), SUN, 30.0);
}

// Солнце пикселя у края тени моделей в полном разрешении (Тр.1в). Картинка теней вдвое
// меньше кадра, и край тени моделей (резкий: лучи ядер попадают или нет) при растяжении
// выходил ступеньками по 3–4 пикселя. Где четыре ближайшие точки теней расходятся по
// солнцу, ядра отвечают ещё раз: для самого пикселя и для каждой из четырёх точек. У точки,
// которую модель не закрыла, её солнце — это всё остальное (формы, земля, карты), без
// моделей; это «остальное» растягивается как обычно и умножается на ответ ядер для
// пикселя. Пять лучей только на краях теней; где всё ровно, ответ прежний. `up` — солнце
// после обычного растяжения.
float model_sun_full(int2 px, float t, float3 n, float up, int2 half_size, int2 gsize)
{
    uint mesh_at = pc.scene[7];
    if (mesh_at == 0 || all(uint2(pc.scene[mesh_at + MESH_MODEL_RAYS],
                                  pc.scene[mesh_at + MESH_MODEL_RAYS + 1]) == 0)
        || (pc.scene[11] & SCENE_NO_SUN) != 0 || dot(n, SUN) <= 0.0)
        return up;
    int2 base = px >> 1;
    float2 f = float2(px & 1) * 0.5;
    float lo = 1.0, hi = 0.0;
    float sums[4];
    float weights[4];
    for (uint k = 0; k < 4; k++)
    {
        int2 o = int2(k & 1, k >> 1);
        int2 hp = min(base + o, half_size - 1);
        float bilinear = (o.x == 1 ? f.x : 1.0 - f.x) * (o.y == 1 ? f.y : 1.0 - f.y);
        weights[k] = bilinear > 0.0 ? shadow_weight(hp, bilinear, t, n, gsize) : 0.0;
        sums[k] = textures[shadow_slot()].Load(int3(hp, 0)).x;
        if (weights[k] > 0.0)
        {
            lo = min(lo, sums[k]);
            hi = max(hi, sums[k]);
        }
    }
    if (hi - lo < 0.02)
        return up;
    float3 p = pixel_point(px, t, gsize);
    bool blocked = model_sun_blocked(p, n, t);
    if (blocked)
        return 0.0;
    // «Остальное» — по точкам, которые модели не закрыли.
    float rest = 0.0, total = 0.0;
    for (uint k = 0; k < 4; k++)
    {
        if (weights[k] <= 0.0)
            continue;
        int2 hp = min(base + int2(k & 1, k >> 1), half_size - 1);
        int2 at = min(hp * 2, gsize - 1);
        float4 g = gbuffer_load(at);
        float3 q = pixel_point(at, g.x, gsize);
        if (model_sun_blocked(q, oct_decode(g.zw), g.x))
            continue;
        rest += sums[k] * weights[k];
        total += weights[k];
    }
    // Все четыре точки за моделью, а пиксель нет (узкая щель света): остального не
    // знаем — берём самую светлую точку.
    return total > 1e-4 ? rest / total : hi;
}
#endif

// Тени для пикселя `px` из половинного разрешения (7.6б). Точка теней h посчитана для
// пикселя кадра 2h, поэтому пиксель кадра лежит между четырьмя ближайшими точками.
// Каждая берётся с весом по расстоянию (как при обычном растяжении) и по сходству с
// пикселем: та же глубина и та же сторона. Так тень не перетекает с переднего
// предмета на пол за ним. Если похожих нет среди четырёх, ищем в квадрате 4×4.
// `similar` — сколько веса набрали четыре ближайшие точки (0..1): меньше половины —
// тени пикселя растянуты из чужой или далёкой поверхности, ненадёжны (7.6с).
float4 upsampled_shadows_checked(int2 px, float t, float3 n, out float similar)
{
    uint sw, sh;
    int2 gsize = gbuffer_size();
    textures[shadow_slot()].GetDimensions(sw, sh);
    int2 base = px >> 1;
    float2 f = float2(px & 1) * 0.5;
    float4 sum = float4(0.0, 0.0, 0.0, 0.0);
    float total = 0.0;
    float4 nearest = textures[shadow_slot()].Load(int3(min(base, int2(sw, sh) - 1), 0));
    for (uint k = 0; k < 4; k++)
    {
        int2 o = int2(k & 1, k >> 1);
        int2 hp = min(base + o, int2(sw, sh) - 1);
        float bilinear = (o.x == 1 ? f.x : 1.0 - f.x) * (o.y == 1 ? f.y : 1.0 - f.y);
        if (bilinear <= 0.0)
            continue;
        // Как в shadow_similarity: по `similar` края заранее делятся на два списка.
        float weight = shadow_weight(hp, bilinear, t, n, gsize);
        if (weight <= 0.0)
            continue;
        sum += textures[shadow_slot()].Load(int3(hp, 0)) * weight;
        total += weight;
    }
    similar = total;
    if (total > 1e-4)
    {
        float4 up = sum / total;
#ifdef SPACE_RAY_QUERY
        up.x = model_sun_full(px, t, n, up.x, int2(sw, sh), gsize);
#endif
        return up;
    }
    // Ни одна из четырёх точек не похожа на пиксель: тонкая перемычка или край формы,
    // где вокруг другая поверхность. Раньше бралась ближняя точка как есть — и пиксель
    // получал чужую тень (тёмные точки на краях). Теперь ищем похожие точки шире,
    // квадратом 4×4 вокруг, уже без веса по расстоянию.
    for (uint k = 0; k < 16; k++)
    {
        int2 hp = clamp(base + int2(int(k & 3) - 1, int(k >> 2) - 1), int2(0, 0), int2(sw, sh) - 1);
        float4 g = gbuffer_load(min(hp * 2, gsize - 1));
        if (g.x < 0.0)
            continue;
        float depth = saturate(1.0 - abs(g.x - t) / (0.02 * t + 0.05));
        float facing = saturate(dot(oct_decode(g.zw), n));
        facing *= facing;
        float weight = depth * facing * facing;
        sum += textures[shadow_slot()].Load(int3(hp, 0)) * weight;
        total += weight;
    }
    return total > 1e-4 ? sum / total : nearest;
}

// Тени пикселя без проверки (см. upsampled_shadows_checked).
float4 upsampled_shadows(int2 px, float t, float3 n)
{
    float similar;
    return upsampled_shadows_checked(px, t, n, similar);
}

// Блеск материала номер `material` (Л1): слово 6 записи материала, 0 — не отражает.
float material_shine(uint material)
{
    return asfloat(pc.scene[pc.scene[2] + material * MATERIAL_WORDS + 6]);
}

// Шероховатость блеска (Л2): слово 7 записи материала, 0 — отражение резкое.
float material_rough(uint material)
{
    return asfloat(pc.scene[pc.scene[2] + material * MATERIAL_WORDS + 7]);
}

// Доля отражения (Л1): блеск, если смотреть прямо, и больше вскользь (приближение
// Шлика к Френелю). Вскользь растёт только у заметно блестящих: у матовых (блеск
// меньше 0,25) прибавка меньше, иначе всё вскользь становилось бы зеркалом.
float reflect_share(float shine, float3 n, float3 dir)
{
    float c = 1.0 - saturate(-dot(n, dir));
    float c2 = c * c;
    return shine + (1.0 - shine) * c2 * c2 * c * saturate(shine * 4.0);
}

// Материал точки `p` поверхности (луч шёл по `dir`, материал `mat` — как в буфере
// геометрии, нормаль `n`): цвет с сеткой пола и текстурой, есть ли сетка, свечение и
// адрес записи материала. `ax` и `ay` — сдвиг точки луча на соседний пиксель по x и y
// (ширина линий сетки пола). Текстура полигона — только у луча глаза (`primary`; `px` и
// `sub` — пиксель и луч края в нём, −1 — луч середины).
struct SurfaceMaterial
{
    float3 albedo;
    bool grid_on;
    float glow;
    uint at;
    // Нормаль для света: у сплошного материала (0028) — с его мелким рельефом.
    float3 normal;
    // Цвет и сила блика: 1 у обычных; у сплошных слабее на шершавом, у голого металла —
    // цвета металла.
    float3 spec;
    // Доля отражения при взгляде прямо (Л1): блеск материала, у модели с картинкой
    // шероховатости и металла (Мк.2) — по точке.
    float shine;
    // Свечение своим цветом (Мк.2, модели из файлов): цвет свечения × картинка свечения.
    float3 emit;
    // Рельеф (Кр.1): доля солнца (тень соседнего камня) и неба (глубина щели); 1 без него.
    float sun;
    float sky;
};

SurfaceMaterial surface_material(float3 p, float3 dir, float mat, float3 n, float3 ax, float3 ay,
                                 int2 px, int sub, bool primary)
{
    uint material = min(uint(mat + 0.5), max(pc.scene[3], 1) - 1);
    uint m = pc.scene[2] + material * MATERIAL_WORDS;
    float3 albedo = float3(asfloat(pc.scene[m]), asfloat(pc.scene[m + 1]), asfloat(pc.scene[m + 2]));
    bool grid_on = (pc.scene[m + 3] & MATERIAL_GRID) != 0;
    uint mr_slot = pc.scene[m + 8];
    uint emit_slot = pc.scene[m + 9];
    bool textured = (pc.scene[m + 3] & MATERIAL_TEXTURED) != 0;
    uint2 tint = MESH_TINT_NONE;
    if (primary && (textured || mr_slot != 0 || emit_slot != 0))
        tint = mesh_tint(px, sub, mat);
    if (primary && textured)
        albedo *= unpack_rgb8(tint.x);
    float3 normal = n;
    float3 spec = float3(1.0);
    float shine = asfloat(pc.scene[m + 6]);
    // Мк.2: шероховатость и металл модели — числа материала, с картинкой — по точке.
    float rough = asfloat(pc.scene[m + 7]);
    float metal = asfloat(pc.scene[m + 13]);
    if (primary && mr_slot != 0)
    {
        float2 mr = unpack_mr(tint.x);
        rough *= mr.x;
        metal *= mr.y;
        float smooth = 1.0 - rough;
        shine = metal * smooth * smooth;
    }
    if (mr_slot != 0 || metal > 0.0)
        spec = lerp(float3(saturate(1.15 - rough)), albedo * 3.0, metal);
    float3 emit = float3(asfloat(pc.scene[m + 10]), asfloat(pc.scene[m + 11]), asfloat(pc.scene[m + 12]));
    if (emit_slot != 0)
        emit *= primary ? unpack_rgb8(tint.y) : float3(0.0, 0.0, 0.0);
#ifdef REYVEC_SOLID
    if ((pc.scene[m + 3] & MATERIAL_SOLID) != 0)
    {
        // Деталь точки пикселя — из картинки «детали 3D» (solid_part_at). Лучам краёв
        // (sub ≥ 0) и отражениям — поиск: их точка может лежать на другой детали или на
        // грани выреза, а не там, где середина пикселя.
        solid_pixel = primary && sub < 0 ? px : int2(-1, -1);
        solid_pixel_material = material;
#ifdef REYVEC_SOLID_SINGLE
        // Лучи краёв и отражений: один расчёт без рельефа.
        SolidSurface solid = solid_surface_flat(pc.scene[m + 5], p, n, max(length(ax), length(ay)));
#else
        SolidSurface solid;
#ifdef REYVEC_SOLID_QUAD
        // Освещение: материал пикселя уже посчитан в solid_quad_prepare.
        if (primary && sub < 0 && solid_quad.ok && solid_quad.at == pc.scene[m + 5])
            solid = solid_quad.surface;
        else
#endif
            // Три пробы внутри пикселя: узор сглажен, а не рвётся «лесенкой».
            solid = solid_surface_filtered(pc.scene[m + 5], p, n, dir, ax, ay);
#endif
        albedo = solid.albedo;
        normal = solid.normal;
        spec = lerp(float3(saturate(1.15 - solid.rough)), solid.albedo * 3.0, solid.metal);
    }
#endif
    // Рельеф по карте высот (Кр.1): только у луча глаза (отражениям хватает ровного).
    float relief_sun = 1.0, relief_sky_share = 1.0;
    if (primary && pc.scene[m + 16] != 0)
    {
        ReliefLook r = relief_look(m, p, n, dir, ax, ay);
        albedo = r.albedo;
        normal = r.normal;
        relief_sun = r.sun;
        relief_sky_share = r.sky;
    }
    if (grid_on)
    {
        // Сколько метров пола в пикселе: соседний луч пересекается с той же плоскостью.
        float facing = min(dot(n, dir), -1e-4);
        ax -= dir * (dot(n, ax) / facing);
        ay -= dir * (dot(n, ay) / facing);
        float2 fw = abs(ax.xz) + abs(ay.xz);
        // Сетка: тонкие линии каждый метр, яркие каждые 10 м; оси X и Z цветом.
        float minor = grid(p.xz, 1.0, 0.02, fw);
        float major = grid(p.xz, 10.0, 0.05, fw);
        albedo = lerp(albedo, float3(0.34, 0.36, 0.40), minor * 0.6);
        albedo = lerp(albedo, float3(0.55, 0.58, 0.62), major);
        float2 axis = saturate(1.0 - (abs(p.zx) - 0.025) / max(fw.yx, 1e-5));
        albedo = lerp(albedo, float3(0.85, 0.15, 0.12), axis.x); // ось X (вдоль z = 0)
        albedo = lerp(albedo, float3(0.15, 0.35, 0.95), axis.y); // ось Z (вдоль x = 0)
    }
    SurfaceMaterial out_;
    out_.albedo = albedo;
    out_.grid_on = grid_on;
    out_.glow = asfloat(pc.scene[m + 4]);
    out_.at = m;
    out_.normal = normal;
    out_.spec = spec;
    out_.shine = shine;
    out_.emit = emit;
    out_.sun = relief_sun;
    out_.sky = relief_sky_share;
    return out_;
}

// Вода 3D (10.21): сквозь воду видно дно, с глубиной цвет уходит в цвет материала
// воды; у берега и на перекатах — пена. Сверху — отражение неба по Френелю.
static const float3 WATER_ABSORB = float3(0.45, 0.16, 0.10); // гаснет за метр: красный быстрее
static const float WATER_SEE = 12.0; // дальше этого дно не ищем, м
static const float FOAM_SHALLOW = 0.12; // мельче — пена у берега, м

float water_hash(float2 q)
{
    return frac(sin(dot(q, float2(127.1, 311.7))) * 43758.5453);
}

// Пятнистость пены: шум по клеткам 0,35 м, плывёт со временем.
float water_foam_noise(float2 xz)
{
    float2 q = xz / 0.35 + float2(0.21, 0.13) * pc.time;
    float2 i = floor(q);
    float2 f = frac(q);
    f = f * f * (3.0 - 2.0 * f);
    float a = water_hash(i);
    float b = water_hash(i + float2(1.0, 0.0));
    float c = water_hash(i + float2(0.0, 1.0));
    float d = water_hash(i + float2(1.0, 1.0));
    return lerp(lerp(a, b, f.x), lerp(c, d, f.x), f.y);
}

// Цвет воды в точке `p` поверхности (нормаль `n`, луч `dir`): `deep` — цвет толщи
// (материал воды под светом), `sun` — доля солнца на поверхности, `kind` — как у
// terrain_water. Луч идёт сквозь воду до дна (земли), дно освещено солнцем.
float3 water_color(float3 p, float3 dir, float3 n, float3 deep, float sun, uint kind)
{
    // Луч под водой: слегка преломлён к нормали (вода гуще воздуха).
    float3 under = normalize(refract(dir, n, 1.0 / 1.33));
    if (dot(under, under) < 0.5 || any(isnan(under)))
        under = dir;
    float3 from = p + under * 0.01;
    float tb = terrain_ray(from, under, WATER_SEE);
    float depth = tb >= 0.0 ? tb : WATER_SEE;
    float3 color = deep;
    if (tb >= 0.0)
    {
        float3 q = from + under * tb;
        float3 nq = terrain_normal_at(q);
        uint mq = terrain_material(q, nq);
        uint m = pc.scene[2] + min(mq, max(pc.scene[3], 1) - 1) * MATERIAL_WORDS;
        float3 ground = float3(asfloat(pc.scene[m]), asfloat(pc.scene[m + 1]), asfloat(pc.scene[m + 2]));
        float3 lit = ground * (float3(1.0, 0.95, 0.85) * saturate(dot(nq, SUN)) * sun + float3(0.25, 0.30, 0.40));
        float3 keep = exp(-WATER_ABSORB * depth);
        // Толща воды светится своим цветом там, где дно уже не видно.
        float murk = 1.0 - exp(-0.35 * depth);
        color = lit * keep * (1.0 - murk) + deep * murk;
    }
    // Пена: у берега (мелко) и на перекатах текущей воды (крутой верх).
    float foam = saturate(1.0 - depth / FOAM_SHALLOW);
    if (kind == 2)
        foam = max(foam, saturate((0.985 - n.y) * 25.0));
    foam *= smoothstep(0.25, 0.65, water_foam_noise(p.xz) + 0.35 * foam);
    float3 white = float3(0.92, 0.94, 0.96) * (float3(1.0, 0.95, 0.85) * saturate(dot(n, SUN)) * sun + float3(0.25, 0.30, 0.40));
    color = lerp(color, white, foam);
    // Небо в воде по Френелю (зеркала добавят своё сверху).
    float fresnel = 0.02 + 0.98 * pow(1.0 - saturate(-dot(n, dir)), 5.0);
    return lerp(color, sky(reflect(dir, n)), fresnel * (1.0 - foam));
}

// Цвет точки `p` поверхности: луч шёл по `dir` и прошёл `t` метров (по ним дымка),
// материал `mat` (как в буфере геометрии), нормаль `n`, доли света `shadows` (солнце,
// углы, две лампы). `ax`, `ay`, `px`, `sub` — как у surface_material. `primary` — луч
// глаза: только у него цвет текстуры полигона и отражение из картинки отражений. Лучи
// отражений (raymarch_reflect.slang) красят свою точку без них.
float3 shade_surface(float3 p, float3 dir, float t, float mat, float3 n, float4 shadows,
                     float3 ax, float3 ay, int2 px, int sub, bool primary)
{
    SurfaceMaterial sm = surface_material(p, dir, mat, n, ax, ay, px, sub, primary);
    float3 albedo = sm.albedo;
    bool grid_on = sm.grid_on;
    float glow = sm.glow;
    uint m = sm.at;
    n = sm.normal;
    // Режимы показа (Ур.8): без света — цвет материала; нормали — цветом; только свет —
    // серый материал без блика, отражений и воды.
    uint view = scene_view();
    if (view == SCENE_VIEW_UNLIT)
        return lerp(albedo * (1.0 + glow) + sm.emit, sky(dir), haze_at(t));
    if (view == SCENE_VIEW_NORMALS)
        return n * 0.5 + 0.5;
    if (view == SCENE_VIEW_LIGHT)
    {
        albedo = float3(0.6, 0.6, 0.6);
        glow = 0.0;
    }

    // Солнце с мягкой тенью; свет неба сверху и отражённый от пола снизу, их затеняют углы.
    // У сцены с небом (Кр.2) цвет и сила солнца и свет неба — из записи неба.
    bool with_sky = sky_on();
    float3 sun_dir_here = SUN;
    float3 sun_color = with_sky ? sky_float3(SKY_SUN_LIGHT) : float3(1.0, 0.95, 0.85);
    float sun_light = saturate(dot(n, sun_dir_here)) * shadows.x * sm.sun;
    float3 light = sun_color * sun_light;
    float3 ambient = with_sky ? sky_ambient(n)
                              : float3(0.25, 0.30, 0.40) * (0.5 + 0.5 * n.y) + GROUND * (0.5 - 0.5 * n.y);
    // Пробы (Кр.3): небо, закрытое предметами, и свет, отражённый от освещённого.
    float3 probe_ambient;
    float probe_share;
    if (with_sky && probes_ready() && probe_light(p, n, probe_ambient, probe_share))
        ambient = lerp(ambient, probe_ambient, probe_share);
    light += ambient * (shadows.y * sm.sky);
    // Лампы: у двух первых тени из прохода «тени 3D», остальные светят без теней.
    float3 h = normalize(sun_dir_here - dir);
    // Без неба блик белый, как прежде (эталонные кадры не меняются).
    float3 spec_sun = with_sky ? sun_color : float3(1.0, 1.0, 1.0);
    float3 specular = spec_sun * (pow(saturate(dot(n, h)), 48.0) * shadows.x * sm.sun);
    uint lamps = lamp_count();
    for (uint i = 0; i < lamps; i++)
    {
        Lamp l = read_lamp(i);
        float3 to = l.at - p;
        float distance = length(to);
        float3 ldir = to / max(distance, 1e-4);
        float shadow = i == 0 ? shadows.z : (i == 1 ? shadows.w : 1.0);
        float amount = lamp_falloff(l, distance) * saturate(dot(n, ldir)) * shadow;
        light += l.color * amount;
        specular += (with_sky ? l.color : float3(1.0, 1.0, 1.0)) * (amount * pow(saturate(dot(n, normalize(ldir - dir))), 48.0));
    }
    float3 color = albedo * light;
    if (view == SCENE_VIEW_LIGHT)
        return lerp(color, sky(dir), haze_at(t));
    // Вода земли (10.21): дно сквозь воду, цвет по глубине, пена.
    uint water = primary ? terrain_water(min(uint(mat + 0.5), max(pc.scene[3], 1) - 1), p) : 0;
    if (water != 0)
        color = water_color(p, dir, n, color, shadows.x, water);
    // Блик у форм (не у пола с сеткой).
    if (!grid_on)
        color += 0.25 * specular * sm.spec;
    // Отражение (Л1): цвет того, что видно в зеркальном направлении, уже посчитан
    // проходом «отражения 3D» для луча середины пикселя. Луч края, попавший на блестящее,
    // берёт его, если и середина пикселя попала на блестящее (иначе там пусто).
    uint slot = reflect_slot();
    if (primary && slot != 0)
    {
        float shine = sm.shine;
        if (shine > 0.0)
        {
            float4 mirror = textures[slot - 1].Load(int3(px, 0));
            if (mirror.a > 0.0)
                color = lerp(color, mirror.rgb, reflect_share(shine, n, dir));
        }
    }
    // Свечение: своя яркость, тень и свет на неё не влияют. Ярче 1 — ореол при выводе.
    color += albedo * glow;
    if (view != SCENE_VIEW_LIGHT)
        color += sm.emit;
    // Даль уходит в дымку неба (сетка не рябит у горизонта).
    return lerp(color, sky(dir), haze_at(t));
}

// То же для точки буфера геометрии `g` луча глаза через точку экрана `screen` с готовыми
// долями света `shadows`. `px` и `sub` — пиксель и луч края в нём (−1 — луч середины).
float3 shade_lit(float2 screen, float4 g, float4 shadows, int2 px, int sub)
{
    Ray ray = screen_ray(screen);
    float t = g.x;
    if (t < 0.0)
        return sky_behind(ray.dir);
    // Как меняется луч к соседнему пикселю: лучи через соседние точки экрана. Не ddx:
    // так же считается и в вычислительном шейдере краёв, где производных нет.
    float2 size = float2(round(pc.aspect * pc.height), pc.height);
    Ray rx = screen_ray(screen + float2(2.0 / size.x, 0.0));
    Ray ry = screen_ray(screen - float2(0.0, 2.0 / size.y));
    float3 ax = rx.origin - ray.origin + (rx.dir - ray.dir) * t;
    float3 ay = ry.origin - ray.origin + (ry.dir - ray.dir) * t;
    float3 p = ray.origin + ray.dir * t;
    return sky_finish(shade_surface(p, ray.dir, t, g.y, oct_decode(g.zw), shadows, ax, ay, px, sub, true));
}

// Цвет точки буфера геометрии `g`, полученной лучом через точку экрана `screen`
// пикселя `px` (тени берутся вокруг этого пикселя).
float3 shade_point(float2 screen, float4 g, int2 px)
{
    if (g.x < 0.0)
        return sky_behind(screen_ray(screen).dir);
    return shade_lit(screen, g, upsampled_shadows(px, g.x, oct_decode(g.zw)), px, -1);
}

