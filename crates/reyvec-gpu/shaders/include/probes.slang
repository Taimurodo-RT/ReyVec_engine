// Пробы света (Кр.3): свет на поверхность из сетки проб вокруг неподвижного. Перевод
// строка в строку из crates/reyvec-sdf/src/probes.rs (эталон и тесты там). Запись сетки —
// по адресу в слове SCENE_PROBES заголовка сцены, раскладка — ProbeGrid::words; пробы —
// в своём буфере видеокарты (адрес в записи), по PROBE_FLOATS чисел. Печёт их
// probe_bake.slang. Подключать после space.slang.

// Слово заголовка сцены с адресом записи сетки проб (0 — проб нет). Как shape3d::SCENE_PROBES.
static const uint SCENE_PROBES = 17;
static const uint PROBE_RAYS = 64;     // как probes::PROBE_RAYS
static const uint PROBE_FLOATS = 16;   // как probes::PROBE_FLOATS

uint probe_record()
{
    return pc.scene[SCENE_PROBES];
}

// Сетка есть и испечена.
bool probes_ready()
{
    uint a = probe_record();
    return a != 0 && pc.scene[a + 7] != 0;
}

float3 probe_origin(uint a)
{
    return float3(asfloat(pc.scene[a]), asfloat(pc.scene[a + 1]), asfloat(pc.scene[a + 2]));
}

uint3 probe_dims(uint a)
{
    return uint3(pc.scene[a + 4], pc.scene[a + 5], pc.scene[a + 6]);
}

uint* probe_buffer(uint a)
{
    return bit_cast<uint*>(uint2(pc.scene[a + 8], pc.scene[a + 9]));
}

// Номер пробы → место по осям (x быстрее всех, потом z, потом y). Как ProbeGrid::cell.
int3 probe_cell(uint3 dims, uint index)
{
    return int3(int(index % dims.x), int(index / (dims.x * dims.z)), int((index / dims.x) % dims.z));
}

uint probe_index(uint3 dims, int3 c)
{
    return uint(c.x) + dims.x * (uint(c.z) + dims.z * uint(c.y));
}

// Направление луча `k`: спираль Фибоначчи. Как probes::probe_ray.
float3 probe_ray(uint k)
{
    float n = float(PROBE_RAYS);
    float y = 1.0 - (float(k) + 0.5) / n * 2.0;
    float r = sqrt(max(1.0 - y * y, 0.0));
    float phi = float(k) * 2.399963;
    return float3(r * cos(phi), y, r * sin(phi));
}

float4 probe_sh1_basis(float3 d)
{
    return float4(0.282095, 0.488603 * d.y, 0.488603 * d.z, 0.488603 * d.x);
}

// Свет пробы `index` на нормаль `n` (освещённость / π) и её доля «снаружи» в w. Как
// probes::irradiance.
float4 probe_irradiance(uint* buf, uint index, float3 n)
{
    uint o = index * PROBE_FLOATS;
    float4 b = probe_sh1_basis(n);
    float3 c0 = float3(asfloat(buf[o]), asfloat(buf[o + 1]), asfloat(buf[o + 2]));
    float3 c1 = float3(asfloat(buf[o + 3]), asfloat(buf[o + 4]), asfloat(buf[o + 5]));
    float3 c2 = float3(asfloat(buf[o + 6]), asfloat(buf[o + 7]), asfloat(buf[o + 8]));
    float3 c3 = float3(asfloat(buf[o + 9]), asfloat(buf[o + 10]), asfloat(buf[o + 11]));
    float3 e = c0 * b.x + (c1 * b.y + c2 * b.z + c3 * b.w) * (2.0 / 3.0);
    return float4(max(e, float3(0.0, 0.0, 0.0)), asfloat(buf[o + 12]));
}

// Свет на точку `p` с нормалью `n` из восьми проб вокруг: веса по расстоянию, по стороне
// и по доле «снаружи». false — точка вне сетки или все пробы вокруг внутри форм. `share` —
// доля света проб у края сетки (за краем свет неба, без шва). Как probes::corner_weights и
// probes::edge_share.
bool probe_light(float3 p, float3 n, out float3 light, out float share)
{
    light = float3(0.0, 0.0, 0.0);
    share = 0.0;
    uint a = probe_record();
    float spacing = asfloat(pc.scene[a + 3]);
    uint3 dims = probe_dims(a);
    float3 origin = probe_origin(a);
    float3 q = (p + n * (0.3 * spacing) - origin) / spacing;
    float3 top = float3(dims) - 1.0;
    if (any(q < 0.0) || any(q > top))
        return false;
    float3 edge = min(q, top - q);
    share = saturate(min(edge.x, min(edge.y, edge.z)));
    float3 base = max(min(floor(q), top - 1.0), float3(0.0, 0.0, 0.0));
    float3 f = q - base;
    uint* buf = probe_buffer(a);
    float total = 0.0;
    for (uint k = 0; k < 8; k++)
    {
        int3 o = int3(int(k & 1), int((k >> 1) & 1), int((k >> 2) & 1));
        int3 c = int3(base) + o;
        float3 t = float3(o.x == 1 ? f.x : 1.0 - f.x, o.y == 1 ? f.y : 1.0 - f.y,
                          o.z == 1 ? f.z : 1.0 - f.z);
        float3 to = origin + float3(c) * spacing - p;
        float side = 1.0;
        if (dot(to, to) > 1e-8)
        {
            float s = dot(normalize(to), n) * 0.5 + 0.5;
            side = max(s * s, 0.02);
        }
        float4 e = probe_irradiance(buf, probe_index(dims, c), n);
        float w = t.x * t.y * t.z * side * e.w;
        light += e.rgb * w;
        total += w;
    }
    if (total < 1e-4)
        return false;
    light /= total;
    return true;
}
