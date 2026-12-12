// Проверка при сборке (ТК.7б): программа своего эффекта букв из общих частей и простого
// эффекта собирается. Движок этот конвейер не рисует: эффекты букв игры он собирает на
// лету так же (`game_ui_fx.rs`).

#include "include/game_ui_common.slang"

float4 letter(float4 color, float2 pixel, float index, float time)
{
    return float4(color.rgb, color.a * (0.5 + 0.5 * sin(time + index)));
}

#include "include/game_ui_letter.slang"
