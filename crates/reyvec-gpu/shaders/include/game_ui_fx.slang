// Пиксельный шейдер живого фона интерфейса (И.6г). Движок собирает программу так:
// `include/game_ui_common.slang`, потом файл игры (`ui/fx/*.slang`) с функцией
//
//     float4 effect(float2 uv, float2 size, float time)
//
// (uv — 0…1 по блоку, сверху вниз; size — размер блока в пикселях окна; time — секунды;
// ответ — линейный цвет, прозрачность не умножена), потом этот файл.

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    float4 c = effect(input.uv, 2.0 * input.half_size, pc.time);
    float d = rounded_box(input.local, input.half_size, input.params.x);
    float cover = input.params.x > 0.0 ? saturate(0.5 - d) : 1.0;
    float a = saturate(c.a) * input.color.a * cover;
    return float4(c.rgb * a, a);
}
