// Общее для эффектов прямо в мире (Эф.3, `world_fx.rs`): push-константы, записи
// эффектов кадра и вершинный шейдер прямоугольника. Движок собирает программу на лету,
// как живые фоны интерфейса (`game_ui_fx.rs`): этот файл, библиотека эффектов
// (`game_ui_fx_lib.slang`), строки `#define` настроек, файл эффекта, `world_fx.slang`.
//
// Push — та же раскладка, что у `space_push` (`reyvec-gpu/src/demo/mod.rs`) и `Push` в
// `space.slang`: обратная матрица камеры, глаз, время, адрес слов, … номер буфера
// геометрии. Вместо слов сцены — слова эффектов кадра (`world_fx::words`): 16 чисел
// матрицы «мир → экран» столбцами, потом по WORLD_FX_WORDS на эффект.

struct Push
{
    float4 inv0; // столбцы обратной матрицы «мир → экран»
    float4 inv1;
    float4 inv2;
    float4 inv3;
    float3 eye;
    float time;
    uint* words; // матрица и эффекты кадра
    float aspect;
    float height;
    uint flags;
    uint gbuffer; // буфер геометрии 3D (расстояние вдоль луча — биты float, <0 — небо)
    uint shadows;
    uint target;
    uint cone;
    uint meshes;
    uint* edges;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

[[vk::binding(0, 0)]] Texture2D textures[];
[[vk::binding(0, 0)]] Texture2D<uint4> textures_u[];
[[vk::binding(1, 0)]] SamplerState samplers[2];

static const uint WORLD_FX_HEADER = 16;
static const uint WORLD_FX_WORDS = 24;
// Флаг push: сцена 2D (Эф.3б) — без буфера геометрии и глубины.
static const uint WORLD_FX_FLAT = 1;

float world_fx_word(uint i)
{
    return asfloat(pc.words[i]);
}

float3 world_fx_vec(uint i)
{
    return float3(world_fx_word(i), world_fx_word(i + 1), world_fx_word(i + 2));
}

struct VertexOut
{
    float4 position : SV_Position;
    // Имена с fx_: так их не заденут `#define` настроек эффекта (у настроек fx_ нельзя).
    float3 fx_world : WORLD;
    float2 fx_uv : UV; // 0…1 по прямоугольнику, сверху вниз, как у живого фона
    nointerpolation uint fx_at : AT; // первое слово записи эффекта
};

static const float2 CORNERS[6] = {
    float2(-1.0, 1.0), float2(1.0, 1.0), float2(1.0, -1.0),
    float2(-1.0, 1.0), float2(1.0, -1.0), float2(-1.0, -1.0)
};

[shader("vertex")]
VertexOut vs_main(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    uint at = WORLD_FX_HEADER + instance * WORLD_FX_WORDS;
    float2 c = CORNERS[vertex % 6];
    float3 p = world_fx_vec(at) + world_fx_vec(at + 4) * c.x + world_fx_vec(at + 8) * c.y;
    float4 clip = float4(0.0, 0.0, 0.0, 0.0);
    for (uint k = 0; k < 4; k++)
    {
        float4 column = float4(world_fx_word(4 * k), world_fx_word(4 * k + 1),
                               world_fx_word(4 * k + 2), world_fx_word(4 * k + 3));
        clip += column * (k < 3 ? p[k] : 1.0);
    }
    VertexOut o;
    // У камеры y экрана вверх, у Vulkan — вниз (как to_clip в mesh3d.slang).
    o.position = float4(clip.x, -clip.y, clip.z, clip.w);
    o.fx_world = p;
    o.fx_uv = float2(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5);
    o.fx_at = at;
    return o;
}
