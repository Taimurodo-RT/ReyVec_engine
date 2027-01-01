// Общее для проходов сцены «3D» (этапы 7.3–7.4): константы, луч из точки экрана, поле
// сцены и лампы. Проход «реймарчинг» (raymarch.slang) шагает лучами и пишет буфер
// геометрии, «тени 3D» (raymarch_shadow.slang) считают по нему тени и затенение в углах,
// «сцена» (raymarch_shade.slang) освещает.
//
// Луч строится так же, как Camera3D::ray в crates/reyvec-sdf/src/camera3d.rs: точка
// экрана через обратную матрицу камеры ложится на ближнюю (глубина 1) и дальнюю
// (глубина 0) плоскости. Матрица приходит столбцами. Раскладка Push — space_push в
// crates/reyvec-gpu/src/demo.rs.

#include "sdf3d.slang"

struct Push
{
    float4 inv0; // столбцы обратной матрицы «мир → экран»
    float4 inv1;
    float4 inv2;
    float4 inv3;
    float3 eye;  // где глаз (для плоской камеры не нужен: начало луча из матрицы)
    float time;  // секунды с запуска
    uint* scene; // объекты, материалы и программы форм (pack_scene)
    float aspect; // ширина / высота
    float height; // высота кадра в пикселях
    uint flags;
    uint gbuffer; // буфер геометрии в общем списке текстур (читают тени и освещение)
    uint shadows; // тени и затенение в углах (7.4, читает освещение)
    // Куда вычислительный проход пишет: номер в images[] (реймарчинг 7.6м — буфер
    // геометрии, края 7.6о — цвет краёв). Освещение читает по нему цвет краёв из textures[].
    uint target;
    uint cone; // длины начала лучей (7.8, raymarch_cone.slang)
    uint meshes; // буфер геометрии полигонов (7.6ж), если стоит SPACE_FLAG_MESHES
    uint* edges; // список пикселей на краях форм (7.6о, raymarch_edge_find.slang)
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

// Треугольник на весь экран для проходов-лучей. Файл со своим вершинным шейдером
// (mesh3d.slang) определяет SPACE_OWN_VERTEX до подключения.
#ifndef SPACE_OWN_VERTEX
struct VertexOut
{
    float4 position : SV_Position;
    float2 screen : SCREEN; // точка экрана: x и y от -1 до 1, y вверх
};

[shader("vertex")]
VertexOut vs_main(uint vertex : SV_VulkanVertexID)
{
    // Вершины (-1,-1), (3,-1), (-1,3): треугольник накрывает весь экран.
    float2 uv = float2((vertex << 1) & 2, vertex & 2);
    float2 ndc = uv * 2.0 - 1.0;
    VertexOut o;
    o.position = float4(ndc, 0.0, 1.0);
    o.screen = float2(ndc.x, -ndc.y);
    return o;
}
#endif

float3 unproject(float2 s, float depth)
{
    float4 p = pc.inv0 * s.x + pc.inv1 * s.y + pc.inv2 * depth + pc.inv3;
    return p.xyz / p.w;
}

// Луч точки экрана: начало на ближней плоскости, направление и длина до дальней.
struct Ray
{
    float3 origin;
    float3 dir;
    float limit;
};

Ray screen_ray(float2 s)
{
    float3 near = unproject(s, 1.0);
    float3 far = unproject(s, 0.0);
    Ray r;
    r.origin = near;
    r.dir = normalize(far - near);
    r.limit = length(far - near);
    return r;
}

static const uint MAX_OBJECTS = 4096;
static const uint MAX_PROGRAM_WORDS = 16384;

static const uint OBJECT_WORDS = 8; // как shape3d::OBJECT_WORDS
static const uint OBJECT_BOX = 1u << 30; // как shape3d::OBJECT_BOX: в слове 3 коробка
static const uint OBJECT_SHADOW_ONLY = 1; // как shape3d::OBJECT_SHADOW_ONLY
static const uint OBJECT_NO_SHADOW = 8; // как shape3d::OBJECT_NO_SHADOW
static const uint OBJECT_PLANE = 2; // как shape3d::OBJECT_PLANE
static const uint OBJECT_CHAIN = 4; // как shape3d::OBJECT_CHAIN
static const uint OBJECT_STILL = 16; // как shape3d::OBJECT_STILL
static const uint OBJECT_BRICKS = 32; // как shape3d::OBJECT_BRICKS
static const uint MAX_PLANES = 8; // как shape3d::MAX_PLANES
// Флаги констант (pc.flags) сцены «3D», как SPACE_FLAG_* в demo.rs.
static const uint SPACE_FLAG_MESHES = 1; // у «реймарчинга» есть буфер геометрии полигонов
static const uint SPACE_FLAG_EDGES = 2; // края форм сглажены (7.6о): освещение берёт их цвет
// Края — по два луча на пиксель вместо четырёх (7.15, уменьшенное разрешение 3D):
// поиск краёв считает группы по 32 пикселя, проход «края 3D» — по два потока на пиксель.
static const uint SPACE_FLAG_EDGE_PAIRS = 4;
// Тени ламп от треугольников — картами теней (7.9б, 2.5D-вид треугольниками): номер
// картинки карт в общем списке текстур — старшие 16 бит pc.flags.
static const uint SPACE_FLAG_SHADOW_MAP = 8;
// Картинка «полигоны 3D» с образцами MSAA (7.18е2): 2 или 4 образца на пиксель (бит 5:
// 0 — два, 1 — четыре). Луч края `sub` читает образец номер (pc.flags >> (8 + 2·sub)) & 3
// — ближайший к его точке пикселя (таблица в demo.rs, mesh_samples).
static const uint SPACE_FLAG_MESH_MS = 16;
static const uint SPACE_FLAG_MESH_X4 = 32;
static const uint MESH_SAMPLE_SHIFT = 8;
// Вывод «3D» прямо в окно (7.20а): шум против полос (дизеринг) — у растяжения в проходе
// «вывод» (raymarch_upscale.slang) и у «освещения 3D» при 100 % (raymarch_shade.slang).
static const uint SPACE_FLAG_DITHER = 64;
// Освещение умножает цвет материалов с текстурой на «цвет полигонов 3D» (8.14б2): её
// номер — старшие 16 бит pc.meshes (include/mesh.slang, mesh_tint).
static const uint SPACE_FLAG_MESH_COLOR = 128;
// Флаг материала (8.14б2, как shape3d::MATERIAL_TEXTURED): у полигонов цвет умножается на
// цвет текстуры, её номер в общем списке — слово 5 записи материала.
static const uint MATERIAL_TEXTURED = 2;
// Сплошной материал из формул (0028, shape3d::MATERIAL_SOLID): слово 5 — адрес его записи.
static const uint MATERIAL_SOLID = 8;
// Стекло (Мк.3, как MATERIAL_GLASS в shape3d.rs): слова 14–15 записи — покрытие и
// пропускание с долей отражения в лоб (по 16 бит). С MATERIAL_GLASS_TEXTURE покрытие
// умножается на прозрачность текстуры цвета.
static const uint MATERIAL_GLASS = 16;
static const uint MATERIAL_GLASS_TEXTURE = 32;

// Как glass_fresnel, glass_through, glass_own в crates/reyvec-sdf/src/surface_maps.rs.
float glass_fresnel(float f0, float cos_view)
{
    float k = 1.0 - saturate(cos_view);
    float k2 = k * k;
    return f0 + (1.0 - f0) * (k2 * k2 * k);
}

float3 glass_through(float3 color, float alpha, float transmission, float fresnel)
{
    return float3(1.0 - alpha, 1.0 - alpha, 1.0 - alpha) + color * (alpha * (1.0 - fresnel) * transmission);
}

float3 glass_own(float3 env, float3 diffuse, float alpha, float transmission, float fresnel)
{
    return (env * fresnel + diffuse * ((1.0 - fresnel) * (1.0 - transmission))) * alpha;
}
// Порог выреза по прозрачности (Мк.1, shape3d::MATERIAL_CUTOUT_SHIFT): биты 8–15 слова
// флагов, порог × 255; 0 — без выреза. Номер карты нормалей — биты 16–31
// (MATERIAL_NORMAL_SHIFT), 0 — без неё.
static const uint MATERIAL_CUTOUT_SHIFT = 8;
// Слов на материал (как shape3d::MATERIAL_WORDS): 8 основных, потом карты моделей (Мк.2):
// слово 8 — картинка шероховатости и металла, 9 — картинка свечения, 10–12 — цвет
// свечения, 13 — металличность; 14–15 — стекло (Мк.3); 16–19 — рельеф (Кр.1,
// shape3d::relief_words): номер картинки, сторона картинки и высота рельефа (м), точек
// картинки по стороне.
static const uint MATERIAL_WORDS = 20;
static const uint MATERIAL_NORMAL_SHIFT = 16;

// Цвет полигонов упакован (Мк.2, как surface_maps::pack_tint): цвет sRGB по 8 бит и
// байт «шероховатость 5 бит, металл 3 бита».
uint srgb8(float c)
{
    c = saturate(c);
    float s = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055;
    return uint(s * 255.0 + 0.5);
}

float unsrgb8(uint b)
{
    float s = float(b & 0xffu) / 255.0;
    return s <= 0.04045 ? s / 12.92 : pow((s + 0.055) / 1.055, 2.4);
}

uint pack_rgb8(float3 c)
{
    return srgb8(c.r) | (srgb8(c.g) << 8) | (srgb8(c.b) << 16);
}

float3 unpack_rgb8(uint w)
{
    return float3(unsrgb8(w), unsrgb8(w >> 8), unsrgb8(w >> 16));
}

uint pack_tint(float3 tint, float rough, float metal)
{
    uint mr = (uint(saturate(rough) * 31.0 + 0.5) << 3) | uint(saturate(metal) * 7.0 + 0.5);
    return pack_rgb8(tint) | (mr << 24);
}

// Шероховатость и металл из упакованного цвета (x).
float2 unpack_mr(uint w)
{
    return float2(float((w >> 27) & 31u) / 31.0, float((w >> 24) & 7u) / 7.0);
}

// Видна ли точка с прозрачностью текстуры `alpha` при пороге `cut_byte` (как cutout_keeps
// в crates/reyvec-sdf/src/surface_maps.rs).
bool cutout_keeps(float alpha, uint cut_byte)
{
    return cut_byte == 0 || alpha >= float(cut_byte) / 255.0;
}
// Флаг материала: шарик лампы (как shape3d::MATERIAL_BULB). Его свет — свет лампы.
static const uint MATERIAL_BULB = 4;
// Раздел полигонов (слово 7 заголовка сцены): число вершин, число карт теней, адрес
// счётчиков (2 слова), матрица камеры, матрицы ламп для карт теней (по 16 чисел,
// столбцами), сетки из форм (8.20б: адрес их буфера — 2 слова, где их места в сцене и
// сколько мест), карты теней солнца (8.20в: сколько их, 0 — нет, и их матрицы — по
// SUN_CASCADES, ближняя первой), потом вершины.
static const uint SUN_CASCADES = 2;
// После карт солнца (опыт Р1, как MESH_RAY в space.rs): где раздел коробок для
// RT-ядер (0 — его нет), и запасное слово.
static const uint MESH_RAY = 57 + 16 * SUN_CASCADES;
// Следом (опыт Р3, как MESH_DIRTY в space.rs): где раздел изменившихся квадратов «теней
// 3D»; 0 — его нет.
static const uint MESH_DIRTY = MESH_RAY + 1;
// Следом (ReSTIR DI, как MESH_PREV_VIEW_PROJ в space.rs): матрица камеры прошлого кадра и
// слово «прошлый кадр годится».
static const uint MESH_PREV_VIEW_PROJ = MESH_DIRTY + 1;
// Следом (С.9е, как MESH_MODELS в space.rs): модели из файлов на видеокарте — адрес их
// буфера (2 слова), где их места в сцене и сколько мест; потом их куски (Кл.1,
// model_cull.slang): где в сцене задания, сколько заданий, сколько окон списка рисования и
// с какого слова буфера моделей начинаются куски.
static const uint MESH_MODELS = MESH_PREV_VIEW_PROJ + 17;
// Следом (Тр.1б, как MESH_MODEL_RAYS в space.rs): адрес дерева треугольников моделей для
// теней через RT-ядра (2 слова; 0 — его нет).
static const uint MESH_MODEL_RAYS = MESH_MODELS + 8;
static const uint MESH_HEADER_WORDS = MESH_MODEL_RAYS + 2;
// Бит номера экземпляра у вызова модели из файла (как MODEL_INSTANCE в space.rs): ниже
// него — номер места плюс 1.
static const uint MODEL_INSTANCE = 1u << 19;
static const uint MESH_SHAPES = 52;
static const uint MESH_SUN = 56;
static const uint MESH_SUN_PROJ = 57;
// Слов на место сетки из формы (как SHAPE_INSTANCE_WORDS в space.rs): столбцы матрицы
// (поворот с увеличением) и сдвиг.
static const uint SHAPE_INSTANCE_WORDS = 12;
// Слов на вершину (как VERTEX_WORDS в space.rs): место, слово материала, точка текстуры
// (8.14б2: u и v числами половинной точности).
static const uint MESH_VERTEX_WORDS = 5;
static const uint MESH_VIEW_PROJ = 4;
static const uint MESH_SHADOW_PROJ = 20;
// Слово 11 заголовка сцены, бит 1: солнца нет (2.5D-вид — уровень в помещении).
static const uint SCENE_NO_SUN = 2;
// Бит 3 слова 11 (8.20в2, как SCENE_LAMP_MAPS_DOWN в space.rs): карты ламп смотрят вниз
// (сцена «3D», режим «треугольники»; оси вида: x — X, y — −Z, z — Y), и внутри карты тень
// лампы — только по ней, без лучей.
static const uint SCENE_LAMP_MAPS_DOWN = 8;
// Луч тени лампы не доходит до неё столько (м): шарик-лампочка вокруг лампы не должен
// закрывать свою же лампу. Карты ламп сцены «3D» не рисуют ничего ближе (8.20в2).
static const float LAMP_SHADOW_GAP = 0.35;
// Бит 4 слова 11 (8.20г, как SCENE_AO_FIELD_ONLY в space.rs): затенение в углах только по
// запечённому полю, и ближняя проба тоже (режим «треугольники»: формы не считаются ни для
// одной пробы внутри поля).
static const uint SCENE_AO_FIELD_ONLY = 16;
// Бит 5 слова 11 (опыт Р2, как SCENE_SUN_STATIC в space.rs): карта солнца — запечённая
// карта неподвижных предметов (кэш солнца, crates/reyvec-gpu/src/sun_cache.rs). Внутри
// неё тень солнца — меньшее из карты и живого луча только по движущимся предметам.
static const uint SCENE_SUN_STATIC = 32;
// Бит 8 слова 11 (Тр.4в, как SCENE_RAY_FORMS в space.rs): в режиме «треугольники» часть
// ограниченных форм осталась лучам («По предметам», `draw: Rays`, «авто», меняющиеся). В
// картах теней их нет, поэтому внутри карты тень ещё и лучом — только по видимым глазу
// формам (заменители сеток и моделей луч пропускает: их тень уже в карте).
static const uint SCENE_RAY_FORMS = 256;
// Биты 6–7 слова 11 (Ур.8, как SpaceView в demo/mod.rs и set_view в space.rs): режим
// показа — 0 обычный, 1 без света, 2 только свет, 3 нормали.
static const uint SCENE_VIEW_SHIFT = 6;
static const uint SCENE_VIEW_UNLIT = 1;
static const uint SCENE_VIEW_LIGHT = 2;
static const uint SCENE_VIEW_NORMALS = 3;
uint scene_view()
{
    return (pc.scene[11] >> SCENE_VIEW_SHIFT) & 3;
}

// Перебор пропускает неподвижные предметы (OBJECT_STILL): их тень от солнца уже в
// запечённой карте (опыт Р2). Ставит и снимает shadow_part вокруг одного луча тени.
static bool g_skip_still = false;
// Луч пропускает заменители (только для теней: сетки форм и модели) — Тр.4в.
static bool g_skip_shadow_only = false;

// Расстояние до ближайшего объекта (x) и его материал (y).
//
// У каждого конечного объекта есть шар-граница (7.6): снаружи шара до формы не ближе,
// чем до шара. Поэтому объект, чей шар дальше уже найденного, не считается вовсе (это
// точно), а объект, чей шар дальше `near`, отвечает расстоянием до шара (это меньше
// настоящего, но шагать по лучу на него безопасно). Программа формы выполняется только
// вблизи объекта. `near` выбирает вызывающий: шагание берёт больше своей точности
// попадания, чтобы попадание всегда считалось по настоящей форме; нормаль и углы —
// бесконечность (только точный пропуск). Ответ-оценка помечен материалом -1.
//
// Сетка отсева (7.6е, crates/reyvec-sdf/src/grid3d.rs): точка берёт свою клетку и
// перебирает только её список (объекты ближе размера клетки) и бесконечные формы.
// Объекты не из списка дальше размера клетки и дальше свободного расстояния клетки
// (7.18д4, до 2 м) — большее из двух и есть начальная оценка. Снаружи сетки
// оценка — расстояние до коробки, где лежат все шары-границы. Без сетки (слово 6
// заголовка 0) перебираются все объекты. Список один проход: тело цикла встраивается
// в шейдер один раз.
//
// Заменители полигональных моделей (7.6ж, флаг OBJECT_SHADOW_ONLY) видны только при
// `proxies`: тени и углы их считают, лучи глаза и нормали — нет.
//
// Плоскости (7.6и, флаг OBJECT_PLANE: пол, стены) видны только при `planes`. Луч глаза
// находит их точку формулой (plane_hit) и шагает без них: иначе у пола каждый шаг
// короче высоты над полом, и луч, скользящий вдоль пола, тратит на это десятки шагов.
//
// scene_walk<1> (scene_pick, 7.18д5) ещё говорит, чей ответ (`winner`, SCENE_ALL — оценка)
// и сколько не меньше расстояние до всех остальных (`second`), а с `only` считает один этот
// объект — так нормаль считает три точки из четырёх (normal_at).
static const uint SCENE_ALL = 0xffffffffu;

float2 scene_walk<let PICK : int>(float3 p, float near, bool proxies, bool planes, uint only, float bound, out uint winner, out float second)
{
    count_scene();
    winner = SCENE_ALL;
    second = 1e9;
    // Числа из буфера ограничены сверху: испорченный буфер не должен вешать видеокарту.
    uint count = min(pc.scene[0], MAX_OBJECTS);
    uint objects = pc.scene[1];
    uint g = pc.scene[6];
    float2 best = float2(1e9, 0.0);
    // Список — два куска подряд: бесконечные формы, потом объекты клетки. Без сетки —
    // все объекты по порядку (номер — сам индекс).
    uint first = 0;
    uint first_count = count;
    uint second_list = 0;
    uint second_count = 0;
    bool direct = g == 0;
    uint level = pc.scene[12];
    bool single = PICK != 0 && only != SCENE_ALL;
    if (single)
    {
        // Один объект: поле уровня считается ниже, остальные — циклом из одного шага.
        first_count = only + 1 == level ? 0 : 1;
        direct = true;
    }
    else if (!direct)
    {
        first = pc.scene[g + 16];
        // Плоскости — в конце списка бесконечных форм: без них список короче.
        first_count = min(pc.scene[g + (planes ? 17 : 18)], MAX_OBJECTS);
        // Мелкая сетка поверх тесной части (8.10б, слово 19 заголовка — где её
        // заголовок, 0 — нет): точка внутри её коробки берёт клетку из неё.
        uint h = pc.scene[g + 19];
        float3 origin;
        float cell;
        int3 dims;
        int3 q;
        bool inside = false;
        if (h != 0)
        {
            origin = float3(asfloat(pc.scene[h]), asfloat(pc.scene[h + 1]), asfloat(pc.scene[h + 2]));
            cell = asfloat(pc.scene[h + 3]);
            dims = int3(pc.scene[h + 4], pc.scene[h + 5], pc.scene[h + 6]);
            q = int3(floor((p - origin) / cell));
            inside = all(q >= 0) && all(q < dims);
        }
        if (!inside)
        {
            h = g;
            origin = float3(asfloat(pc.scene[g]), asfloat(pc.scene[g + 1]), asfloat(pc.scene[g + 2]));
            cell = asfloat(pc.scene[g + 3]);
            dims = int3(pc.scene[g + 4], pc.scene[g + 5], pc.scene[g + 6]);
            q = int3(floor((p - origin) / cell));
            inside = all(q >= 0) && all(q < dims);
        }
        if (inside)
        {
            uint c = pc.scene[h + 14] + uint((q.z * dims.y + q.y) * dims.x + q.x) * 2;
            second_list = pc.scene[c];
            // Длина списка — младшие 16 бит, свободное расстояние клетки в мм — старшие
            // (7.18д4): объекты не из списка не ближе большего из него и размера клетки.
            uint packed = pc.scene[c + 1];
            second_count = min(packed & 0xffffu, MAX_OBJECTS);
            best = float2(max(asfloat(pc.scene[h + 7]), float(packed >> 16) * 0.001), -1.0);
        }
        else
        {
            float3 lo = float3(asfloat(pc.scene[g + 8]), asfloat(pc.scene[g + 9]), asfloat(pc.scene[g + 10]));
            float3 hi = float3(asfloat(pc.scene[g + 11]), asfloat(pc.scene[g + 12]), asfloat(pc.scene[g + 13]));
            best = float2(length(p - clamp(p, lo, hi)), -1.0);
        }
    }
    // Уже известное расстояние (7.19в: плоскости, посчитанные формулой): объекты дальше
    // него не считаются, как если бы оно было первым объектом.
    if (bound < best.x)
        best = float2(bound, 0.0);
    // Поле уровня (7.18д3, слова 12 и 13 заголовка: номер объекта + 1 и начало его
    // программы) — до перебора: в списках сетки его нет, без сетки он пропускается ниже.
    if (level != 0 && (!single || only + 1 == level))
    {
        float2 s = level_field_near(pc.scene, pc.scene[13], p);
        if (PICK != 0)
        {
            if (s.x < best.x)
            {
                second = min(second, best.x);
                winner = level - 1;
            }
            else
                second = min(second, s.x);
        }
        if (s.x < best.x)
            best = s;
    }
    uint total = first_count + second_count;
    for (uint k = 0; k < total; k++)
    {
        uint o = single ? only : (direct ? k : (k < first_count ? pc.scene[first + k] : pc.scene[second_list + k - first_count]));
        if (o >= count || o + 1 == level)
            continue;
        uint w = objects + o * OBJECT_WORDS;
        uint flags = pc.scene[w + 2];
        if (!proxies && (flags & OBJECT_SHADOW_ONLY) != 0)
            continue;
        // Светящиеся без теней (7.9б) теням и углам не видны.
        if (proxies && (flags & OBJECT_NO_SHADOW) != 0)
            continue;
        if (!planes && (flags & OBJECT_PLANE) != 0)
            continue;
        if (g_skip_still && (flags & OBJECT_STILL) != 0)
            continue;
        if (g_skip_shadow_only && (flags & OBJECT_SHADOW_ONLY) != 0)
            continue;
        count_object();
        float radius = asfloat(pc.scene[w + 7]);
        if (radius >= 0.0)
        {
            float3 center = float3(asfloat(pc.scene[w + 4]), asfloat(pc.scene[w + 5]), asfloat(pc.scene[w + 6]));
            float outside = length(p - center) - radius;
            // Коробка вокруг той же середины (М.1в, shape3d::box_word): у доски и балки
            // шар огромен, коробка почти по форме.
            uint packed = pc.scene[w + 3];
            if ((flags & OBJECT_PLANE) == 0 && (packed & OBJECT_BOX) != 0)
            {
                float3 h = float3(float(packed & 1023u), float((packed >> 10) & 1023u), float((packed >> 20) & 1023u)) * (radius / 1023.0);
                // Со знаком: внутри коробки — минус до её стенки (не больше, чем внутри формы).
                float3 q = abs(p - center) - h;
                outside = max(outside, length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0));
            }
            if (outside >= best.x)
            {
                if (PICK != 0)
                    second = min(second, outside);
                continue;
            }
            if (outside > near)
            {
                if (PICK != 0)
                {
                    second = min(second, best.x);
                    winner = SCENE_ALL;
                }
                best = float2(outside, -1.0);
                continue;
            }
        }
        count_form();
        uint start = pc.scene[w];
        uint len = min(pc.scene[w + 1], MAX_PROGRAM_WORDS);
        // Модель кирпичами: тени и углы (proxies) считают полутень по настоящему расстоянию
        // до `near`; лучу глаза хватает оценки за полосой мелких кирпичей.
        float2 s = sdf_object(pc.scene, start, len, (flags & OBJECT_CHAIN) != 0,
                              (flags & OBJECT_BRICKS) != 0, p, proxies ? near : 0.0);
        if (PICK != 0)
        {
            if (s.x < best.x)
            {
                second = min(second, best.x);
                winner = o;
            }
            else
                second = min(second, s.x);
        }
        if (s.x < best.x)
            best = s;
    }
    return best;
}

float2 scene_near(float3 p, float near, bool proxies, bool planes)
{
    uint winner;
    float second;
    return scene_walk<0>(p, near, proxies, planes, SCENE_ALL, 1e9, winner, second);
}

// Для теней (7.19в): как scene_near(p, near, true, false), но плоскости, которые
// пропускаются, уже посчитаны формулой — их расстояние `planes_d` (planes_distance_shadow).
// Ответ тот же, что у scene_near(p, near, true, true), до округления формулы плоскости:
// плоскость в переборе стояла раньше объектов клетки и так же отсекала их по
// шару-границе. Материал плоскости здесь 0: тени нужен только знак.
float2 scene_near_shadow(float3 p, float near, float planes_d)
{
    uint winner;
    float second;
    return scene_walk<0>(p, near, true, false, SCENE_ALL, planes_d, winner, second);
}

float2 scene_pick(float3 p, float near, bool proxies, bool planes, uint only, out uint winner, out float second)
{
    return scene_walk<1>(p, near, proxies, planes, only, 1e9, winner, second);
}

// Ближайшая точка плоскостей сцены на луче (7.6и): x — длина вдоль луча (1e30 — ни
// одной плоскости впереди), y — материал; `normal` — нормаль этой плоскости. Луч,
// начатый за плоскостью (внутри), упирается в неё сразу.
float2 plane_hit(float3 origin, float3 dir, out float3 normal)
{
    uint list = pc.scene[8];
    uint count = min(pc.scene[9], MAX_PLANES);
    uint objects = pc.scene[1];
    float2 best = float2(1e30, 0.0);
    normal = float3(0.0, 1.0, 0.0);
    for (uint k = 0; k < count; k++)
    {
        uint w = objects + min(pc.scene[list + k], MAX_OBJECTS - 1) * OBJECT_WORDS;
        float3 n = float3(asfloat(pc.scene[w + 4]), asfloat(pc.scene[w + 5]), asfloat(pc.scene[w + 6]));
        float above = dot(n, origin) + asfloat(pc.scene[w + 3]);
        float toward = dot(n, dir);
        float t = above <= 0.0 ? 0.0 : (toward < 0.0 ? -above / toward : 1e30);
        if (t < best.x)
        {
            best = float2(t, float(pc.scene[pc.scene[w] + 1]));
            normal = n;
        }
    }
    return best;
}

// Уходит ли луч от всех плоскостей сцены (7.6и): тогда плоскости его не заслонят, и
// шагать по лучу тени можно без них (у пола шаг иначе не длиннее высоты над полом).
bool away_from_planes(float3 origin, float3 dir)
{
    uint list = pc.scene[8];
    uint count = min(pc.scene[9], MAX_PLANES);
    uint objects = pc.scene[1];
    for (uint k = 0; k < count; k++)
    {
        uint w = objects + min(pc.scene[list + k], MAX_OBJECTS - 1) * OBJECT_WORDS;
        float3 n = float3(asfloat(pc.scene[w + 4]), asfloat(pc.scene[w + 5]), asfloat(pc.scene[w + 6]));
        if (dot(n, dir) < 0.0 || dot(n, origin) + asfloat(pc.scene[w + 3]) <= 0.0)
            return false;
    }
    return true;
}

// Расстояние до плоскостей сцены (пол, стены), найденных формулой (7.6и): запечённое
// поле (7.10) их не хранит.
float planes_distance(float3 p)
{
    uint list = pc.scene[8];
    uint count = min(pc.scene[9], MAX_PLANES);
    uint objects = pc.scene[1];
    float best = 1e9;
    for (uint k = 0; k < count; k++)
    {
        uint w = objects + min(pc.scene[list + k], MAX_OBJECTS - 1) * OBJECT_WORDS;
        float3 n = float3(asfloat(pc.scene[w + 4]), asfloat(pc.scene[w + 5]), asfloat(pc.scene[w + 6]));
        best = min(best, dot(n, p) + asfloat(pc.scene[w + 3]));
    }
    return best;
}

// То же для лучей тени (7.19в): без плоскостей «без тени» (OBJECT_NO_SHADOW), как их
// пропускает перебор при `proxies` (scene_walk).
float planes_distance_shadow(float3 p)
{
    uint list = pc.scene[8];
    uint count = min(pc.scene[9], MAX_PLANES);
    uint objects = pc.scene[1];
    float best = 1e9;
    for (uint k = 0; k < count; k++)
    {
        uint w = objects + min(pc.scene[list + k], MAX_OBJECTS - 1) * OBJECT_WORDS;
        if ((pc.scene[w + 2] & OBJECT_NO_SHADOW) != 0)
            continue;
        float3 n = float3(asfloat(pc.scene[w + 4]), asfloat(pc.scene[w + 5]), asfloat(pc.scene[w + 6]));
        best = min(best, dot(n, p) + asfloat(pc.scene[w + 3]));
    }
    return best;
}

// Какую копию счётчиков берёт волна пикселя `px`: соседние квадраты 8×8 — разные.
uint counter_spread(int2 px)
{
    return uint((px.x >> 3) + (px.y >> 3) * 5);
}

#ifdef SPACE_COUNTERS
// Добавить счётчики потоков волны к проходу `pass` (номера PASS_* в counters.slang) и
// обнулить их. Одно сложение на волну и счётчик: сумма по волне (WaveActiveSum), пишет
// первый настоящий поток (у вспомогательных потоков пиксельного шейдера запись в память
// не действует, и их работу не считаем). `spread` выбирает одну из COUNTER_SPREAD копий
// счётчика: иначе все волны кадра складывали бы в одно слово по очереди. Число — 64 бита
// парой слов: перенос в старшее слово делает тот, чьё сложение переполнило младшее.
void counter_add(uint* out, uint pass, uint c, uint spread, uint v, bool helper, bool writer)
{
    uint sum = WaveActiveSum(helper ? 0u : v);
    if (!writer || sum == 0)
        return;
    uint at = ((pass * COUNTERS + c) * COUNTER_SPREAD + spread) * 2;
    uint old;
    InterlockedAdd(out[at], sum, old);
    if (old + sum < old)
        InterlockedAdd(out[at + 1], 1u);
}

// `key` — своё у каждого потока волны число: пишет поток с наименьшим среди настоящих.
void counters_flush_key(uint pass, bool helper, uint spread, uint key)
{
    // Адрес буфера счётчиков — слова 2 и 3 раздела моделей (space::set_counters);
    // 0 — счётчики этому кадру не нужны.
    uint m = pc.scene[7];
    uint2 a = m == 0 ? uint2(0, 0) : uint2(pc.scene[m + 2], pc.scene[m + 3]);
    if (all(a == 0))
        return;
    uint* out = bit_cast<uint*>(a);
    uint first = WaveActiveMin(helper ? 0xffffffffu : key);
    bool writer = !helper && key == first;
    uint s = spread % COUNTER_SPREAD;
    counter_add(out, pass, 0, s, counted_rays, helper, writer);
    counter_add(out, pass, 1, s, counted_steps, helper, writer);
    counter_add(out, pass, 2, s, counted_scene, helper, writer);
    counter_add(out, pass, 3, s, counted_normal, helper, writer);
    counter_add(out, pass, 4, s, counted_objects, helper, writer);
    counter_add(out, pass, 5, s, counted_forms, helper, writer);
    counter_add(out, pass, 6, s, counted_field, helper, writer);
    counter_add(out, pass, 7, s, counted_material, helper, writer);
    counter_add(out, pass, 8, s, counted_prims, helper, writer);
    counters_reset();
}

// Из вычислительного шейдера: все потоки настоящие, ключ — номер в волне.
void counters_flush(uint pass, uint spread)
{
    counters_flush_key(pass, false, spread, WaveGetLaneIndex());
}

// Из пиксельного шейдера: его вспомогательные потоки не считаются. Ключ — пиксель `px`
// (номер потока в волне здесь не берём: Slang объявляет его входом без Flat, и проверка
// SPIR-V его не пропускает). Только для пиксельных точек входа (IsHelperLane в
// вычислительном шейдере не собирается).
void counters_flush_fragment(uint pass, int2 px)
{
    counters_flush_key(pass, IsHelperLane(), counter_spread(px), (uint(px.y) << 16) | uint(px.x));
}
#else
void counters_flush(uint pass, uint spread) {}
void counters_flush_fragment(uint pass, int2 px) {}
#endif


#include "field3d.slang"
// Земля картой высот (10.14): раздел в конце сцены, слово 15 заголовка.
#include "terrain.slang"

// Нормаль в буфере геометрии: два числа вместо трёх (октаэдрическая раскладка: сфера
// направлений разворачивается в квадрат).
float2 oct_encode(float3 n)
{
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 e = n.xy;
    if (n.z < 0.0)
        e = (1.0 - abs(e.yx)) * select(e >= 0.0, float2(1.0), float2(-1.0));
    return e;
}

float3 oct_decode(float2 e)
{
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    if (n.z < 0.0)
        n.xy = (1.0 - abs(n.yx)) * select(n.xy >= 0.0, float2(1.0), float2(-1.0));
    return normalize(n);
}

// Точка картинки «полигоны 3D» (7.18е2, R32G32_UINT — вдвое меньше RGBA32F: при 2× MSAA
// цвет занимает столько же байт, сколько RGBA32F без образцов): x — расстояние вдоль луча
// (биты float), y — бит 31 «есть попадание», 11 бит материала, по 10 бит на две половины
// нормали. Множитель 1022 оставляет 0 и ±1 точными: нормали граней вдоль осей не
// наклоняются. Очистка картинки — нули: бит попадания 0.
uint2 pack_mesh(float t, uint material, float3 n)
{
    uint2 e = uint2(round(saturate(oct_encode(n) * 0.5 + 0.5) * 1022.0));
    return uint2(asuint(t), 0x80000000u | (min(material, 2047u) << 20) | (e.x << 10) | e.y);
}

// Обратно в раскладку буфера геометрии для шейдеров — float4(t, материал, нормаль), как у
// unpack_gbuffer: без попадания — x = −1.
float4 unpack_mesh(uint2 v)
{
    if ((v.y & 0x80000000u) == 0)
        return float4(-1.0, 0.0, 0.0, 0.0);
    float2 e = float2(float((v.y >> 10) & 1023u), float(v.y & 1023u)) / 1022.0 * 2.0 - 1.0;
    return float4(asfloat(v.x), float((v.y >> 20) & 2047u), e);
}

// Буфер геометрии (7.20б, R32G32_UINT — 8 байт на точку вместо 16 у RGBA32F): x —
// расстояние вдоль луча (биты float; меньше нуля — небо), y — 12 бит материала (старшие)
// и по 10 бит на две половины нормали (oct_encode), как у pack_mesh. Множитель 1022
// оставляет 0 и ±1 точными: нормали пола и граней вдоль осей не наклоняются. Сравнение
// с прежним RGBA32F на lavapipe: пикселей краёв столько же, цвет — в пределах ступеней.
// Раскладка для шейдеров та же, что была у RGBA32F: float4(t, материал, нормаль).
static const uint GBUFFER_MATERIALS = 4096; // как shape3d::MAX_MATERIALS

uint2 pack_gbuffer(float4 g)
{
    uint material = min(uint(max(g.y, 0.0) + 0.5), GBUFFER_MATERIALS - 1);
    uint2 e = uint2(round(saturate(g.zw * 0.5 + 0.5) * 1022.0));
    return uint2(asuint(g.x), (material << 20) | (e.x << 10) | e.y);
}

float4 unpack_gbuffer(uint2 v)
{
    float2 e = float2(float((v.y >> 10) & 1023u), float(v.y & 1023u)) / 1022.0 * 2.0 - 1.0;
    return float4(asfloat(v.x), float(v.y >> 20), e);
}

// Точка буфера геометрии пикселя `px` (картинка pc.gbuffer).
float4 gbuffer_load(int2 px)
{
    return unpack_gbuffer(textures_u[pc.gbuffer & 0xffff].Load(int3(px, 0)).xy);
}

// Картинка теней 3D (pc.shadows, младшие 16 бит). Старшие 16 бит у проходов «края 3D» и
// «освещение 3D» — картинка отражений (Л1, raymarch_reflect.slang) плюс 1; 0 — её нет.
uint shadow_slot()
{
    return pc.shadows & 0xffff;
}

// Картинка «детали 3D» (raymarch_parts.slang, solid_part_at) плюс 1 — в старших 16
// битах pc.gbuffer у проходов «края 3D», «освещение 3D» и «сцена»; 0 — её нет.
uint parts_slot()
{
    return pc.gbuffer >> 16;
}

uint reflect_slot()
{
    return pc.shadows >> 16;
}

int2 gbuffer_size()
{
    uint w, h;
    textures_u[pc.gbuffer & 0xffff].GetDimensions(w, h);
    return int2(w, h);
}

// Буфер геометрии одной точки экрана (см. raymarch.slang).
struct Surface
{
    float t;        // расстояние вдоль луча; меньше нуля — небо
    float material;
    float3 normal;
};

Surface read_surface(float4 g)
{
    Surface s;
    s.t = g.x;
    s.material = g.y;
    s.normal = oct_decode(g.zw);
    return s;
}

// Лампы (7.4): заголовок сцены, слова 4 и 5 — где и сколько. Запись лампы — 8 слов:
// место, дальность, цвет, яркость (Lamp3 в crates/reyvec-sdf/src/shape3d.rs).
static const uint MAX_LAMPS = 64;
static const uint SHADOW_LAMPS = 2; // как shape3d::SHADOW_LAMPS

struct Lamp
{
    float3 at;
    float range;
    float3 color;
    float power;
};

uint lamp_count()
{
    return min(pc.scene[5], MAX_LAMPS);
}

Lamp read_lamp(uint i)
{
    uint w = pc.scene[4] + i * 8;
    Lamp l;
    l.at = float3(asfloat(pc.scene[w]), asfloat(pc.scene[w + 1]), asfloat(pc.scene[w + 2]));
    l.range = asfloat(pc.scene[w + 3]);
    l.color = float3(asfloat(pc.scene[w + 4]), asfloat(pc.scene[w + 5]), asfloat(pc.scene[w + 6]));
    l.power = asfloat(pc.scene[w + 7]);
    return l;
}

// Обратный квадрат, плавно гаснущий к дальности. Зеркало shape3d::lamp_falloff.
float lamp_falloff(Lamp l, float distance)
{
    float x = min(distance / max(l.range, 1e-3), 1.0);
    float fade = max(1.0 - x * x * x * x, 0.0);
    return l.power * fade * fade / (distance * distance + 1.0);
}

// Солнце: сбоку сверху, если у сцены нет неба (Кр.2); иначе — из записи неба.
static const float3 SUN_DEFAULT = float3(0.4969, 0.7950, 0.3478); // normalize(0.5, 0.8, 0.35); как view3d::SUN
// Слово заголовка сцены с адресом записи неба (sky::Sky::words, 0 — неба нет). Как
// shape3d::SCENE_SKY.
static const uint SCENE_SKY = 16;

float3 sun_dir()
{
    uint a = pc.scene[SCENE_SKY];
    if (a == 0)
        return SUN_DEFAULT;
    return float3(asfloat(pc.scene[a]), asfloat(pc.scene[a + 1]), asfloat(pc.scene[a + 2]));
}
#define SUN sun_dir()

// Точка сетки из формы (8.20б): номер `vertex` — место в списке номеров вершин буфера
// сеток, место сетки — `instance` − 1. Общая для «полигонов 3D» и карт теней (8.20в).
// Нет буфера или место за списком — false.
bool shape_point(uint at, uint vertex, uint instance, out float3 p, out float3 normal,
                 out uint material)
{
    p = float3(0.0, 0.0, 0.0);
    normal = float3(0.0, 0.0, 0.0);
    material = 0;
    uint2 a = uint2(pc.scene[at + MESH_SHAPES], pc.scene[at + MESH_SHAPES + 1]);
    uint count = pc.scene[at + MESH_SHAPES + 3];
    if (all(a == 0) || instance == 0 || instance > count)
        return false;
    uint* shapes = bit_cast<uint*>(a);
    uint v = shapes[0] + shapes[1 + vertex] * 4;
    float3 local = float3(asfloat(shapes[v]), asfloat(shapes[v + 1]), asfloat(shapes[v + 2]));
    uint i = pc.scene[at + MESH_SHAPES + 2] + (instance - 1) * SHAPE_INSTANCE_WORDS;
    float3 c0 = float3(asfloat(pc.scene[i]), asfloat(pc.scene[i + 1]), asfloat(pc.scene[i + 2]));
    float3 c1 = float3(asfloat(pc.scene[i + 3]), asfloat(pc.scene[i + 4]), asfloat(pc.scene[i + 5]));
    float3 c2 = float3(asfloat(pc.scene[i + 6]), asfloat(pc.scene[i + 7]), asfloat(pc.scene[i + 8]));
    float3 shift = float3(asfloat(pc.scene[i + 9]), asfloat(pc.scene[i + 10]), asfloat(pc.scene[i + 11]));
    p = c0 * local.x + c1 * local.y + c2 * local.z + shift;
    float4 m = unpack_mesh(uint2(0u, shapes[v + 3]));
    float3 n = oct_decode(m.zw);
    material = uint(m.y);
    // Увеличение у форм одинаково по осям: нормаль поворачивается той же матрицей.
    normal = c0 * n.x + c1 * n.y + c2 * n.z;
    return true;
}

// Вершина модели из файла на видеокарте (С.9е): `vertex` — номер вершины в буфере моделей
// (первая вершина части приходит как firstVertex), место — `instance` без бита
// MODEL_INSTANCE, минус 1. Вершины в буфере — как вершины кадра (MESH_VERTEX_WORDS слов:
// место, слово материала, точка текстуры); `uv` — слово точки текстуры как есть.
bool model_point(uint at, uint vertex, uint instance, out float3 p, out float3 normal,
                 out uint material, out uint uv)
{
    p = float3(0.0, 0.0, 0.0);
    normal = float3(0.0, 0.0, 0.0);
    material = 0;
    uv = 0;
    uint2 a = uint2(pc.scene[at + MESH_MODELS], pc.scene[at + MESH_MODELS + 1]);
    uint count = pc.scene[at + MESH_MODELS + 3];
    uint place = instance & (MODEL_INSTANCE - 1u);
    if (all(a == 0) || place == 0 || place > count)
        return false;
    uint* models = bit_cast<uint*>(a);
    uint v = vertex * MESH_VERTEX_WORDS;
    float3 local = float3(asfloat(models[v]), asfloat(models[v + 1]), asfloat(models[v + 2]));
    uint i = pc.scene[at + MESH_MODELS + 2] + (place - 1) * SHAPE_INSTANCE_WORDS;
    float3 c0 = float3(asfloat(pc.scene[i]), asfloat(pc.scene[i + 1]), asfloat(pc.scene[i + 2]));
    float3 c1 = float3(asfloat(pc.scene[i + 3]), asfloat(pc.scene[i + 4]), asfloat(pc.scene[i + 5]));
    float3 c2 = float3(asfloat(pc.scene[i + 6]), asfloat(pc.scene[i + 7]), asfloat(pc.scene[i + 8]));
    float3 shift = float3(asfloat(pc.scene[i + 9]), asfloat(pc.scene[i + 10]), asfloat(pc.scene[i + 11]));
    p = c0 * local.x + c1 * local.y + c2 * local.z + shift;
    uint word = models[v + 3];
    if ((word & 0x80000000u) != 0)
    {
        float4 m = unpack_mesh(uint2(0u, word));
        material = uint(m.y);
        float3 n = oct_decode(m.zw);
        // Поворот без увеличения: нормаль поворачивается той же матрицей.
        normal = c0 * n.x + c1 * n.y + c2 * n.z;
    }
    else
        material = word;
    uv = models[v + 4];
    return true;
}
