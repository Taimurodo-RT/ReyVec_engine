// Пиксельный шейдер эффекта прямо в мире (Эф.3). Перед ним — `world_fx_common.slang`,
// библиотека эффектов, настройки и файл эффекта с функцией
//
//     float4 effect(float2 uv, float2 size, float time)
//
// (как у живого фона: uv — 0…1 сверху вниз, size — «пиксели» прямоугольника, ответ —
// линейный цвет, прозрачность не умножена).
//
// Слова записи эффекта (`world_fx::effect_words`): середина и яркость, половина ширины и
// мягкий край, половина высоты и угасание краёв, шесть настроек, размер в «пикселях», цвет,
// прозрачность. В сцене 2D (флаг WORLD_FX_FLAT) глубину не сравнивает.
//
// Эффект прозрачный и рисуется поверх освещённого кадра 3D. Там, где стена или пол ближе
// глаза, чем эффект, он гаснет — плавно на `soft` метрах (там, где огонь входит в пол,
// нет резкой черты).
//
// Все имена здесь — с fx_: так их не заденут `#define` настроек эффекта.

float3 world_fx_unproject(float2 fx_s, float fx_depth)
{
    float4 fx_p = pc.inv0 * fx_s.x + pc.inv1 * fx_s.y + pc.inv2 * fx_depth + pc.inv3;
    return fx_p.xyz / fx_p.w;
}

[shader("fragment")]
float4 fs_main(VertexOut fx_input) : SV_Target
{
    uint fx_at = fx_input.fx_at;
    fx_numbers[0] = world_fx_word(fx_at + 12);
    fx_numbers[1] = world_fx_word(fx_at + 13);
    fx_numbers[2] = world_fx_word(fx_at + 14);
    fx_numbers[3] = world_fx_word(fx_at + 15);
    fx_numbers[4] = world_fx_word(fx_at + 16);
    fx_numbers[5] = world_fx_word(fx_at + 17);
    fx_tint = world_fx_vec(fx_at + 20);
    float fx_glow = world_fx_word(fx_at + 3);
    float fx_soft = world_fx_word(fx_at + 7);
    float fx_fade = world_fx_word(fx_at + 11);
    float2 fx_size = float2(world_fx_word(fx_at + 18), world_fx_word(fx_at + 19));
    float4 fx_c = effect(fx_input.fx_uv, fx_size, pc.time);
    float fx_a = saturate(fx_c.a) * world_fx_word(fx_at + 23);
    if (fx_fade > 0.0)
    {
        // Края гаснут: по доле ширины и высоты от каждого края.
        float2 fx_edge = min(fx_input.fx_uv, 1.0 - fx_input.fx_uv);
        fx_a *= smoothstep(0.0, fx_fade, fx_edge.x) * smoothstep(0.0, fx_fade, fx_edge.y);
    }

    // Сцена 2D (Эф.3б): глубины нет, эффект поверх фигур.
    if ((pc.flags & WORLD_FX_FLAT) != 0u)
    {
        return float4(fx_c.rgb * fx_glow * fx_a, fx_a);
    }

    // Что ближе в этом пикселе: расстояние вдоль луча от ближней плоскости, как пишет
    // реймарчинг (unpack_gbuffer в space.slang).
    uint fx_w, fx_h;
    textures_u[pc.gbuffer & 0xffff].GetDimensions(fx_w, fx_h);
    int2 fx_px = min(int2(fx_input.position.xy), int2(fx_w, fx_h) - 1);
    float fx_t = asfloat(textures_u[pc.gbuffer & 0xffff].Load(int3(fx_px, 0)).x);
    if (fx_t >= 0.0)
    {
        float2 fx_s = float2(fx_input.position.x / float(fx_w) * 2.0 - 1.0,
                             1.0 - fx_input.position.y / float(fx_h) * 2.0);
        float fx_mine = length(fx_input.fx_world - world_fx_unproject(fx_s, 1.0));
        fx_a *= fx_soft > 0.0 ? saturate((fx_t - fx_mine) / fx_soft) : step(fx_mine, fx_t);
    }
    return float4(fx_c.rgb * fx_glow * fx_a, fx_a);
}
