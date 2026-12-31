// Сцена «3D», проход «эталон 3D» (путь ReSTIR, шаг 1, docs/rays-further.md): честный
// свет без упрощений — трассировка путей (path tracing) с накоплением. Медленно и с
// шумом, но пока камера и сцена стоят, каждый кадр добавляет по пути на пиксель, и
// картинка сходится к правде. С ним сверяются быстрые режимы.
//
// Путь пикселя: луч глаза через случайную точку пикселя (так же сглаживаются края),
// дальше до PATH_BOUNCES отскоков. В каждой точке:
// - свечение материала светит само;
// - прямой свет с долей рассеянного (1 − доля Френеля): явный луч к солнцу (случайная
//   точка диска) и к каждой лампе (случайная точка шарика), лучи тени «да или нет»;
// - дальше с долей Френеля (блеск, reflect_share) путь отражается зеркально, у
//   шероховатых — в случайную сторону конуса (как пятно размытия Л2), иначе — отскок по
//   косинусу.
// Ушёл в небо — свет неба: сверху тот же цвет, что у «света неба» быстрого режима, снизу —
// GROUND; луч глаза и зеркальные отскоки видят само небо (sky), как в быстром режиме.
// Единицы те же, что у быстрого режима (shade_surface): цвет = альбедо × освещённость,
// поэтому картинки можно сравнивать. Точки света и случайные числа — include/light3d.slang.
//
// Сумма путей — в буфере по адресу pc.edges (4 числа на пиксель), число уже накопленных
// кадров — pc.meshes (0 — начать заново), отскоков — pc.flags. Среднее пишется в картинку
// pc.target, её растягивает «вывод».
//
// Раньше здесь же был режим «качество» (ReSTIR DI/GI, кэш света, шумодав): убран
// 2026-12-31 по решению Романа, код — в истории git (до PR «удалить опыты 3D»).
//
// Не видно: модели из треугольников (их нет в поле сцены).

[[vk::binding(2, 0)]] [format("rgba16f")] RWTexture2D<float4> images[];

#include "include/march.slang"
#include "include/shade3d.slang"
#include "include/shadow3d.slang"
#include "include/trace3d.slang"
#include "include/light3d.slang"

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    return float4(0.0, 0.0, 0.0, 0.0);
}

// Прямой свет солнца и ламп в точке `q` (уже поднятой над поверхностью) с нормалью `n`;
// луч пришёл по `dir`. По случайной точке каждого источника с лучом тени.
float3 direct_light(float3 q, float3 n, float3 dir, SurfaceMaterial sm)
{
    float3 color = float3(0.0, 0.0, 0.0);
    color += sun_light(q, n, dir, sm);
    uint lamps = lamp_count();
    for (uint i = 0; i < lamps; i++)
        color += light_seen(light_sample(i + 1u, float2(rnd(), rnd()), q, n, dir, sm), q);
    return color;
}

// Свет, пришедший в глаз по лучу из `origin` по `dir` (длина до дальней плоскости
// `limit`). `spread` — ширина пикселя на метр пути, `px` — пиксель. Дымку путь не
// добавляет: `first_dist` — длина до первой точки (−1 — небо). `seen` — путь ещё не
// рассеивался (небо видно как небо).
float3 path(float3 origin, float3 dir, float limit, float spread, int2 px, uint bounces, bool seen,
           out float first_dist)
{
    float3 light = float3(0.0, 0.0, 0.0);
    float3 weight = float3(1.0, 1.0, 1.0);
    float travelled = 0.0;
    float first_t = -1.0;
    for (uint k = 0; k <= bounces; k++)
    {
        bool plane;
        float3 n;
        float2 hit = trace_eye(origin, dir, k == 0 ? limit : 80.0, plane, n);
        if (hit.x < 0.0)
        {
            light += weight * (seen ? sky(dir) : sky_light(dir));
            break;
        }
        float3 p = origin + dir * hit.x;
        travelled += hit.x;
        if (k == 0)
            first_t = hit.x;
        if (!plane)
        {
            float mean;
            n = normal_at(p, travelled, false, mean);
        }
        float3 side, up;
        basis(dir, side, up);
        float width = spread * travelled;
        SurfaceMaterial sm = surface_material(p, dir, hit.y, n, side * width, up * width, px, -1, false);
        // Шарик лампы, встреченный после рассеяния, не светит: свет лампы уже взят явным
        // лучом к ней (иначе он учёлся бы дважды, и были бы яркие точки).
        if (seen || (pc.scene[sm.at + 3] & MATERIAL_BULB) == 0)
            light += weight * sm.albedo * sm.glow;
        float3 q = p + n * (0.01 + 0.002 * travelled);
        float shine = asfloat(pc.scene[sm.at + 6]);
        float share = shine > 0.0 ? reflect_share(shine, n, dir) : 0.0;
        // Прямой свет — всегда, с долей рассеянного: случайным выбирается только, куда
        // идёт путь дальше (иначе у зеркал редкие яркие точки рассеянного света).
        float3 direct = float3(0.0, 0.0, 0.0);
        if (share < 1.0)
            direct = direct_light(q, n, dir, sm);
        light += weight * (1.0 - share) * direct;
        if (rnd() < share)
        {
            // Зеркальный отскок: с вероятностью доли Френеля, поэтому вес тот же.
            float3 r = reflect(dir, n);
            float rough = asfloat(pc.scene[sm.at + 7]);
            if (rough > 0.0)
            {
                float3 g = cone_dir(r, rough * 0.5);
                r = dot(g, n) > 0.0 ? g : r;
            }
            origin = q;
            dir = r;
            continue;
        }
        // Рассеянный отскок: с вероятностью 1 − доля, вклад (1 − доля) × цвет.
        weight *= sm.albedo;
        seen = false;
        // Русская рулетка: тусклые пути обрываются, оставшиеся весят больше.
        if (k >= 2)
        {
            float keep = clamp(max(weight.x, max(weight.y, weight.z)), 0.05, 0.95);
            if (rnd() > keep)
                break;
            weight /= keep;
        }
        origin = q;
        dir = cosine_dir(n);
    }
    first_dist = first_t;
    return light;
}

// Дымка — как у быстрого режима, по первой точке (длина `t`, −1 — небо).
float fog_at(float t)
{
    return t >= 0.0 ? haze_at(t) : 0.0;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint w, h;
    images[pc.target].GetDimensions(w, h);
    uint2 at_px = id.xy;
    if (at_px.x >= w || at_px.y >= h)
        return;
    int2 px = int2(at_px);
    uint frame = pc.meshes;
    seed_rng(at_px, frame, 0u);
    float2 jitter = float2(rnd(), rnd());
    float2 screen = float2((float(px.x) + jitter.x) / float(w) * 2.0 - 1.0, 1.0 - (float(px.y) + jitter.y) / float(h) * 2.0);
    Ray ray = screen_ray(screen);
    Ray next = screen_ray(screen + float2(2.0 / float(w), 0.0));
    float spread = length(next.dir - ray.dir);
    float first_dist;
    uint bounces = pc.flags & 15;
    float3 c = path(ray.origin, ray.dir, ray.limit, spread, px, bounces, true, first_dist);
    // Светлячки (редкий путь в яркое) не дают NaN и бесконечностей.
    if (any(isnan(c)) || any(isinf(c)))
        c = float3(0.0, 0.0, 0.0);
    c = lerp(c, sky(ray.dir), fog_at(first_dist));
    uint at = (at_px.y * w + at_px.x) * 4;
    float3 sum = c;
    if (frame > 0)
        sum += float3(asfloat(pc.edges[at]), asfloat(pc.edges[at + 1]), asfloat(pc.edges[at + 2]));
    pc.edges[at] = asuint(sum.x);
    pc.edges[at + 1] = asuint(sum.y);
    pc.edges[at + 2] = asuint(sum.z);
    images[pc.target][at_px] = float4(sum / float(frame + 1), 1.0);
}
