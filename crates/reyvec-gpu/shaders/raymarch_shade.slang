// Сцена «3D», освещение в проходе «сцена» (этапы 7.3–7.4): читает буфер геометрии
// (raymarch.slang) и тени (raymarch_shadow.slang) и красит точку: материал, сетка пола,
// солнце с мягкой тенью, свет неба с затенением в углах, лампы, свечение, блик и дымка.
// Прямой вывод (7.20а): при разрешении 3D 100 % и кадре, где нет ничего, кроме «3D», этот
// же шейдер красит прямо в окно; тогда стоит SPACE_FLAG_DITHER (шум как в present.slang).

#include "include/space.slang"
#include "include/shade3d.slang"
#include "include/dither.slang"

#ifdef REYVEC_SOLID_QUAD
// Сплошной материал пикселя (0028). Сначала один расчёт в середине пикселя; рельеф — по
// разности высот и точек с соседом по квадрату 2×2 (ddx_fine/ddy_fine). Если сосед не
// годится (другой кусок, другая поверхность за краем) или рисунок между соседями резкий
// (тонкие кольца издали, крапинки — иначе «лесенка»), добавляются две пробы внутри
// пикселя: среднее трёх и плоскость через их высоты. Так плавный рисунок стоит один
// расчёт, резкий — три, как раньше (на 5080 вблизи сосны три пробы везде давали 1,94 мс
// освещения против 0,09 без материалов, 2026-12-27). Вызывается до любых ветвлений:
// производные верны, только пока весь квадрат считает вместе.
void solid_quad_prepare(float2 screen, float4 g, int2 px)
{
    solid_quad.ok = false;
    solid_quad.at = 0;
    uint at = 0;
    float3 p = float3(0.0);
    float3 n = float3(0.0, 1.0, 0.0);
    float3 ax = float3(0.0);
    float3 ay = float3(0.0);
    float foot = 0.0;
    SolidAt a;
    SolidFrame frame;
    frame.r0 = float3(1.0, 0.0, 0.0);
    frame.r1 = float3(0.0, 1.0, 0.0);
    frame.r2 = float3(0.0, 0.0, 1.0);
    uint along = 0;
    if (g.x >= 0.0)
    {
        uint material = min(uint(g.y + 0.5), max(pc.scene[3], 1) - 1);
        uint m = pc.scene[2] + material * MATERIAL_WORDS;
        if ((pc.scene[m + 3] & MATERIAL_SOLID) != 0)
        {
            at = pc.scene[m + 5];
            Ray ray = screen_ray(screen);
            p = ray.origin + ray.dir * g.x;
            n = oct_decode(g.zw);
            // След пикселя на поверхности, как в shade_lit и solid_surface_filtered.
            float2 size = float2(round(pc.aspect * pc.height), pc.height);
            Ray rx = screen_ray(screen + float2(2.0 / size.x, 0.0));
            Ray ry = screen_ray(screen - float2(0.0, 2.0 / size.y));
            ax = rx.origin - ray.origin + (rx.dir - ray.dir) * g.x;
            ay = ry.origin - ray.origin + (ry.dir - ray.dir) * g.x;
            float facing = min(dot(n, ray.dir), -0.2);
            ax -= ray.dir * (dot(n, ax) / facing);
            ay -= ray.dir * (dot(n, ay) / facing);
            foot = max(length(ax), length(ay));
            float grow = max(1.0, 0.0003 / max(foot, 1e-9));
            ax *= grow;
            ay *= grow;
            solid_pixel = px;
            solid_pixel_material = material;
            frame = solid_frame(at, p);
            a = solid_piece_at(frame, at, p, n, 0.5 * foot * grow, along);
        }
    }
    float3 pax = solid_to_piece(solid_frame_vector(frame, ax), along);
    float3 pay = solid_to_piece(solid_frame_vector(frame, ay), along);
    float3 albedo = float3(0.0);
    float rough = 0.0;
    float h0 = 0.0;
    float d1 = 0.0;
    float d2 = 0.0;
    float3 dpx = float3(0.0);
    float3 dpy = float3(0.0);
    float dhx = 0.0;
    float dhy = 0.0;
    bool quad = false;
    uint count = 0;
    // Одна копия solid_raw в цикле: тело материала большое, три вставки раздували шейдер.
    [loop]
    for (uint i = 0; i < 3; i++)
    {
        if (i > 0 && quad)
            break;
        if (at != 0)
        {
            // Середина, затем две пробы: вместе треугольник вокруг точки чуть ниже середины.
            float2 o = i == 0 ? float2(0.0) : float2(i == 1 ? 0.45 : -0.45, -0.26);
            SolidRaw r = solid_any_raw(a, a.p + pax * o.x + pay * o.y);
            albedo += clamp(r.c, float3(0.003), float3(0.92));
            rough += clamp(r.r, 0.04, 1.0);
            count += 1;
            if (i == 0)
                h0 = r.h;
            else if (i == 1)
                d1 = r.h - h0;
            else
                d2 = r.h - h0;
        }
        if (i == 0)
        {
            // Первый шаг — весь квадрат 2×2 вместе (никто ещё не вышел из цикла):
            // производные здесь верны.
            float lum = dot(albedo, float3(0.2126, 0.7152, 0.0722));
            dpx = ddx_fine(p);
            dpy = ddy_fine(p);
            dhx = ddx_fine(h0);
            dhy = ddy_fine(h0);
            float dk = abs(ddx_fine(float(at))) + abs(ddy_fine(float(at)));
            float dl = max(abs(ddx_fine(lum)), abs(ddy_fine(lum)));
            // Сосед на той же поверхности: тот же кусок, точка не дальше четырёх следов
            // пикселя, рисунок между ними плавный.
            float near = 4.0 * max(foot, 1e-6);
            quad = at == 0 || (dk == 0.0 && length(dpx) <= near && length(dpy) <= near
                && dl <= 0.03 + 0.1 * lum);
        }
    }
    if (at == 0)
        return;
    float gx = dhx;
    float gy = dhy;
    float3 bx = dpx;
    float3 by = dpy;
    if (!quad)
    {
        // h1 − h0 = 0,45·gx − 0,26·gy, h2 − h0 = −0,45·gx − 0,26·gy (на пиксель).
        gx = (d1 - d2) / 0.9;
        gy = -(d1 + d2) / 0.52;
        bx = ax;
        by = ay;
    }
    // Наклон высоты по поверхности grad: grad·bx = gx, grad·by = gy (grad в плоскости bx, by).
    float aa = dot(bx, bx);
    float ab = dot(bx, by);
    float bb = dot(by, by);
    float det = aa * bb - ab * ab;
    float3 grad = det > 1e-20 ? (bx * (gx * bb - gy * ab) + by * (gy * aa - gx * ab)) / det : float3(0.0);
    SolidSurface s;
    s.albedo = albedo / float(count) * frame.stain_color;
    s.normal = normalize(n - grad);
    s.rough = min(rough / float(count) + frame.stain_rough, 1.0);
    s.metal = solid_any_metalness(a);
    solid_quad.ok = true;
    solid_quad.at = at;
    solid_quad.surface = s;
}
#endif

float3 shade_pixel(VertexOut input)
{
    int2 px = int2(input.position.xy);
#ifdef REYVEC_SOLID_QUAD
    solid_quad_prepare(input.screen, gbuffer_load(px), px);
#endif
    // Края форм (7.6о): цвет из нескольких лучей внутри пикселя уже посчитан.
    if ((pc.flags & SPACE_FLAG_EDGES) != 0)
    {
        float4 edge = textures[pc.target].Load(int3(px, 0));
        if (edge.a > 0.0)
            return edge.rgb;
    }
    float4 g = gbuffer_load(px);
    return shade_point(input.screen, g, px);
}

[shader("fragment")]
float4 fs_main(VertexOut input) : SV_Target
{
    float3 c = shade_pixel(input);
    if ((pc.flags & SPACE_FLAG_DITHER) != 0)
        c = dither(c, input.position.xy);
    return float4(c, 1.0);
}
