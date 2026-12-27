// Проверка при сборке (И.6г): программа живого фона из общих частей и простого фона
// собирается. Движок этот конвейер не рисует: живые фоны игры он собирает на лету
// так же (`game_ui_fx.rs`).

#include "include/game_ui_common.slang"
#include "include/game_ui_fx_lib.slang"

float4 effect(float2 uv, float2 size, float time)
{
    return float4(uv * fx_noise(uv * 8.0), 0.5 + 0.5 * sin(time), 1.0) * float4(fx_tint, fx_numbers[0]);
}

#include "include/game_ui_fx.slang"
