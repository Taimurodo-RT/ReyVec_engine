// Сцена «3D», проход «кусочки моделей» (Кл.1): видеокарта сама решает, какие куски
// моделей из файлов рисовать. Перевод строка в строку функции draw_list из
// crates/reyvec-gpu/src/clusters.rs (процессор — эталон, там же тесты).
//
// На каждое окно списка рисования — одна команда VkDrawIndirectCommand (вершин, мест,
// первая вершина, первое место): вершины куска, если он виден, иначе нули. Проход
// «полигоны 3D» рисует весь список одним vkCmdDrawIndirect.
//
// Где что лежит (раздел моделей сцены, MESH_MODELS в include/space.slang): адрес буфера
// моделей (вершины, за ними куски по CLUSTER_WORDS слов с слова MESH_MODELS + 7), места
// моделей в сцене (SHAPE_INSTANCE_WORDS слов), задания в сцене по JOB_WORDS слов: место
// плюс 1 (бит NO_CONE — спиной не отбрасывать), первый кусок, сколько кусков, первое окно.
//
// Список — pc.edges: 4 слова заголовка (видно кусков, видно треугольников, два
// запасных), потом команды. Глаз — pc.eye, матрица камеры — MESH_VIEW_PROJ.

#include "include/space.slang"

static const uint CLUSTER_WORDS = 12;
static const uint JOB_WORDS = 4;
static const uint NO_CONE = 0x80000000u;
// Запас шара куска (MARGIN в clusters.rs).
static const float MARGIN = 1e-3;

// Строка `r` матрицы камеры раздела моделей (столбцы лежат подряд, как в to_clip у
// mesh3d.slang).
float4 view_row(uint at, uint r)
{
    uint m = at + MESH_VIEW_PROJ;
    return float4(asfloat(pc.scene[m + r]), asfloat(pc.scene[m + 4 + r]),
                  asfloat(pc.scene[m + 8 + r]), asfloat(pc.scene[m + 12 + r]));
}

// Плоскость, приведённая к единичной нормали (как planes в clusters.rs).
float4 unit_plane(float4 p)
{
    return p / max(length(p.xyz), 1e-12);
}

// Задание окна `slot` (job_of в clusters.rs): поиск делением пополам по первым окнам.
bool job_of(uint jobs, uint count, uint slot, out uint place, out uint cluster, out bool cone)
{
    place = 0;
    cluster = 0;
    cone = false;
    if (count == 0)
        return false;
    uint lo = 0;
    uint hi = count - 1;
    while (lo < hi)
    {
        uint mid = (lo + hi + 1) / 2;
        if (pc.scene[jobs + mid * JOB_WORDS + 3] <= slot)
            lo = mid;
        else
            hi = mid - 1;
    }
    uint j = jobs + lo * JOB_WORDS;
    uint first_slot = pc.scene[j + 3];
    if (slot < first_slot)
        return false;
    uint k = slot - first_slot;
    if (k >= pc.scene[j + 2])
        return false;
    place = pc.scene[j] & ~NO_CONE;
    cluster = pc.scene[j + 1] + k;
    cone = (pc.scene[j] & NO_CONE) == 0;
    return place > 0;
}

[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint at = pc.scene[7];
    if (at == 0)
        return;
    uint slots = pc.scene[at + MESH_MODELS + 6];
    uint slot = id.x;
    if (slot >= slots)
        return;
    uint* list = pc.edges;
    uint cmd = 4 + slot * 4;
    list[cmd] = 0;
    list[cmd + 1] = 0;
    list[cmd + 2] = 0;
    list[cmd + 3] = 0;

    uint place;
    uint cluster;
    bool cone;
    uint jobs = pc.scene[at + MESH_MODELS + 4];
    uint count = pc.scene[at + MESH_MODELS + 5];
    uint places = pc.scene[at + MESH_MODELS + 3];
    uint2 a = uint2(pc.scene[at + MESH_MODELS], pc.scene[at + MESH_MODELS + 1]);
    if (all(a == 0) || !job_of(jobs, count, slot, place, cluster, cone) || place > places)
        return;
    uint* models = bit_cast<uint*>(a);
    uint c = pc.scene[at + MESH_MODELS + 7] + cluster * CLUSTER_WORDS;
    float3 center = float3(asfloat(models[c]), asfloat(models[c + 1]), asfloat(models[c + 2]));
    float radius = asfloat(models[c + 3]);
    float3 axis = float3(asfloat(models[c + 4]), asfloat(models[c + 5]), asfloat(models[c + 6]));
    float cutoff = asfloat(models[c + 7]);
    uint first = models[c + 8];
    uint vertices = models[c + 9];

    // Место модели: столбцы поворота и сдвиг (model_point в include/space.slang).
    uint i = pc.scene[at + MESH_MODELS + 2] + (place - 1) * SHAPE_INSTANCE_WORDS;
    float3 c0 = float3(asfloat(pc.scene[i]), asfloat(pc.scene[i + 1]), asfloat(pc.scene[i + 2]));
    float3 c1 = float3(asfloat(pc.scene[i + 3]), asfloat(pc.scene[i + 4]), asfloat(pc.scene[i + 5]));
    float3 c2 = float3(asfloat(pc.scene[i + 6]), asfloat(pc.scene[i + 7]), asfloat(pc.scene[i + 8]));
    float3 shift = float3(asfloat(pc.scene[i + 9]), asfloat(pc.scene[i + 10]), asfloat(pc.scene[i + 11]));

    // visible в clusters.rs.
    float3 world = c0 * center.x + c1 * center.y + c2 * center.z + shift;
    float r = radius * (1.0 + MARGIN) + MARGIN;
    float4 r0 = view_row(at, 0);
    float4 r1 = view_row(at, 1);
    float4 r2 = view_row(at, 2);
    float4 r3 = view_row(at, 3);
    float4 planes[6] = { unit_plane(r3 + r0), unit_plane(r3 - r0), unit_plane(r3 + r1),
                         unit_plane(r3 - r1), unit_plane(r2), unit_plane(r3 - r2) };
    for (uint k = 0; k < 6; k++)
    {
        if (dot(planes[k].xyz, world) + planes[k].w < -r)
            return;
    }
    if (cone)
    {
        float3 d = world - pc.eye;
        float3 turned = c0 * axis.x + c1 * axis.y + c2 * axis.z;
        if (dot(d, turned) >= cutoff * length(d) + r)
            return;
    }
    list[cmd] = vertices;
    list[cmd + 1] = 1;
    list[cmd + 2] = first;
    list[cmd + 3] = MODEL_INSTANCE | place;
    InterlockedAdd(pc.edges[0], 1u);
    InterlockedAdd(pc.edges[1], vertices / 3);
}

// Файл нужен только как вычислительный; пиксельный шейдер для пары рисования — пустой
// (вершинный — общий из include/space.slang).
[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    return float4(0.0, 0.0, 0.0, 0.0);
}
