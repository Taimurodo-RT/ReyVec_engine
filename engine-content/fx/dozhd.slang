// Дождь: косые струи трёх слоёв — дальние тоньше и медленнее. Фон прозрачный.
// @name "Дождь"
// @param amount "Сила" 0..1 = 0.6
// @param speed "Скорость" 0.5..4 = 1.6
// @param angle "Наклон" -0.6..0.6 = 0.15
// @param drops "Длина капель" 0.3..3 = 1
// @color tint "Цвет" #AFC4DA
//
// Полка движка, Эф.1. Блок делится на столбцы; в каждом столбце капля со своей скоростью
// и сдвигом падает по кругу; наклон — сдвиг столбцов вдоль высоты.

float rain_layer(float2 px, float spacing, float fall_px, float drop_len, float width, float amt, float seed)
{
    float col = floor(px.x / spacing);
    float present = step(1.0 - amt, fx_hash11(col * 1.31 + seed));
    float jitter = (fx_hash11(col * 7.7 + seed) - 0.5) * spacing * 0.6;
    float dx = px.x - (col + 0.5) * spacing - jitter;
    float v = 0.7 + 0.6 * fx_hash11(col * 3.3 + seed);
    float period = drop_len * 4.0;
    float y = (px.y + fall_px * v) / period + fx_hash11(col * 5.9 + seed);
    float along = frac(y) * period; // где точка в своей капле, пикселей от головы
    float body = 1.0 - smoothstep(0.0, drop_len, along);
    return present * body * exp(-dx * dx / max(width * width, 0.05));
}

float4 effect(float2 uv, float2 size, float time)
{
    float scale = size.y / 1080.0;
    float2 px = uv * size;
    px.x += px.y * angle; // наклон: чем ниже, тем дальше в сторону
    float fall = time * speed * 900.0 * scale; // пикселей окна с начала, ближний слой
    px.y = -px.y;

    float a = 0.0;
    a += rain_layer(px, 9.0 * scale, fall * 0.45, 40.0 * scale * drops, 0.6 * scale, amount, 1.0) * 0.35;
    a += rain_layer(px, 15.0 * scale, fall * 0.7, 60.0 * scale * drops, 0.9 * scale, amount, 2.0) * 0.55;
    a += rain_layer(px, 26.0 * scale, fall, 90.0 * scale * drops, 1.4 * scale, amount * 0.8, 3.0) * 0.8;
    return float4(tint, saturate(a));
}
