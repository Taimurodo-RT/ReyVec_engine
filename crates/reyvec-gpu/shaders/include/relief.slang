// Рельеф по карте высот (Кр.1): ровная поверхность выглядит мостовой. Перенос строка в
// строку из crates/reyvec-sdf/src/relief.rs (там тесты и объяснения). Перед подключением —
// space.slang (textures[], field_sampler, SUN).
//
// Картинка рельефа: цвет (sRGB) и высота 0…1 в прозрачности; уровни уменьшения — готовая
// размытая высота для тени (как в статье «Flat cobbles»: резкая тень давала чёрные рваные
// линии).

float relief_height(uint slot, float2 uv, float lod)
{
    return textures[NonUniformResourceIndex(slot)].SampleLevel(field_sampler, uv, lod).a;
}

// Как relief::relief_axes: оси поверхности по ближайшим мировым осям.
void relief_axes(float3 n, out float3 t, out float3 b)
{
    float3 a = abs(n);
    float3 t0 = (a.y >= a.x && a.y >= a.z) ? float3(1.0, 0.0, 0.0)
              : (a.x >= a.z ? float3(0.0, 0.0, 1.0) : float3(1.0, 0.0, 0.0));
    t = normalize(t0 - n * dot(n, t0));
    b = cross(n, t);
}

// Как relief::relief_steps.
uint relief_steps(float vz)
{
    return uint(round(lerp(40.0, 12.0, saturate(vz))));
}

struct ReliefHit
{
    float2 uv;
    float depth;
};

// Как relief::relief_march: шаги вдоль взгляда `v` (к глазу, в осях поверхности) внутрь
// рельефа, две поправки точки по линии между последними шагами.
ReliefHit relief_march(uint slot, float2 uv, float3 v, float scale, float lod)
{
    ReliefHit hit;
    float vz = max(v.z, 0.12);
    uint steps = relief_steps(vz);
    float2 delta = -v.xy / vz * scale;
    float step = 1.0 / float(steps);
    float2 prev = float2(0.0, 1.0 - relief_height(slot, uv, lod));
    hit.uv = uv;
    hit.depth = 0.0;
    if (prev.y <= 0.0)
        return hit;
    for (uint i = 1; i <= steps; i++)
    {
        float d = float(i) * step;
        float gap = 1.0 - relief_height(slot, uv + delta * d, lod) - d;
        if (gap <= 0.0)
        {
            float2 a = prev;
            float2 b = float2(d, gap);
            for (uint k = 0; k < 2; k++)
            {
                float w = a.y / (a.y - b.y);
                float dm = a.x + (b.x - a.x) * w;
                float gm = 1.0 - relief_height(slot, uv + delta * dm, lod) - dm;
                if (gm > 0.0)
                    a = float2(dm, gm);
                else
                    b = float2(dm, gm);
            }
            float w = a.y / (a.y - b.y);
            hit.depth = a.x + (b.x - a.x) * w;
            hit.uv = uv + delta * hit.depth;
            return hit;
        }
        prev = float2(d, gap);
    }
    hit.uv = uv + delta;
    hit.depth = 1.0;
    return hit;
}

// Как relief::SHADOW_STEPS и relief::relief_shadow: шаги от точки вверх к солнцу `l`
// по размытой высоте (уровень `lod`).
static const uint RELIEF_SHADOW_STEPS = 8;

float relief_shadow(uint slot, ReliefHit hit, float3 l, float scale, float lod)
{
    if (l.z <= 0.0)
        return 0.0;
    if (hit.depth <= 0.0)
        return 1.0;
    float2 delta = l.xy / max(l.z, 0.05) * scale;
    float lit = 1.0;
    for (uint i = 1; i <= RELIEF_SHADOW_STEPS; i++)
    {
        float rise = hit.depth * float(i) / float(RELIEF_SHADOW_STEPS);
        float d = hit.depth - rise;
        float surface = 1.0 - relief_height(slot, hit.uv + delta * rise, lod);
        float block = d - surface - 0.03;
        lit = min(lit, saturate(1.0 - block * 6.0));
    }
    return lit;
}

// Как relief::relief_normal.
float3 relief_normal(uint slot, float2 uv, float texel, float scale, float lod)
{
    float dx = relief_height(slot, uv + float2(texel, 0.0), lod) - relief_height(slot, uv - float2(texel, 0.0), lod);
    float dy = relief_height(slot, uv + float2(0.0, texel), lod) - relief_height(slot, uv - float2(0.0, texel), lod);
    float k = scale / (2.0 * texel);
    return normalize(float3(-dx * k, -dy * k, 1.0));
}

// Как relief::relief_sky.
float relief_sky(float height)
{
    return 0.35 + 0.65 * saturate(height / 0.6);
}

// Вид точки с рельефом: цвет, нормаль, доля солнца и неба.
struct ReliefLook
{
    float3 albedo;
    float3 normal;
    float sun;
    float sky;
};

// Точка `p` поверхности с нормалью `n`, взгляд `dir`; `ax`, `ay` — сдвиг луча к соседнему
// пикселю (как у surface_material). Слова материала `m`: 16 — картинка, 17 — её сторона в
// мире, 18 — высота рельефа (м), 19 — точек по стороне. Вдали (точка картинки меньше
// пикселя) шаги гаснут: там рельеф дают уровни уменьшения — нормаль и темнота щелей.
ReliefLook relief_look(uint m, float3 p, float3 n, float3 dir, float3 ax, float3 ay)
{
    uint slot = pc.scene[m + 16];
    float tile = max(asfloat(pc.scene[m + 17]), 1e-3);
    float depth = asfloat(pc.scene[m + 18]);
    float pixels = float(max(pc.scene[m + 19], 1u));
    float3 t, b;
    relief_axes(n, t, b);
    float2 uv = float2(dot(p, t), dot(p, b)) / tile;
    // Сколько метров поверхности в пикселе: соседний луч пересекается с той же плоскостью.
    float facing = min(dot(n, dir), -1e-4);
    float3 fx = ax - dir * (dot(n, ax) / facing);
    float3 fy = ay - dir * (dot(n, ay) / facing);
    float texels = max(length(fx), length(fy)) / tile * pixels;
    float lod = log2(max(texels, 1.0));
    float fade = saturate(4.0 - lod);
    float scale = depth / tile;
    float3 v = -dir;
    float3 vt = float3(dot(v, t), dot(v, b), dot(v, n));
    ReliefHit hit;
    hit.uv = uv;
    hit.depth = 0.0;
    if (fade > 0.0 && vt.z > 0.0)
        hit = relief_march(slot, uv, vt, scale * fade, lod);
    float texel = exp2(lod) / pixels;
    float3 nt = relief_normal(slot, hit.uv, texel, scale, lod);
    float3 lt = float3(dot(SUN, t), dot(SUN, b), dot(SUN, n));
    ReliefLook o;
    o.normal = normalize(t * nt.x + b * nt.y + n * nt.z);
    o.sun = fade > 0.0 ? lerp(1.0, relief_shadow(slot, hit, lt, scale * fade, lod + 2.0), fade) : 1.0;
    float4 c = textures[NonUniformResourceIndex(slot)].SampleLevel(field_sampler, hit.uv, lod);
    o.albedo = c.rgb;
    o.sky = relief_sky(c.a);
    return o;
}
