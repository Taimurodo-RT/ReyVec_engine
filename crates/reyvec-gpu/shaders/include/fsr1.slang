// Растяжение FSR 1 (EASU) — перевод строка в строку easu_pixel из
// crates/reyvec-gpu/src/fsr1.rs (процессор — эталон, там же тесты). Источник: FsrEasuF в
// ffx_fsr1.h, AMD FidelityFX Super Resolution 1 (github.com/GPUOpen-Effects/FidelityFX-FSR),
// лицензия MIT, © 2021 Advanced Micro Devices, Inc. Без gather4: двенадцать точек — по
// одной, с зажимом в пределы картинки.

float fsr_rcp_lo(float x)
{
    return asfloat(0x7ef07ebbu - asuint(x));
}

float fsr_rsq_lo(float x)
{
    return asfloat(0x5f347d74u - (asuint(x) >> 1));
}

float fsr_luma(float3 c)
{
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

void fsr_set(inout float2 dir, inout float len, float w, float a, float b, float c, float d, float e)
{
    float dc = d - c;
    float cb = c - b;
    float len_x = fsr_rcp_lo(max(abs(dc), abs(cb)));
    float dir_x = d - b;
    dir.x += dir_x * w;
    len_x = saturate(abs(dir_x) * len_x);
    len_x *= len_x;
    len += len_x * w;
    float ec = e - c;
    float ca = c - a;
    float len_y = fsr_rcp_lo(max(abs(ec), abs(ca)));
    float dir_y = e - a;
    dir.y += dir_y * w;
    len_y = saturate(abs(dir_y) * len_y);
    len_y *= len_y;
    len += len_y * w;
}

void fsr_tap(inout float3 sum, inout float weight, float2 off, float2 dir, float2 len, float lob,
             float clp, float3 c)
{
    float vx = (off.x * dir.x + off.y * dir.y) * len.x;
    float vy = (off.x * -dir.y + off.y * dir.x) * len.y;
    float d2 = min(vx * vx + vy * vy, clp);
    float wb = 2.0 / 5.0 * d2 - 1.0;
    float wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    wb = 25.0 / 16.0 * wb - (25.0 / 16.0 - 1.0);
    float w = wb * wa;
    sum += c * w;
    weight += w;
}

float3 fsr_fetch(Texture2D small, int2 p, int2 last)
{
    return small.Load(int3(clamp(p, int2(0, 0), last), 0)).rgb;
}

// Цвет пикселя ip кадра dst, растянутого из картинки small размером src.
float3 fsr_easu(Texture2D small, uint2 ip, uint2 src, uint2 dst)
{
    float2 scale = float2(src) / float2(dst);
    float2 pp = float2(ip) * scale + (0.5 * scale - 0.5);
    float2 fp = floor(pp);
    pp -= fp;
    int2 q = int2(fp);
    int2 last = int2(src) - 1;
    float3 b = fsr_fetch(small, q + int2(0, -1), last);
    float3 c = fsr_fetch(small, q + int2(1, -1), last);
    float3 e = fsr_fetch(small, q + int2(-1, 0), last);
    float3 f = fsr_fetch(small, q + int2(0, 0), last);
    float3 g = fsr_fetch(small, q + int2(1, 0), last);
    float3 h = fsr_fetch(small, q + int2(2, 0), last);
    float3 i = fsr_fetch(small, q + int2(-1, 1), last);
    float3 j = fsr_fetch(small, q + int2(0, 1), last);
    float3 k = fsr_fetch(small, q + int2(1, 1), last);
    float3 l = fsr_fetch(small, q + int2(2, 1), last);
    float3 n = fsr_fetch(small, q + int2(0, 2), last);
    float3 o = fsr_fetch(small, q + int2(1, 2), last);
    float bl = fsr_luma(b);
    float cl = fsr_luma(c);
    float el = fsr_luma(e);
    float fl = fsr_luma(f);
    float gl = fsr_luma(g);
    float hl = fsr_luma(h);
    float il = fsr_luma(i);
    float jl = fsr_luma(j);
    float kl = fsr_luma(k);
    float ll = fsr_luma(l);
    float nl = fsr_luma(n);
    float ol = fsr_luma(o);
    float2 dir = float2(0.0, 0.0);
    float len = 0.0;
    fsr_set(dir, len, (1.0 - pp.x) * (1.0 - pp.y), bl, el, fl, gl, jl);
    fsr_set(dir, len, pp.x * (1.0 - pp.y), cl, fl, gl, hl, kl);
    fsr_set(dir, len, (1.0 - pp.x) * pp.y, fl, il, jl, kl, nl);
    fsr_set(dir, len, pp.x * pp.y, gl, jl, kl, ll, ol);
    float dir_r = dir.x * dir.x + dir.y * dir.y;
    bool zero = dir_r < 1.0 / 32768.0;
    dir_r = zero ? 1.0 : fsr_rsq_lo(dir_r);
    dir.x = zero ? 1.0 : dir.x;
    dir *= dir_r;
    len = len * 0.5;
    len *= len;
    float stretch = (dir.x * dir.x + dir.y * dir.y) * fsr_rcp_lo(max(abs(dir.x), abs(dir.y)));
    float2 len2 = float2(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    float lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    float clp = fsr_rcp_lo(lob);
    float3 lo = min(min(f, g), min(j, k));
    float3 hi = max(max(f, g), max(j, k));
    float3 sum = float3(0.0, 0.0, 0.0);
    float weight = 0.0;
    fsr_tap(sum, weight, float2(0.0, -1.0) - pp, dir, len2, lob, clp, b);
    fsr_tap(sum, weight, float2(1.0, -1.0) - pp, dir, len2, lob, clp, c);
    fsr_tap(sum, weight, float2(-1.0, 1.0) - pp, dir, len2, lob, clp, i);
    fsr_tap(sum, weight, float2(0.0, 1.0) - pp, dir, len2, lob, clp, j);
    fsr_tap(sum, weight, float2(0.0, 0.0) - pp, dir, len2, lob, clp, f);
    fsr_tap(sum, weight, float2(-1.0, 0.0) - pp, dir, len2, lob, clp, e);
    fsr_tap(sum, weight, float2(1.0, 1.0) - pp, dir, len2, lob, clp, k);
    fsr_tap(sum, weight, float2(2.0, 1.0) - pp, dir, len2, lob, clp, l);
    fsr_tap(sum, weight, float2(2.0, 0.0) - pp, dir, len2, lob, clp, h);
    fsr_tap(sum, weight, float2(1.0, 0.0) - pp, dir, len2, lob, clp, g);
    fsr_tap(sum, weight, float2(1.0, 2.0) - pp, dir, len2, lob, clp, o);
    fsr_tap(sum, weight, float2(0.0, 2.0) - pp, dir, len2, lob, clp, n);
    return min(hi, max(lo, sum * (1.0 / weight)));
}

// Резкость RCAS (Гр.2) — перевод rcas, to_unit, from_unit и easu_rcas_pixel из
// crates/reyvec-gpu/src/fsr1.rs (FsrRcasF в ffx_fsr1.h, без FSR_RCAS_DENOISE).
static const float FSR_RCAS_LIMIT = 0.25 - 1.0 / 16.0;

float fsr_rcp_med(float x)
{
    float b = asfloat(0x7ef19fffu - asuint(x));
    return b * (-b * x + 2.0);
}

float3 fsr_to_unit(float3 c)
{
    c = max(c, 0.0);
    return c / (1.0 + c);
}

float3 fsr_from_unit(float3 t)
{
    t = clamp(t, 0.0, 0.999);
    return t / (1.0 - t);
}

float3 fsr_rcas(float3 b, float3 d, float3 e, float3 f, float3 h, float strength)
{
    float3 mn4 = min(min(b, d), min(f, h));
    float3 mx4 = max(max(b, d), max(f, h));
    float3 hit_min = min(mn4, e) * (1.0 / (4.0 * mx4));
    float3 hit_max = (1.0 - max(mx4, e)) * (1.0 / (4.0 * mn4 - 4.0));
    float3 l = max(-hit_min, hit_max);
    float lobe = max(-FSR_RCAS_LIMIT, min(max(max(l.r, l.g), l.b), 0.0)) * strength;
    float r = fsr_rcp_med(4.0 * lobe + 1.0);
    return (lobe * b + lobe * d + lobe * h + lobe * f + e) * r;
}

// EASU и RCAS вместе: растянутый пиксель и четыре растянутых соседа (у края кадра — сам
// пиксель), RCAS в цвете до белого.
float3 fsr_easu_rcas(Texture2D small, uint2 ip, uint2 src, uint2 dst, float strength)
{
    int2 last = int2(dst) - 1;
    int2 p = int2(ip);
    float3 b = fsr_to_unit(fsr_easu(small, uint2(clamp(p + int2(0, -1), int2(0, 0), last)), src, dst));
    float3 d = fsr_to_unit(fsr_easu(small, uint2(clamp(p + int2(-1, 0), int2(0, 0), last)), src, dst));
    float3 e = fsr_to_unit(fsr_easu(small, ip, src, dst));
    float3 f = fsr_to_unit(fsr_easu(small, uint2(clamp(p + int2(1, 0), int2(0, 0), last)), src, dst));
    float3 h = fsr_to_unit(fsr_easu(small, uint2(clamp(p + int2(0, 1), int2(0, 0), last)), src, dst));
    return fsr_from_unit(fsr_rcas(b, d, e, f, h, strength));
}
