// Фейковые интерьеры за окнами (docs/roadmap/interery.md). Проход «интерьеры 3D»
// рисует стёкла окон прямоугольниками поверх освещённого кадра 3D; комнаты за ними нет в
// сцене — цвет каждой точки стекла берётся из запечённых снимков комнаты. Строка в строку
// как crates/reyvec-interior/src/sample.rs (процессор — эталон, там тесты против прямого
// луча по комнате):
// - коробка (box_color): луч упирается в стену воображаемой комнаты, точка стены
//   переводится в один снимок комнаты;
// - 25 снимков с глубиной (views_color): первая поверхность ищется по глубинам четырёх
//   ближних снимков, цвета смешиваются по видимости.
// Без накопления кадров: каждый кадр заново из снимков.
//
// Push — та же раскладка, что у space_push (reyvec-gpu/src/demo/mod.rs). Вместо слов
// сцены — слова окон кадра (interior.rs, `words`): шапка INTERIOR_HEADER слов, потом по
// INTERIOR_WORDS на окно.

struct Push
{
    float4 inv0; // столбцы обратной матрицы «мир → экран»
    float4 inv1;
    float4 inv2;
    float4 inv3;
    float3 eye;
    float time;
    uint* words; // шапка и окна кадра
    float aspect;
    float height;
    uint flags;
    uint gbuffer; // буфер геометрии 3D (расстояние вдоль луча — биты float, <0 — небо)
    uint shadows;
    uint target;
    uint cone;
    uint meshes;
    uint* edges;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

[[vk::binding(0, 0)]] Texture2D textures[];
[[vk::binding(0, 0)]] Texture2D<uint4> textures_u[];
[[vk::binding(1, 0)]] SamplerState samplers[2];

// Шапка (interior::HEADER): 0–15 матрица «мир → экран» столбцами, 16 картинка коробок,
// 17–18 клеток в ряд и рядов, 19–20 её ширина и высота в точках, 21 последний уровень
// уменьшения, 22–23 расстояния смешанного способа (ближе 22 — снимки, дальше 23 —
// коробка).
static const uint INTERIOR_HEADER = 32;
// Слов на окно (interior::WORDS).
static const uint INTERIOR_WORDS = 24;
// Сдвиги точек съёмки 25 снимков (KX, KY в reyvec-interior/src/lib.rs).
static const float KX[5] = { -1.5, -0.5, 0.0, 0.5, 1.5 };
static const float KY[5] = { -2.5, -0.5, 0.0, 0.5, 2.5 };
static const uint MARCH_STEPS = 48;
static const uint BISECT_STEPS = 6;

float word(uint i)
{
    return asfloat(pc.words[i]);
}

float3 vec3_at(uint i)
{
    return float3(word(i), word(i + 1), word(i + 2));
}

struct VertexOut
{
    float4 position : SV_Position;
    float3 world : WORLD;
    nointerpolation uint at : AT; // первое слово записи окна
};

static const float2 CORNERS[6] = {
    float2(-1.0, 1.0), float2(1.0, 1.0), float2(1.0, -1.0),
    float2(-1.0, 1.0), float2(1.0, -1.0), float2(-1.0, -1.0)
};

// Окно: 0–2 середина стекла, 4–6 половина ширины вдоль «вправо», 8–10 половина высоты
// вдоль «вверх», 3 способ (0 — коробка, 1 — снимки, 2 — по расстоянию), 7 клетка снимка
// коробки, 11 яркость, 12–14 комната (ширина, высота, глубина), 15 флаги (1 — отражена,
// 2 — рама с переплётом), 16–17 левый нижний угол окна на передней стене комнаты,
// 18 штора (доля высоты сверху), 19–20 картинки 25 снимков (цвет, глубина), 21 размер
// снимка (ширина | высота << 16), 22 последний уровень уменьшения снимков, 23 метры от
// стекла до точек съёмки.
[shader("vertex")]
VertexOut vs_main(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    uint at = INTERIOR_HEADER + instance * INTERIOR_WORDS;
    float2 c = CORNERS[vertex % 6];
    float3 p = vec3_at(at) + vec3_at(at + 4) * c.x + vec3_at(at + 8) * c.y;
    float4 clip = float4(0.0, 0.0, 0.0, 0.0);
    for (uint k = 0; k < 4; k++)
    {
        float4 column = float4(word(4 * k), word(4 * k + 1), word(4 * k + 2), word(4 * k + 3));
        clip += column * (k < 3 ? p[k] : 1.0);
    }
    VertexOut o;
    // У камеры y экрана вверх, у Vulkan — вниз (как to_clip в mesh3d.slang).
    o.position = float4(clip.x, -clip.y, clip.z, clip.w);
    o.world = p;
    o.at = at;
    return o;
}

float3 unproject(float2 s, float depth)
{
    float4 p = pc.inv0 * s.x + pc.inv1 * s.y + pc.inv2 * depth + pc.inv3;
    return p.xyz / p.w;
}

// Двулинейное чтение клетки картинки: q — доли клетки, край прижат на полточки внутрь
// (как bilinear в sample.rs), lod — уровень уменьшения.
float3 cell_color(uint slot, float2 atlas, float2 cell_at, float2 cell_size, float2 q, float lod)
{
    float2 texels = cell_size * atlas / exp2(floor(lod));
    float2 half_texel = 0.5 / max(texels, 1.0);
    float2 local = clamp(q, half_texel, 1.0 - half_texel);
    float2 uv = (cell_at + local * cell_size);
    return textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], uv, lod).rgb;
}

// Коробка (box_color в sample.rs): from — точка стекла в метрах комнаты, dir — луч
// (z = 1), room — комната. Ответ — доли передней стены на снимке.
float2 box_q(float3 room, float3 from, float3 dir)
{
    float t = 1e30;
    for (uint axis = 0; axis < 3; axis++)
    {
        float d = dir[axis];
        if (abs(d) > 1e-12)
        {
            float bound = d > 0.0 ? room[axis] : 0.0;
            t = min(t, (bound - from[axis]) / d);
        }
    }
    float3 p = from + dir * max(t, 0.0);
    float2 b = float2(p.x / room.x, 1.0 - p.y / room.y);
    float depth = max(p.z / room.z, 0.0);
    return 0.5 + (b - 0.5) / (1.0 + depth);
}

// --- 25 снимков (views_color в sample.rs) ---

// Снимки окна, которое сейчас рисуется (ставит fs_main).
static uint view_color_slot;
static uint view_depth_slot;
static uint2 view_size;
static float view_lod;
// Глубина комнаты: картинка глубин хранит долю от неё (pack.rs).
static float view_room_z;

// Глубина ближней точки снимка k (0…24) в доле окна q; 0 — за краем (ViewTaps::depth).
float view_depth(uint k, float2 q)
{
    if (q.x < 0.0 || q.y < 0.0 || q.x >= 1.0 || q.y >= 1.0)
        return 0.0;
    uint w = view_size.x, h = view_size.y;
    uint x = min(uint(q.x * float(w)), w - 1) + (k % 5) * w;
    uint y = min(uint(q.y * float(h)), h - 1) + (k / 5) * h;
    return textures[NonUniformResourceIndex(view_depth_slot)].Load(int3(int(x), int(y), 0)).r * view_room_z;
}

// Самое большое расхождение глубин четырёх точек вокруг q с z (ViewTaps::depth_spread).
float view_spread(uint k, float2 q, float z)
{
    float2 size = float2(view_size);
    float2 p = q * size - 0.5;
    float worst = 0.0;
    for (uint i = 0; i < 4; i++)
    {
        float2 t = (floor(p) + float2(float(i & 1), float(i >> 1)) + 0.5) / size;
        float d = view_depth(k, clamp(t, 0.0, 0.9999));
        worst = max(worst, abs(d - z));
    }
    return worst;
}

// Цвет снимка k (ViewTaps::color). Вдали — с уровня уменьшения по размеру окна на экране
// (на процессоре эталон только уровня 0).
float3 view_color(uint k, float2 q)
{
    float2 cell = float2(0.2, 0.2);
    float2 at = float2(float(k % 5), float(k / 5)) * cell;
    float2 atlas = float2(view_size) * 5.0;
    return cell_color(view_color_slot, atlas, at, cell, q, view_lod);
}

// Где брать снимок a между точками съёмки (bracket в sample.rs): x — номер левой точки,
// y — доля до правой.
float2 bracket_x(float a)
{
    uint i = 0;
    while (i < 3 && a > KX[i + 1])
        i++;
    return float2(float(i), saturate((a - KX[i]) / (KX[i + 1] - KX[i])));
}

float2 bracket_y(float a)
{
    uint i = 0;
    while (i < 3 && a > KY[i + 1])
        i++;
    return float2(float(i), saturate((a - KY[i]) / (KY[i + 1] - KY[i])));
}

static uint pick_n[4];
static float2 pick_k[4];
static float pick_b[4];
static float2 view_u;
static float2 view_a;
static float view_e;

float2 view_q(float2 k, float z)
{
    return view_u + (view_a - k) * (z / (view_e + z));
}

// Запас пустоты: насколько дальше z видит самый дальнозоркий из четырёх снимков; уходящий
// гаснет на последних 5 % клетки.
float view_gap(float z)
{
    float far = 0.0;
    for (uint i = 0; i < 4; i++)
    {
        if (pick_b[i] > 0.0)
            far = max(far, view_depth(pick_n[i], view_q(pick_k[i], z)) * min(pick_b[i] / 0.05, 1.0));
    }
    return far - z;
}

// room — комната, from — точка стекла в метрах комнаты, pane_size — окно, e — метры от
// стекла до точек съёмки.
float3 views_color(float3 room, float3 from, float2 pane_size, float e, float2 u, float3 dir)
{
    float w = pane_size.x, h = pane_size.y;
    float2 c = float2(0.5, 0.5);
    float2 r = float2(dir.x / dir.z / w, -dir.y / dir.z / h);
    float2 a = e * r - (u - c);
    view_u = u;
    view_a = a;
    view_e = e;
    // Выход из комнаты: задняя стена, боковые, пол и потолок (в метрах).
    float2 slope = float2(dir.x / dir.z, dir.y / dir.z);
    float exit = room.z;
    for (uint i = 0; i < 2; i++)
    {
        if (slope[i] > 1e-9)
            exit = min(exit, (room[i] - from[i]) / slope[i]);
        else if (slope[i] < -1e-9)
            exit = min(exit, -from[i] / slope[i]);
    }
    exit = max(exit, 1e-3);
    float2 bx = bracket_x(a.x);
    float2 by = bracket_y(a.y);
    uint ix = uint(bx.x), iy = uint(by.x);
    float fx = bx.y, fy = by.y;
    pick_n[0] = iy * 5 + ix;
    pick_n[1] = iy * 5 + ix + 1;
    pick_n[2] = iy * 5 + ix + 5;
    pick_n[3] = iy * 5 + ix + 6;
    pick_k[0] = float2(KX[ix], KY[iy]);
    pick_k[1] = float2(KX[ix + 1], KY[iy]);
    pick_k[2] = float2(KX[ix], KY[iy + 1]);
    pick_k[3] = float2(KX[ix + 1], KY[iy + 1]);
    pick_b[0] = (1.0 - fx) * (1.0 - fy);
    pick_b[1] = fx * (1.0 - fy);
    pick_b[2] = (1.0 - fx) * fy;
    pick_b[3] = fx * fy;
    float step = exit / float(MARCH_STEPS);
    float lo = 0.0, hi = exit;
    bool found = false;
    for (uint s = 1; s <= MARCH_STEPS; s++)
    {
        float z = step * float(s);
        if (view_gap(z) <= 0.0)
        {
            hi = z;
            found = true;
            break;
        }
        lo = z;
    }
    if (found)
    {
        for (uint s = 0; s < BISECT_STEPS; s++)
        {
            float mid = 0.5 * (lo + hi);
            if (view_gap(mid) > 0.0)
                lo = mid;
            else
                hi = mid;
        }
    }
    float z = found ? 0.5 * (lo + hi) : exit;
    float3 sum = float3(0.0, 0.0, 0.0);
    float total = 0.0;
    for (uint i = 0; i < 4; i++)
    {
        if (pick_b[i] <= 0.0)
            continue;
        float2 q = view_q(pick_k[i], z);
        float dk = view_depth(pick_n[i], q);
        if (dk <= 0.0)
            continue;
        float e = 25.0 * (dk - z);
        float wk = pick_b[i] / (1.0 + e * e);
        if (view_spread(pick_n[i], q, z) > 0.09)
            wk *= 0.25;
        sum += view_color(pick_n[i], q) * wk;
        total += wk;
    }
    if (total > 1e-4)
        return sum / total;
    // Ни один из четырёх не видит эту точку: лучший из всех 25 по глубине и углу.
    float best = 1e30;
    uint best_n = 0;
    float2 best_k = float2(0.0, 0.0);
    for (uint n = 0; n < 25; n++)
    {
        float2 k = float2(KX[n % 5], KY[n / 5]);
        float dk = view_depth(n, view_q(k, z));
        if (dk > 0.0)
        {
            float score = abs(dk - z) + 0.02 * length(a - k);
            if (score < best)
            {
                best = score;
                best_n = n;
                best_k = k;
            }
        }
    }
    return view_color(best_n, view_q(best_k, z));
}

// Небо в стекле: отражение простым градиентом (проба, без сцены).
float3 sky_in_glass(float3 r)
{
    float up = saturate(r.y * 0.5 + 0.5);
    return lerp(float3(0.35, 0.33, 0.30), float3(0.55, 0.68, 0.85), up);
}

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    uint at = input.at;
    // То, что ближе глаза в этом пикселе (стена, столб, герой), закрывает окно: расстояние
    // вдоль луча от ближней плоскости, как пишет реймарчинг (как у эффектов в мире).
    uint gw, gh;
    textures_u[pc.gbuffer & 0xffff].GetDimensions(gw, gh);
    int2 px = min(int2(input.position.xy), int2(gw, gh) - 1);
    float scene_t = asfloat(textures_u[pc.gbuffer & 0xffff].Load(int3(px, 0)).x);
    float2 screen = float2(input.position.x / float(gw) * 2.0 - 1.0,
                           1.0 - input.position.y / float(gh) * 2.0);
    float3 near_point = unproject(screen, 1.0);
    float mine = length(input.world - near_point);
    // Запас растёт с расстоянием: точность шагания лучей по стене — сантиметры вдали, а
    // окно стоит на миллиметры перед стеной (без запаса дальние окна рябят).
    if (scene_t >= 0.0 && scene_t < mine - (0.05 + 0.01 * mine))
        discard;

    float3 half_right = vec3_at(at + 4);
    float3 half_up = vec3_at(at + 8);
    float2 pane_size = float2(length(half_right), length(half_up)) * 2.0;
    float3 right = half_right / (pane_size.x * 0.5);
    float3 up = half_up / (pane_size.y * 0.5);
    float3 inward = cross(up, right);
    float3 rd = normalize(input.world - pc.eye);
    float3 local = float3(dot(rd, right), dot(rd, up), dot(rd, inward));
    if (local.z <= 1e-4)
        discard;
    float3 rel = input.world - vec3_at(at);
    float2 u = float2(dot(rel, right) / pane_size.x + 0.5, 0.5 - dot(rel, up) / pane_size.y);
    float2 frame_u = u;
    uint flags = pc.words[at + 15];
    float3 dir = local / local.z;
    if ((flags & 1u) != 0u)
    {
        u.x = 1.0 - u.x;
        dir.x = -dir.x;
    }
    float3 room = vec3_at(at + 12);
    float2 pane_min = float2(word(at + 16), word(at + 17));
    float3 from = float3(pane_min.x + u.x * pane_size.x, pane_min.y + (1.0 - u.y) * pane_size.y, 0.0);
    // Сколько долей окна на пиксель экрана (для уровней уменьшения).
    float2 du = float2(length(ddx(frame_u)), length(ddy(frame_u)));
    // Способ: смешанный выбирает по расстоянию от глаза до середины окна, между
    // расстояниями 22 и 23 шапки — плавно (доля коробки).
    uint method = pc.words[at + 3];
    float box_share = method == 0u ? 1.0 : 0.0;
    if (method == 2u)
    {
        float far = length(vec3_at(at) - pc.eye);
        box_share = saturate((far - word(22)) / max(word(23) - word(22), 1e-3));
    }
    float3 color = float3(0.0, 0.0, 0.0);
    if (box_share < 1.0)
    {
        view_color_slot = pc.words[at + 19];
        view_depth_slot = pc.words[at + 20];
        uint packed_size = pc.words[at + 21];
        view_size = uint2(packed_size & 0xffffu, packed_size >> 16);
        view_room_z = room.z;
        float texels = max(du.x * float(view_size.x), du.y * float(view_size.y));
        view_lod = clamp(log2(max(texels, 1e-6)), 0.0, word(at + 22));
        color = views_color(room, from, pane_size, word(at + 23), u, dir) * (1.0 - box_share);
    }
    if (box_share > 0.0)
    {
        float2 q = box_q(room, from, dir);
        uint cell = pc.words[at + 7];
        uint columns = pc.words[17], rows = pc.words[18];
        float2 cell_size = float2(1.0 / float(columns), 1.0 / float(rows));
        float2 cell_at = float2(float(cell % columns), float(cell / columns)) * cell_size;
        float2 atlas = float2(float(pc.words[19]), float(pc.words[20]));
        // Уровень уменьшения по размеру окна в пикселях: точек снимка на пиксель.
        float texels = max(du.x * atlas.x * cell_size.x, du.y * atlas.y * cell_size.y);
        float lod = clamp(log2(max(texels, 1e-6)), 0.0, word(21));
        color += cell_color(pc.words[16], atlas, cell_at, cell_size, q, lod) * box_share;
    }
    color *= word(at + 11);
    // Штора сверху: светлая ткань с горизонтальными складками.
    float blinds = word(at + 18);
    if (frame_u.y < blinds)
    {
        float fold = 0.85 + 0.15 * sin(frame_u.y * pane_size.y * 60.0);
        color = float3(0.55, 0.50, 0.42) * fold * (0.35 + 0.4 * word(at + 11));
    }
    // Рама: тёмная полоса 4 см по краю и переплёт посередине у окон квартир.
    float2 edge = min(frame_u, 1.0 - frame_u) * pane_size;
    bool mullion = (flags & 2u) != 0u && abs(frame_u.x - 0.5) * pane_size.x < 0.025;
    if (min(edge.x, edge.y) < 0.04 || mullion)
        return float4(0.06, 0.06, 0.065, 1.0);
    // Стекло отражает небо по Френелю (Шлик, f0 = 0.04).
    float cos_v = saturate(local.z);
    float fresnel = 0.04 + 0.96 * pow(1.0 - cos_v, 5.0);
    float3 n_out = -inward;
    float3 refl = reflect(rd, n_out);
    color = lerp(color, sky_in_glass(refl), fresnel);
    return float4(color, 1.0);
}
