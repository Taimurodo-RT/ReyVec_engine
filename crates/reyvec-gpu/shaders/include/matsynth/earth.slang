// SPDX-License-Identifier: MPL-2.0
// Matsynth (github.com/xirtus/Matsynth), перенесено с WGSL на Slang для ReyVec машинно,
// строка в строку: third_party/matsynth/port/wgsl2slang.py. Руками не править: правка —
// в .wgsl рядом с solid.rs, потом port/check.sh (перенос и сверка с Rust).
// Ground that is ground all the way down: earth_look(EarthAt) -> EarthLook. No bindings.
// Needs tools.wgsl (or all of SOLID_WGSL) before it. The twin of src/earth.rs, which explains
// each step; tests/solid_gpu.rs holds the two together.

static const uint EARTH_FOREST = 0u;
static const uint EARTH_LOAM = 1u;
static const uint EARTH_GARDEN = 2u;
static const uint EARTH_CLAY = 3u;
static const uint EARTH_SANDY = 4u;
static const uint EARTH_CHALK = 5u;

struct EarthAt
{
    float3 p;  // world metres, y up
    float deep;  // metres below the untouched surface
    float3 n;
    float px;  // width of a pixel there, metres
    uint earth;
    float loose;  // the fields of foreplay-ground's GroundCell
    float sat;
    float film;
    float wear;
    float cover;  // living cover 0..1: what grows here plus GroundCell.growth
};
struct EarthLook
{
    float3 albedo;  // linear
    float rough;
    float3 normal;
    float height;  // relief above the surface, metres
};
struct EarthProfile
{
    float3 a; float3 b; float3 c; float3 d;
    float3 ends; float crumb; float3 stone; float stones;
    float3 shade; float crack; float3 lit;
};

EarthProfile earth_profile(uint e) {
    let grass0 = float3(0.026, 0.044, 0.012); let grass1 = float3(0.105, 0.150, 0.042);
    let turf0 = float3(0.040, 0.050, 0.018); let turf1 = float3(0.160, 0.165, 0.065);
    switch (e) {
        case 0u: { return EarthProfile(float3(0.034, 0.022, 0.014), float3(0.064, 0.040, 0.024), float3(0.165, 0.098, 0.050), float3(0.26, 0.185, 0.115),
            float3(0.03, 0.12, 0.45), 0.0065, float3(0.21, 0.19, 0.16), 0.10, float3(0.022, 0.036, 0.007), 0.0, float3(0.120, 0.150, 0.030)); }
        case 1u: { return EarthProfile(float3(0.080, 0.056, 0.035), float3(0.084, 0.058, 0.038), float3(0.185, 0.125, 0.075), float3(0.29, 0.22, 0.145),
            float3(0.02, 0.22, 0.60), 0.0060, float3(0.25, 0.22, 0.18), 0.07, grass0, 0.25, grass1); }
        case 2u: { return EarthProfile(float3(0.034, 0.024, 0.017), float3(0.048, 0.033, 0.023), float3(0.150, 0.100, 0.060), float3(0.27, 0.20, 0.13),
            float3(0.05, 0.38, 0.70), 0.0070, float3(0.24, 0.21, 0.18), 0.03, grass0, 0.0, grass1); }
        case 3u: { return EarthProfile(float3(0.120, 0.072, 0.043), float3(0.155, 0.083, 0.046), float3(0.30, 0.130, 0.060), float3(0.35, 0.200, 0.110),
            float3(0.015, 0.10, 0.55), 0.0110, float3(0.27, 0.20, 0.15), 0.03, turf0, 1.0, turf1); }
        case 4u: { return EarthProfile(float3(0.150, 0.115, 0.077), float3(0.185, 0.140, 0.092), float3(0.33, 0.245, 0.150), float3(0.42, 0.33, 0.22),
            float3(0.02, 0.16, 0.50), 0.0028, float3(0.33, 0.28, 0.22), 0.05, turf0, 0.0, turf1); }
        default: { return EarthProfile(float3(0.078, 0.058, 0.040), float3(0.120, 0.092, 0.067), float3(0.34, 0.290, 0.220), float3(0.62, 0.60, 0.53),
            float3(0.02, 0.14, 0.32), 0.0065, float3(0.60, 0.58, 0.52), 0.26, turf0, 0.0, turf1); }
    }
}

float earth_thread(float3 p, float f) {
    return length(float2(solid_noise(p * f), solid_noise(p * f + float3(19.7, 7.3, 41.1)))) / (1.7 * f);
}
float3 earth_pebble(float3 p, float f, float share) {
    let q = p * f;
    let i = floor(q);
    let c = int3(i);
    var best = float3(9.0, 0.0, 0.0);
    let bump = 1.0 + 0.20 * solid_noise(q * 3.1) + 0.10 * solid_noise(q * 7.7);
    for (var k = 0; k < 27; k++) {
        let o = int3(k % 3, (k / 3) % 3, k / 9) - 1;
        let id = solid_hash(c.x + o.x, c.y + o.y, c.z + o.z);
        if (solid_unit(id) > share) { continue; }
        let r = solid_three((id * 0x9e3779b1u) ^ (id >> 13u));
        let t = solid_three((id * 0x85ebca6bu) ^ (id >> 11u));
        let d = q - i - float3(o) - r;
        let sn = sin(t.x * 6.2831853); let cs = cos(t.x * 6.2831853);
        let e = float3(d.x * cs + d.z * sn, (d.z * cs - d.x * sn) / lerp(0.58, 0.95, t.z), d.y / 0.62);
        let l = length(e) / lerp(0.20, 0.52, t.y) * bump;
        if (l < best.x) { best = float3(l, r.x, r.y); }
    }
    return best;
}
float2 earth_site(float2 i, int2 o, float2 x) {
    let r = solid_three(solid_hash(int(i.x) + o.x, 77, int(i.y) + o.y));
    return i + float2(o) + 0.12 + 0.76 * r.xy - x;
}
float earth_plates(float2 x) {
    let i = floor(x);
    var near = float2(0.0); var least = 9.0;
    for (var k = 0; k < 9; k++) {
        let q = earth_site(i, int2(k % 3, k / 3) - 1, x);
        if (dot(q, q) < least) { least = dot(q, q); near = q; }
    }
    var edge = 9.0;
    for (var k = 0; k < 25; k++) {
        let q = earth_site(i, int2(k % 5, k / 5) - 2, x);
        let u = q - near;
        let l = length(u);
        if (l > 1e-4) { edge = min(edge, dot(0.5 * (q + near), u) / l); }
    }
    return edge;
}
float earth_dome(float4 g) { return solid_ss(0.0, 0.5, g.x); }
float earth_pit(float4 g, float least, float mean, float k) { return lerp(mean, lerp(least, 1.0, solid_ss(0.0, 0.32, g.x)), k); }
float earth_stick(float u, float v, float z) { return solid_ss(0.42, 0.56, solid_noise(float3(u * 46.0, z, v * 460.0))); }

// One layer of lumps on what lies below it (tone, height). See src/earth.rs `lumps`.
float2 earth_layer(float2 below, float3 p, float n, float f, float share, float mean, float px) {
    let k = solid_keep(0.8 / f, px);
    if (k <= 0.0) { return below; }
    let q = earth_pebble(p + n * float3(5.3, 2.9, 7.1), f, share);
    let g = q.x / 1.6;
    let on = solid_ss(1.0, 0.92, g);
    let under = 1.0 - 0.45 * solid_ss(1.25, 1.0, g);
    let own = (0.78 + 0.44 * q.y) * (1.0 - 0.45 * solid_ss(0.50, 1.0, g));
    let t = lerp(below.x * under, own * lerp(1.0, below.x, 0.55), on);
    let l = lerp(below.y, (0.50 * sqrt(max(1.0 - g * g, 0.0)) + 0.05) / f + 0.45 * below.y, on);
    return lerp(below, float2(t / mean, l), k);
}
float2 earth_lumps(float3 p, float size, float px) {
    let grit = solid_noise(p * (2.6 / size)) * solid_keep(0.4 * size, px);
    var w = float2(1.0 + 0.30 * grit, 0.10 * size * grit);
    w = earth_layer(w, p, 0.0, 1.10 / size, 1.0, 0.8529, px);
    w = earth_layer(w, p, 1.0, 0.42 / size, 0.85, 0.8674, px);
    w = earth_layer(w, p, 2.0, 0.20 / size, 0.45, 0.9204, px);
    return float2(w.x, w.y - 0.6 * size);
}

SolidRaw earth_raw(EarthAt a, float3 p) {
    let s = earth_profile(a.earth);
    let up = solid_ss(0.35, 0.75, a.n.y);
    let heap = solid_ss(0.4, 7.0, a.loose);
    let hard = a.wear * (1.0 - heap);

    let mat_ = solid_ss(0.42, 0.62, a.cover * 1.25 - 0.10 + 0.24 * solid_fbm(float3(p.x * 6.5, 3.5, p.z * 6.5))) * up * (1.0 - 0.85 * a.wear) * (1.0 - heap) * solid_ss(0.045, 0.012, a.deep);
    let bend = float3(solid_noise(p * 60.0), solid_noise(p * 60.0 + float3(31.0, 0.0, 0.0)), solid_noise(p * 60.0 + float3(0.0, 57.0, 0.0))) * 0.35;
    let size = s.crumb;
    // ReyVec: under full cover the soil is not seen (see src/earth.rs `raw`).
    var c = float3(0.0); var h = 0.0; var r = 0.96;
    if (mat_ < 1.0) {
    let d0 = max(a.deep + a.p.y - p.y, 0.0);
    let d = d0 * (1.0 + 0.30 * solid_noise(p * 2.9)) + 0.10 * s.ends.x * solid_noise(p * 40.0) + 0.02 * solid_ss(0.02, 0.15, d0) * solid_fbm(p * 11.0);
    c = lerp(s.a, s.b, solid_ss(s.ends.x * 0.5, s.ends.x * 1.5, d));
    c = lerp(c, s.c, solid_ss(s.ends.y * 0.82, s.ends.y * 1.18, d));
    c = lerp(c, s.d, solid_ss(s.ends.z * 0.84, s.ends.z * 1.16, d));
    c = lerp(c, lerp(c, s.c, 0.18) * 1.10, heap);
    c *= 1.0 + 0.16 * solid_fbm(p * 4.3);

    let kb = solid_keep(3.0 * size, a.px); let km = solid_keep(1.1 * size, a.px); let ks = solid_keep(0.36 * size, a.px);
    var big = float4(0.0); var mid = float4(0.0); var small = float4(0.0);
    if (heap < 1.0) {
        if (kb > 0.0) { big = solid_grains(p * (0.30 / size) + bend); }
        if (km > 0.0) { mid = solid_grains(p * (0.85 / size) + bend); }
        if (ks > 0.0) { small = solid_grains(p * (2.7 / size)); }
    }
    let open = (1.0 - 0.85 * hard) * (1.0 - 0.65 * s.crack * up * (1.0 - heap) * solid_ss(0.6, 0.2, a.sat));
    let rough = open * max(lerp(0.55, 1.0, solid_ss(-0.4, 0.4, solid_noise(p * 13.0))), heap);
    h = rough * size * (0.85 * (earth_dome(big) * (0.5 + big.y) - 0.35) * kb + 0.42 * (earth_dome(mid) * (0.4 + mid.y) - 0.3) * km + 0.13 * (earth_dome(small) - 0.4) * ks);
    let shade = earth_pit(big, 0.62, 0.816, kb) * earth_pit(mid, 0.58, 0.797, km) * earth_pit(small, 0.72, 0.865, ks) / 0.729;
    var tone = lerp(1.0, shade * (1.0 + 0.24 * (big.z - 0.5) * kb + 0.30 * (mid.z - 0.5) * km), 0.30 + 0.70 * rough);
    if (heap > 0.0) {
        let l = earth_lumps(p, size, a.px);
        tone = lerp(tone, l.x, heap);
        h = lerp(h, l.y, heap);
    }
    c *= tone;
    c *= 1.0 + 0.09 * hard;
    r = lerp(0.96, 0.80, hard);

    let dry = solid_ss(0.45, 0.10, a.sat) * s.crack * up * (1.0 - heap) * solid_ss(0.30, 0.05, a.deep) * solid_keep(0.012, a.px);
    if (dry > 0.0) {
        let gap = earth_plates(p.xz * 11.0 + 0.10 * float2(solid_noise(p * 38.0), solid_noise(p * 38.0 + float3(31.0, 0.0, 0.0))));
        let line = solid_ss(0.050, 0.018, gap) * dry * solid_ss(-0.55, 0.1, solid_noise(p * 3.1));
        c *= 1.0 - 0.80 * line;
        h -= 0.007 * line;
    }

    let share = s.stones * (0.5 + 2.2 * solid_ss(0.05, s.ends.z, d));
    var g1 = float3(9.0, 0.5, 0.5); var g2 = g1;
    if (solid_keep(0.5 / 21.0, a.px) > 0.0) { g1 = earth_pebble(p, 21.0, share); }
    if (solid_keep(0.5 / 52.0, a.px) > 0.0) { g2 = earth_pebble(p + float3(3.7, 1.9, 8.3), 52.0, 1.4 * share); }
    let first = g1.x < g2.x;
    let g = select(first, g1, g2);
    let wide = select(first, 1.0 / 21.0, 1.0 / 52.0);
    let kw = solid_keep(0.5 * wide, a.px);
    let stone = solid_ss(1.0, 0.94, g.x) * kw;
    let face = 1.0 + 0.10 * solid_noise(p * 170.0) + 0.14 * solid_noise(p * 700.0) * solid_keep(0.0014, a.px) + 0.45 * (g.y - 0.5);
    let rock = s.stone * face * float3(1.0 + 0.16 * (g.z - 0.5), 1.0, 1.0 - 0.22 * (g.z - 0.5));
    let clean = 0.90 - 0.45 * solid_ss(0.55, 1.0, g.x) - 0.35 * solid_ss(-0.1, 0.5, solid_noise(p * 75.0));
    c = lerp(c, rock, stone * clean);
    c *= 1.0 - 0.42 * solid_ss(1.25, 1.0, g.x) * (1.0 - stone) * kw;
    h = lerp(h, wide * 0.17 * sqrt(max(1.0 - g.x * g.x, 0.0)) + 0.00035 * solid_noise(p * 210.0), stone);
    r = lerp(r, 0.78, stone);

    let deepest = solid_ss(s.ends.z * 1.2, s.ends.x, d) * (1.0 - stone) * (1.0 - 0.7 * heap);
    let seen = deepest * lerp(1.0, 0.25 + 0.75 * solid_ss(0.0, 0.02, a.deep), up);
    let thick = solid_ss(0.0026, 0.0018, earth_thread(p, 6.0)) * solid_keep(0.004, a.px);
    let fine = solid_ss(0.00075, 0.00045, earth_thread(p, 31.0)) * solid_keep(0.0014, a.px);
    c = lerp(c, float3(0.27, 0.185, 0.110) * (0.85 + 0.35 * solid_noise(p * 300.0)), 0.80 * max(thick, fine) * seen);
    h += 0.0011 * thick * seen + 0.0003 * fine * seen;

    let lie = (1.0 - solid_ss(0.0, 0.012, a.deep)) * up * (1.0 - a.wear) * (1.0 - heap) * solid_keep(0.0025, a.px);
    let bits = max(max(earth_stick(p.x + 0.4 * p.z, p.z - 0.4 * p.x, 2.5), earth_stick(p.z - 0.7 * p.x, p.x + 0.7 * p.z, 7.5)), earth_stick(0.3 * p.x - p.z, p.x + 0.3 * p.z, 5.5));
    c = lerp(c, lerp(float3(0.23, 0.150, 0.080), float3(0.33, 0.27, 0.165), big.w) * (0.9 + 0.3 * solid_noise(p * 90.0)), 0.75 * bits * lie);
    h += 0.0009 * bits * lie;

    }
    if (mat_ > 0.0) {
        let moss = a.earth == EARTH_FOREST;
        let f = select(moss, 185.0, 260.0);
        let m = solid_grains(p * float3(f, f * select(moss, 1.0, 0.30), f) + bend * 1.4);
        let kt = solid_keep(3.0 / f, a.px);
        let tuft = solid_ss(0.0, 0.55, m.x);
        let area = solid_noise(float3(p.x * 1.6, 5.5, p.z * 1.6)) + 0.5 * solid_noise(float3(p.x * 8.0, 8.5, p.z * 8.0));
        let lit = lerp(0.40, tuft * (0.55 + 0.75 * m.y) + 0.10, kt) * (1.0 + 0.30 * area);
        var green = lerp(s.shade, s.lit, clamp(lit, 0.0, 1.0));
        green = lerp(green, float3(0.24, 0.19, 0.085), select(moss, 0.10, 0.22) * lerp(0.325, solid_ss(0.60, 0.75, m.z), kt));
        c = lerp(c, green, mat_);
        h = lerp(h, h * 0.3 + select(moss, 0.006, 0.004) * tuft * kt + 0.004 * area, mat_);
        r = lerp(r, 0.88, mat_);
    }

    let soak = solid_ss(0.05, 0.85, max(a.sat, solid_ss(0.0, 0.001, a.film)));
    c = lerp(c, pow(max(c, float3(0.0)), float3(1.12)) * 0.66, soak * (1.0 - 0.6 * mat_));
    r = lerp(r, 0.52, soak * (1.0 - 0.5 * mat_) * solid_ss(0.4, 1.0, a.sat));
    if (a.film > 0.0) {
        let level = a.film - 0.45 * size;
        let under = solid_ss(-0.0004, 0.0004, level - h) * up;
        c = lerp(c, lerp(c * 0.72, s.b * 0.9, solid_ss(0.0, 0.03, level - h)), under);
        h = lerp(h, max(level, h), under);
        r = lerp(r, 0.04, under);
    }
    return SolidRaw(c, r, h);
}

EarthLook earth_look(EarthAt a) {
    let w = earth_raw(a, a.p);
    let e = max(a.px, 0.00025);
    let t = select(abs(a.n.x) < 0.8, float3(1.0, 0.0, 0.0), float3(0.0, 1.0, 0.0));
    let u = normalize(t - a.n * dot(t, a.n));
    let v = cross(a.n, u);
    let hu = (earth_raw(a, a.p + u * e).h - w.h) / e;
    let hv = (earth_raw(a, a.p + v * e).h - w.h) / e;
    return EarthLook(clamp(w.c, float3(0.003), float3(0.92)), clamp(w.r, 0.04, 1.0), normalize(a.n - u * hu - v * hv), w.h);
}

