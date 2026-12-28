//! Ground that is ground all the way down.
//!
//! The earth under a lawn is not brown paint: there is thatch, dark topsoil full of roots, paler
//! subsoil, then whatever rock it came from. [`look`] is a function of the point in the world and
//! of how deep it lies below the untouched surface, so a footprint, a trench wall and the heap
//! beside it all show the right layer. What has happened to the place comes in as the fields of
//! Foreplay's shared ground map: loose soil, water, wear and living cover.
//!
//! ```
//! use matsynth::earth::{Earth, Here, look};
//! let lawn = look(Earth::Loam, &Here { p: [3.0, 0.0, 1.0], cover: 0.0, ..Here::default() });
//! let trench = look(Earth::Loam, &Here { p: [3.0, -0.9, 1.0], n: [1.0, 0.0, 0.0], deep: 0.9, ..Here::default() });
//! assert!(trench.albedo[0] > lawn.albedo[0]); // pale subsoil at the bottom
//! ```

use crate::solid::{
    Look, Raw, add, dot, fbm3, grains, hash, keep, lerp, mix, mul, noise, ss, three, unit, unit3,
};

type V = [f32; 3];

/// The same ground for a graphics card, WGSL without bindings: `earth_look(EarthAt) -> EarthLook`.
/// It uses the helpers of [`crate::solid::SOLID_WGSL`]: paste it after that, or after
/// [`crate::solid::TOOLS_WGSL`] alone.
pub const EARTH_WGSL: &str = include_str!("shaders/earth.wgsl");

/// What the ground is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Earth {
    /// Black humus over brown earth. Its cover is moss.
    Forest,
    /// Good garden-variety loam. Its cover is mown grass.
    Loam,
    /// A dug and composted bed, dark and deep. Its cover is weeds.
    Garden,
    /// Red clay that cracks when it dries. Its cover is thin grass.
    Clay,
    /// Pale sandy soil. Its cover is thin grass.
    Sandy,
    /// Thin soil over white chalk. Its cover is short turf.
    Chalk,
}

impl Earth {
    /// Every kind, in the order of its number.
    pub const ALL: &[Earth] = &[
        Earth::Forest,
        Earth::Loam,
        Earth::Garden,
        Earth::Clay,
        Earth::Sandy,
        Earth::Chalk,
    ];
    /// The number the shader knows it by.
    pub fn id(self) -> u32 {
        self as u32
    }
    /// Its name in files.
    pub fn name(self) -> &'static str {
        match self {
            Earth::Forest => "forest",
            Earth::Loam => "loam",
            Earth::Garden => "garden",
            Earth::Clay => "clay",
            Earth::Sandy => "sandy",
            Earth::Chalk => "chalk",
        }
    }
}

/// A point on the ground. World metres, `y` up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Here {
    pub p: V,
    pub n: V,
    /// How far the point lies below the untouched surface (m). On a changed surface that is
    /// minus the ground map's `height`; on a trench wall it grows with the wall.
    pub deep: f32,
    /// Width of a pixel there (m).
    pub px: f32,
    /// Loose soil lying on top (kg/m²): heaps, spoil, fresh crumbs.
    pub loose: f32,
    /// Water in the pores, 0..1.
    pub sat: f32,
    /// Water standing on the surface (m).
    pub film: f32,
    /// 0 untouched .. 1 trodden bare and hard.
    pub wear: f32,
    /// Living cover, 0 bare .. 1 closed: what grows here plus the ground map's `growth`.
    pub cover: f32,
}

impl Default for Here {
    fn default() -> Self {
        Self {
            p: [0.0; 3],
            n: [0.0, 1.0, 0.0],
            deep: 0.0,
            px: 0.0005,
            loose: 0.0,
            sat: 0.0,
            film: 0.0,
            wear: 0.0,
            cover: 0.0,
        }
    }
}

/// One soil: four layers from the top down, dry colours (linear), and where they change (m).
struct Profile {
    layer: [V; 4],
    ends: V,
    /// Size of its crumbs (m).
    crumb: f32,
    /// Share of stones, and their colour.
    stones: f32,
    stone: V,
    /// How much it cracks when dry.
    crack: f32,
    /// Its cover, in shade and in light.
    green: [V; 2],
}

const MOSS: [V; 2] = [[0.022, 0.036, 0.007], [0.120, 0.150, 0.030]];
const GRASS: [V; 2] = [[0.026, 0.044, 0.012], [0.105, 0.150, 0.042]];
const TURF: [V; 2] = [[0.040, 0.050, 0.018], [0.160, 0.165, 0.065]];

fn profile(e: Earth) -> Profile {
    match e {
        Earth::Forest => Profile {
            layer: [
                [0.034, 0.022, 0.014],
                [0.064, 0.040, 0.024],
                [0.165, 0.098, 0.050],
                [0.26, 0.185, 0.115],
            ],
            ends: [0.03, 0.12, 0.45],
            crumb: 0.0065,
            stones: 0.10,
            stone: [0.21, 0.19, 0.16],
            crack: 0.0,
            green: MOSS,
        },
        Earth::Loam => Profile {
            layer: [
                [0.080, 0.056, 0.035],
                [0.084, 0.058, 0.038],
                [0.185, 0.125, 0.075],
                [0.29, 0.22, 0.145],
            ],
            ends: [0.02, 0.22, 0.60],
            crumb: 0.0060,
            stones: 0.07,
            stone: [0.25, 0.22, 0.18],
            crack: 0.25,
            green: GRASS,
        },
        Earth::Garden => Profile {
            layer: [
                [0.034, 0.024, 0.017],
                [0.048, 0.033, 0.023],
                [0.150, 0.100, 0.060],
                [0.27, 0.20, 0.13],
            ],
            ends: [0.05, 0.38, 0.70],
            crumb: 0.0070,
            stones: 0.03,
            stone: [0.24, 0.21, 0.18],
            crack: 0.0,
            green: GRASS,
        },
        Earth::Clay => Profile {
            layer: [
                [0.120, 0.072, 0.043],
                [0.155, 0.083, 0.046],
                [0.30, 0.130, 0.060],
                [0.35, 0.200, 0.110],
            ],
            ends: [0.015, 0.10, 0.55],
            crumb: 0.0110,
            stones: 0.03,
            stone: [0.27, 0.20, 0.15],
            crack: 1.0,
            green: TURF,
        },
        Earth::Sandy => Profile {
            layer: [
                [0.150, 0.115, 0.077],
                [0.185, 0.140, 0.092],
                [0.33, 0.245, 0.150],
                [0.42, 0.33, 0.22],
            ],
            ends: [0.02, 0.16, 0.50],
            crumb: 0.0028,
            stones: 0.05,
            stone: [0.33, 0.28, 0.22],
            crack: 0.0,
            green: TURF,
        },
        Earth::Chalk => Profile {
            layer: [
                [0.078, 0.058, 0.040],
                [0.120, 0.092, 0.067],
                [0.34, 0.290, 0.220],
                [0.62, 0.60, 0.53],
            ],
            ends: [0.02, 0.14, 0.32],
            crumb: 0.0065,
            stones: 0.26,
            stone: [0.60, 0.58, 0.52],
            crack: 0.0,
            green: TURF,
        },
    }
}

/// Distance (m) to the nearest of a tangle of threads: the curves in space where two noises are
/// both zero. A cut shows them as dots, a surface as lines.
fn thread(p: V, f: f32) -> f32 {
    let (a, b) = (noise(mul(p, f)), noise(add(mul(p, f), [19.7, 7.3, 41.1])));
    (a * a + b * b).sqrt() / (1.7 * f)
}

/// The nearest pebble of a scatter, `f` cells to the metre: distance from its middle (1 at its
/// rim), then two random numbers. `share` of the cells hold one.
fn pebble(p: V, f: f32, share: f32) -> V {
    let q = mul(p, f);
    let i = q.map(|v| v.floor());
    let mut best = [9.0, 0.0, 0.0];
    // bumps, so none is quite an egg
    let bump = 1.0 + 0.20 * noise(mul(q, 3.1)) + 0.10 * noise(mul(q, 7.7));
    for k in 0..27 {
        let o = [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1];
        let id = hash(i[0] as i32 + o[0], i[1] as i32 + o[1], i[2] as i32 + o[2]);
        if unit(id) > share {
            continue;
        }
        let (r, t) = (
            three(id.wrapping_mul(0x9e37_79b1) ^ (id >> 13)),
            three(id.wrapping_mul(0x85eb_ca6b) ^ (id >> 11)),
        );
        let c: V = std::array::from_fn(|j| q[j] - i[j] - o[j] as f32 - r[j]);
        // an egg lying any way round, wider than high
        let turn = t[0] * std::f32::consts::TAU;
        let (u, v) = (
            c[0] * turn.cos() + c[2] * turn.sin(),
            c[2] * turn.cos() - c[0] * turn.sin(),
        );
        let half = lerp(0.20, 0.52, t[1]);
        let d = (u * u + (v / lerp(0.58, 0.95, t[2])).powi(2) + (c[1] / 0.62).powi(2)).sqrt()
            / half
            * bump;
        if d < best[0] {
            best = [d, r[0], r[1]];
        }
    }
    best
}

/// Distance to the nearest border of a tiling of plates, in cells.
fn plates(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let site = |a: i32, b: i32| {
        let r = three(hash(i as i32 + a, 77, j as i32 + b));
        [
            i + a as f32 + 0.12 + 0.76 * r[0] - x,
            j + b as f32 + 0.12 + 0.76 * r[1] - y,
        ]
    };
    let (mut near, mut least) = ([0.0; 2], 9.0f32);
    for k in 0..9 {
        let q = site(k % 3 - 1, k / 3 - 1);
        let d = q[0] * q[0] + q[1] * q[1];
        if d < least {
            least = d;
            near = q;
        }
    }
    let mut edge = 9.0f32;
    for k in 0..25 {
        let q = site(k % 5 - 2, k / 5 - 2);
        let (u, v) = (q[0] - near[0], q[1] - near[1]);
        let l = (u * u + v * v).sqrt();
        if l > 1e-4 {
            edge = edge.min((0.5 * (q[0] + near[0]) * u + 0.5 * (q[1] + near[1]) * v) / l);
        }
    }
    edge
}

/// Soil thrown on a heap: lumps lying on smaller lumps lying on crumbs, none of them joined.
/// Tone (1 on average) and height.
fn lumps(p: V, size: f32, px: f32) -> (f32, f32) {
    // grit
    let grit = noise(mul(p, 2.6 / size)) * keep(0.4 * size, px);
    let (mut tone, mut h) = (1.0 + 0.30 * grit, 0.10 * size * grit);
    // from the crumbs up: cells to the metre, share of cells filled, what it does to the tone on
    // average (measured)
    for (n, f, share, mean) in [
        (0.0, 1.10 / size, 1.0, 0.8529),
        (1.0, 0.42 / size, 0.85, 0.8674),
        (2.0, 0.20 / size, 0.45, 0.9204),
    ] {
        let k = keep(0.8 / f, px);
        if k <= 0.0 {
            continue;
        }
        let q = pebble(add(p, [n * 5.3, n * 2.9, n * 7.1]), f, share);
        // they swell until they touch
        let g = q[0] / 1.6;
        let on = ss(1.0, 0.92, g);
        // dark where it touches what it lies on; some lumps are paler
        let under = 1.0 - 0.45 * ss(1.25, 1.0, g);
        let own = (0.78 + 0.44 * q[1]) * (1.0 - 0.45 * ss(0.50, 1.0, g));
        let t = lerp(tone * under, own * lerp(1.0, tone, 0.55), on);
        let l = lerp(
            h,
            (0.50 * (1.0 - g * g).max(0.0).sqrt() + 0.05) / f + 0.45 * h,
            on,
        );
        tone = lerp(tone, t / mean, k);
        h = lerp(h, l, k);
    }
    (tone, h - 0.6 * size)
}

fn raw(e: Earth, a: &Here, p: V) -> Raw {
    let s = profile(e);
    let up = ss(0.35, 0.75, a.n[1]);
    let heap = ss(0.4, 7.0, a.loose);
    let hard = a.wear * (1.0 - heap);

    // The living cover, where the caller has no blades to draw or stands too far away to see them.
    let mat = ss(
        0.42,
        0.62,
        a.cover * 1.25 - 0.10 + 0.24 * fbm3([p[0] * 6.5, 3.5, p[2] * 6.5]),
    ) * up
        * (1.0 - 0.85 * a.wear)
        * (1.0 - heap)
        * ss(0.045, 0.012, a.deep);
    let bend = mul(
        [
            noise(mul(p, 60.0)),
            noise(add(mul(p, 60.0), [31.0, 0.0, 0.0])),
            noise(add(mul(p, 60.0), [0.0, 57.0, 0.0])),
        ],
        0.35,
    );
    let size = s.crumb;
    // ReyVec: under full cover the soil's colour and roughness are not seen at all (the
    // cover replaces them), so it is not worked out: on the ground the soil was most of the
    // cost. Only its faint relief under the blades (0.3 of it) goes.
    let (mut c, mut h, mut r) = if mat < 1.0 {
        // Which layer: the borders wave, and roots and worms have stirred each a little into the next.
        let d = (a.deep + a.p[1] - p[1]).max(0.0);
        let d = d * (1.0 + 0.30 * noise(mul(p, 2.9)))
            + 0.10 * s.ends[0] * noise(mul(p, 40.0))
            + 0.02 * ss(0.02, 0.15, d) * fbm3(mul(p, 11.0));
        let at = |b: f32, soft: f32| ss(b * (1.0 - soft), b * (1.0 + soft), d);
        let mut c = mix(
            mix(
                mix(s.layer[0], s.layer[1], at(s.ends[0], 0.5)),
                s.layer[2],
                at(s.ends[1], 0.18),
            ),
            s.layer[3],
            at(s.ends[2], 0.16),
        );
        // a heap is all of it turned over, dried and paler
        c = mix(c, mul(mix(c, s.layer[2], 0.18), 1.10), heap);
        let cloud = fbm3(mul(p, 4.3));
        c = mul(c, 1.0 + 0.16 * cloud);

        // Crumbs of three sizes, pressed flat where feet went.
        let (kb, km, ks) = (
            keep(3.0 * size, a.px),
            keep(1.1 * size, a.px),
            keep(0.36 * size, a.px),
        );
        // what is too fine for the pixel, or buried in a heap, is not worked out at all
        let seen = |k: f32, q: V| {
            if k > 0.0 && heap < 1.0 {
                grains(q)
            } else {
                [0.0; 4]
            }
        };
        let big = seen(kb, add(mul(p, 0.30 / size), bend));
        let mid = seen(km, add(mul(p, 0.85 / size), bend));
        let small = seen(ks, mul(p, 2.7 / size));
        // clay that has dried out in plates is smooth between its cracks
        let open =
            (1.0 - 0.85 * hard) * (1.0 - 0.65 * s.crack * up * (1.0 - heap) * ss(0.6, 0.2, a.sat));
        let dome = |g: [f32; 4]| ss(0.0, 0.5, g[0]);
        // some places are crumbled and some are smooth
        let rough = open * lerp(0.55, 1.0, ss(-0.4, 0.4, noise(mul(p, 13.0)))).max(heap);
        let mut h = rough
            * size
            * (0.85 * (dome(big) * (0.5 + big[1]) - 0.35) * kb
                + 0.42 * (dome(mid) * (0.4 + mid[1]) - 0.3) * km
                + 0.13 * (dome(small) - 0.4) * ks);
        // light does not reach between them
        let pit = |g: [f32; 4], least: f32, mean: f32, k: f32| {
            lerp(mean, lerp(least, 1.0, ss(0.0, 0.32, g[0])), k)
        };
        let shade =
            pit(big, 0.62, 0.816, kb) * pit(mid, 0.58, 0.797, km) * pit(small, 0.72, 0.865, ks)
                / 0.729;
        let mut tone = lerp(
            1.0,
            shade * (1.0 + 0.24 * (big[2] - 0.5) * kb + 0.30 * (mid[2] - 0.5) * km),
            0.30 + 0.70 * rough,
        );
        if heap > 0.0 {
            let (t, l) = lumps(p, size, a.px);
            tone = lerp(tone, t, heap);
            h = lerp(h, l, heap);
        }
        c = mul(c, tone);
        c = mul(c, 1.0 + 0.09 * hard);
        let mut r = lerp(0.96, 0.80, hard);

        // Cracks, when a clay soil dries out.
        let dry = ss(0.45, 0.10, a.sat)
            * s.crack
            * up
            * (1.0 - heap)
            * ss(0.30, 0.05, a.deep)
            * keep(0.012, a.px);
        if dry > 0.0 {
            let gap = plates(
                p[0] * 11.0 + 0.10 * noise(mul(p, 38.0)),
                p[2] * 11.0 + 0.10 * noise(add(mul(p, 38.0), [31.0, 0.0, 0.0])),
            );
            let line = ss(0.050, 0.018, gap) * dry * ss(-0.55, 0.1, noise(mul(p, 3.1)));
            c = mul(c, 1.0 - 0.80 * line);
            h -= 0.007 * line;
        }

        // Stones, more of them further down.
        let share = s.stones * (0.5 + 2.2 * ss(0.05, s.ends[2], d));
        let egg = |q: V, f: f32, share: f32| {
            if keep(0.5 / f, a.px) > 0.0 {
                pebble(q, f, share)
            } else {
                [9.0, 0.5, 0.5]
            }
        };
        let (g1, g2) = (
            egg(p, 21.0, share),
            egg(add(p, [3.7, 1.9, 8.3]), 52.0, 1.4 * share),
        );
        let g = if g1[0] < g2[0] { g1 } else { g2 };
        let wide = if g1[0] < g2[0] {
            1.0 / 21.0
        } else {
            1.0 / 52.0
        };
        let stone = ss(1.0, 0.94, g[0]) * keep(0.5 * wide, a.px);
        let face = 1.0
            + 0.10 * noise(mul(p, 170.0))
            + 0.14 * noise(mul(p, 700.0)) * keep(0.0014, a.px)
            + 0.45 * (g[1] - 0.5);
        let warm = g[2] - 0.5;
        let rock = [
            s.stone[0] * face * (1.0 + 0.16 * warm),
            s.stone[1] * face,
            s.stone[2] * face * (1.0 - 0.22 * warm),
        ];
        // soil clings to them, most of all round the rim
        let clean = 0.90 - 0.45 * ss(0.55, 1.0, g[0]) - 0.35 * ss(-0.1, 0.5, noise(mul(p, 75.0)));
        c = mix(c, rock, stone * clean);
        c = mul(
            c,
            1.0 - 0.42 * ss(1.25, 1.0, g[0]) * (1.0 - stone) * keep(0.5 * wide, a.px),
        );
        h = lerp(
            h,
            wide * 0.17 * (1.0 - g[0] * g[0]).max(0.0).sqrt() + 0.000_35 * noise(mul(p, 210.0)),
            stone,
        );
        r = lerp(r, 0.78, stone);

        // Roots: thick ones few, fine ones many near the top; torn ends show in a cut.
        let deepest = ss(s.ends[2] * 1.2, s.ends[0], d) * (1.0 - stone) * (1.0 - 0.7 * heap);
        let seen = deepest * lerp(1.0, 0.25 + 0.75 * ss(0.0, 0.02, a.deep), up);
        let thick = ss(0.0026, 0.0018, thread(p, 6.0)) * keep(0.004, a.px);
        let fine = ss(0.000_75, 0.000_45, thread(p, 31.0)) * keep(0.0014, a.px);
        let root = thick.max(fine) * seen;
        c = mix(
            c,
            mul([0.27, 0.185, 0.110], 0.85 + 0.35 * noise(mul(p, 300.0))),
            0.80 * root,
        );
        h += 0.0011 * thick * seen + 0.000_3 * fine * seen;

        // Bits of dead stem and needle on ground that was left alone.
        let lie = (1.0 - ss(0.0, 0.012, a.deep))
            * up
            * (1.0 - a.wear)
            * (1.0 - heap)
            * keep(0.0025, a.px);
        let stick = |u: f32, v: f32, z: f32| ss(0.42, 0.56, noise([u * 46.0, z, v * 460.0]));
        let bits = stick(p[0] + 0.4 * p[2], p[2] - 0.4 * p[0], 2.5)
            .max(stick(p[2] - 0.7 * p[0], p[0] + 0.7 * p[2], 7.5))
            .max(stick(0.3 * p[0] - p[2], p[0] + 0.3 * p[2], 5.5));
        c = mix(
            c,
            mul(
                mix([0.23, 0.150, 0.080], [0.33, 0.27, 0.165], big[3]),
                0.9 + 0.3 * noise(mul(p, 90.0)),
            ),
            0.75 * bits * lie,
        );
        h += 0.0009 * bits * lie;
        (c, h, r)
    } else {
        ([0.0; 3], 0.0, 0.96)
    };

    if mat > 0.0 {
        let moss = e == Earth::Forest;
        let (f, long) = if moss { (185.0, 1.0) } else { (260.0, 0.30) };
        let g = grains(add([p[0] * f, p[1] * f * long, p[2] * f], mul(bend, 1.4)));
        let kt = keep(3.0 / f, a.px);
        let tuft = ss(0.0, 0.55, g[0]);
        let area =
            noise([p[0] * 1.6, 5.5, p[2] * 1.6]) + 0.5 * noise([p[0] * 8.0, 8.5, p[2] * 8.0]);
        let lit = lerp(0.40, tuft * (0.55 + 0.75 * g[1]) + 0.10, kt) * (1.0 + 0.30 * area);
        let g2 = mix(s.green[0], s.green[1], lit.clamp(0.0, 1.0));
        // a few blades are straw
        let g2 = mix(
            g2,
            [0.24, 0.19, 0.085],
            if moss { 0.10 } else { 0.22 } * lerp(0.325, ss(0.60, 0.75, g[2]), kt),
        );
        c = mix(c, g2, mat);
        h = lerp(
            h,
            h * 0.3 + if moss { 0.006 } else { 0.004 } * tuft * kt + 0.004 * area,
            mat,
        );
        r = lerp(r, 0.88, mat);
    }

    // Water in the pores makes it dark, more so in dry-pale soil; on the surface it fills the
    // hollows first and lies flat.
    let soak = ss(0.05, 0.85, a.sat.max(ss(0.0, 0.001, a.film)));
    c = c.map(|v| lerp(v, v.max(0.0).powf(1.12) * 0.66, soak * (1.0 - 0.6 * mat)));
    r = lerp(r, 0.52, soak * (1.0 - 0.5 * mat) * ss(0.4, 1.0, a.sat));
    if a.film > 0.0 {
        let floor = -0.45 * size;
        let level = floor + a.film;
        let under = ss(-0.000_4, 0.000_4, level - h) * up;
        let murk = ss(0.0, 0.03, level - h);
        c = mix(
            c,
            mul(mix(mul(c, 0.72), mul(s.layer[1], 0.9), murk), 1.0),
            under,
        );
        h = lerp(h, level.max(h), under);
        r = lerp(r, 0.04, under);
    }
    Raw { c, r, h }
}

/// What the ground looks like at a point. The normal is in world space.
pub fn look(e: Earth, a: &Here) -> Look {
    let w = raw(e, a, a.p);
    let s = a.px.max(0.000_25);
    let t = if a.n[0].abs() < 0.8 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = unit3(add(t, mul(a.n, -dot(t, a.n))));
    let v = [
        a.n[1] * u[2] - a.n[2] * u[1],
        a.n[2] * u[0] - a.n[0] * u[2],
        a.n[0] * u[1] - a.n[1] * u[0],
    ];
    let hu = (raw(e, a, add(a.p, mul(u, s))).h - w.h) / s;
    let hv = (raw(e, a, add(a.p, mul(v, s))).h - w.h) / s;
    let n = unit3(add(a.n, add(mul(u, -hu), mul(v, -hv))));
    Look {
        albedo: w.c.map(|v| v.clamp(0.003, 0.92)),
        normal: n,
        rough: w.r.clamp(0.04, 1.0),
        height: w.h,
        metal: 0.0,
    }
}
