// Дым: мягкие клубы поднимаются снизу и расходятся кверху, или ровная струйка из точки
// внизу посередине (над костром, трубой, свечой). Фон прозрачный.
// @name "Дым"
// @choice form "Вид" Облако|Струйка = Облако
// @param density "Плотность" 0..2 = 1
// @param speed "Скорость" 0..3 = 0.5
// @param swirl "Завихрения" 0..2 = 1
// @param spread "Расход кверху" 0..1 = 0.6
// @color tint "Цвет" #9A9CA3
//
// Полка движка, Эф.1. Приём: слоистый шум, искажённый другим шумом (клубы), едет вверх;
// снизу дым гуще. Струйка: тот же шум, но только внутри столба, который растёт вширь
// кверху и качается вбок волной, бегущей вверх (её снос растёт с высотой).

float4 effect(float2 uv, float2 size, float time)
{
    float aspect = size.x / max(size.y, 1.0);
    float y = 1.0 - uv.y;
    float2 p = float2((uv.x - 0.5) * aspect / (1.0 + spread * y), y);
    float t = time * speed;

    float2 q = p * 2.5 - float2(0.0, t);
    float2 warp = float2(fx_fbm(q + float2(1.7, 9.2) + 0.15 * t, 4),
                         fx_fbm(q + float2(8.3, 2.8) - 0.12 * t, 4));
    float n = fx_fbm(q + swirl * 2.0 * (warp - 0.5), 5);

    float body = smoothstep(0.35, 0.8, n);
    float fade = (1.0 - y * 0.75) * smoothstep(0.0, 0.08, y + 0.02);
    if (form == 1)
    {
        // Ось струйки: качается тем шире, чем выше; волна бежит вверх со скоростью дыма.
        float x = (uv.x - 0.5) * aspect;
        float sway = (0.06 + 0.25 * swirl * y) * y;
        float axis = sway * sin(y * 5.0 - t * 2.2) + 0.5 * sway * sin(y * 11.0 - t * 3.7 + 1.3);
        float width = 0.025 + spread * 0.32 * y;
        float d = (x - axis) / width;
        float column = exp(-d * d);
        // Внутри столба — мягче и плотнее, чем облако; кверху редеет и рвётся шумом.
        body = column * (0.55 + 0.45 * smoothstep(0.2, 0.75, n)) * (1.0 - smoothstep(0.55, 1.0, y) * smoothstep(0.55, 0.3, n));
        fade = (1.0 - y * 0.85) * smoothstep(0.0, 0.05, y);
    }
    float alpha = saturate(body * fade * density);
    float3 color = tint * (0.55 + 0.7 * n);
    return float4(color, alpha);
}
