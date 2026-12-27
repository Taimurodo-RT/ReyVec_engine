// Объёмные формы (этап 7.2): примитивы, операции и стековая машина, которая выполняет
// программу формы. Зеркало crates/reyvec-sdf/src/shape3d.rs (Program::distance) — те же
// формулы и та же раскладка слов, менять вместе.
//
// Программа — слова подряд. Примитив (19 слов): команда (код 1 и вид в битах 8–15),
// материал, матрица «мир → форма» тремя строками по 4 числа (поворот и сдвиг), множитель
// расстояния (масштаб), 4 параметра. Биты 16–31 команды — сколько слов данных идёт после
// примитива: поле 2D-фигуры у выдавливания и вращения (7.7, раскладка — в
// crates/reyvec-sdf/src/profile2d.rs), заголовок поля слоя (7.18б, раскладка — в
// crates/reyvec-sdf/src/layer_field.rs). Операция (2 слова): код (2 — объединить, 3 —
// вырезать, 4 — пересечь) и ширина плавного перехода.
//
// Материал результата −1 — «только оценка» (7.18б): ближайшая часть — поле слоя за его
// полосой, расстояние там не больше настоящего, материала нет (тени не пишут полутень).

#include "textures.slang"
#include "counters.slang"

static const uint OP_PRIM = 1;
static const uint OP_UNION = 2;
static const uint OP_SUBTRACT = 3;
static const uint OP_INTERSECT = 4;
static const uint OP_SKIP = 5;

static const uint PRIM_SPHERE = 0;
static const uint PRIM_BOX = 1;
static const uint PRIM_CAPSULE = 2;
static const uint PRIM_CYLINDER = 3;
static const uint PRIM_TORUS = 4;
static const uint PRIM_PLANE = 5;
static const uint PRIM_EXTRUDE = 6;
static const uint PRIM_REVOLVE = 7;
static const uint PRIM_FIELD = 8;
static const uint PRIM_BRICK = 9;
static const uint PRIM_CONE = 10;

static const uint PRIM_WORDS = 19;
static const uint FIELD_HEADER_WORDS = 8;
// Слов данных у поля слоя: номер картинки поля, номер картинки материалов, угол (x, y),
// шаг, nx | ny << 16, прямоугольник фигуры (4), 2 запасных (shape3d::FIELD_PRIM_WORDS).
static const uint FIELD_PRIM_WORDS = 12;
// Слов данных у кирпича поля (8.15): номер картинки, угол сетки (3), шаг, nx | ny << 16,
// nz, 1 запасное (brick3d::BRICK_PRIM_WORDS).
static const uint BRICK_PRIM_WORDS = 8;
static const uint OP_WORDS = 2;
// Слов на границу части (OP_SKIP, М.1): команда, середина шара, радиус, ширина шва.
static const uint SKIP_WORDS = 6;
static const uint SDF_STACK = 8;

float sd3_sphere(float3 p, float r)
{
    return length(p) - r;
}

float sd3_box(float3 p, float3 half_size, float round)
{
    float3 q = abs(p) - half_size + round;
    return length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - round;
}

float sd3_capsule(float3 p, float half_height, float r)
{
    float y = clamp(p.y, -half_height, half_height);
    return length(p - float3(0.0, y, 0.0)) - r;
}

float sd3_cylinder(float3 p, float half_height, float r, float round)
{
    float2 d = float2(length(p.xz) - r + round, abs(p.y) - half_height + round);
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - round;
}

float sd3_torus(float3 p, float big, float small)
{
    return length(float2(length(p.xz) - big, p.y)) - small;
}

// Усечённый конус вдоль Y (М.0б): половина высоты, радиусы внизу и вверху, скругление.
// Зеркало shape3d::sd_cone (sdCappedCone Иниго Килеса, уменьшен на round и раздут).
float sd3_cone(float3 p, float half_height, float r1, float r2, float round)
{
    float h = max(half_height - round, 0.0);
    r1 = max(r1 - round, 0.0);
    r2 = max(r2 - round, 0.0);
    float2 q = float2(length(p.xz), p.y);
    float2 k1 = float2(r2, h);
    float2 k2 = float2(r2 - r1, 2.0 * h);
    float2 ca = float2(q.x - min(q.x, q.y < 0.0 ? r1 : r2), abs(q.y) - h);
    float2 cb = q - k1 + k2 * clamp(dot(k1 - q, k2) / max(dot(k2, k2), 1e-12), 0.0, 1.0);
    float s = (cb.x < 0.0 && ca.y < 0.0) ? -1.0 : 1.0;
    return s * sqrt(min(dot(ca, ca), dot(cb, cb))) - round;
}

float sd3_plane(float3 p, float3 n, float offset)
{
    return dot(p, n) - offset;
}

// Расстояние до 2D-фигуры по её запечённому полю с слова `at` (зеркало field_distance
// в profile2d.rs): внутри сетки — смесь четырёх соседних точек, снаружи — оценка снизу
// от края сетки и от прямоугольника фигуры.
float sd2_field(uint* code, uint at, float2 p)
{
    float2 corner = float2(asfloat(code[at]), asfloat(code[at + 1]));
    float cell = asfloat(code[at + 2]);
    uint nx = code[at + 3] & 0xffff;
    uint ny = code[at + 3] >> 16;
    float2 g = (p - corner) / cell - 0.5;
    float2 top = float2(float(nx) - 1.0, float(ny) - 1.0);
    float2 gc = clamp(g, float2(0.0, 0.0), top);
    float e = length(g - gc) * cell;
    float2 i0 = min(floor(gc), top - 1.0);
    float2 t = gc - i0;
    uint base = at + FIELD_HEADER_WORDS + uint(i0.y) * nx + uint(i0.x);
    float v = lerp(lerp(asfloat(code[base]), asfloat(code[base + 1]), t.x),
                   lerp(asfloat(code[base + nx]), asfloat(code[base + nx + 1]), t.x), t.y);
    if (e > 0.0)
    {
        float2 lo = float2(asfloat(code[at + 4]), asfloat(code[at + 5]));
        float2 hi = float2(asfloat(code[at + 6]), asfloat(code[at + 7]));
        float to_box = length(max(max(lo - p, p - hi), 0.0));
        float vp = max(v, 0.0);
        return max(sqrt(e * e + vp * vp), to_box);
    }
    return v;
}

// Точка `p` на сетке поля слоя (угол `corner`, клетка `cell`, nx × ny точек): где брать в
// картинке (uv, края прижаты) и `e` — насколько точка за краем сетки (0 — внутри).
float2 layer_uv(float2 p, float2 corner, float cell, uint nx, uint ny, out float e)
{
    float2 g = (p - corner) / cell - 0.5;
    float2 top = float2(float(nx) - 1.0, float(ny) - 1.0);
    float2 gc = clamp(g, float2(0.0, 0.0), top);
    e = length(g - gc) * cell;
    return (gc + 0.5) / float2(float(nx), float(ny));
}

// Ближайшая к `p` точка сетки поля слоя (для картинки номеров материалов).
int2 layer_cell(float2 p, float2 corner, float cell, uint nx, uint ny)
{
    int2 ij = int2(floor(max((p - corner) / cell, 0.0)));
    return min(ij, int2(int(nx) - 1, int(ny) - 1));
}

// Расстояние до фигур обоих слоёв поля слоя (7.18б, 7.18в) по заголовку с слова `at` и
// картинке из общего списка (зеркало LayerField::distance2 в layer_field.rs): x — первый
// слой, y — второй. Внутри сетки — линейная смесь четырёх точек картинки (samplers[0]:
// линейный, края прижаты); снаружи — оценка снизу от ближайшей точки края сетки и, если
// задан, от прямоугольника фигуры. Значения обрезаны полосой `band`: где поле не ближе
// band − клетка, это только оценка (`estimate`), настоящая поверхность может быть дальше.
float2 sd2_layer(uint* code, uint at, float2 p, float band, out bool2 estimate)
{
    count_field();
    uint slot = code[at];
    float2 corner = float2(asfloat(code[at + 2]), asfloat(code[at + 3]));
    float cell = asfloat(code[at + 4]);
    uint size = code[at + 5];
    float e;
    float2 uv = layer_uv(p, corner, cell, size & 0xffff, size >> 16, e);
    float2 v = textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], uv, 0.0).xy;
    estimate = v >= band - cell;
    if (e > 0.0)
    {
        float2 vp = max(v, 0.0);
        float2 d = sqrt(e * e + vp * vp);
        float2 lo = float2(asfloat(code[at + 6]), asfloat(code[at + 7]));
        float2 hi = float2(asfloat(code[at + 8]), asfloat(code[at + 9]));
        // Пустой прямоугольник (lo > hi) — прямоугольника нет (поле уровня, 7.18в).
        if (lo.x <= hi.x && lo.y <= hi.y)
            d = max(d, length(max(max(lo - p, p - hi), 0.0)));
        return d;
    }
    return v;
}

// Ближе этого к форме поля слоя (в её координатах) материал первого слоя берётся из
// картинки номеров (LayerField::MATERIAL_NEAR); дальше он не нужен.
static const float LAYER_MATERIAL_NEAR = 0.05;

// Номер материала первого слоя поля слоя в ближайшей к `p` точке сетки: картинка номеров
// R16_UNORM (номер / 65535) в ячейке `mslot` (зеркало LayerField::material_at).
// `mslot` — слово заголовка: ячейка картинки + 1, 0 — картинки нет.
float layer_material(uint* code, uint at, uint mslot, float2 p)
{
    count_material();
    float2 corner = float2(asfloat(code[at + 2]), asfloat(code[at + 3]));
    float cell = asfloat(code[at + 4]);
    uint size = code[at + 5];
    int2 ij = layer_cell(p, corner, cell, size & 0xffff, size >> 16);
    float id = textures[NonUniformResourceIndex(mslot - 1)].Load(int3(ij, 0)).x;
    return floor(id * 65535.0 + 0.5);
}

// «Кирпич поля» (8.15): число объёмной сетки расстояний модели в точке `q` (координаты
// модели), без отступа внутрь. Зеркало Brick::sample в crates/reyvec-sdf/src/brick3d.rs.
// Картинка R16_SFLOAT шириной nx и высотой ny · nz (слои Z друг под другом): два
// сглаженных чтения соседних слоёв и смесь между ними. Точка внутри слоя прижата к
// крайним точкам сетки, поэтому чтение не залезает в соседний слой. За сеткой — оценка
// снизу от её края.
float sd3_brick(uint* code, uint at, float3 q)
{
    count_field();
    uint slot = code[at];
    float3 corner = float3(asfloat(code[at + 1]), asfloat(code[at + 2]), asfloat(code[at + 3]));
    float cell = asfloat(code[at + 4]);
    uint nx = code[at + 5] & 0xffff;
    uint ny = code[at + 5] >> 16;
    uint nz = code[at + 6];
    float3 g = (q - corner) / cell - 0.5;
    float3 top = float3(float(nx) - 1.0, float(ny) - 1.0, float(nz) - 1.0);
    float3 gc = clamp(g, float3(0.0, 0.0, 0.0), top);
    float e = length(g - gc) * cell;
    float z0 = min(floor(gc.z), top.z - 1.0);
    float tz = gc.z - z0;
    float2 inv = 1.0 / float2(float(nx), float(ny * nz));
    float2 uv = float2(gc.x + 0.5, gc.y + 0.5 + z0 * float(ny)) * inv;
    float a = textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], uv, 0.0).x;
    float b = textures[NonUniformResourceIndex(slot)].SampleLevel(
        samplers[0], uv + float2(0.0, float(ny) * inv.y), 0.0).x;
    float v = lerp(a, b, tz);
    if (e > 0.0)
    {
        float vp = max(v, 0.0);
        return sqrt(e * e + vp * vp);
    }
    return v;
}

// Выдавливание: d2 — расстояние до 2D-фигуры в точке (x, y), толщина ±half по Z.
float sd3_extrude(float3 p, float d2, float half_depth, float round)
{
    float2 w = float2(d2 + round, abs(p.z) - half_depth + round);
    return length(max(w, 0.0)) + min(max(w.x, w.y), 0.0) - round;
}

float op3_union(float a, float b, float k)
{
    if (k <= 0.0)
        return min(a, b);
    float h = saturate(0.5 + 0.5 * (b - a) / k);
    return lerp(b, a, h) - k * h * (1.0 - h);
}

float op3_subtract(float a, float b, float k)
{
    return -op3_union(-a, b, k);
}

float op3_intersect(float a, float b, float k)
{
    return -op3_union(-a, -b, k);
}

// Один примитив, записанный с слова `i`: расстояние (уже с масштабом) и материал.
float2 sdf_primitive(uint* code, uint i, float3 p)
{
    count_prim();
    uint kind = (code[i] >> 8) & 0xff;
    float material = float(code[i + 1]);
    float4 r0 = float4(asfloat(code[i + 2]), asfloat(code[i + 3]), asfloat(code[i + 4]), asfloat(code[i + 5]));
    float4 r1 = float4(asfloat(code[i + 6]), asfloat(code[i + 7]), asfloat(code[i + 8]), asfloat(code[i + 9]));
    float4 r2 = float4(asfloat(code[i + 10]), asfloat(code[i + 11]), asfloat(code[i + 12]), asfloat(code[i + 13]));
    float3 q = float3(dot(r0.xyz, p) + r0.w, dot(r1.xyz, p) + r1.w, dot(r2.xyz, p) + r2.w);
    float scale = asfloat(code[i + 14]);
    float4 a = float4(asfloat(code[i + 15]), asfloat(code[i + 16]), asfloat(code[i + 17]), asfloat(code[i + 18]));
    float d;
    if (kind == PRIM_SPHERE)
        d = sd3_sphere(q, a.x);
    else if (kind == PRIM_BOX)
        d = sd3_box(q, a.xyz, a.w);
    else if (kind == PRIM_CAPSULE)
        d = sd3_capsule(q, a.x, a.y);
    else if (kind == PRIM_CYLINDER)
        d = sd3_cylinder(q, a.x, a.y, a.z);
    else if (kind == PRIM_TORUS)
        d = sd3_torus(q, a.x, a.y);
    else if (kind == PRIM_EXTRUDE)
        d = sd3_extrude(q, sd2_field(code, i + PRIM_WORDS, q.xy), a.x, a.y);
    else if (kind == PRIM_REVOLVE)
        d = sd2_field(code, i + PRIM_WORDS, float2(length(q.xz) - a.x, q.y));
    else if (kind == PRIM_FIELD)
    {
        // Поле слоя (7.18б, 7.18в): a.x — половина толщины, a.y — скругление рёбер,
        // a.z — половина толщины второго слоя (0 — его нет; середина по Z и материал — в
        // словах 10 и 11 заголовка), a.w — полоса B. Зеркало LayerField::sample.
        uint at = i + PRIM_WORDS;
        bool2 estimate;
        float2 d2 = sd2_layer(code, at, q.xy, a.w, estimate);
        d = sd3_extrude(q, d2.x, a.x, a.y);
        bool est = estimate.x;
        bool first = true;
        if (a.z > 0.0)
        {
            float3 qs = float3(q.xy, q.z - asfloat(code[at + 10]));
            float ds = sd3_extrude(qs, d2.y, a.z, a.y);
            if (ds < d)
            {
                d = ds;
                est = estimate.y;
                first = false;
                material = float(code[at + 11]);
            }
        }
        uint mslot = code[at + 1];
        if (est)
            material = -1.0;
        else if (first && mslot != 0 && d < LAYER_MATERIAL_NEAR)
            material = layer_material(code, at, mslot, q.xy);
    }
    else if (kind == PRIM_BRICK)
        d = sd3_brick(code, i + PRIM_WORDS, q) + a.x;
    else if (kind == PRIM_CONE)
        d = sd3_cone(q, a.x, a.y, a.z, a.w);
    else
        d = sd3_plane(q, a.xyz, a.w);
    return float2(d * scale, material);
}

// Поле уровня (7.18д3): объект, чья программа — один примитив «поле слоя» без поворота,
// масштаба и прямоугольника фигуры (отбор — shape3d::Program::level_field). Начало его
// программы — слово 13 заголовка сцены, одно у всех потоков: слова читаются без цепочки
// «список → объект → программа», без матрицы и лестницы видов, картинка — без
// NonUniformResourceIndex. Расчёт тот же, что у ветки PRIM_FIELD в sdf_primitive (тот же
// ответ до бита), кроме материала первого слоя вблизи формы: вместо чтения картинки
// номеров — LAYER_MATERIAL_LOOKUP (номер читает вызывающий в точке попадания,
// level_field_material). Он не меньше нуля: тени видят настоящую форму, как раньше.
static const float LAYER_MATERIAL_LOOKUP = 65536.0;

float2 level_field_near(uint* code, uint i, float3 p)
{
    count_field();
    float material = float(code[i + 1]);
    float3 q = p + float3(asfloat(code[i + 5]), asfloat(code[i + 9]), asfloat(code[i + 13]));
    float4 a = float4(asfloat(code[i + 15]), asfloat(code[i + 16]), asfloat(code[i + 17]), asfloat(code[i + 18]));
    uint at = i + PRIM_WORDS;
    uint slot = code[at];
    float2 corner = float2(asfloat(code[at + 2]), asfloat(code[at + 3]));
    float cell = asfloat(code[at + 4]);
    uint size = code[at + 5];
    float e;
    float2 uv = layer_uv(q.xy, corner, cell, size & 0xffff, size >> 16, e);
    float2 v = textures[slot].SampleLevel(samplers[0], uv, 0.0).xy;
    bool2 estimate = v >= a.w - cell;
    float2 d2 = v;
    if (e > 0.0)
    {
        float2 vp = max(v, 0.0);
        d2 = sqrt(e * e + vp * vp);
    }
    float d = sd3_extrude(q, d2.x, a.x, a.y);
    bool est = estimate.x;
    bool first = true;
    if (a.z > 0.0)
    {
        float3 qs = float3(q.xy, q.z - asfloat(code[at + 10]));
        float ds = sd3_extrude(qs, d2.y, a.z, a.y);
        if (ds < d)
        {
            d = ds;
            est = estimate.y;
            first = false;
            material = float(code[at + 11]);
        }
    }
    if (est)
        material = -1.0;
    else if (first && code[at + 1] != 0 && d < LAYER_MATERIAL_NEAR)
        material = LAYER_MATERIAL_LOOKUP;
    return float2(d, material);
}

// Номер материала первого слоя поля уровня в точке `p` мира (вместо LAYER_MATERIAL_LOOKUP,
// который вернул level_field_near в этой точке): то же, что layer_material.
float level_field_material(uint* code, uint i, float3 p)
{
    count_material();
    uint at = i + PRIM_WORDS;
    float2 q = p.xy + float2(asfloat(code[i + 5]), asfloat(code[i + 9]));
    float2 corner = float2(asfloat(code[at + 2]), asfloat(code[at + 3]));
    float cell = asfloat(code[at + 4]);
    uint size = code[at + 5];
    int2 ij = layer_cell(q, corner, cell, size & 0xffff, size >> 16);
    float id = textures[code[at + 1] - 1].Load(int3(ij, 0)).x;
    return floor(id * 65535.0 + 0.5);
}

// Граница части (М.1, слова OP_SKIP с `i`): true, если часть итог объединения не
// изменит; `outside` — расстояние до шара части. `near` — наименьший из итогов объединений, с которыми
// сравнивает часть: если точка от шара не ближе него плюс ширина шва, вместо части на
// стек кладётся расстояние до шара (shape3d::op::SKIP).
bool skip_part(uint* code, uint i, float3 p, float near, out float outside)
{
    float3 c = float3(asfloat(code[i + 1]), asfloat(code[i + 2]), asfloat(code[i + 3]));
    outside = length(p - c) - asfloat(code[i + 4]);
    return outside >= near + asfloat(code[i + 5]);
}

// Список команд кирпича (С.0ж): 16-битное число `k` с адреса `base`.
uint bricks_half(uint* code, uint base, uint k)
{
    return (code[base + (k >> 1)] >> ((k & 1u) * 16u)) & 0xffffu;
}

// Откуда интерпретатор берёт команды: подряд `len` слов с `start` или, у модели
// кирпичами, по списку кирпича (`listed`): номера команд с `data + list + 1` (их `count`),
// адрес команды — `program + code[commands + номер]`. Список читает только машина со
// стеком (sdf_program), и зовёт её одно место (sdf_object): своя копия интерпретатора для
// кирпичей вдвое удлиняла сборку шейдеров (С.0ж, CI 2026-12-16).
struct SdfWalk
{
    uint start;
    uint len;
    bool listed;
    uint data;
    uint list;
    uint count;
    uint commands;
    uint program;
};

SdfWalk sdf_walk(uint start, uint len)
{
    SdfWalk w;
    w.start = start;
    w.len = len;
    w.listed = false;
    w.data = 0;
    w.list = 0;
    w.count = 0;
    w.commands = 0;
    w.program = 0;
    return w;
}

// Адрес `k`-й команды списка (с 1).
uint sdf_walk_at(uint* code, SdfWalk w, uint k)
{
    return w.program + code[w.commands + bricks_half(code, w.data, w.list + k)];
}

// Расстояние до формы (x) и материал ближайшей части (y, номер как float) по программе
// из `len` слов, начиная с `start` (или по списку кирпича, см. SdfWalk).
float2 sdf_program(uint* code, SdfWalk walk, float3 p)
{
    float2 stack[SDF_STACK];
    int top = 0;
    uint k = 1;
    uint i = walk.listed ? sdf_walk_at(code, walk, 1) : walk.start;
    uint end = walk.start + walk.len;
    while (walk.listed ? k <= walk.count : i < end)
    {
        uint from = i;
        uint word = code[i];
        uint op = word & 0xff;
        if (op == OP_PRIM)
        {
            float2 s = sdf_primitive(code, i, p);
            if (top < int(SDF_STACK))
                stack[top] = s;
            top++;
            i += PRIM_WORDS + (word >> 16);
        }
        else if (op == OP_SKIP)
        {
            // Граница части (М.1): сравниваем с наименьшим из `count` итогов на вершине.
            int count = int((word >> 8) & 0xff);
            float d = 0.0;
            bool skip = false;
            if (count > 0 && top >= count && top < int(SDF_STACK))
            {
                float near = stack[top - 1].x;
                for (int k = 2; k <= count; k++)
                    near = min(near, stack[top - k].x);
                skip = !walk.listed && skip_part(code, i, p, near, d);
            }
            i += SKIP_WORDS;
            if (skip)
            {
                stack[top] = float2(d, 0.0);
                top++;
                i += word >> 16;
            }
        }
        else
        {
            // Неизвестная команда — испорченная программа: дальше не читаем.
            if (op < OP_UNION || op > OP_INTERSECT)
                break;
            float k = asfloat(code[i + 1]);
            top--;
            float2 b = stack[max(top, 0)];
            float2 a = stack[max(top - 1, 0)];
            float d;
            if (op == OP_UNION)
                d = op3_union(a.x, b.x, k);
            else if (op == OP_SUBTRACT)
                d = op3_subtract(a.x, b.x, k);
            else
                d = op3_intersect(a.x, b.x, k);
            // Материал: у объединения — ближайшей части, иначе — основы.
            float material = (op == OP_UNION && b.x < a.x) ? b.y : a.y;
            stack[max(top - 1, 0)] = float2(d, material);
            i += OP_WORDS;
        }
        // По списку кирпича — следующая команда списка (пропусков частей в нём нет).
        if (walk.listed)
        {
            k++;
            i = k <= walk.count ? sdf_walk_at(code, walk, k) : from;
        }
    }
    return top > 0 ? stack[0] : float2(1e9, 0.0);
}


// То же для программы, где ждёт операции не больше одной формы (7.6т): цепочка «форма,
// форма, операция, форма, операция…» — объединение и пересечение списком, вырезание.
// Таких почти все. Стек машины видеокарта держит в медленной памяти, а здесь он не нужен:
// хватает итога `acc` и следующей формы `next` в регистрах. Признак — флаг объекта
// OBJECT_CHAIN, его ставит упаковка сцены на процессоре (shape3d::Program::chain).
float2 sdf_chain(uint* code, uint start, uint len, float3 p)
{
    float2 acc = float2(1e9, 0.0);
    float2 next = float2(1e9, 0.0);
    bool first = true;
    uint i = start;
    uint end = start + len;
    while (i < end)
    {
        uint word = code[i];
        uint op = word & 0xff;
        if (op == OP_PRIM)
        {
            float2 s = sdf_primitive(code, i, p);
            if (first)
                acc = s;
            else
                next = s;
            first = false;
            i += PRIM_WORDS + (word >> 16);
        }
        else if (op == OP_SKIP)
        {
            // Здесь итог один — acc.
            float d = 0.0;
            bool skip = !first && ((word >> 8) & 0xff) != 0 && skip_part(code, i, p, acc.x, d);
            i += SKIP_WORDS;
            if (skip)
            {
                next = float2(d, 0.0);
                i += word >> 16;
            }
        }
        else
        {
            if (op < OP_UNION || op > OP_INTERSECT)
                break;
            float k = asfloat(code[i + 1]);
            float d;
            if (op == OP_UNION)
                d = op3_union(acc.x, next.x, k);
            else if (op == OP_SUBTRACT)
                d = op3_subtract(acc.x, next.x, k);
            else
                d = op3_intersect(acc.x, next.x, k);
            float material = (op == OP_UNION && next.x < acc.x) ? next.y : acc.y;
            acc = float2(d, material);
            i += OP_WORDS;
        }
    }
    return acc;
}

// Модель кирпичами со своими списками команд (С.0ж, docs/roadmap/isoclay.md): зеркало
// brick_lists::packed_distance. Слова с `start` — упаковка BrickLevels::pack: заголовок
// BRICKS_HEADER_WORDS (размеров, где адреса команд, где программа), по BRICKS_LEVEL_WORDS
// на размер кирпичей (угол решётки, сторона, кирпичей по осям, полоса, где кирпичи, адреса
// списков, списки), потом данные размеров, адреса команд и программа модели. Кирпич по 16
// бит: старший бит — пустой (в младших — сколько пустых до непустого), иначе номер списка;
// список по 16 бит: длина (старший бит — цепочка), номера команд. Кирпич считает только
// свои команды; в полосе ответ равен полю модели, дальше — оценка с материалом −1. Если
// оценка ближе `near` (тени и углы считают полутень по настоящему расстоянию), спрашиваем
// следующий размер — в 4 раза крупнее (полоса тоже полкирпича).
static const uint BRICKS_HEADER_WORDS = 4; // как brick_lists::HEADER_WORDS
static const uint BRICKS_LEVEL_WORDS = 10; // как brick_lists::LEVEL_WORDS

// Кирпич размера с заголовком `h` под точкой `p` (как brick_lists::packed_level до
// расчёта списка): `true` — ответ уже в `r` (вне решётки или пустой кирпич), иначе список
// в `walk`.
bool bricks_cell(uint* code, uint start, uint h, float3 p, inout SdfWalk walk, out float reach, out float2 r)
{
    float3 origin = float3(asfloat(code[h]), asfloat(code[h + 1]), asfloat(code[h + 2]));
    float side = asfloat(code[h + 3]);
    uint packed = code[h + 4];
    int3 dims = int3(int(packed & 1023u), int((packed >> 10) & 1023u), int(packed >> 20));
    reach = asfloat(code[h + 5]);
    r = float2(1e9, -1.0);
    int3 c = int3(floor((p - origin) / side));
    if (any(c < int3(0)) || any(c >= dims))
    {
        // Вне решётки: до неё плюс полоса (решётка шире коробки модели на полосу).
        float3 hi = origin + float3(dims) * side;
        r = float2(length(max(max(origin - p, p - hi), 0.0)) + reach, -1.0);
        return true;
    }
    uint cells = start + code[h + 6];
    uint table = start + code[h + 7];
    uint data = start + code[h + 8];
    uint i = uint(c.x + dims.x * (c.y + dims.y * c.z));
    uint cell = bricks_half(code, cells, i);
    if ((cell & 0x8000u) != 0)
    {
        r = float2(max(reach, (float(cell & 0x7fffu) - 1.0) * side), -1.0);
        return true;
    }
    uint list = code[table + cell];
    uint head = bricks_half(code, data, list);
    walk.listed = true;
    walk.data = data;
    walk.list = list;
    walk.count = head & 0x7fffu; // старший бит (цепочка) шейдеру не нужен, см. SdfWalk
    return false;
}

#ifdef REYVEC_SOLID
// Какая деталь (примитив) дала материал в точке `p` (Мт.2, сплошной материал в осях
// детали): адрес первого слова её команды, 0xffffffff — ответ дала граница пропущенной
// части. Тот же обход, что у sdf_program (по программе или по списку кирпича, Мт.4), и то
// же правило, что у материала: у объединения — ближайшей части, иначе — основы. Зеркало
// shape3d::listed_part / Program::part_at. Только в вариантах со сплошными материалами.
// Бит 31 у детали на стеке — срез (Мт.3, как shape3d::part_combine): у вычитания
// поверхность дал вырез (−b > a), у пересечения — вторая часть (b > a), у объединения —
// что было у ближайшей. Граница пропущенной части — 0x7fffffff.
uint sdf_part(uint* code, SdfWalk walk, float3 p, out bool cut)
{
    float dist[SDF_STACK];
    uint part[SDF_STACK];
    int top = 0;
    uint k = 1;
    uint i = walk.listed ? sdf_walk_at(code, walk, 1) : walk.start;
    uint end = walk.start + walk.len;
    while (walk.listed ? k <= walk.count : i < end)
    {
        uint from = i;
        uint word = code[i];
        uint op = word & 0xff;
        if (op == OP_PRIM)
        {
            float2 s = sdf_primitive(code, i, p);
            if (top < int(SDF_STACK))
            {
                dist[top] = s.x;
                part[top] = i;
            }
            top++;
            i += PRIM_WORDS + (word >> 16);
        }
        else if (op == OP_SKIP)
        {
            int count = int((word >> 8) & 0xff);
            float d = 0.0;
            bool skip = false;
            if (count > 0 && top >= count && top < int(SDF_STACK))
            {
                float near = dist[top - 1];
                for (int n = 2; n <= count; n++)
                    near = min(near, dist[top - n]);
                skip = !walk.listed && skip_part(code, i, p, near, d);
            }
            i += SKIP_WORDS;
            if (skip)
            {
                dist[top] = d;
                part[top] = 0x7fffffffu;
                top++;
                i += word >> 16;
            }
        }
        else
        {
            if (op < OP_UNION || op > OP_INTERSECT)
                break;
            float s = asfloat(code[i + 1]);
            top--;
            int b = max(top, 0);
            int a = max(top - 1, 0);
            float d;
            if (op == OP_UNION)
                d = op3_union(dist[a], dist[b], s);
            else if (op == OP_SUBTRACT)
                d = op3_subtract(dist[a], dist[b], s);
            else
                d = op3_intersect(dist[a], dist[b], s);
            uint winner = (op == OP_UNION && dist[b] < dist[a]) ? part[b] : part[a];
            if ((op == OP_SUBTRACT && -dist[b] > dist[a]) || (op == OP_INTERSECT && dist[b] > dist[a]))
                winner |= 0x80000000u;
            dist[a] = d;
            part[a] = winner;
            i += OP_WORDS;
        }
        if (walk.listed)
        {
            k++;
            i = k <= walk.count ? sdf_walk_at(code, walk, k) : from;
        }
    }
    uint r = top > 0 ? part[0] : 0x7fffffffu;
    cut = (r >> 31) != 0;
    r &= 0x7fffffffu;
    return r == 0x7fffffffu ? 0xffffffffu : r;
}

// Деталь в точке `p` у объекта со словами с `start` (как sdf_object): у модели
// кирпичами (Мт.4) — по списку того размера кирпичей, где `p` в полосе поля модели.
// `cut` — точка на грани выреза (Мт.3).
uint sdf_object_part(uint* code, uint start, uint len, bool bricks, float3 p, out bool cut)
{
    cut = false;
    SdfWalk walk = sdf_walk(start, len);
    if (!bricks)
        return sdf_part(code, walk, p, cut);
    uint levels = code[start];
    walk.commands = start + code[start + 1];
    walk.program = start + code[start + 2];
    for (uint l = 0; l < levels; l++)
    {
        float reach = 0.0;
        float2 r;
        if (bricks_cell(code, start, start + BRICKS_HEADER_WORDS + l * BRICKS_LEVEL_WORDS, p, walk, reach, r))
            continue;
        r = sdf_program(code, walk, p);
        if (abs(r.x) < reach)
            return sdf_part(code, walk, p, cut);
    }
    return 0xffffffffu;
}
#endif

// Расстояние и материал объекта сцены с программой `len` слов с `start`: один примитив
// напрямую, цепочка (`chain`, 7.6т) или машина со стеком; модель кирпичами (`bricks`,
// С.0ж) — по размерам кирпичей, пока ответ — оценка ближе `near`. Единственное место,
// где шейдер зовёт интерпретаторы программ: каждый вызов — своя копия кода.
float2 sdf_object(uint* code, uint start, uint len, bool chain, bool bricks, float3 p, float near)
{
    uint head = code[start];
    // Объект из одного примитива (шар, коробка, пол — их большинство) считается
    // напрямую: без стека машины, который видеокарта держит в медленной памяти (7.6в).
    if (!bricks && len == PRIM_WORDS + (head >> 16) && (head & 0xff) == OP_PRIM)
        return sdf_primitive(code, start, p);
    SdfWalk walk = sdf_walk(start, len);
    uint levels = 1;
    if (bricks)
    {
        levels = code[start];
        walk.commands = start + code[start + 1];
        walk.program = start + code[start + 2];
    }
    float2 r = float2(1e9, -1.0);
    for (uint l = 0; l < levels; l++)
    {
        float reach = 0.0;
        bool done = false;
        if (bricks)
            done = bricks_cell(code, start, start + BRICKS_HEADER_WORDS + l * BRICKS_LEVEL_WORDS, p, walk, reach, r);
        if (!done)
        {
            // Список кирпича — машиной со стеком даже у цепочки: режим списка только у
            // неё, второй такой режим (в sdf_chain) тоже удлинял сборку шейдеров.
            r = (chain && !bricks) ? sdf_chain(code, start, len, p) : sdf_program(code, walk, p);
            // За полосой — оценка (brick_lists::clamp_band): снаружи полоса, внутри само число.
            if (bricks && r.x >= reach)
                r = float2(reach, -1.0);
            else if (bricks && r.x <= -reach)
                r.y = -1.0;
        }
        if (!bricks || r.y >= 0.0 || r.x >= near)
            break;
    }
    return r;
}
