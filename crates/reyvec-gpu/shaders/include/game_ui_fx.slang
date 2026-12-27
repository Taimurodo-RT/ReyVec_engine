// Пиксельный шейдер живого фона интерфейса (И.6г). Движок собирает программу так:
// `include/game_ui_common.slang`, потом файл игры (`ui/fx/*.slang`) с функцией
//
//     float4 effect(float2 uv, float2 size, float time)
//
// (uv — 0…1 по блоку, сверху вниз; size — размер блока в пикселях окна; time — секунды;
// ответ — линейный цвет, прозрачность не умножена), потом этот файл. Между общей частью
// и файлом игры — `include/game_ui_fx_lib.slang` (настройки, шум) и строки `#define`
// настроек из шапки файла (Эф.1).

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    // Настройки эффекта (Эф.1): как их пакует `quad_bytes` в `game_ui.rs`.
    fx_numbers[0] = input.grad.x;
    fx_numbers[1] = input.grad.y;
    fx_numbers[2] = input.grad.z;
    fx_numbers[3] = input.grad.w;
    fx_numbers[4] = input.params.y;
    fx_numbers[5] = input.params.w;
    fx_tint = input.color.rgb;
    float4 c = effect(input.uv, 2.0 * input.half_size, pc.time);
    float d = rounded_box(input.local, input.half_size, input.params.x);
    float cover = input.params.x > 0.0 ? saturate(0.5 - d) : 1.0;
    float a = saturate(c.a) * input.color.a * cover;
    return float4(c.rgb * a, a);
}
