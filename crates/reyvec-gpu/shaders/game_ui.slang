// Интерфейс игры (reyvec-ui, решение 0022): прямоугольники экрана и буквы одной командой.
//
// Процессор кладёт в буфер список прямоугольников в пикселях окна (`UiQuad` в reyvec-ui),
// шесть вершин на каждый. Скругления, обводку и край без ступенек считает этот шейдер по
// расстоянию до скруглённого прямоугольника, поэтому их не нужно резать на треугольники и
// они ровные в любом размере. Буквы — из атласа MSDF, как в `vector_text.slang`.
// Градиент фона, мягкие тени и свечение (И.6а) — тоже по этому расстоянию.
// Картинки (И.6б) — из общего списка текстур, номер в `params.w`; рамку из девяти частей
// процессор уже нарезал на девять прямоугольников. Общая часть — `include/game_ui_common.slang`.
//
// Цвет выходит с умноженной прозрачностью (смешивание Premultiplied).

#include "include/game_ui_common.slang"

float median(float a, float b, float c)
{
    return max(min(a, b), min(max(a, b), c));
}

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    if (input.params.z > 3.5)
    {
        // Живой фон рисует своя программа (И.6г); если её нет (не собралась) — пусто.
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    if (input.params.z > 2.5)
    {
        // Картинка: цвета sRGB текстура отдаёт линейными; края скругления сглажены.
        uint tex = asuint(input.params.w);
        // params.y = 1 — без сглаживания (пиксельная графика): сэмплер 1.
        float4 s;
        if (input.params.y > 0.5)
        {
            s = textures[NonUniformResourceIndex(tex)].Sample(samplers[1], input.uv);
        }
        else
        {
            s = textures[NonUniformResourceIndex(tex)].Sample(samplers[0], input.uv);
        }
        float d = rounded_box(input.local, input.half_size, input.params.x);
        float cover = input.params.x > 0.0 ? saturate(0.5 - d) : 1.0;
        float a = s.a * input.color.a * cover;
        return float4(s.rgb * input.color.rgb * a, a);
    }
    if (input.params.z > 1.5)
    {
        // Тень и свечение: край размыт на `blur` пикселей в обе стороны, плавно.
        float d = rounded_box(input.local, input.half_size, input.params.x);
        float blur = max(input.params.y, 0.5);
        float t = saturate(0.5 - d / (2.0 * blur));
        float a = input.color.a * t * t * (3.0 - 2.0 * t);
        return float4(input.color.rgb * a, a);
    }
    if (input.params.z > 0.5)
    {
        // Буква: как в vector_text.slang.
        float4 s = textures[pc.atlas].Sample(samplers[0], input.local);
        float2 unit = pc.range / pc.atlas_size;
        float2 screen_px = 1.0 / max(fwidth(input.local), float2(1e-9, 1e-9));
        float px_range = max(0.5 * dot(unit, screen_px), 1.0);
        float coverage;
        if (input.params.x <= 0.0 && input.params.y <= 0.0)
        {
            float sd = min(median(s.r, s.g, s.b), s.a + 1.0 / pc.range);
            coverage = saturate(px_range * (sd - 0.5) + 0.5);
        }
        else
        {
            // Обводка, тень, свечение (ТК.2): как reyvec_text::cover — по честному
            // расстоянию в альфе, x — толще на столько пикселей атласа, y — размытие.
            float d = s.a - 0.5 + input.params.x / pc.range;
            float half_w = max(input.params.y / pc.range, 0.5 / px_range);
            float t = saturate(d / (2.0 * half_w) + 0.5);
            coverage = input.params.y > 0.0 ? t * t * (3.0 - 2.0 * t) : t;
        }
        float a = input.color.a * coverage;
        return float4(input.color.rgb * a, a);
    }
    float d = rounded_box(input.local, input.half_size, input.params.x);
    float outer = saturate(0.5 - d);
    float border = input.params.y;
    float inner = border > 0.0 ? saturate(0.5 - (d + border)) : outer;
    // Градиент: доля пути вдоль направления угла, от края до края блока.
    float2 dir = float2(sin(input.params.w), cos(input.params.w));
    float reach = max(abs(input.half_size.x * dir.x) + abs(input.half_size.y * dir.y), 1e-3);
    float g = saturate(0.5 + 0.5 * dot(input.local, dir) / reach);
    float4 fill = lerp(input.color, input.grad, g);
    float fill_a = fill.a * inner;
    float border_a = input.extra.a * (outer - inner);
    return float4(fill.rgb * fill_a + input.extra.rgb * border_a, fill_a + border_a);
}
