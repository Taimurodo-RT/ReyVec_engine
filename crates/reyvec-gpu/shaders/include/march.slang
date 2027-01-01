// Шагание луча глаза (7.3): общее для прохода «реймарчинг» (raymarch.slang) и краёв
// форм (7.6о, raymarch_edges.slang). Список картинок `textures[]` приходит из
// textures.slang. Начальные длины — `textures[pc.cone]`, полигоны — `pc.meshes`
// (упакованные, mesh_sample).

#include "space.slang"
#include "mesh.slang"

// Нормаль у точки попадания `p` (на расстоянии `t` по лучу). Ближе NORMAL_NEAR к точкам
// тетраэдра настоящая форма всегда есть, поэтому объекты дальше отвечают шаром-границей —
// ответ тот же до бита, что без этого. Если в первой точке ближайший объект впереди
// остальных больше чем на NORMAL_GAP, в трёх других точках он ближайший заведомо
// (расстояния меняются не быстрее чем в 4 раза быстрее точки, а точки тетраэдра — в
// 2√2·e друг от друга), и считается он один (7.18д5; зеркало Grid::normal_samples).
static const float NORMAL_NEAR = 0.02;
static const float NORMAL_GAP = 0.024;
// Бит 2 слова 11 заголовка: нормаль всегда по всей сцене (сравнение в тестах).
static const uint SCENE_FULL_NORMAL = 4;

// `shapes` — точка сетки из форм (8.20б): наклон по заменителям и без плоскостей; `mean` —
// среднее расстояние в четырёх точках (почти расстояние до форм в самой точке). Флаг —
// не постоянная, а значение: вызов один, и сцена встраивается в шейдер один раз.
float3 normal_at(float3 p, float t, bool shapes, out float mean)
{
    // Наклон поля по четырём точкам тетраэдра: дешевле шести и без перекоса. Точки
    // перебираются циклом, а не четырьмя вызовами подряд: так scene() встраивается в
    // шейдер один раз, и драйверы (особенно программный lavapipe) собирают его быстро.
    // Плоскости (пол, стены) в наклон не входят: их точки берут нормаль формулой, а у
    // формы, стоящей на плоскости, наклон с ней у самого стыка смотрел вдоль плоскости —
    // низ стены светился, как пол под лампами (белые точки по стыку в режиме «качество»).
    const float e = 0.001;
    float near = 0.0005 * max(t, 1.0) + NORMAL_NEAR;
    bool full = (pc.scene[11] & SCENE_FULL_NORMAL) != 0;
    float3 n = float3(0.0, 0.0, 0.0);
    mean = 0.0;
    uint only = SCENE_ALL;
    for (uint k = 0; k < 4; k++)
    {
        float3 dir = float3(float(((k + 3) >> 1) & 1), float((k >> 1) & 1), float(k & 1)) * 2.0 - 1.0;
        count_normal();
        uint winner;
        float second;
        float d = scene_pick(p + dir * e, full || only != SCENE_ALL ? 1e9 : near, shapes, false, only, winner, second).x;
        if (k == 0 && !full && winner != SCENE_ALL && second - d > NORMAL_GAP)
            only = winner;
        n += dir * d;
        mean += 0.25 * d;
    }
    // Ровное поле (луч проскочил внутрь сетки расстояний, где все значения — «−полоса»):
    // наклона нет, normalize дал бы «не число», а свечение размазало бы его по экрану
    // чёрным прямоугольником (Фб.7б). Такая точка смотрит вверх.
    return dot(n, n) > 0.0 ? normalize(n) : float3(0.0, 1.0, 0.0);
}

// Сетки из форм (8.20б, режим «треугольники»): точка сетки лежит на форме с точностью до
// миллиметров, а сама форма осталась в сцене заменителем (только тени). Нормаль точки
// берётся по наклону формы (normal_at с заменителями), а не по углам треугольников: свет
// ложится так же гладко, как у лучей, и большие плоские треугольники на изгибах не видны
// гранями. Точки моделей (их в поле нет — далеко от форм) и точки, где наклон формы с
// гранью не сходится (модель касается формы), остаются со своей нормалью.
static const float SHAPE_MESH_NEAR = 0.006;

// Точка буфера геометрии для пикселя `px` (точка экрана `screen`). Общая для
// пиксельного шейдера и вычислительного (опыт 7.6м). Лучи краёв (raymarch_edges.slang)
// передают свой номер `sub` и середину пикселя `center` на экране, луч середины — −1.
// Точка полигонов как есть; у кусков земли (Тр.3б) материал — номер
// TERRAIN_MESH_MATERIAL: берётся материал земли в этой точке, как у земли лучами
// (слой по высоте и крутизне, стенки вырезов), — границы материалов не зубчатые.
static const uint TERRAIN_MESH_MATERIAL = 2047; // как space::TERRAIN_MESH_MATERIAL
float4 mesh_point(Ray ray, float4 mesh)
{
    if (terrain_on() && uint(mesh.y + 0.5) == TERRAIN_MESH_MATERIAL)
    {
        float3 p = ray.origin + ray.dir * mesh.x;
        mesh.y = float(terrain_material(p, terrain_normal_at(p)));
    }
    return mesh;
}

float4 march_pixel(int2 px, float2 screen, int sub, float2 center, float start)
{
    count_ray();
    Ray ray = screen_ray(screen);

    // Шагаем по лучу: каждый шаг — на расстояние до ближайшей формы, ближе неё ничего нет.
    // Начало — там, куда дошёл конус квадрата 8×8 (до этого места пусто для всех его
    // лучей).
    // Полигоны (7.6ж) нарисованы раньше: дальше их точки луч не идёт, а если ни во что
    // не попал раньше — пиксель их.
    float4 mesh = float4(-1.0, 0.0, 0.0, 0.0);
    if ((pc.flags & SPACE_FLAG_MESHES) != 0)
    {
        mesh = mesh_sample(px, sub);
        // Расстояние в картинке — луча середины пикселя до плоскости грани (без затенения
        // по образцам). Лучу края со своим образцом — до той же плоскости по его
        // направлению; почти вдоль грани — как есть. Без образцов все лучи пикселя берут
        // одну точку, как до 7.18е2.
        if (sub >= 0 && mesh.x >= 0.0 && (pc.flags & SPACE_FLAG_MESH_MS) != 0)
        {
            Ray middle = screen_ray(center);
            float3 n = oct_decode(mesh.zw);
            float facing = dot(ray.dir, n);
            if (abs(facing) > 0.05)
                mesh.x = dot(middle.origin + middle.dir * mesh.x - ray.origin, n) / facing;
        }
    }
    float limit = mesh.x >= 0.0 ? min(mesh.x, ray.limit) : ray.limit;
    // Земля картой высот (10.14) — формулой, как плоскости: дальше её точки луч по формам
    // не идёт, а если раньше ни во что не попал — пиксель её.
    float3 terrain_n;
    float2 terrain = terrain_hit(ray.origin, ray.dir, limit, terrain_n);
    if (terrain.x >= 0.0)
        limit = terrain.x;
    // Плоскости (пол, стены) — формулой (7.6и): луч шагает только среди остальных форм
    // и не дальше точки плоскости; не встретив ничего раньше, пиксель берёт её.
    float3 plane_normal;
    float2 plane = plane_hit(ray.origin, ray.dir, plane_normal);
    bool plane_first = plane.x <= limit;
    limit = min(limit, plane.x);
    // Доп. лучи краёв (8.23) начинают не раньше `start` — чуть ближе ближайшей точки
    // соседних пикселей: до неё пусто и у них. Основной проход передаёт 0.
    float t = min(max(textures[pc.cone].Load(int3(px / 8, 0)).x, start), limit);
    float2 hit = float2(-1.0, 0.0);
    bool shape_point = false;
    // Шаг с «перелётом» (over-relaxation, Keinert и др., «Enhanced Sphere Tracing»,
    // 2014): шагаем в 1.6 раза дальше безопасного. Пока шары пустоты соседних точек
    // перекрываются, между ними точно пусто и перелёт законен. Если не перекрылись —
    // мы могли проскочить поверхность: откатываемся на последний шаг и дальше идём
    // обычными шагами. Вдоль пола и боков предметов (луч скользит почти параллельно)
    // это экономит пятую часть шагов (замер на процессоре по сцене «3D»).
    float omega = 1.6;
    float step = 0.0;
    float previous = 0.0;
    float3 hit_at = ray.origin;
    for (int i = 0; i < 160; i++)
    {
        count_step();
        // Дальше 25 см (и ещё миллиметр на метр пути) от границы объекта его форма не
        // считается: это всегда больше точности попадания ниже.
        float3 at = ray.origin + ray.dir * t;
        float2 s = scene_near(at, 0.25 + 0.001 * t, false, false);
        float radius = abs(s.x);
        if (omega > 1.0 && radius + previous < step)
        {
            // Могли перелететь: назад, на обычный безопасный шаг от прошлой точки
            // (её пустота `previous` уже посчитана), дальше без перелёта.
            t -= step - previous;
            step = previous;
            omega = 1.0;
            continue;
        }
        // Точность растёт к камере: половина миллиметра на метр пути.
        if (s.x < 0.0005 * max(t, 1.0))
        {
            hit = float2(t, s.y);
            hit_at = at;
            break;
        }
        step = s.x * omega;
        previous = radius;
        t += step;
        if (t > limit)
        {
            // Перелёт мог уйти за пол (или полигоны) и проскочить форму, стоящую на нём:
            // без отката луч брал точку пола под ней, в тени и в углу, — чёрные пятна
            // квадратами 8×8 у подножий форм, видные сквозь дыры (7.6р). Откатываемся
            // на безопасный шаг; останавливаемся, только если и он за пределом.
            if (omega <= 1.0)
                break;
            t -= step - previous;
            step = previous;
            omega = 1.0;
            if (t > limit)
                break;
        }
    }
    if (hit.x < 0.0)
    {
        if (plane_first)
            return float4(plane.x, plane.y, oct_encode(plane_normal));
        if (terrain.x >= 0.0)
            return float4(terrain.x, terrain.y, oct_encode(terrain_n));
        // Без сеток из форм в кадре — точка полигонов как есть.
        uint at = pc.scene[7];
        if (mesh.x < 0.0 || at == 0 || pc.scene[at + MESH_SHAPES + 3] == 0)
            return mesh_point(ray, mesh);
        shape_point = true;
        hit = mesh.xy;
    }
    // Материал первого слоя поля уровня — один раз, в точке попадания (7.18д3).
    if (hit.y == LAYER_MATERIAL_LOOKUP)
        hit.y = level_field_material(pc.scene, pc.scene[13], hit_at);
    float mean;
    float3 n = normal_at(ray.origin + ray.dir * hit.x, hit.x, shape_point, mean);
    if (shape_point && (abs(mean) > SHAPE_MESH_NEAR || dot(n, oct_decode(mesh.zw)) < 0.5))
        return mesh_point(ray, mesh);
    // Луч останавливается, не дойдя до поверхности до полумиллиметра на метр, и этот
    // недолёт от пикселя к пикселю разный. Узору из формул (0028: кольца дерева на
    // пласти меняются от глубины на доли миллиметра) он рвёт границы «лесенкой».
    // Доводим точку до поверхности: недолёт `mean` вдоль нормали — это mean / cos вдоль
    // луча, не больше двух допусков попадания. Только у сплошных материалов: у остальных
    // цвет от глубины не зависит, а у рёбер `mean` задевает соседнюю грань — края 3D
    // и тени чуть сдвигались бы во всех сценах.
    uint hit_material = min(uint(hit.y + 0.5), max(pc.scene[3], 1) - 1);
    if (!shape_point && (pc.scene[pc.scene[2] + hit_material * MATERIAL_WORDS + 3] & MATERIAL_SOLID) != 0)
    {
        float most = 0.001 * max(hit.x, 1.0);
        hit.x += clamp(mean / max(-dot(ray.dir, n), 0.25), -most, most);
    }
    return float4(hit.x, hit.y, oct_encode(n));
}

