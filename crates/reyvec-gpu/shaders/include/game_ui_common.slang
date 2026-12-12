// Общее для шейдеров интерфейса игры (`game_ui.slang` и живых фонов `shader("…")`, И.6г):
// прямоугольник в буфере, push-константы, вершинный шейдер и расстояние до скруглённого
// прямоугольника. Движок вставляет этот файл и в программы живых фонов, которые собирает
// на лету (`game_ui_fx.rs`), поэтому `Quad`, `Push` и `VertexOut` везде одинаковы.

struct Quad
{
    float4 rect;   // пиксели окна: левый, верхний, правый, нижний
    float4 color;  // линейный, прозрачность не умножена
    float4 extra;  // блок: цвет обводки; буква: прямоугольник в долях атласа;
                   // картинка: её часть в долях
    float4 params; // x: скругление, y: обводка (блок) или размытие (тень), пиксели;
                   // z: 0 — блок, 1 — буква, 2 — тень или свечение, 3 — картинка,
                   // 4 — живой фон (своя программа, И.6г);
                   // w: угол градиента или номер текстуры картинки (биты uint);
                   // буква со своим эффектом (ТК.7б): номер буквы в тексте
    float4 grad;   // блок: цвет на другом конце градиента (без градиента — как color);
                   // буква: x — наклон (сдвиг вправо на пиксель высоты), y — строка (y окна)
    float4 clip;   // что видно (прокрутка, И.8б): пиксели окна, как rect
    float4 turn;   // поворот (И.11ж, `.rotate`): cos, sin, сдвиг x, y; без поворота 1, 0, 0, 0
};

struct Push
{
    Quad* quads;
    float2 screen;     // размер окна в пикселях
    uint atlas;        // номер атласа букв в общем списке текстур
    float range;       // охват расстояний атласа в его пикселях (RANGE в reyvec-text)
    float2 atlas_size; // в пикселях
    float time;        // секунды с запуска: для живых фонов
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

[[vk::binding(0, 0)]] Texture2D textures[];
[[vk::binding(1, 0)]] SamplerState samplers[2];

struct VertexOut
{
    float4 position : SV_Position;
    float2 local : LOCAL;   // блок: пиксель от середины прямоугольника; буква: место в атласе
    nointerpolation float4 color : COLOR;
    nointerpolation float4 extra : EXTRA;
    nointerpolation float4 params : PARAMS; // x, y как у Quad; z — вид; w — не нужно
    nointerpolation float2 half_size : HALF;
    nointerpolation float4 grad : GRAD;
    float2 uv : UV;         // картинка: место в ней; живой фон: 0…1 по блоку
};

static const float2 CORNERS[6] = {
    float2(0.0, 0.0), float2(1.0, 0.0), float2(1.0, 1.0),
    float2(0.0, 0.0), float2(1.0, 1.0), float2(0.0, 1.0)
};

[shader("vertex")]
VertexOut vs_main(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    Quad q = pc.quads[instance];
    float2 c = CORNERS[vertex % 6];
    bool glyph = q.params.z > 0.5 && q.params.z < 1.5;
    bool shadow = q.params.z > 1.5 && q.params.z < 2.5;
    bool picture = q.params.z > 2.5;
    float2 lo = q.rect.xy;
    float2 hi = q.rect.zw;
    float2 center = 0.5 * (lo + hi);
    float2 half_size = 0.5 * (hi - lo);
    // Блок растёт на пиксель с каждой стороны: там его сглаженный край. Тень — на своё
    // размытие.
    // Картинка не растёт: её место в долях — ровно по прямоугольнику.
    float grow = (glyph || picture) ? 0.0 : (shadow ? q.params.y + 1.0 : 1.0);
    float2 from = lo - grow;
    float2 to = hi + grow;
    // Прокрутка (И.8б): углы прижаты к видимой части, а место в картинке, букве и
    // расстояние до края считаются от прижатого угла — обрезано ровно, без сжатия.
    float2 p = clamp(lerp(from, to, c), q.clip.xy, max(q.clip.zw, q.clip.xy));
    c = (p - from) / max(to - from, float2(1e-6, 1e-6));
    // Наклонные буквы `{i}` (ТК.3): верх сдвинут вправо, строка на месте. Место в
    // атласе остаётся по прямому углу — буква наклоняется целиком.
    if (glyph)
    {
        p.x += q.grad.x * (q.grad.y - p.y);
    }

    // Поворот — уже после обрезки: прямоугольник, его край и прокрутка считаются как без
    // поворота, на окно встаёт повёрнутый.
    float2 w = float2(q.turn.x * p.x - q.turn.y * p.y, q.turn.y * p.x + q.turn.x * p.y)
        + q.turn.zw;

    VertexOut o;
    o.position = float4(w / pc.screen * 2.0 - 1.0, 0.0, 1.0);
    o.local = glyph ? lerp(q.extra.xy, q.extra.zw, c) : p - center;
    o.color = q.color;
    o.extra = q.extra;
    o.params = q.params;
    o.half_size = half_size;
    o.grad = q.grad;
    o.uv = lerp(q.extra.xy, q.extra.zw, c);
    return o;
}

// Расстояние до скруглённого прямоугольника с половинами `b` и скруглением `r`
// (меньше нуля — внутри).
float rounded_box(float2 p, float2 b, float r)
{
    r = min(r, min(b.x, b.y));
    float2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}


float median(float a, float b, float c)
{
    return max(min(a, b), min(max(a, b), c));
}

// Покрытие буквы атласа MSDF в точке `local` (доли атласа), как в vector_text.slang.
// `params.x` — толще на столько пикселей атласа, `params.y` — размытие (ТК.2: обводка,
// тень, свечение, как reyvec_text::cover). Общее для `game_ui.slang` и своих эффектов
// букв (ТК.7б, `include/game_ui_letter.slang`).
float glyph_cover(float2 local, float4 params)
{
    float4 s = textures[pc.atlas].Sample(samplers[0], local);
    float2 unit = pc.range / pc.atlas_size;
    float2 screen_px = 1.0 / max(fwidth(local), float2(1e-9, 1e-9));
    float px_range = max(0.5 * dot(unit, screen_px), 1.0);
    if (params.x <= 0.0 && params.y <= 0.0)
    {
        float sd = min(median(s.r, s.g, s.b), s.a + 1.0 / pc.range);
        return saturate(px_range * (sd - 0.5) + 0.5);
    }
    float d = s.a - 0.5 + params.x / pc.range;
    float half_w = max(params.y / pc.range, 0.5 / px_range);
    float t = saturate(d / (2.0 * half_w) + 0.5);
    return params.y > 0.0 ? t * t * (3.0 - 2.0 * t) : t;
}
