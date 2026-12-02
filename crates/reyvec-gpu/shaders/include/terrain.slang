// Земля картой высот (10.13–10.14): луч по карте высот с пирамидой максимумов (Tevs,
// Ihrke, Seidel, «Maximum Mipmaps», 2008) и доля света, которую земля оставляет точке.
// То же самое на процессоре — crates/reyvec-terrain/src/rays.rs (TerrainRays): этот файл
// — его перевод строка в строку, тесты сверяют там.
//
// Раздел земли в конце буфера сцены, слово 15 заголовка — где он (0 — земли нет).
// Заголовок раздела, 32 слова: точек по x и z, угол x и z, шаг, уровней пирамиды, правил,
// где маска (0 — нет), где высоты, где уровни 1..15 (15 слов), низ и верх земли. Дальше
// правила по 8 слов (выше, ниже, наименьший и наибольший y нормали, номер материала),
// высоты точек, уровни пирамиды, маска кисти (байт на точку).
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

uint terrain_word(uint k)
{
    return pc.scene[pc.scene[15] + k];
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

// Номер материала сцены над (x, z) с нормалью `n`: маска кисти, иначе первое правило по
// высоте и наклону, иначе последнее.
uint terrain_material(float x, float z, float3 n)
{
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
    float y = terrain_height(x, z);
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

// Первая встреча луча (`dir` единичный) с землёй не дальше `limit`; −1 — не встретил.
float terrain_ray(float3 from, float3 dir, float limit)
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

// Точка земли для луча глаза: x — расстояние (−1 — мимо), y — материал; нормаль в `n`.
float2 terrain_hit(float3 from, float3 dir, float limit, out float3 n)
{
    n = float3(0.0, 1.0, 0.0);
    if (!terrain_on())
        return float2(-1.0, 0.0);
    float t = terrain_ray(from, dir, limit);
    if (t < 0.0)
        return float2(-1.0, 0.0);
    float3 p = from + dir * t;
    n = terrain_normal(p.x, p.z);
    return float2(t, float(terrain_material(p.x, p.z, n)));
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
        light = min(light, k * (p.y - terrain_height(p.x, p.z)) / t);
    }
    light = saturate(light);
    return light * light * (3.0 - 2.0 * light);
}
