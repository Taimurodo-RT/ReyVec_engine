// Сцена «3D», проход «полигоны 3D» (опыт совмещения 7.6ж): полигональные модели
// растеризацией с глубиной в свой буфер геометрии — то же, что у «реймарчинга»
// (расстояние вдоль луча, материал, нормаль), упакованное в 8 байт (pack_mesh).
// «Реймарчинг» не шагает дальше этих точек и берёт их, если луч раньше ни во что не
// попал; тени, затенение в углах и свет дальше общие (raymarch_shadow.slang,
// raymarch_shade.slang).
//
// Сетки из форм (8.20б, режим «треугольники» для 3D) рисуются тем же проходом, своими
// вызовами с firstInstance ≥ 1 (shape_vertex).
//
// Вершины лежат в буфере сцены (crates/reyvec-gpu/src/space.rs): слово 7 заголовка —
// начало раздела моделей (раскладка — MESH_HEADER_WORDS в space.slang), потом вершины
// по 5 слов (место, слово материала и точка текстуры), по 3 на треугольник.
// Слово материала без бита 31 — просто номер: грань плоская, нормаль — по наклону соседних
// точек. С битом 31 (модели glTF с нормалями, 8.14б) — раскладка pack_mesh: 11 бит
// материала и нормаль вершины; нормаль плавно меняется по грани (гладкие грани).
//
// Текстуры цвета (8.14б2): вариант mesh3d_color.slang (MESH_COLOR) пишет ещё картинку
// «цвет полигонов 3D» — цвет текстуры точки (у материала с флагом MATERIAL_TEXTURED,
// номер картинки — слово 5 записи материала), у остальных белый. Освещение умножает на
// него цвет материала (shade3d.slang, mesh_tint). Без текстур в кадре движок берёт этот
// файл как есть: лишней картинки нет.
//
// Мк.1: в том же варианте — вырез по прозрачности текстуры цвета (порог — биты 8–15
// слова флагов материала) и карта нормалей (номер картинки — биты 16–31). Эталон —
// crates/reyvec-sdf/src/surface_maps.rs.
//
// Мк.3: варианты glass3d.slang и glass3d_tint.slang (MESH_GLASS) рисуют стекло после
// освещения поверх готового кадра — см. их fs_main ниже.

#define SPACE_OWN_VERTEX
#include "include/space.slang"
#ifdef MESH_GLASS
#include "include/shade3d.slang"
#endif

struct MeshOut
{
    float4 position : SV_Position;
    float3 world : WORLD;
    nointerpolation uint material : MATERIAL;
    // Нормаль вершины; нулевая — грань плоская.
    float3 normal : NORMAL;
    // Точка текстуры (8.14б2).
    float2 uv : TEXCOORD;
};

// Число половинной точности из 16 бит (как f16_bits в space.rs). Не f16tof32: тот
// требует от видеокарты чисел half (shaderFloat16, shaderInt16), а их умеют не все.
float half_bits(uint h)
{
    float sign = (h & 0x8000u) != 0 ? -1.0 : 1.0;
    uint e = (h >> 10) & 0x1fu;
    uint m = h & 0x3ffu;
    if (e == 0)
        return sign * float(m) * (1.0 / 16777216.0); // денормальное: m · 2^−24
    if (e == 31)
        return sign * 65504.0; // бесконечность и не-число — самое большое число
    return sign * asfloat(((e + 112u) << 23) | (m << 13));
}

// Матрица камеры из раздела моделей: точка мира → точка отсечения.
float4 to_clip(uint at, float3 p)
{
    uint m = at + MESH_VIEW_PROJ;
    float4 clip = float4(0.0, 0.0, 0.0, 0.0);
    for (uint c = 0; c < 4; c++)
    {
        float4 column = float4(asfloat(pc.scene[m + 4 * c]), asfloat(pc.scene[m + 4 * c + 1]),
                               asfloat(pc.scene[m + 4 * c + 2]), asfloat(pc.scene[m + 4 * c + 3]));
        clip += column * (c < 3 ? p[c] : 1.0);
    }
    // У камеры y экрана вверх, у Vulkan — вниз.
    return float4(clip.x, -clip.y, clip.z, clip.w);
}

MeshOut nothing()
{
    // Испорченный буфер: точка за кадром, треугольник не рисуется.
    MeshOut o;
    o.position = float4(0.0, 0.0, -1.0, 1.0);
    o.world = float3(0.0, 0.0, 0.0);
    o.material = 0;
    o.normal = float3(0.0, 0.0, 0.0);
    o.uv = float2(0.0, 0.0);
    return o;
}

// Сетка из формы (8.20б): номер `vertex` — место в списке номеров вершин буфера сеток
// (первый номер сетки приходит как firstVertex), место сетки — `instance` − 1 (0 —
// модели). Буфер: слово 0 — начало вершин, номера, вершины по 4 слова (место, слово
// материала с нормалью, раскладка pack_mesh).
MeshOut shape_vertex(uint at, uint vertex, uint instance)
{
    float3 p;
    float3 normal;
    uint material;
    if (!shape_point(at, vertex, instance, p, normal, material))
        return nothing();
    MeshOut o;
    o.position = to_clip(at, p);
    o.world = p;
    o.material = material;
    o.normal = normal;
    o.uv = float2(0.0, 0.0);
    return o;
}

// Вершина модели из файла на видеокарте (С.9е, экземпляры с битом MODEL_INSTANCE).
MeshOut model_vertex(uint at, uint vertex, uint instance)
{
    float3 p;
    float3 normal;
    uint material;
    uint uv;
    if (!model_point(at, vertex, instance, p, normal, material, uv))
        return nothing();
    MeshOut o;
    o.position = to_clip(at, p);
    o.world = p;
    o.material = material;
    o.normal = normal;
    o.uv = float2(half_bits(uv & 0xffff), half_bits(uv >> 16));
    return o;
}

[shader("vertex")]
MeshOut vs_main(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    uint at = pc.scene[7];
    if ((instance & MODEL_INSTANCE) != 0)
        return model_vertex(at, vertex, instance);
    if (instance > 0)
        return shape_vertex(at, vertex, instance);
    uint count = pc.scene[at];
    if (vertex >= count)
        return nothing();
    uint v = at + MESH_HEADER_WORDS + vertex * MESH_VERTEX_WORDS;
    float3 p = float3(asfloat(pc.scene[v]), asfloat(pc.scene[v + 1]), asfloat(pc.scene[v + 2]));
    MeshOut o;
    o.position = to_clip(at, p);
    o.world = p;
    uint word = pc.scene[v + 3];
    if ((word & 0x80000000u) != 0)
    {
        float4 m = unpack_mesh(uint2(0u, word));
        o.material = uint(m.y);
        o.normal = oct_decode(m.zw);
    }
    else
    {
        o.material = word;
        o.normal = float3(0.0, 0.0, 0.0);
    }
    uint uv = pc.scene[v + 4];
    o.uv = float2(half_bits(uv & 0xffff), half_bits(uv >> 16));
    return o;
}

// Точка полигона до упаковки: расстояние вдоль луча пикселя, лицевая нормаль (`front`:
// нормаль вершин, а без неё — грань, повёрнутая к камере) и нормаль для света (`n`, к
// камере).
struct MeshSurface
{
    float t;
    float3 front;
    float3 n;
};

MeshSurface mesh_surface(MeshOut input)
{
    // Луч этого пикселя — как у «реймарчинга»: расстояние считается от его начала.
    float2 size = float2(round(pc.aspect * pc.height), pc.height);
    float2 s = float2(input.position.x / size.x * 2.0 - 1.0, 1.0 - input.position.y / size.y * 2.0);
    Ray ray = screen_ray(s);
    MeshSurface o;
    o.t = dot(input.world - ray.origin, ray.dir);
    // Сторона треугольника, обращённая к камере.
    float3 face = normalize(cross(ddx(input.world), ddy(input.world)));
    if (dot(face, ray.dir) > 0.0)
        face = -face;
    o.front = dot(input.normal, input.normal) > 1e-8 ? normalize(input.normal) : face;
    o.n = o.front;
    // Нормаль переворачивается, только если она с другой стороны треугольника (модель,
    // видимая с изнанки). До 8.20к сравнивали с лучом: на гранях, видных вскользь,
    // нормаль угла, наклонённая к скруглению, смотрела чуть от камеры — и переворачивалась
    // внутрь формы. Чёрные клинья на ящиках, ползущие при полёте камеры.
    if (dot(o.n, face) < 0.0)
        o.n = -o.n;
    return o;
}

// Точка — упакованной (pack_mesh, 7.18е2). Без затенения по образцам: при MSAA все
// накрытые образцы пикселя получают одно и то же — расстояние луча середины пикселя до
// плоскости грани; лучи краёв пересчитывают его для своей точки (march.slang).
uint4 mesh_point(MeshOut input)
{
    MeshSurface s = mesh_surface(input);
    return uint4(pack_mesh(s.t, input.material, s.n), 0, 0);
}

#if defined(MESH_GLASS) || defined(MESH_COLOR)
// Нормаль точки с картой нормалей (Мк.1): рамка по производным места и точки текстуры,
// без касательных из файла. Как bumped_normal в crates/reyvec-sdf/src/surface_maps.rs.
float3 bumped_normal(float3 front, float3 n, float3 dp1, float3 dp2, float2 duv1, float2 duv2,
                     float3 texel)
{
    float3 t = texel * 2.0 - 1.0;
    float3 dp2perp = cross(dp2, front);
    float3 dp1perp = cross(front, dp1);
    float3 tangent = dp2perp * duv1.x + dp1perp * duv2.x;
    float3 bitangent = dp2perp * duv1.y + dp1perp * duv2.y;
    float len = max(dot(tangent, tangent), dot(bitangent, bitangent));
    if (!(len > 1e-30))
        return n;
    float det = dot(front, cross(dp1, dp2));
    float inv = rsqrt(len) * (det < 0.0 ? -1.0 : 1.0);
    float3 o = tangent * (inv * t.x) - bitangent * (inv * t.y) + n * t.z;
    float l = dot(o, o);
    return l > 0.0 ? o * rsqrt(l) : n;
}
#endif

#if defined(MESH_GLASS)
// Стекло (Мк.3). Проход «стекло 3D» идёт после «освещения 3D» и рисует только части со
// стеклом (в «полигоны 3D» они не попадают, поэтому в буфере геометрии — то, что за
// ними) прямо в освещённый кадр, двумя конвейерами с одним расчётом (glass_light в
// crates/reyvec-sdf/src/surface_maps.rs, строка в строку):
// - glass3d_tint.slang (GLASS_TINT, смешивание «умножить»): то, что видно сквозь стекло,
//   умножается на пропускание T — у пустого места покрытия (1 − покрытие), у самой
//   поверхности (1 − Френель) × пропускание × цвет (цветное стекло красит свет);
// - glass3d.slang («сложить»): своё — отражение неба и солнца по Френелю и рассеянный
//   цвет непрозрачной доли поверхности, всё × покрытие.
// Стекло за непрозрачным (буфер геометрии ближе) не рисуется. Глубину стекло не пишет:
// слои стекла накладываются в порядке рисования.
[shader("fragment")]
float4 fs_main(MeshOut input) : SV_Target
{
    uint material = min(input.material, max(pc.scene[3], 1) - 1);
    uint m = pc.scene[2] + material * MATERIAL_WORDS;
    float2 dx = ddx(input.uv), dy = ddy(input.uv);
    float3 px = ddx(input.world), py = ddy(input.world);
    MeshSurface s = mesh_surface(input);
    uint flags = pc.scene[m + 3];
    if ((flags & MATERIAL_GLASS) == 0)
        discard;
    float4 g = gbuffer_load(int2(input.position.xy));
    if (g.x >= 0.0 && g.x < s.t * 0.999 - 0.002)
        discard;
    float3 color = float3(asfloat(pc.scene[m]), asfloat(pc.scene[m + 1]), asfloat(pc.scene[m + 2]));
    float alpha = asfloat(pc.scene[m + 14]);
    uint words = pc.scene[m + 15];
    float transmission = float(words & 0xffffu) / 65535.0;
    float f0 = float(words >> 16) / 65535.0;
    if ((flags & MATERIAL_TEXTURED) != 0)
    {
        float4 c = textures[NonUniformResourceIndex(pc.scene[m + 5])].SampleGrad(field_sampler, input.uv, dx, dy);
        color *= c.rgb;
        if ((flags & MATERIAL_GLASS_TEXTURE) != 0)
            alpha *= c.a;
    }
    uint normal_slot = flags >> MATERIAL_NORMAL_SHIFT;
    if (normal_slot != 0)
    {
        float3 texel = textures[NonUniformResourceIndex(normal_slot)].SampleGrad(field_sampler, input.uv, dx, dy).rgb;
        s.n = bumped_normal(s.front, s.n, px, py, dx, dy, texel);
    }
    float2 size = float2(round(pc.aspect * pc.height), pc.height);
    float2 screen = float2(input.position.x / size.x * 2.0 - 1.0, 1.0 - input.position.y / size.y * 2.0);
    float3 dir = screen_ray(screen).dir;
    float3 n = s.n;
    float fresnel = glass_fresnel(f0, saturate(dot(n, -dir)));
    float haze = haze_at(s.t);
#ifdef GLASS_TINT
    float3 through = glass_through(color, alpha, transmission, fresnel);
    return float4(lerp(through, float3(1.0, 1.0, 1.0), haze), 1.0);
#else
    float3 r = reflect(dir, n);
    float3 env = sky(r) + float3(1.0, 0.95, 0.85) * (8.0 * pow(saturate(dot(r, SUN)), 256.0));
    float3 light = float3(1.0, 0.95, 0.85) * saturate(dot(n, SUN))
                 + float3(0.25, 0.30, 0.40) * (0.5 + 0.5 * n.y) + GROUND * (0.5 - 0.5 * n.y);
    for (uint i = 0; i < lamp_count(); i++)
    {
        Lamp l = read_lamp(i);
        float3 to = l.at - input.world;
        float distance = length(to);
        light += l.color * (lamp_falloff(l, distance) * saturate(dot(n, to / max(distance, 1e-4))));
    }
    float3 glow = float3(asfloat(pc.scene[m + 10]), asfloat(pc.scene[m + 11]), asfloat(pc.scene[m + 12]));
    float3 own = glass_own(env, color * light, alpha, transmission, fresnel) + glow * alpha;
    return float4(own * (1.0 - haze), 0.0);
#endif
}
#elif defined(MESH_COLOR)
struct MeshTargets
{
    uint4 mesh : SV_Target0;
    // Мк.2: цвет полигонов упакован (pack_tint в space.slang): x — цвет текстуры (sRGB по
    // 8 бит) и байт шероховатости с металлом, y — цвет картинки свечения (sRGB по 8 бит).
    uint4 color : SV_Target1;
};

// Цвет текстуры точки (белый у материала без текстуры). Сглаживающий сэмплер с повтором
// (тот же, что у слоёв поля, binding 4) и уровни уменьшения текстуры: вдали не рябит.
// Мк.1: точка, прозрачная ниже порога выреза материала, не рисуется (листья); карта
// нормалей наклоняет нормаль точки (мелкий рельеф).
[shader("fragment")]
MeshTargets fs_main(MeshOut input)
{
    MeshTargets o;
    o.color = uint4(0, 0, 0, 0);
    uint material = min(input.material, max(pc.scene[3], 1) - 1);
    uint m = pc.scene[2] + material * MATERIAL_WORDS;
    // Наклон точки текстуры и места к соседним пикселям — до ветвления: внутри него
    // соседние пиксели могут не считаться, и уровень текстуры вышел бы любым.
    float2 dx = ddx(input.uv), dy = ddy(input.uv);
    float3 px = ddx(input.world), py = ddy(input.world);
    MeshSurface s = mesh_surface(input);
    uint flags = pc.scene[m + 3];
    float3 tint = float3(1.0, 1.0, 1.0);
    if ((flags & MATERIAL_TEXTURED) != 0)
    {
        // У соседних треугольников бывают разные текстуры: номер не общий для группы.
        uint slot = NonUniformResourceIndex(pc.scene[m + 5]);
        float4 c = textures[slot].SampleGrad(field_sampler, input.uv, dx, dy);
        if (!cutout_keeps(c.a, (flags >> MATERIAL_CUTOUT_SHIFT) & 0xffu))
            discard;
        tint = c.rgb;
    }
    uint normal_slot = flags >> MATERIAL_NORMAL_SHIFT;
    if (normal_slot != 0)
    {
        float3 texel = textures[NonUniformResourceIndex(normal_slot)].SampleGrad(field_sampler, input.uv, dx, dy).rgb;
        s.n = bumped_normal(s.front, s.n, px, py, dx, dy, texel);
    }
    // Мк.2: шероховатость (зелёный) и металл (синий) картинки, свечение — её цвет.
    float rough = 1.0, metal = 1.0;
    uint mr_slot = pc.scene[m + 8];
    if (mr_slot != 0)
    {
        float4 mr = textures[NonUniformResourceIndex(mr_slot)].SampleGrad(field_sampler, input.uv, dx, dy);
        rough = mr.g;
        metal = mr.b;
    }
    float3 glow = float3(0.0, 0.0, 0.0);
    uint emit_slot = pc.scene[m + 9];
    if (emit_slot != 0)
        glow = textures[NonUniformResourceIndex(emit_slot)].SampleGrad(field_sampler, input.uv, dx, dy).rgb;
    o.color = uint4(pack_tint(tint, rough, metal), pack_rgb8(glow), 0, 0);
    o.mesh = uint4(pack_mesh(s.t, input.material, s.n), 0, 0);
    return o;
}
#else
[shader("fragment")]
uint4 fs_main(MeshOut input) : SV_Target
{
    return mesh_point(input);
}
#endif
