// Сцена «3D», проход «пробы света» (Кр.3; процессорная часть — crates/reyvec-gpu/src/
// light_probes.rs, эталон — crates/reyvec-sdf/src/probes.rs): печёт свет в пробах сетки
// вокруг неподвижного. Группа из PROBE_RAYS потоков — одна проба, поток — один луч из неё.
// Луч, ушедший мимо всего, видит небо; попавший в форму — её освещённую точку: солнце
// (луч тени «да или нет»), свет неба и блик, как у отражений (shade_surface), без углов.
// Попавший в изнанку формы (проба внутри стены или под полом) считается и гасит пробу.
//
// Слова сцены (`pc.scene`) — отдельная сцена из неподвижных предметов с небом и записью
// сетки (ещё не готовой: свет неба в точках попадания — по небу, не по пробам). Пробы с
// pc.flags, их pc.gbuffer штук; пишутся в буфер проб из записи сетки.

#include "include/march.slang"
#include "include/shade3d.slang"
#include "include/trace3d.slang"

// Дальше лучи пробы не смотрят, м: за этим — небо.
static const float PROBE_FAR = 80.0;

groupshared float3 g_probe_sh[4][PROBE_RAYS];
groupshared uint g_probe_back[PROBE_RAYS];

float4 fs_main(VertexOut input) : SV_Target
{
    return float4(0.0, 0.0, 0.0, 0.0);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 group : SV_GroupID, uint3 thread : SV_GroupThreadID)
{
    uint a = probe_record();
    uint3 dims = probe_dims(a);
    uint index = pc.flags + group.x;
    uint k = thread.x;
    bool live = a != 0 && group.x < pc.gbuffer && index < dims.x * dims.y * dims.z;
    float3 radiance = float3(0.0, 0.0, 0.0);
    uint back = 0;
    if (live)
    {
        float3 p = probe_origin(a) + float3(probe_cell(dims, index)) * asfloat(pc.scene[a + 3]);
        float3 dir = probe_ray(k);
        bool plane;
        float3 normal;
        float2 hit = trace_eye(p, dir, PROBE_FAR, plane, normal);
        if (hit.x < 0.0)
            radiance = sky(dir);
        else
        {
            float3 at = p + dir * hit.x;
            if (!plane)
            {
                float mean;
                normal = normal_at(at, hit.x, false, mean);
            }
            if (dot(dir, normal) > 0.0)
                back = 1;
            else
            {
                float sun = 0.0;
                if (dot(normal, SUN) > 0.0 && (pc.scene[11] & SCENE_NO_SUN) == 0)
                    sun = occluded(at + normal * 0.02, SUN, 200.0) ? 0.0 : 1.0;
                float3 zero = float3(0.0, 0.0, 0.0);
                radiance = shade_surface(at, dir, hit.x, hit.y, normal, float4(sun, 1.0, 1.0, 1.0),
                                         zero, zero, int2(0, 0), -1, false);
            }
        }
    }
    float4 b = probe_sh1_basis(probe_ray(k));
    float weight = 4.0 * 3.14159265 / float(PROBE_RAYS);
    g_probe_sh[0][k] = radiance * (b.x * weight);
    g_probe_sh[1][k] = radiance * (b.y * weight);
    g_probe_sh[2][k] = radiance * (b.z * weight);
    g_probe_sh[3][k] = radiance * (b.w * weight);
    g_probe_back[k] = back;
    GroupMemoryBarrierWithGroupSync();
    if (!live || k != 0)
        return;
    float3 c[4] = { float3(0.0, 0.0, 0.0), float3(0.0, 0.0, 0.0), float3(0.0, 0.0, 0.0),
                    float3(0.0, 0.0, 0.0) };
    uint backs = 0;
    for (uint r = 0; r < PROBE_RAYS; r++)
    {
        for (uint i = 0; i < 4; i++)
            c[i] += g_probe_sh[i][r];
        backs += g_probe_back[r];
    }
    // Как probes::outside.
    float outside = saturate(1.0 - (float(backs) / float(PROBE_RAYS) - 0.1) * 4.0);
    uint* buf = probe_buffer(a);
    uint o = index * PROBE_FLOATS;
    for (uint i = 0; i < 4; i++)
    {
        buf[o + 3 * i] = asuint(c[i].x);
        buf[o + 3 * i + 1] = asuint(c[i].y);
        buf[o + 3 * i + 2] = asuint(c[i].z);
    }
    buf[o + 12] = asuint(outside);
}
