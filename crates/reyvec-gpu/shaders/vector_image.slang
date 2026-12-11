// Кусок картинки векторного слоя (Дм.1в): кадр из листа спрайтов. Рисуется по порядку
// вместе с фигурами и текстом, поэтому стоит между ними по глубине, попадает в слои (тень
// по силуэту, прозрачность) и освещается светом сцены, как всё в векторном слое.
//
// Экземпляр — та же запись в 64 байта, что у фигур и текста: матрица переводит квадрат
// 0..1 (y вверх) в сцену, вместо первой буквы — номер картинки в общем списке текстур,
// вместо числа букв — номер сэмплера (0 сглаживающий, 1 чёткие пиксели), в конце — кусок
// картинки в долях (левый, верхний, правый, нижний; y вниз, как в файле).

struct Instance
{
    float4 linear;
    float2 offset;
    uint texture;
    uint sampler;
    float4 color; // оттенок, линейный; прозрачность в a
    float4 uv;
};

struct Push
{
    uint2 unused_glyphs; // не uint64_t: у видеокарт без shaderInt64 такой шейдер не собрать
    Instance* instances;
    float aspect;
    uint unused0;
    float2 unused1;
    float unused2;
    float unused3;
    float unused4;
    float unused5;
    float4 view_linear; // вид камеры: матрица 2×2 (a, b, c, d)
    float2 view_offset; // и сдвиг: сцена → экран
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

[[vk::binding(0, 0)]] Texture2D textures[];
[[vk::binding(1, 0)]] SamplerState samplers[2];

struct VertexOut
{
    float4 position : SV_Position;
    float2 uv : UV;
    nointerpolation uint texture : TEXTURE;
    nointerpolation uint sampler : SAMPLER;
    float4 color : COLOR;
};

// Углы квадрата: (0, 0) левый нижний, (1, 1) правый верхний.
static const float2 CORNERS[6] = {
    float2(0.0, 0.0), float2(1.0, 0.0), float2(1.0, 1.0),
    float2(0.0, 0.0), float2(1.0, 1.0), float2(0.0, 1.0)
};

[shader("vertex")]
VertexOut vs_main(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    Instance inst = pc.instances[instance];
    float2 c = CORNERS[vertex % 6];
    float2 p = float2(
        inst.linear.x * c.x + inst.linear.z * c.y,
        inst.linear.y * c.x + inst.linear.w * c.y) + inst.offset;
    // Сцена: y вверх от -1 до 1, x от -aspect до aspect.
    p = float2(
        pc.view_linear.x * p.x + pc.view_linear.z * p.y,
        pc.view_linear.y * p.x + pc.view_linear.w * p.y) + pc.view_offset;
    p.x /= pc.aspect;

    VertexOut o;
    o.position = float4(p.x, -p.y, 0.0, 1.0);
    // Низ квадрата (c.y = 0) — нижний край куска (uv.w), верх — верхний (uv.y).
    o.uv = float2(lerp(inst.uv.x, inst.uv.z, c.x), lerp(inst.uv.w, inst.uv.y, c.y));
    o.texture = inst.texture;
    o.sampler = inst.sampler;
    o.color = inst.color;
    return o;
}

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    float4 s = textures[NonUniformResourceIndex(input.texture)]
        .Sample(samplers[NonUniformResourceIndex(input.sampler)], input.uv);
    // Как у текста: цвет без умножения на прозрачность, смешивание «Alpha».
    return float4(s.rgb * input.color.rgb, s.a * input.color.a);
}
