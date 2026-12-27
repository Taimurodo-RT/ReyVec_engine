// Сцена «3D», проход «пирамида глубины» (Кл.2): по глубине полигонов строится пирамида
// самых дальних глубин для отсева кусочков моделей, закрытых другими. Перевод строка в
// строку функции build из crates/reyvec-gpu/src/hiz.rs (процессор — эталон, там же тесты
// и описание слов буфера).
//
// Один вызов на уровень: pc.target — номер уровня. Уровень 0 читает картинку глубины
// (pc.cone, образцов MSAA — pc.meshes) и пишет заголовок, следующие — прошлый уровень.
// Буфер пирамиды — pc.edges, матрица камеры — MESH_VIEW_PROJ раздела моделей сцены.

#include "include/space.slang"

// Глубина полигонов в общем списке текстур: с образцами MSAA или без (как картинки
// полигонов в include/mesh.slang, ячейка одна, вид чтения — по числу образцов).
[[vk::binding(0, 0)]] Texture2DMS<float> depth_ms[];
[[vk::binding(0, 0)]] Texture2D<float> depth_one[];

static const uint HEADER_WORDS = 64;
static const uint MAX_LEVELS = 16;

uint2 frame_size()
{
    uint w;
    uint h;
    uint n;
    if (pc.meshes > 1)
        depth_ms[NonUniformResourceIndex(pc.cone)].GetDimensions(w, h, n);
    else
        depth_one[NonUniformResourceIndex(pc.cone)].GetDimensions(w, h);
    return uint2(w, h);
}

float depth_at(uint2 p, uint s)
{
    if (pc.meshes > 1)
        return depth_ms[NonUniformResourceIndex(pc.cone)].Load(int2(p), int(s));
    return depth_one[NonUniformResourceIndex(pc.cone)].Load(int3(int2(p), 0));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint* hiz = pc.edges;
    uint level = pc.target;
    uint2 size = frame_size();
    if (level == 0)
    {
        uint2 dims = max((size + 1) / 2, uint2(1, 1));
        if (all(id.xy == 0))
        {
            // Заголовок (как в build): уровни с округлением вверх до квадрата 1×1.
            uint at = pc.scene[7];
            hiz[1] = 0;
            hiz[2] = size.x;
            hiz[3] = size.y;
            for (uint k = 0; k < 16; k++)
                hiz[4 + k] = pc.scene[at + MESH_VIEW_PROJ + k];
            uint2 l = dims;
            uint first = HEADER_WORDS;
            uint count = 0;
            while (true)
            {
                hiz[20 + 2 * count] = first;
                hiz[21 + 2 * count] = l.x | (l.y << 16);
                first += l.x * l.y;
                count += 1;
                if (all(l == 1) || count == MAX_LEVELS)
                    break;
                l = (l + 1) / 2;
            }
            hiz[1] = count;
            hiz[0] = 1;
        }
        if (id.x >= dims.x || id.y >= dims.y)
            return;
        float far = 1e30;
        uint samples = max(pc.meshes, 1u);
        for (uint py = 2 * id.y; py < min(2 * id.y + 2, size.y); py++)
        {
            for (uint px = 2 * id.x; px < min(2 * id.x + 2, size.x); px++)
            {
                for (uint s = 0; s < samples; s++)
                    far = min(far, depth_at(uint2(px, py), s));
            }
        }
        hiz[HEADER_WORDS + id.y * dims.x + id.x] = asuint(far);
        return;
    }
    if (level >= hiz[1])
        return;
    uint dims = hiz[21 + 2 * level];
    uint lw = dims & 0xffff;
    uint lh = dims >> 16;
    if (id.x >= lw || id.y >= lh)
        return;
    uint pat = hiz[20 + 2 * (level - 1)];
    uint pdims = hiz[21 + 2 * (level - 1)];
    uint pw = pdims & 0xffff;
    uint ph = pdims >> 16;
    float far = 1e30;
    for (uint py = 2 * id.y; py < min(2 * id.y + 2, ph); py++)
    {
        for (uint px = 2 * id.x; px < min(2 * id.x + 2, pw); px++)
            far = min(far, asfloat(hiz[pat + py * pw + px]));
    }
    hiz[hiz[20 + 2 * level] + id.y * lw + id.x] = asuint(far);
}

// Файл нужен только как вычислительный; пиксельный шейдер для пары рисования — пустой
// (вершинный — общий из include/space.slang).
[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    return float4(0.0, 0.0, 0.0, 0.0);
}
