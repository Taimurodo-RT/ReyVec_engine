// Молния: ломаный разряд сверху вниз с ответвлением, вспыхивает и гаснет. Фон прозрачный.
// @name "Молния"
// @param thickness "Толщина" 0.5..6 = 2
// @param jitter "Изломы" 0..1 = 0.5
// @param rate "Удары в секунду" 0.1..4 = 1.5
// @param branches "Ветвь" 0..1 = 0.6
// @color tint "Цвет" #9FC4FF
//
// Полка движка, Эф.1. Каждый удар — свой номер (целая часть времени × частота): от него
// зависят форма разряда и место ветви, поэтому следующий удар другой.

// Отклонение разряда по высоте y для удара seed: слоистый шум вдоль высоты.
float bolt_x(float y, float seed, float amp)
{
    float big = fx_fbm(float2(y * 3.0, seed * 7.3), 3) - 0.5;
    float small = fx_noise(float2(y * 40.0, seed * 3.1)) - 0.5;
    return (big * 0.7 + small * 0.08) * amp;
}

float4 effect(float2 uv, float2 size, float time)
{
    float strike = time * rate;
    float seed = floor(strike);
    float f = frac(strike);
    // Вспышка: ярко сразу, гаснет, в середине ещё раз мигает.
    float flash = exp(-f * 4.0) + 0.5 * exp(-abs(f - 0.12) * 40.0);
    if (flash < 0.01)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    float start = 0.25 + 0.5 * fx_hash11(seed * 1.7);
    float xb = start + bolt_x(uv.y, seed, jitter);
    float dx = (uv.x - xb) * size.x;
    float core = exp(-dx * dx / max(thickness * thickness, 0.1));
    float halo = exp(-abs(dx) / max(thickness * 14.0, 1.0));

    // Ветвь: с высоты y0 уходит вбок и слабеет к концу.
    float y0 = 0.25 + 0.4 * fx_hash11(seed * 5.1);
    float side = fx_hash11(seed * 9.7) < 0.5 ? -1.0 : 1.0;
    float along = uv.y - y0;
    float branch = 0.0;
    if (branches > 0.0 && along > 0.0 && along < 0.45 * branches)
    {
        float x0 = start + bolt_x(y0, seed, jitter);
        float xb2 = x0 + side * along * 0.8 + bolt_x(uv.y, seed + 31.0, jitter) * 0.5;
        float d2 = (uv.x - xb2) * size.x;
        float fade = 1.0 - along / (0.45 * branches);
        float w = thickness * (0.4 + 0.6 * fade);
        branch = (exp(-d2 * d2 / max(w * w, 0.1)) + 0.5 * exp(-abs(d2) / max(w * 10.0, 1.0))) * fade;
    }
    float glow = (core + halo * 0.6 + branch) * flash;
    float3 color = lerp(tint, float3(1.0, 1.0, 1.0), saturate(core + branch * 0.5));
    return float4(color, saturate(glow));
}
