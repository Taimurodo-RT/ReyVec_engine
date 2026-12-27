// Живой градиент для фонов меню и экранов: схема цветов от одного цвета, форма перехода и
// поверхность (дым, рифлёное стекло, жидкий металл, растр, зерно, пиксели, шёлк).
// @name "Градиент"
// @choice scheme "Схема" Одноцветная|Соседние|Контраст|Акцент = Контраст
// @choice shape "Форма" Линейная|Круг|Сетка|Лента = Лента
// @choice surface "Поверхность" Чистая|Дым|Стекло|Металл|Растр|Зерно|Пиксели|Шёлк = Дым
// @param zoom "Размер" 0.3..3 = 1
// @param speed "Скорость" 0..2 = 0.4
// @param detail "Фактура" 0..1 = 0.5
// @color tint "Цвет" #2F5BFF
//
// Полка движка, Эф.1. Идея набора настроек (цвет, форма, поверхность) — по подборке
// «Gradient styles» (sujin.tech), код свой. Обычный двухцветный градиент без движения —
// `.background(gradient(#от, #до, 90))`, ему шейдер не нужен.
//
// Как устроено: форма даёт каждой точке число 0…1 (где она на переходе), схема — пять
// цветов по этому числу (тёмный фон, основной, светлый, второй и третий), поверхность
// портит точку или число до того, как взят цвет.

// Пять цветов схемы от основного: 0 — фон, 4 — дальний конец перехода.
float3 scheme_color(int i, int sc, float3 base)
{
    float3 h = fx_to_hsv(base);
    float s = max(h.y, 0.35);
    float3 c[5];
    if (sc == 0) // одноцветная: один тон, разная яркость
    {
        c[0] = fx_hsv(h.x, s, 0.04);
        c[1] = fx_hsv(h.x, s, 0.35);
        c[2] = fx_hsv(h.x, s, 0.85);
        c[3] = fx_hsv(h.x, s * 0.35, 1.0);
        c[4] = fx_hsv(h.x, s * 0.8, 0.6);
    }
    else if (sc == 1) // соседние тона по кругу
    {
        c[0] = fx_hsv(h.x, s, 0.05);
        c[1] = fx_hsv(frac(h.x - 0.08), s, 0.8);
        c[2] = fx_hsv(h.x, s * 0.5, 1.0);
        c[3] = fx_hsv(frac(h.x + 0.07), s, 0.95);
        c[4] = fx_hsv(frac(h.x + 0.14), s, 0.75);
    }
    else if (sc == 2) // контраст: основной и противоположный тон
    {
        c[0] = fx_hsv(h.x, s, 0.04);
        c[1] = fx_hsv(h.x, s, 0.9);
        c[2] = fx_hsv(frac(h.x + 0.5), 0.15, 1.0);
        c[3] = fx_hsv(frac(h.x + 0.5), s, 1.0);
        c[4] = fx_hsv(frac(h.x + 0.45), s, 0.85);
    }
    else // акцент: почти всё тёмное, узкая яркая полоса
    {
        c[0] = fx_hsv(h.x, s * 0.6, 0.03);
        c[1] = fx_hsv(h.x, s * 0.7, 0.08);
        c[2] = fx_hsv(h.x, s, 1.0);
        c[3] = fx_hsv(h.x, s * 0.7, 0.12);
        c[4] = fx_hsv(h.x, s * 0.6, 0.05);
    }
    return fx_linear(c[clamp(i, 0, 4)]);
}

// Цвет по месту на переходе t (0…1): плавно между пятью цветами.
float3 palette(float t, int sc, float3 base)
{
    float x = saturate(t) * 4.0;
    int i = int(floor(min(x, 3.999)));
    float f = x - float(i);
    f = f * f * (3.0 - 2.0 * f);
    return lerp(scheme_color(i, sc, base), scheme_color(i + 1, sc, base), f);
}

// Место точки p на переходе: число 0…1 по форме.
float shape_t(float2 p, int sh, float time)
{
    if (sh == 0) // линейная: полосы под медленно поворачивающимся углом
    {
        float2 dir = float2(cos(0.6 + 0.2 * sin(time * 0.3)), sin(0.6 + 0.2 * sin(time * 0.3)));
        return 0.5 + 0.45 * dot(p, dir) + 0.08 * (fx_fbm(p * 1.5 + time * 0.2, 3) - 0.5);
    }
    if (sh == 1) // круг: середина плавает
    {
        float2 c = 0.25 * float2(sin(time * 0.4), cos(time * 0.3));
        return saturate(length(p - c) * 0.9);
    }
    if (sh == 2) // сетка: мягкие пятна, перетекают друг в друга
    {
        float2 w = float2(fx_fbm(p * 0.8 + time * 0.15, 3), fx_fbm(p * 0.8 - time * 0.12 + 5.0, 3));
        return fx_fbm(p * 0.9 + w * 1.5, 4) * 1.4 - 0.2;
    }
    // лента: волнистая граница, выше — тёмное, ниже — дальний конец
    float wave = 0.18 * sin(p.x * 1.7 + time * 0.8) + 0.1 * sin(p.x * 3.1 - time * 0.5)
        + 0.15 * (fx_fbm(float2(p.x * 1.2 + time * 0.2, time * 0.1), 3) - 0.5);
    float drift = 0.25 * (fx_fbm(p * 1.1 + float2(time * 0.1, 0.0), 3) - 0.5);
    return saturate(0.4 + (p.y - wave) * 0.85 + drift * saturate(p.y - wave + 0.3));
}

float4 effect(float2 uv, float2 size, float time)
{
    float m = min(size.x, size.y);
    float2 px = uv * size;
    float2 p = (uv - 0.5) * size / max(m, 1.0) * 2.0 / zoom;
    float t_time = time * speed;
    float k = detail;

    // Поверхности, которые меняют точку до формы.
    if (surface == 6) // пиксели: точка — середина своей клетки
    {
        float cell = lerp(4.0, 28.0, k) * m / 1080.0;
        px = (floor(px / cell) + 0.5) * cell;
        p = (px / size - 0.5) * size / max(m, 1.0) * 2.0 / zoom;
    }
    if (surface == 2) // рифлёное стекло: каждая полоса сдвигает картинку под собой
    {
        float stripes = 14.0 / zoom * size.x / m;
        float s = frac(uv.x * stripes);
        p.x += (s - 0.5) * 0.6 * k;
        p.y += sin(s * FX_PI) * 0.12 * k;
    }
    if (surface == 1) // дым: точка сносится слоистым шумом
    {
        float2 w = float2(fx_fbm(p * 2.5 + t_time * 0.3, 5), fx_fbm(p * 2.5 - t_time * 0.25 + 9.0, 5));
        p += (w - 0.5) * 0.6 * (0.3 + k);
    }
    if (surface == 7) // шёлк: мелкие волны вдоль перехода
    {
        p.y += sin(p.x * 18.0 + fx_fbm(p * 3.0, 3) * 6.0) * 0.05 * k;
    }

    float t = shape_t(p, shape, t_time);

    if (surface == 3) // жидкий металл: переход повторяется полосами, как отражение
    {
        float n = fx_fbm(p * 1.5 + t_time * 0.2, 4);
        float bands = 0.5 + 0.5 * sin((t * 2.0 + n * 1.2) * lerp(3.0, 9.0, k));
        t = lerp(t, bands * bands * (3.0 - 2.0 * bands), 0.7);
    }
    float3 color = palette(t, scheme, tint);

    if (surface == 2) // блик на краю каждой полосы стекла
    {
        float s = frac(uv.x * 14.0 / zoom * size.x / m);
        color *= 0.8 + 0.6 * smoothstep(0.8, 1.0, s) * k + 0.15 * (1.0 - s) * k;
    }
    if (surface == 4) // растр: кружки, размер — по яркости
    {
        float cell = lerp(6.0, 22.0, k) * m / 1080.0;
        float2 g = px / cell;
        float2 f = frac(g) - 0.5;
        float lum = dot(color, float3(0.2126, 0.7152, 0.0722));
        float r = sqrt(saturate(lum * 1.4)) * 0.62;
        float dot_on = smoothstep(r + 0.06, r - 0.06, length(f));
        color = lerp(scheme_color(0, scheme, tint), color * 1.3, dot_on);
    }
    if (surface == 5) // зерно: шум на каждый пиксель, меняется во времени
    {
        float g = fx_hash12(px + floor(time * 24.0) * 37.0) - 0.5;
        color *= 1.0 + g * 0.6 * k;
    }
    if (surface == 6) // пиксели: немного ступенек в цвете
    {
        float steps = lerp(24.0, 6.0, k);
        color = fx_linear(floor(pow(color, 1.0 / 2.2) * steps + 0.5) / steps);
    }
    if (surface == 7) // шёлк: блестящие нити
    {
        float sheen = pow(0.5 + 0.5 * sin(p.x * 60.0 + p.y * 8.0 + fx_noise(p * 6.0) * 4.0), 8.0);
        color += sheen * 0.6 * k * (color + 0.05);
    }
    return float4(color, 1.0);
}
