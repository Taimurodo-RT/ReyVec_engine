// Тени моделей из файлов через RT-ядра (Тр.1б): лучи по деревьям треугольников
// (crates/reyvec-gpu/src/rt_models.rs). Подключают shadow3d.slang (проход «тени 3D» и
// края) и shade3d.slang (освещение: край тени в полном разрешении, Тр.1в), только в
// вариантах с SPACE_RAY_QUERY. Перед подключением — space.slang.
#pragma once

// Тени моделей из файлов по их треугольникам (Тр.1б, crates/reyvec-gpu/src/rt_models.rs):
// есть ли на луче до света треугольник модели. Дерево держит места моделей кадра; хватает
// первого попадания. Тень резкая: попадание не говорит, насколько близко луч прошёл мимо
// края.
//
// Части с вырезом по прозрачности (листья, решётки, Мк.1) в дереве «непрозрачными» не
// помечены: попадание в них шейдер проверяет сам, по прозрачности текстуры в точке
// треугольника, как проход карт теней (mesh_shadow.slang). Номер экземпляра у таких частей —
// первая вершина части в буфере моделей.
// Число половинной точности из 16 бит битами, без f16tof32: тот требует от устройства
// shaderFloat16/shaderInt16 (как shadow_half в mesh_shadow.slang).
float model_ray_half(uint h)
{
    float sign = (h & 0x8000u) != 0 ? -1.0 : 1.0;
    uint e = (h >> 10) & 0x1fu;
    uint m = h & 0x3ffu;
    if (e == 0)
        return sign * float(m) * (1.0 / 16777216.0);
    if (e == 31)
        return sign * 65504.0;
    return sign * asfloat(((e + 112u) << 23) | (m << 13));
}

bool model_ray_cutout_keeps(uint at, uint first, uint primitive, float2 bary)
{
    uint2 a = uint2(pc.scene[at + MESH_MODELS], pc.scene[at + MESH_MODELS + 1]);
    if (all(a == 0))
        return true;
    uint* models = bit_cast<uint*>(a);
    uint v = (first + primitive * 3) * MESH_VERTEX_WORDS;
    uint word = models[v + 3];
    uint material = (word & 0x80000000u) != 0 ? uint(unpack_mesh(uint2(0u, word)).y) : word;
    uint m = pc.scene[2] + min(material, max(pc.scene[3], 1) - 1) * MATERIAL_WORDS;
    uint flags = pc.scene[m + 3];
    uint cut = (flags >> MATERIAL_CUTOUT_SHIFT) & 0xffu;
    if (cut == 0 || (flags & MATERIAL_TEXTURED) == 0)
        return true;
    float2 uv = float2(0.0, 0.0);
    float w[3] = { 1.0 - bary.x - bary.y, bary.x, bary.y };
    for (uint k = 0; k < 3; k++)
    {
        uint t = models[v + k * MESH_VERTEX_WORDS + 4];
        uv += w[k] * float2(model_ray_half(t & 0xffffu), model_ray_half(t >> 16));
    }
    uint slot = NonUniformResourceIndex(pc.scene[m + 5]);
    float alpha = textures[slot].SampleLevel(field_sampler, uv, 0.0).a;
    return cutout_keeps(alpha, cut);
}

bool model_rays_blocked(float3 from, float3 dir, float far)
{
    uint at = pc.scene[7];
    if (at == 0)
        return false;
    uint2 a = uint2(pc.scene[at + MESH_MODEL_RAYS], pc.scene[at + MESH_MODEL_RAYS + 1]);
    if (a.x == 0 && a.y == 0)
        return false;
    RaytracingAccelerationStructure tlas = spirv_asm { result:$$RaytracingAccelerationStructure = OpConvertUToAccelerationStructureKHR $a };
    RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH> q;
    RayDesc r;
    r.Origin = from;
    r.Direction = dir;
    // Точка уже приподнята над поверхностью; ещё 2 см — чтобы гладкая нормаль модели из
    // плоских треугольников не давала точек тени на её же освещённой стороне.
    r.TMin = 0.02;
    r.TMax = far;
    q.TraceRayInline(tlas, RAY_FLAG_NONE, 0xff, r);
    while (q.Proceed())
    {
        if (q.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE
            && model_ray_cutout_keeps(at, q.CandidateInstanceID(), q.CandidatePrimitiveIndex(),
                                      q.CandidateTriangleBarycentrics()))
            q.CommitNonOpaqueTriangleHit();
    }
    return q.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
}
