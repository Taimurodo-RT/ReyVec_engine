// SPDX-License-Identifier: MPL-2.0
// Ground that is ground all the way down: earth_look(EarthAt) -> EarthLook. No bindings.
// Needs tools.wgsl (or all of SOLID_WGSL) before it. The twin of src/earth.rs, which explains
// each step; tests/solid_gpu.rs holds the two together.

const EARTH_FOREST = 0u;
const EARTH_LOAM = 1u;
const EARTH_GARDEN = 2u;
const EARTH_CLAY = 3u;
const EARTH_SANDY = 4u;
const EARTH_CHALK = 5u;

struct EarthAt {
    p: vec3f,       // world metres, y up
    deep: f32,      // metres below the untouched surface
    n: vec3f,
    px: f32,        // width of a pixel there, metres
    earth: u32,
    loose: f32,     // the fields of foreplay-ground's GroundCell
    sat: f32,
    film: f32,
    wear: f32,
    cover: f32,     // living cover 0..1: what grows here plus GroundCell.growth
};
struct EarthLook {
    albedo: vec3f,  // linear
    rough: f32,
    normal: vec3f,
    height: f32,    // relief above the surface, metres
};
struct EarthProfile {
    a: vec3f, b: vec3f, c: vec3f, d: vec3f,
    ends: vec3f, crumb: f32, stone: vec3f, stones: f32,
    shade: vec3f, crack: f32, lit: vec3f,
};

fn earth_profile(e: u32) -> EarthProfile {
    let grass0 = vec3f(0.026, 0.044, 0.012); let grass1 = vec3f(0.105, 0.150, 0.042);
    let turf0 = vec3f(0.040, 0.050, 0.018); let turf1 = vec3f(0.160, 0.165, 0.065);
    switch e {
        case 0u: { return EarthProfile(vec3f(0.034, 0.022, 0.014), vec3f(0.064, 0.040, 0.024), vec3f(0.165, 0.098, 0.050), vec3f(0.26, 0.185, 0.115),
            vec3f(0.03, 0.12, 0.45), 0.0065, vec3f(0.21, 0.19, 0.16), 0.10, vec3f(0.022, 0.036, 0.007), 0.0, vec3f(0.120, 0.150, 0.030)); }
        case 1u: { return EarthProfile(vec3f(0.080, 0.056, 0.035), vec3f(0.084, 0.058, 0.038), vec3f(0.185, 0.125, 0.075), vec3f(0.29, 0.22, 0.145),
            vec3f(0.02, 0.22, 0.60), 0.0060, vec3f(0.25, 0.22, 0.18), 0.07, grass0, 0.25, grass1); }
        case 2u: { return EarthProfile(vec3f(0.034, 0.024, 0.017), vec3f(0.048, 0.033, 0.023), vec3f(0.150, 0.100, 0.060), vec3f(0.27, 0.20, 0.13),
            vec3f(0.05, 0.38, 0.70), 0.0070, vec3f(0.24, 0.21, 0.18), 0.03, grass0, 0.0, grass1); }
        case 3u: { return EarthProfile(vec3f(0.120, 0.072, 0.043), vec3f(0.155, 0.083, 0.046), vec3f(0.30, 0.130, 0.060), vec3f(0.35, 0.200, 0.110),
            vec3f(0.015, 0.10, 0.55), 0.0110, vec3f(0.27, 0.20, 0.15), 0.03, turf0, 1.0, turf1); }
        case 4u: { return EarthProfile(vec3f(0.150, 0.115, 0.077), vec3f(0.185, 0.140, 0.092), vec3f(0.33, 0.245, 0.150), vec3f(0.42, 0.33, 0.22),
            vec3f(0.02, 0.16, 0.50), 0.0028, vec3f(0.33, 0.28, 0.22), 0.05, turf0, 0.0, turf1); }
        default: { return EarthProfile(vec3f(0.078, 0.058, 0.040), vec3f(0.120, 0.092, 0.067), vec3f(0.34, 0.290, 0.220), vec3f(0.62, 0.60, 0.53),
            vec3f(0.02, 0.14, 0.32), 0.0065, vec3f(0.60, 0.58, 0.52), 0.26, turf0, 0.0, turf1); }
    }
}

fn earth_thread(p: vec3f, f: f32) -> f32 {
    return length(vec2f(solid_noise(p * f), solid_noise(p * f + vec3f(19.7, 7.3, 41.1)))) / (1.7 * f);
}
fn earth_pebble(p: vec3f, f: f32, share: f32) -> vec3f {
    let q = p * f;
    let i = floor(q);
    let c = vec3i(i);
    var best = vec3f(9.0, 0.0, 0.0);
    let bump = 1.0 + 0.20 * solid_noise(q * 3.1) + 0.10 * solid_noise(q * 7.7);
    for (var k = 0; k < 27; k++) {
        let o = vec3i(k % 3, (k / 3) % 3, k / 9) - 1;
        let id = solid_hash(c.x + o.x, c.y + o.y, c.z + o.z);
        if (solid_unit(id) > share) { continue; }
        let r = solid_three((id * 0x9e3779b1u) ^ (id >> 13u));
        let t = solid_three((id * 0x85ebca6bu) ^ (id >> 11u));
        let d = q - i - vec3f(o) - r;
        let sn = sin(t.x * 6.2831853); let cs = cos(t.x * 6.2831853);
        let e = vec3f(d.x * cs + d.z * sn, (d.z * cs - d.x * sn) / mix(0.58, 0.95, t.z), d.y / 0.62);
        let l = length(e) / mix(0.20, 0.52, t.y) * bump;
        if (l < best.x) { best = vec3f(l, r.x, r.y); }
    }
    return best;
}
fn earth_site(i: vec2f, o: vec2i, x: vec2f) -> vec2f {
    let r = solid_three(solid_hash(i32(i.x) + o.x, 77, i32(i.y) + o.y));
    return i + vec2f(o) + 0.12 + 0.76 * r.xy - x;
}
fn earth_plates(x: vec2f) -> f32 {
    let i = floor(x);
    var near = vec2f(0.0); var least = 9.0;
    for (var k = 0; k < 9; k++) {
        let q = earth_site(i, vec2i(k % 3, k / 3) - 1, x);
        if (dot(q, q) < least) { least = dot(q, q); near = q; }
    }
    var edge = 9.0;
    for (var k = 0; k < 25; k++) {
        let q = earth_site(i, vec2i(k % 5, k / 5) - 2, x);
        let u = q - near;
        let l = length(u);
        if (l > 1e-4) { edge = min(edge, dot(0.5 * (q + near), u) / l); }
    }
    return edge;
}
fn earth_dome(g: vec4f) -> f32 { return solid_ss(0.0, 0.5, g.x); }
fn earth_pit(g: vec4f, least: f32, mean: f32, k: f32) -> f32 { return mix(mean, mix(least, 1.0, solid_ss(0.0, 0.32, g.x)), k); }
fn earth_stick(u: f32, v: f32, z: f32) -> f32 { return solid_ss(0.42, 0.56, solid_noise(vec3f(u * 46.0, z, v * 460.0))); }

// One layer of lumps on what lies below it (tone, height). See src/earth.rs `lumps`.
fn earth_layer(below: vec2f, p: vec3f, n: f32, f: f32, share: f32, mean: f32, px: f32) -> vec2f {
    let k = solid_keep(0.8 / f, px);
    if (k <= 0.0) { return below; }
    let q = earth_pebble(p + n * vec3f(5.3, 2.9, 7.1), f, share);
    let g = q.x / 1.6;
    let on = solid_ss(1.0, 0.92, g);
    let under = 1.0 - 0.45 * solid_ss(1.25, 1.0, g);
    let own = (0.78 + 0.44 * q.y) * (1.0 - 0.45 * solid_ss(0.50, 1.0, g));
    let t = mix(below.x * under, own * mix(1.0, below.x, 0.55), on);
    let l = mix(below.y, (0.50 * sqrt(max(1.0 - g * g, 0.0)) + 0.05) / f + 0.45 * below.y, on);
    return mix(below, vec2f(t / mean, l), k);
}
fn earth_lumps(p: vec3f, size: f32, px: f32) -> vec2f {
    let grit = solid_noise(p * (2.6 / size)) * solid_keep(0.4 * size, px);
    var w = vec2f(1.0 + 0.30 * grit, 0.10 * size * grit);
    w = earth_layer(w, p, 0.0, 1.10 / size, 1.0, 0.8529, px);
    w = earth_layer(w, p, 1.0, 0.42 / size, 0.85, 0.8674, px);
    w = earth_layer(w, p, 2.0, 0.20 / size, 0.45, 0.9204, px);
    return vec2f(w.x, w.y - 0.6 * size);
}

fn earth_raw(a: EarthAt, p: vec3f) -> SolidRaw {
    let s = earth_profile(a.earth);
    let up = solid_ss(0.35, 0.75, a.n.y);
    let heap = solid_ss(0.4, 7.0, a.loose);
    let hard = a.wear * (1.0 - heap);

    let mat_ = solid_ss(0.42, 0.62, a.cover * 1.25 - 0.10 + 0.24 * solid_fbm(vec3f(p.x * 6.5, 3.5, p.z * 6.5))) * up * (1.0 - 0.85 * a.wear) * (1.0 - heap) * solid_ss(0.045, 0.012, a.deep);
    let bend = vec3f(solid_noise(p * 60.0), solid_noise(p * 60.0 + vec3f(31.0, 0.0, 0.0)), solid_noise(p * 60.0 + vec3f(0.0, 57.0, 0.0))) * 0.35;
    let size = s.crumb;
    // ReyVec: under full cover the soil is not seen (see src/earth.rs `raw`).
    var c = vec3f(0.0); var h = 0.0; var r = 0.96;
    if (mat_ < 1.0) {
    let d0 = max(a.deep + a.p.y - p.y, 0.0);
    let d = d0 * (1.0 + 0.30 * solid_noise(p * 2.9)) + 0.10 * s.ends.x * solid_noise(p * 40.0) + 0.02 * solid_ss(0.02, 0.15, d0) * solid_fbm(p * 11.0);
    c = mix(s.a, s.b, solid_ss(s.ends.x * 0.5, s.ends.x * 1.5, d));
    c = mix(c, s.c, solid_ss(s.ends.y * 0.82, s.ends.y * 1.18, d));
    c = mix(c, s.d, solid_ss(s.ends.z * 0.84, s.ends.z * 1.16, d));
    c = mix(c, mix(c, s.c, 0.18) * 1.10, heap);
    c *= 1.0 + 0.16 * solid_fbm(p * 4.3);

    let kb = solid_keep(3.0 * size, a.px); let km = solid_keep(1.1 * size, a.px); let ks = solid_keep(0.36 * size, a.px);
    var big = vec4f(0.0); var mid = vec4f(0.0); var small = vec4f(0.0);
    if (heap < 1.0) {
        if (kb > 0.0) { big = solid_grains(p * (0.30 / size) + bend); }
        if (km > 0.0) { mid = solid_grains(p * (0.85 / size) + bend); }
        if (ks > 0.0) { small = solid_grains(p * (2.7 / size)); }
    }
    let open = (1.0 - 0.85 * hard) * (1.0 - 0.65 * s.crack * up * (1.0 - heap) * solid_ss(0.6, 0.2, a.sat));
    let rough = open * max(mix(0.55, 1.0, solid_ss(-0.4, 0.4, solid_noise(p * 13.0))), heap);
    h = rough * size * (0.85 * (earth_dome(big) * (0.5 + big.y) - 0.35) * kb + 0.42 * (earth_dome(mid) * (0.4 + mid.y) - 0.3) * km + 0.13 * (earth_dome(small) - 0.4) * ks);
    let shade = earth_pit(big, 0.62, 0.816, kb) * earth_pit(mid, 0.58, 0.797, km) * earth_pit(small, 0.72, 0.865, ks) / 0.729;
    var tone = mix(1.0, shade * (1.0 + 0.24 * (big.z - 0.5) * kb + 0.30 * (mid.z - 0.5) * km), 0.30 + 0.70 * rough);
    if (heap > 0.0) {
        let l = earth_lumps(p, size, a.px);
        tone = mix(tone, l.x, heap);
        h = mix(h, l.y, heap);
    }
    c *= tone;
    c *= 1.0 + 0.09 * hard;
    r = mix(0.96, 0.80, hard);

    let dry = solid_ss(0.45, 0.10, a.sat) * s.crack * up * (1.0 - heap) * solid_ss(0.30, 0.05, a.deep) * solid_keep(0.012, a.px);
    if (dry > 0.0) {
        let gap = earth_plates(p.xz * 11.0 + 0.10 * vec2f(solid_noise(p * 38.0), solid_noise(p * 38.0 + vec3f(31.0, 0.0, 0.0))));
        let line = solid_ss(0.050, 0.018, gap) * dry * solid_ss(-0.55, 0.1, solid_noise(p * 3.1));
        c *= 1.0 - 0.80 * line;
        h -= 0.007 * line;
    }

    let share = s.stones * (0.5 + 2.2 * solid_ss(0.05, s.ends.z, d));
    var g1 = vec3f(9.0, 0.5, 0.5); var g2 = g1;
    if (solid_keep(0.5 / 21.0, a.px) > 0.0) { g1 = earth_pebble(p, 21.0, share); }
    if (solid_keep(0.5 / 52.0, a.px) > 0.0) { g2 = earth_pebble(p + vec3f(3.7, 1.9, 8.3), 52.0, 1.4 * share); }
    let first = g1.x < g2.x;
    let g = select(g2, g1, first);
    let wide = select(1.0 / 52.0, 1.0 / 21.0, first);
    let kw = solid_keep(0.5 * wide, a.px);
    let stone = solid_ss(1.0, 0.94, g.x) * kw;
    let face = 1.0 + 0.10 * solid_noise(p * 170.0) + 0.14 * solid_noise(p * 700.0) * solid_keep(0.0014, a.px) + 0.45 * (g.y - 0.5);
    let rock = s.stone * face * vec3f(1.0 + 0.16 * (g.z - 0.5), 1.0, 1.0 - 0.22 * (g.z - 0.5));
    let clean = 0.90 - 0.45 * solid_ss(0.55, 1.0, g.x) - 0.35 * solid_ss(-0.1, 0.5, solid_noise(p * 75.0));
    c = mix(c, rock, stone * clean);
    c *= 1.0 - 0.42 * solid_ss(1.25, 1.0, g.x) * (1.0 - stone) * kw;
    h = mix(h, wide * 0.17 * sqrt(max(1.0 - g.x * g.x, 0.0)) + 0.00035 * solid_noise(p * 210.0), stone);
    r = mix(r, 0.78, stone);

    let deepest = solid_ss(s.ends.z * 1.2, s.ends.x, d) * (1.0 - stone) * (1.0 - 0.7 * heap);
    let seen = deepest * mix(1.0, 0.25 + 0.75 * solid_ss(0.0, 0.02, a.deep), up);
    let thick = solid_ss(0.0026, 0.0018, earth_thread(p, 6.0)) * solid_keep(0.004, a.px);
    let fine = solid_ss(0.00075, 0.00045, earth_thread(p, 31.0)) * solid_keep(0.0014, a.px);
    c = mix(c, vec3f(0.27, 0.185, 0.110) * (0.85 + 0.35 * solid_noise(p * 300.0)), 0.80 * max(thick, fine) * seen);
    h += 0.0011 * thick * seen + 0.0003 * fine * seen;

    let lie = (1.0 - solid_ss(0.0, 0.012, a.deep)) * up * (1.0 - a.wear) * (1.0 - heap) * solid_keep(0.0025, a.px);
    let bits = max(max(earth_stick(p.x + 0.4 * p.z, p.z - 0.4 * p.x, 2.5), earth_stick(p.z - 0.7 * p.x, p.x + 0.7 * p.z, 7.5)), earth_stick(0.3 * p.x - p.z, p.x + 0.3 * p.z, 5.5));
    c = mix(c, mix(vec3f(0.23, 0.150, 0.080), vec3f(0.33, 0.27, 0.165), big.w) * (0.9 + 0.3 * solid_noise(p * 90.0)), 0.75 * bits * lie);
    h += 0.0009 * bits * lie;

    }
    if (mat_ > 0.0) {
        let moss = a.earth == EARTH_FOREST;
        let f = select(260.0, 185.0, moss);
        let m = solid_grains(p * vec3f(f, f * select(0.30, 1.0, moss), f) + bend * 1.4);
        let kt = solid_keep(3.0 / f, a.px);
        let tuft = solid_ss(0.0, 0.55, m.x);
        let area = solid_noise(vec3f(p.x * 1.6, 5.5, p.z * 1.6)) + 0.5 * solid_noise(vec3f(p.x * 8.0, 8.5, p.z * 8.0));
        let lit = mix(0.40, tuft * (0.55 + 0.75 * m.y) + 0.10, kt) * (1.0 + 0.30 * area);
        var green = mix(s.shade, s.lit, clamp(lit, 0.0, 1.0));
        green = mix(green, vec3f(0.24, 0.19, 0.085), select(0.22, 0.10, moss) * mix(0.325, solid_ss(0.60, 0.75, m.z), kt));
        c = mix(c, green, mat_);
        h = mix(h, h * 0.3 + select(0.004, 0.006, moss) * tuft * kt + 0.004 * area, mat_);
        r = mix(r, 0.88, mat_);
    }

    let soak = solid_ss(0.05, 0.85, max(a.sat, solid_ss(0.0, 0.001, a.film)));
    c = mix(c, pow(max(c, vec3f(0.0)), vec3f(1.12)) * 0.66, soak * (1.0 - 0.6 * mat_));
    r = mix(r, 0.52, soak * (1.0 - 0.5 * mat_) * solid_ss(0.4, 1.0, a.sat));
    if (a.film > 0.0) {
        let level = a.film - 0.45 * size;
        let under = solid_ss(-0.0004, 0.0004, level - h) * up;
        c = mix(c, mix(c * 0.72, s.b * 0.9, solid_ss(0.0, 0.03, level - h)), under);
        h = mix(h, max(level, h), under);
        r = mix(r, 0.04, under);
    }
    return SolidRaw(c, r, h);
}

fn earth_look(a: EarthAt) -> EarthLook {
    let w = earth_raw(a, a.p);
    let e = max(a.px, 0.00025);
    let t = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(a.n.x) < 0.8);
    let u = normalize(t - a.n * dot(t, a.n));
    let v = cross(a.n, u);
    let hu = (earth_raw(a, a.p + u * e).h - w.h) / e;
    let hv = (earth_raw(a, a.p + v * e).h - w.h) / e;
    return EarthLook(clamp(w.c, vec3f(0.003), vec3f(0.92)), clamp(w.r, 0.04, 1.0), normalize(a.n - u * hu - v * hv), w.h);
}
