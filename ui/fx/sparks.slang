// Живой фон главного меню: жар горна внизу и искры, которые летят вверх (И.6г).
// Подключается в экране так: .background(shader("fx/sparks.slang")).
//
// Движок зовёт функцию effect для каждой точки блока:
//   uv   — место в блоке, от (0, 0) слева сверху до (1, 1) справа снизу;
//   size — размер блока в пикселях окна;
//   time — секунды с запуска игры.
// Ответ — цвет (линейный, как в остальном движке) и непрозрачность.
// Правка файла видна сразу: движок пересобирает программу на лету.

// Случайное число 0…1 из номера: одно и то же для одного номера.
float hash11(float n)
{
    return frac(sin(n * 127.1) * 43758.5453);
}

static const int SPARKS = 70;

float4 effect(float2 uv, float2 size, float time)
{
    // Жар горна: снизу тёплый свет, который чуть дрожит, кверху — темнота.
    float heat = pow(saturate(uv.y), 2.5);
    float flicker = 0.85 + 0.15 * sin(time * 6.0 + uv.x * 11.0) * sin(time * 2.3 + uv.x * 4.0);
    float3 color = float3(0.008, 0.008, 0.012) + float3(0.45, 0.10, 0.012) * heat * flicker;

    // Искры: каждая взлетает снизу, покачивается и гаснет к верху.
    float sparks = 0.0;
    float scale = size.y / 1080.0;
    for (int i = 0; i < SPARKS; i++)
    {
        float fi = float(i);
        float speed = 0.06 + 0.12 * hash11(fi * 3.7);
        float life = frac(time * speed + hash11(fi * 1.3));
        float x = hash11(fi * 7.1) + 0.03 * sin(time * 1.7 + fi * 2.1) * life;
        float2 at = float2(x, 1.02 - life * 1.05);
        float2 d = (uv - at) * size;
        d.y *= 0.45; // искра вытянута вдоль полёта
        float r = (1.2 + 2.2 * hash11(fi * 4.4)) * scale;
        float fade = (1.0 - life) * smoothstep(0.0, 0.08, life);
        sparks += fade * exp(-dot(d, d) / (r * r));
    }
    color += float3(1.0, 0.50, 0.12) * sparks * 2.5;

    // Сверху фон полупрозрачный: игра за меню чуть видна.
    float alpha = lerp(0.72, 0.96, heat);
    return float4(color, max(alpha, saturate(sparks)));
}
