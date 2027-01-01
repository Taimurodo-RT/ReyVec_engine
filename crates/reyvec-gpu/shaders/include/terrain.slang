// Земля картой высот (10.13–10.14): луч по карте высот с пирамидой максимумов (Tevs,
// Ihrke, Seidel, «Maximum Mipmaps», 2008) и доля света, которую земля оставляет точке.
// То же самое на процессоре — crates/reyvec-terrain/src/rays.rs (TerrainRays): этот файл
// — его перевод строка в строку, тесты сверяют там.
//
// Раздел земли в конце буфера сцены, слово 15 заголовка — где он (0 — земли нет).
// Заголовок раздела, 32 слова: точек по x и z, угол x и z, шаг, уровней пирамиды, правил,
// где маска (0 — нет), где высоты, где уровни 1..15 (15 слов), низ и верх земли, число
// вырезов и где они. Дальше правила по 8 слов (выше, ниже, наименьший и наибольший y
// нормали, номер материала), высоты точек, уровни пирамиды, маска кисти (байт на точку),
// вырезы по 8 слов (вид: 0 шар, 1 труба, 2 коробка; точка a, точка b, радиус).
//
// Вырезы (10.18): пустоты под картой высот — пещеры, туннели, навесы. Точка карты
// высот в вырезе — луч идёт по пустоте до стенки (шаг — расстояние до неё): стенка под
// картой высот — попадание, над ней — луч на воздухе ищет землю дальше.
//
// Текущая вода (10.20): слово 29 — где её карта высот (0 — нет): раздел того же вида,
// что у земли (верх воды в мокрых точках, глубоко под землёй в сухих), луч по нему тот
// же (`g_terrain_part`).
//
// Нетронутые высоты (Мт.5): слово 30 — где копия высот до лепки (0 — нет), по ней почвы
// выбирают слой (terrain_untouched_height в solid_material.slang).
//
// Земля треугольниками (Тр.3б): слово 31 не 0 — землю рисуют куски сетки (проход
// «полигоны 3D»), луч глаза саму землю пропускает (вода остаётся). Тени, почвы и вода
// берут землю по-прежнему. На процессоре этого слова нет: это выбор графики.
//
// Вода с волнами (10.19): слово 28 — где раздел воды (0 — нет): уровень, материал,
// наибольшее отклонение от уровня, 5 пустых, 8 волн по 8 слов (направление x и z,
// волновое число, частота, высота, острота, сдвиг фазы, длина). Сумма волн Герстнера,
// эталон — crates/reyvec-terrain/src/sea.rs (Sea). Луч глаза видит то, что раньше:
// землю или воду.
//
// Земля стыкуется с формами по глубине так же, как плоскости (7.6и): луч глаза находит
// её точку формулой, шагает по формам не дальше неё, и если раньше ни во что не попал —
// пиксель её (march.slang). Тени: доля света земли умножается на долю света форм
// (shadow3d.slang, shadow_part).

static const uint TERRAIN_W = 0;
static const uint TERRAIN_H = 1;
static const uint TERRAIN_OX = 2;
static const uint TERRAIN_OZ = 3;
static const uint TERRAIN_STEP = 4;
static const uint TERRAIN_LEVELS = 5;
static const uint TERRAIN_RULES = 6;
static const uint TERRAIN_MASK = 7;
static const uint TERRAIN_HEIGHTS = 8;
static const uint TERRAIN_LEVEL_AT = 9;
static const uint TERRAIN_YMIN = 24;
static const uint TERRAIN_YMAX = 25;
static const uint TERRAIN_CUTS = 26;
static const uint TERRAIN_CUT_AT = 27;
static const uint TERRAIN_SEA = 28;
static const uint TERRAIN_FLOW = 29;
static const uint TERRAIN_UNTOUCHED = 30; // Мт.5: копия нетронутых высот, 0 — нет
static const uint TERRAIN_NO_EYE = 31; // Тр.3б: землю рисуют треугольники
static const uint TERRAIN_CUT_WORDS = 8;
static const uint TERRAIN_CUT_ROUNDS = 8; // как rays::CUT_ROUNDS
static const uint TERRAIN_CUT_STEPS = 64; // как rays::CUT_STEPS
static const float TERRAIN_CUT_EPS = 1e-3; // как rays::CUT_EPS
static const uint TERRAIN_HEADER = 32;
static const uint TERRAIN_RULE_WORDS = 8;
static const uint TERRAIN_MAX_STEPS = 384; // как rays::MAX_STEPS
static const uint TERRAIN_PENUMBRA = 24; // как rays::PENUMBRA_SAMPLES
// Как далеко земля заслоняет солнце, м.
static const float TERRAIN_SUN_FAR = 2000.0;

bool terrain_on()
{
    return pc.scene[15] != 0;
}

// Какую карту высот читают функции ниже: 0 — землю, иначе — карту текущей воды
// (10.20), которая лежит в разделе земли с этого места. Её проходит тот же луч.
static uint g_terrain_part = 0;

uint terrain_word(uint k)
{
    return pc.scene[pc.scene[15] + g_terrain_part + k];
}

float terrain_float(uint k)
{
    return asfloat(terrain_word(k));
}

float terrain_point(int i, int j)
{
    int w = int(terrain_word(TERRAIN_W));
    int h = int(terrain_word(TERRAIN_H));
    i = clamp(i, 0, w - 1);
    j = clamp(j, 0, h - 1);
    return terrain_float(terrain_word(TERRAIN_HEIGHTS) + uint(j * w + i));
}

// Высота над (x, z) по треугольникам ячейки: диагональ (i, j)–(i+1, j+1).
float terrain_height(float x, float z)
{
    float s = terrain_float(TERRAIN_STEP);
    float fx = (x - terrain_float(TERRAIN_OX)) / s;
    float fz = (z - terrain_float(TERRAIN_OZ)) / s;
    float fi = floor(fx);
    float fj = floor(fz);
    float tx = fx - fi;
    float tz = fz - fj;
    int i = int(fi);
    int j = int(fj);
    float a = terrain_point(i, j);
    float b = terrain_point(i + 1, j);
    float c = terrain_point(i, j + 1);
    float d = terrain_point(i + 1, j + 1);
    if (tx >= tz)
        return a + (b - a) * tx + (d - b) * tz;
    return a + (c - a) * tz + (d - c) * tx;
}

float3 terrain_normal(float x, float z)
{
    float s = terrain_float(TERRAIN_STEP);
    float dx = terrain_height(x + s, z) - terrain_height(x - s, z);
    float dz = terrain_height(x, z + s) - terrain_height(x, z - s);
    return normalize(float3(-dx, 2.0 * s, -dz));
}

// Номер материала сцены в точке `p` с нормалью `n`: маска кисти, иначе первое правило по
// высоте точки и наклону, иначе последнее.
uint terrain_material(float3 p, float3 n)
{
    float x = p.x;
    float z = p.z;
    uint count = terrain_word(TERRAIN_RULES);
    if (count == 0)
        return 0;
    uint mask = terrain_word(TERRAIN_MASK);
    if (mask != 0)
    {
        float s = terrain_float(TERRAIN_STEP);
        int w = int(terrain_word(TERRAIN_W));
        int h = int(terrain_word(TERRAIN_H));
        int i = int(round((x - terrain_float(TERRAIN_OX)) / s));
        int j = int(round((z - terrain_float(TERRAIN_OZ)) / s));
        if (i >= 0 && j >= 0 && i < w && j < h)
        {
            uint k = uint(j * w + i);
            uint m = (terrain_word(mask + k / 4) >> (8 * (k % 4))) & 0xffu;
            if (m > 0 && m <= count)
                return terrain_word(TERRAIN_HEADER + (m - 1) * TERRAIN_RULE_WORDS + 4);
        }
    }
    float y = p.y;
    for (uint k = 0; k < count; k++)
    {
        uint r = TERRAIN_HEADER + k * TERRAIN_RULE_WORDS;
        if (y >= terrain_float(r) && y < terrain_float(r + 1) && n.y >= terrain_float(r + 2)
            && n.y <= terrain_float(r + 3))
            return terrain_word(r + 4);
    }
    return terrain_word(TERRAIN_HEADER + (count - 1) * TERRAIN_RULE_WORDS + 4);
}

// Наибольшая высота квадрата (a, b) уровня `level` (0 — ячейка, по её углам).
float terrain_level_max(uint level, int a, int b)
{
    if (level == 0)
    {
        float m = max(terrain_point(a, b), terrain_point(a + 1, b));
        return max(m, max(terrain_point(a, b + 1), terrain_point(a + 1, b + 1)));
    }
    int w = int(terrain_word(TERRAIN_W));
    int cw = ((w - 1) + (1 << level) - 1) >> level;
    return terrain_float(terrain_word(TERRAIN_LEVEL_AT + level - 1) + uint(b * cw + a));
}

float terrain_inv(float d)
{
    return abs(d) < 1e-12 ? (d < 0.0 ? -1e12 : 1e12) : 1.0 / d;
}

// Расстояние до ближней стенки вырезов (внутри — меньше нуля; вырезов нет — очень много).
float terrain_cut_distance(float3 p)
{
    uint count = terrain_word(TERRAIN_CUTS);
    uint at = terrain_word(TERRAIN_CUT_AT);
    float d = 1e30;
    for (uint k = 0; k < count; k++)
    {
        uint w = at + k * TERRAIN_CUT_WORDS;
        uint kind = terrain_word(w);
        float3 a = float3(terrain_float(w + 1), terrain_float(w + 2), terrain_float(w + 3));
        float3 b = float3(terrain_float(w + 4), terrain_float(w + 5), terrain_float(w + 6));
        float r = terrain_float(w + 7);
        float c;
        if (kind == 0)
            c = length(p - a) - r;
        else if (kind == 1)
        {
            float3 pa = p - a;
            float3 ba = b - a;
            float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-12), 0.0, 1.0);
            c = length(pa - ba * h) - r;
        }
        else
        {
            float rr = clamp(r, 0.0, min(b.x, min(b.y, b.z)));
            float3 q = abs(p - a) - (b - rr);
            c = length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - rr;
        }
        d = min(d, c);
    }
    return d;
}

// Первая встреча луча только с картой высот (без вырезов); −1 — не встретил.
float terrain_field_ray(float3 from, float3 dir, float limit)
{
    float s = terrain_float(TERRAIN_STEP);
    int w = int(terrain_word(TERRAIN_W));
    int h = int(terrain_word(TERRAIN_H));
    float3 lo = float3(terrain_float(TERRAIN_OX), terrain_float(TERRAIN_YMIN) - 0.01, terrain_float(TERRAIN_OZ));
    float3 hi = float3(lo.x + float(w - 1) * s, terrain_float(TERRAIN_YMAX) + 0.01, lo.z + float(h - 1) * s);
    float3 inv = float3(terrain_inv(dir.x), terrain_inv(dir.y), terrain_inv(dir.z));
    float3 ta = (lo - from) * inv;
    float3 tb = (hi - from) * inv;
    float3 tmin = min(ta, tb);
    float3 tmax = max(ta, tb);
    float t0 = max(0.0, max(tmin.x, max(tmin.y, tmin.z)));
    float t1 = min(limit, min(tmax.x, min(tmax.y, tmax.z)));
    if (t0 > t1)
        return -1.0;
    uint top = terrain_word(TERRAIN_LEVELS);
    int cells_w = w - 1;
    int cells_h = h - 1;
    uint level = top;
    float t = t0;
    for (uint step = 0; step < TERRAIN_MAX_STEPS; step++)
    {
        float size = float(1 << level);
        float px = from.x + dir.x * t;
        float pz = from.z + dir.z * t;
        int cw = (cells_w + (1 << level) - 1) >> level;
        int ch = (cells_h + (1 << level) - 1) >> level;
        int a = clamp(int(floor((px - lo.x) / s / size)), 0, cw - 1);
        int b = clamp(int(floor((pz - lo.z) / s / size)), 0, ch - 1);
        float x0 = lo.x + float(a) * size * s;
        float z0 = lo.z + float(b) * size * s;
        float ex = dir.x > 0.0 ? (x0 + size * s - from.x) * inv.x : (dir.x < 0.0 ? (x0 - from.x) * inv.x : 1e30);
        float ez = dir.z > 0.0 ? (z0 + size * s - from.z) * inv.z : (dir.z < 0.0 ? (z0 - from.z) * inv.z : 1e30);
        float exit = max(min(min(ex, ez), t1), t);
        float top_here = terrain_level_max(level, a, b);
        if (min(from.y + dir.y * t, from.y + dir.y * exit) > top_here)
        {
            // Квадрат целиком под лучом: дальше, уровнем выше.
            if (exit >= t1)
                return -1.0;
            t = exit + 1e-4 * max(t, 1.0);
            level = min(level + 1, top);
            continue;
        }
        if (level > 0)
        {
            level -= 1;
            continue;
        }
        // Ячейка: высота луча над землёй линейна на отрезках до и после диагонали.
        float ua = (from.x + dir.x * t - x0) - (from.z + dir.z * t - z0);
        float ub = (from.x + dir.x * exit - x0) - (from.z + dir.z * exit - z0);
        float cuts[3] = { t, exit, exit };
        if ((ua > 0.0) != (ub > 0.0) && abs(ua - ub) > 1e-12)
            cuts[1] = t + (exit - t) * ua / (ua - ub);
        float3 p0 = from + dir * cuts[0];
        float fa = p0.y - terrain_height(p0.x, p0.z);
        if (fa <= 0.0)
            return cuts[0];
        for (uint k = 1; k < 3; k++)
        {
            float3 p = from + dir * cuts[k];
            float fb = p.y - terrain_height(p.x, p.z);
            if (fb <= 0.0)
                return cuts[k - 1] + (cuts[k] - cuts[k - 1]) * fa / (fa - fb);
            fa = fb;
        }
        if (exit >= t1)
            return -1.0;
        t = exit + 1e-4 * max(t, 1.0);
        level = min(1u, top);
    }
    return -1.0;
}

// Первая встреча луча (`dir` единичный) с землёй не дальше `limit`; −1 — не встретил.
float terrain_ray(float3 from, float3 dir, float limit)
{
    if (terrain_word(TERRAIN_CUTS) == 0)
        return terrain_field_ray(from, dir, limit);
    float t = 0.0;
    for (uint turn = 0; turn < TERRAIN_CUT_ROUNDS; turn++)
    {
        float h = terrain_field_ray(from + dir * t, dir, limit - t);
        if (h < 0.0)
            return -1.0;
        t += h;
        float d = terrain_cut_distance(from + dir * t);
        if (d >= 0.0)
            return t;
        // В пустоте выреза: до стенки.
        for (uint k = 0; k < TERRAIN_CUT_STEPS && d < -TERRAIN_CUT_EPS; k++)
        {
            t += -d;
            if (t > limit)
                return -1.0;
            d = terrain_cut_distance(from + dir * t);
        }
        float3 p = from + dir * t;
        if (p.y <= terrain_height(p.x, p.z))
            return t;
        t += 2.0 * TERRAIN_CUT_EPS;
    }
    return -1.0;
}

// Нормаль земли в точке на ней: у стенки выреза — от стенки в пустоту, иначе по карте.
float3 terrain_normal_at(float3 p)
{
    if (terrain_word(TERRAIN_CUTS) != 0 && abs(terrain_cut_distance(p)) < 0.01
        && p.y < terrain_height(p.x, p.z) - 0.01)
    {
        float e = 0.01;
        float3 g = float3(
            terrain_cut_distance(p - float3(e, 0.0, 0.0)) - terrain_cut_distance(p + float3(e, 0.0, 0.0)),
            terrain_cut_distance(p - float3(0.0, e, 0.0)) - terrain_cut_distance(p + float3(0.0, e, 0.0)),
            terrain_cut_distance(p - float3(0.0, 0.0, e)) - terrain_cut_distance(p + float3(0.0, 0.0, e)));
        if (dot(g, g) > 0.0)
            return normalize(g);
    }
    return terrain_normal(p.x, p.z);
}

// Точка земли для луча глаза: x — расстояние (−1 — мимо), y — материал; нормаль в `n`.
static const uint SEA_WAVES = 8; // как sea::WAVES
static const uint SEA_WAVE_WORDS = 8;
static const uint SEA_MARCH = 24; // как sea::SEA_MARCH
static const uint SEA_REFINE = 10; // как sea::SEA_REFINE
static const uint SEA_INVERT = 2; // как sea::SEA_INVERT
static const float SEA_BLUR = 1.0e-3; // как sea::BLUR_PER_METER

float sea_float(uint k)
{
    return terrain_float(terrain_word(TERRAIN_SEA) + k);
}

// Насколько видна волна `w` при размытии `blur` м: 1 — длиной от 8 размытий, 0 — до 4.
float sea_fade(uint w, float blur)
{
    if (blur <= 0.0)
        return 1.0;
    float wave_length = sea_float(8 + w * SEA_WAVE_WORDS + 7);
    return clamp(wave_length / (4.0 * blur) - 1.0, 0.0, 1.0);
}

float sea_phase(uint w, float2 q, float time)
{
    uint b = 8 + w * SEA_WAVE_WORDS;
    float2 d = float2(sea_float(b), sea_float(b + 1));
    return sea_float(b + 2) * dot(d, q) - sea_float(b + 3) * time + sea_float(b + 6);
}

// Точка спокойной воды, которую волны сдвинули в xz.
float2 sea_source(float2 xz, float time, float blur)
{
    float2 q = xz;
    for (uint r = 0; r < SEA_INVERT; r++)
    {
        float2 shift = float2(0.0, 0.0);
        for (uint w = 0; w < SEA_WAVES; w++)
        {
            uint b = 8 + w * SEA_WAVE_WORDS;
            float c = sea_fade(w, blur) * sea_float(b + 5) * sea_float(b + 4) * cos(sea_phase(w, q, time));
            shift += c * float2(sea_float(b), sea_float(b + 1));
        }
        q = xz - shift;
    }
    return q;
}

float sea_height(float2 xz, float time, float blur)
{
    float2 q = sea_source(xz, time, blur);
    float y = sea_float(0);
    for (uint w = 0; w < SEA_WAVES; w++)
        y += sea_fade(w, blur) * sea_float(8 + w * SEA_WAVE_WORDS + 4) * sin(sea_phase(w, q, time));
    return y;
}

float3 sea_normal(float2 xz, float time, float blur)
{
    float2 q = sea_source(xz, time, blur);
    float3 n = float3(0.0, 1.0, 0.0);
    for (uint w = 0; w < SEA_WAVES; w++)
    {
        uint b = 8 + w * SEA_WAVE_WORDS;
        float th = sea_phase(w, q, time);
        float ka = sea_fade(w, blur) * sea_float(b + 2) * sea_float(b + 4);
        n.x -= sea_float(b) * ka * cos(th);
        n.z -= sea_float(b + 1) * ka * cos(th);
        n.y -= sea_float(b + 5) * ka * sin(th);
    }
    return normalize(n);
}

// Насколько точка луча на расстоянии t над водой (меньше 0 — под водой).
float sea_above(float3 from, float3 dir, float t, float time)
{
    float3 p = from + dir * t;
    return p.y - sea_height(p.xz, time, SEA_BLUR * t);
}

// Луч до воды (как Sea::ray): −1 — мимо или глаз под водой.
float sea_ray(float3 from, float3 dir, float limit, float time)
{
    float reach = sea_float(2);
    float top = sea_float(0) + reach;
    float bottom = sea_float(0) - reach;
    float t0;
    float t1;
    if (abs(dir.y) < 1e-6)
    {
        if (from.y > top || from.y < bottom)
            return -1.0;
        t0 = 0.0;
        t1 = limit;
    }
    else
    {
        float a = (top - from.y) / dir.y;
        float b = (bottom - from.y) / dir.y;
        t0 = max(min(a, b), 0.0);
        t1 = min(max(a, b), limit);
    }
    if (t0 >= t1)
        return -1.0;
    if (sea_above(from, dir, t0, time) < 0.0)
        return -1.0;
    float lo = t0;
    float hi = -1.0;
    for (uint i = 1; i <= SEA_MARCH; i++)
    {
        float f = float(i) / float(SEA_MARCH);
        float t = t0 + (t1 - t0) * f * f;
        if (sea_above(from, dir, t, time) < 0.0)
        {
            hi = t;
            break;
        }
        lo = t;
    }
    if (hi < 0.0)
        return -1.0;
    for (uint r = 0; r < SEA_REFINE; r++)
    {
        float mid = 0.5 * (lo + hi);
        if (sea_above(from, dir, mid, time) < 0.0)
            hi = mid;
        else
            lo = mid;
    }
    return 0.5 * (lo + hi);
}

// Попадание луча в землю, текущую воду или воду с волнами, что раньше (как
// TerrainRays::hit_with_water):
// x — расстояние (−1 — мимо), y — материал; нормаль в `n`.
float2 terrain_hit(float3 from, float3 dir, float limit, out float3 n)
{
    n = float3(0.0, 1.0, 0.0);
    if (!terrain_on())
        return float2(-1.0, 0.0);
    // Землю рисуют треугольники (Тр.3б): её точка уже в глубине полигонов.
    float t = terrain_word(TERRAIN_NO_EYE) != 0 ? -1.0 : terrain_ray(from, dir, limit);
    float2 result = float2(-1.0, 0.0);
    if (t >= 0.0)
    {
        float3 p = from + dir * t;
        n = terrain_normal_at(p);
        result = float2(t, float(terrain_material(p, n)));
    }
    uint flow = terrain_word(TERRAIN_FLOW);
    if (flow != 0)
    {
        g_terrain_part = flow;
        float tf = terrain_field_ray(from, dir, t >= 0.0 ? t : limit);
        if (tf >= 0.0)
        {
            float3 p = from + dir * tf;
            n = terrain_normal(p.x, p.z);
            result = float2(tf, float(terrain_material(p, n)));
            t = tf;
        }
        g_terrain_part = 0;
    }
    if (terrain_word(TERRAIN_SEA) != 0)
    {
        float ts = sea_ray(from, dir, t >= 0.0 ? t : limit, pc.time);
        if (ts >= 0.0)
        {
            float3 p = from + dir * ts;
            n = sea_normal(p.xz, pc.time, SEA_BLUR * ts);
            result = float2(ts, float(terrain_word(terrain_word(TERRAIN_SEA) + 1)));
        }
    }
    return result;
}

// Вода ли точка `p` материала `mat` (10.21): 2 — текущая вода (точка на её верхе),
// 1 — вода с волнами, 0 — не вода.
uint terrain_water(uint mat, float3 p)
{
    if (!terrain_on())
        return 0;
    uint flow = terrain_word(TERRAIN_FLOW);
    if (flow != 0 && terrain_word(flow + TERRAIN_HEADER + 4) == mat)
    {
        g_terrain_part = flow;
        float top = terrain_height(p.x, p.z);
        g_terrain_part = 0;
        if (abs(p.y - top) < 0.05)
            return 2;
    }
    uint sea = terrain_word(TERRAIN_SEA);
    if (sea != 0 && terrain_word(sea + 1) == mat)
        return 1;
    return 0;
}

// Доля света по направлению `dir` от точки `from`: 1 — земля не заслоняет, 0 —
// заслоняет; полутень — по самому низкому месту луча над землёй (`k` — жёсткость).
float terrain_light(float3 from, float3 dir, float far, float k)
{
    if (!terrain_on())
        return 1.0;
    if (terrain_ray(from, dir, far) >= 0.0)
        return 0.0;
    float s = terrain_float(TERRAIN_STEP);
    int w = int(terrain_word(TERRAIN_W));
    int h = int(terrain_word(TERRAIN_H));
    float ox = terrain_float(TERRAIN_OX);
    float oz = terrain_float(TERRAIN_OZ);
    float x1 = ox + float(w - 1) * s;
    float z1 = oz + float(h - 1) * s;
    float ymax = terrain_float(TERRAIN_YMAX);
    float near = 2.0 * s;
    float light = 1.0;
    for (uint i = 0; i < TERRAIN_PENUMBRA; i++)
    {
        float f = (float(i) + 1.0) / float(TERRAIN_PENUMBRA);
        float t = near * pow(max(far / near, 1.0), f);
        float3 p = from + dir * t;
        if (p.y > ymax)
            break;
        if (p.x < ox || p.z < oz || p.x > x1 || p.z > z1)
            continue;
        // Высота над землёй; в вырезе — не меньше, чем до его стенки.
        float clear = max(p.y - terrain_height(p.x, p.z), -terrain_cut_distance(p));
        light = min(light, k * clear / t);
    }
    light = saturate(light);
    return light * light * (3.0 - 2.0 * light);
}
