// Пиксельный шейдер своего эффекта букв (ТК.7б): `{fx=blesk}…{/fx}` в тексте.
// Движок собирает программу так: `include/game_ui_common.slang`, потом файл игры
// (`ui/fx/*.slang`) с функцией
//
//     float4 letter(float4 color, float2 pixel, float index, float time)
//
// (color — цвет буквы, линейный, прозрачность не умножена; pixel — место в окне в
// пикселях; index — номер буквы в тексте 0, 1, 2…; time — секунды; ответ — новый цвет
// буквы), потом этот файл. Форма буквы (покрытие MSDF, обводка, тень) — как у обычной
// буквы в `game_ui.slang`: эффект меняет только цвет и прозрачность.

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    float coverage = glyph_cover(input.local, input.params);
    float4 c = letter(input.color, input.position.xy, input.params.w, pc.time);
    float a = saturate(c.a) * coverage;
    return float4(c.rgb * a, a);
}
