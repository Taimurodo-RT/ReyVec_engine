// Общая часть живых фонов интерфейса (Эф.1): настройки эффекта и небольшая библиотека
// приёмов — шум, слоистый шум, цвета. Движок ставит этот файл между общей частью
// интерфейса (`game_ui_common.slang`) и файлом эффекта, поэтому всё отсюда видно в
// `effect(…)` любого эффекта: и с полки движка (`engine-content/fx`), и своего у игры.
// Имена здесь начинаются с `fx_`, чтобы не спорить с именами файла эффекта.

// Настройки из шапки файла (`// @param`, `// @choice`, `// @color`): пиксельный шейдер
// (`game_ui_fx.slang`) кладёт их сюда до вызова `effect`, а строки `#define`, которые
// движок ставит перед файлом, дают им имена из шапки.
static float fx_numbers[6];
static float3 fx_tint;

static const float FX_PI = 3.14159265;
static const float FX_TAU = 6.28318531;

// Случайное число 0…1 из точки: одно и то же для одной точки (без синусов — одинаково
// на всех видеокартах).
float fx_hash12(float2 p)
{
    uint2 q = uint2(int2(floor(p))) * uint2(1597334673u, 3812015801u);
    uint n = (q.x ^ q.y) * 1597334673u;
    return float(n) * (1.0 / 4294967295.0);
}

float fx_hash11(float x)
{
    return fx_hash12(float2(x, 17.0));
}

float2 fx_hash22(float2 p)
{
    return float2(fx_hash12(p), fx_hash12(p + float2(31.7, 113.3)));
}

// Плавный шум 0…1: случайные числа в узлах сетки, между ними — гладкий переход.
float fx_noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    float a = fx_hash12(i);
    float b = fx_hash12(i + float2(1.0, 0.0));
    float c = fx_hash12(i + float2(0.0, 1.0));
    float d = fx_hash12(i + float2(1.0, 1.0));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

// Слоистый шум 0…1: `octaves` слоёв, каждый вдвое мельче и вдвое слабее прежнего.
// Слои повёрнуты друг к другу, чтобы не было видно сетки.
float fx_fbm(float2 p, int octaves)
{
    float sum = 0.0;
    float amp = 0.5;
    float norm = 0.0;
    for (int i = 0; i < octaves; i++)
    {
        sum += amp * fx_noise(p);
        norm += amp;
        p = float2(1.6 * p.x - 1.2 * p.y, 1.2 * p.x + 1.6 * p.y) + float2(17.1, 9.2);
        amp *= 0.5;
    }
    return sum / norm;
}

// Клетки Вороного: расстояние до ближайшей случайной точки (x) и до второй (y).
float2 fx_cells(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float d1 = 8.0;
    float d2 = 8.0;
    for (int y = -1; y <= 1; y++)
    {
        for (int x = -1; x <= 1; x++)
        {
            float2 g = float2(float(x), float(y));
            float2 o = fx_hash22(i + g);
            float d = length(g + o - f);
            if (d < d1)
            {
                d2 = d1;
                d1 = d;
            }
            else if (d < d2)
            {
                d2 = d;
            }
        }
    }
    return float2(d1, d2);
}

// Тон, насыщенность, яркость (всё 0…1) в цвет. Ответ — в sRGB-долях: перевести в
// линейный — `fx_linear`.
float3 fx_hsv(float h, float s, float v)
{
    float3 k = saturate(abs(frac(h + float3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0);
    return v * lerp(float3(1.0, 1.0, 1.0), k, s);
}

// sRGB-доли в линейный цвет (движок считает свет в линейном).
float3 fx_linear(float3 c)
{
    return pow(max(c, 0.0), 2.2);
}

// Линейный цвет в тон, насыщенность, яркость (для цветовых схем от одного цвета).
float3 fx_to_hsv(float3 lin)
{
    float3 c = pow(max(lin, 0.0), 1.0 / 2.2);
    float4 k = float4(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    float4 p = c.g < c.b ? float4(c.bg, k.wz) : float4(c.gb, k.xy);
    float4 q = c.r < p.x ? float4(p.xyw, c.r) : float4(c.r, p.yzx);
    float d = q.x - min(q.w, q.y);
    float e = 1.0e-10;
    return float3(abs(q.z + (q.w - q.y) / (6.0 * d + e)), d / (q.x + e), q.x);
}

// Поворот точки на угол `a` (радианы).
float2 fx_rotate(float2 p, float a)
{
    float c = cos(a);
    float s = sin(a);
    return float2(c * p.x - s * p.y, s * p.x + c * p.y);
}
