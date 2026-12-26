// SPDX-License-Identifier: MPL-2.0
// Matsynth (github.com/xirtus/Matsynth), перенесено с WGSL на Slang для ReyVec машинно,
// строка в строку: third_party/matsynth/port/wgsl2slang.py. Руками не править: правка —
// в .wgsl рядом с solid.rs, потом port/check.sh (перенос и сверка с Rust).
// Noise, grains and fades shared by solid.wgsl and earth.wgsl. The twins of the ones in src/solid.rs.

struct SolidRaw
{
    float3 c; float r; float h;
};

float solid_ss(float a, float b, float x) {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
uint solid_hash(int x, int y, int z) {
    var h = uint(x) * 0x8da6b343u + uint(y) * 0xd8163841u + uint(z) * 0xcb1ab31fu;
    h ^= h >> 15u; h *= 0x2c1b3c6du; h ^= h >> 12u; h *= 0x297a2d39u;
    return h ^ (h >> 15u);
}
float solid_unit(uint h) { return float(h >> 8u) / 16777216.0; }
float solid_own(uint seed, int k) { return solid_unit(solid_hash(int(seed), k, 4177)); }
float3 solid_three(uint h) {
    return float3(float(h & 1023u), float((h >> 10u) & 1023u), float((h >> 20u) & 1023u)) / 1023.0;
}
float solid_corner(int3 c, int3 o, float3 f) {
    let q = c + o;
    return 2.8 * dot(solid_three(solid_hash(q.x, q.y, q.z)) - 0.5, f - float3(o));
}
[noinline]
float solid_noise(float3 p) {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let c = int3(i);
    let a = lerp(lerp(solid_corner(c, int3(0, 0, 0), f), solid_corner(c, int3(1, 0, 0), f), u.x),
                lerp(solid_corner(c, int3(0, 1, 0), f), solid_corner(c, int3(1, 1, 0), f), u.x), u.y);
    let b = lerp(lerp(solid_corner(c, int3(0, 0, 1), f), solid_corner(c, int3(1, 0, 1), f), u.x),
                lerp(solid_corner(c, int3(0, 1, 1), f), solid_corner(c, int3(1, 1, 1), f), u.x), u.y);
    return lerp(a, b, u.z);
}
[noinline]
float solid_fbm(float3 p) {
    return solid_noise(p) + 0.5 * solid_noise(p * 2.03 + float3(17.3, 5.1, 9.7))
        + 0.25 * solid_noise(p * 4.11 + float3(3.7, 41.3, 23.9));
}
float solid_keep(float w, float px) { return solid_ss(1.0, 3.0, w / max(px, 1e-6)); }
// Grains packed tight: x distance to the nearest border (cells), y z w random per grain.
[noinline]
float4 solid_grains(float3 p) {
    let i = floor(p);
    let f = p - i;
    let c = int3(i);
    var a = 9.0; var b = 9.0; var id = 0u;
    for (var k = 0; k < 27; k++) {
        let o = int3(k % 3, (k / 3) % 3, k / 9) - 1;
        let h = solid_hash(c.x + o.x, c.y + o.y, c.z + o.z);
        let q = float3(o) + solid_three(h) - f;
        let d = dot(q, q);
        if (d < a) { b = a; a = d; id = h; } else if (d < b) { b = d; }
    }
    return float4(sqrt(b) - sqrt(a), solid_three((id * 0x9e3779b1u) ^ (id >> 13u)));
}


