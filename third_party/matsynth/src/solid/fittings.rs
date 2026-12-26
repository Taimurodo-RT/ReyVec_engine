//! What a house is fitted out and wrapped with: cloth, leather, counters, metals, sheets, stone.
use super::*;

/// Cut-pile carpet: two-ply tufts on a woven back, leaning wherever feet last brushed them.
pub(super) fn carpet(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    let up = p[2] + a.half[2];
    if up < 0.0018 {
        // the back: jute threads in latex
        let w = noise([p[0] * 900.0 + o, p[1] * 160.0, 1.5])
            + noise([p[0] * 160.0, p[1] * 900.0 + o, 4.5]);
        return Raw {
            c: mul([0.34, 0.27, 0.175], 1.0 + 0.16 * w),
            r: 0.95,
            h: 0.000_1 * w,
        };
    }
    // the tufts are columns, so a cut through the pile shows them as strands
    let sway = [
        noise([p[0] * 9.0 + o, p[1] * 9.0, 2.5]),
        noise([p[0] * 9.0, p[1] * 9.0 + o, 7.5]),
    ];
    let lean = 0.35 * (up - 0.0018);
    let kf = keep(0.0009, a.px);
    // loose ends blur the border between one tuft and the next
    let fuzz = [
        noise([p[0] * 1300.0, p[1] * 1300.0 + o, p[2] * 300.0]) * kf,
        noise([p[0] * 1300.0 + o, p[1] * 1300.0, p[2] * 300.0 + 7.5]) * kf,
    ];
    let q = [
        (p[0] + sway[0] * lean) * 330.0 + o + 0.30 * fuzz[0],
        (p[1] + sway[1] * lean) * 330.0 + 0.30 * fuzz[1],
        0.5,
    ];
    let g = grains(q);
    let k = keep(0.0042, a.px);
    let dome = ss(-0.12, 0.62, g[0]);
    // the cut end of each tuft: strands side by side, turned its own way
    let (sn, cs) = (g[2] * std::f32::consts::TAU).sin_cos();
    let (u, v) = (p[0] * cs + p[1] * sn, p[1] * cs - p[0] * sn);
    let twist = noise([
        u * 420.0 + g[3] * 40.0,
        v * 2600.0 + p[2] * 500.0,
        g[1] * 9.0,
    ]) * kf;
    let shade = lerp(
        0.61,
        lerp(0.34, 1.0, dome) * (0.84 + 0.32 * g[1]) * (1.0 + 0.42 * twist),
        k,
    );
    // brushed one way the pile shows its sides and looks darker
    let brushed = 1.0
        + 0.10
            * ss(
                -0.3,
                0.3,
                sway[0] + 0.4 * noise([p[0] * 31.0, p[1] * 31.0 + o, 3.5]),
            )
        - 0.05;
    let warm = 1.0 + 0.10 * (g[3] - 0.5) * k;
    let c = [
        tint[0] * shade * brushed * warm,
        tint[1] * shade * brushed,
        tint[2] * shade * brushed / warm,
    ];
    Raw {
        c,
        r: 1.0,
        h: if a.n[2] > 0.5 {
            0.0012 * dome * k + 0.000_16 * twist
        } else {
            0.000_4 * dome * k
        },
    }
}

/// Plain-woven cloth: warp and weft of uneven yarn, one over, one under.
pub(super) fn linen(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    const T: f32 = 0.000_62;
    // the threads wander and squeeze each other
    let x = p[0] + 0.000_35 * noise([p[1] * 60.0, p[0] * 130.0 + o, 1.5]);
    let y = p[1] + 0.000_35 * noise([p[0] * 60.0 + o, p[1] * 130.0, 6.5]);
    let (i, j) = ((x / T).floor(), (y / T).floor());
    let (u, v) = (x / T - i - 0.5, y / T - j - 0.5);
    let (i, j) = (i as i32, j as i32);
    let over = (i + j) & 1 == 0;
    let s = a.seed as i32;
    let (warp, weft) = (unit(hash(i, s, 61)), unit(hash(j, s, 67)));
    // slubs: the yarn swells and thins along its length
    let (fat_i, fat_j) = (
        0.40 + 0.09 * noise([warp * 50.0, p[1] * 45.0, 2.5]),
        0.40 + 0.09 * noise([weft * 50.0, p[0] * 45.0, 8.5]),
    );
    let (across, along, fat, yarn) = if over {
        (u, v, fat_i, warp)
    } else {
        (v, u, fat_j, weft)
    };
    let round = 1.0 - (across / fat).powi(2);
    let hole = ss(-0.05, 0.10, round);
    let up = round.max(0.0).sqrt() * (1.0 - 1.6 * along * along);
    let fibre = noise([
        across * 9.0 + yarn * 70.0,
        along * 1.5 + (i + 3 * j) as f32 * 1.7,
        0.5,
    ]);
    let k = keep(0.0013, a.px);
    let fine = lerp(0.30, 1.0, hole) * lerp(0.80, 1.06, up.max(0.0)) * (1.0 + 0.10 * fibre * hole);
    // whole threads are lighter or darker than their neighbours; seen a bit further off than the weave
    let bands = 1.0
        + 0.13 * ((warp - 0.5) + (weft - 0.5)) * keep(0.0011, a.px)
        + 0.03 * noise([p[0] * 210.0 + o, p[1] * 6.0, 3.5])
        + 0.03 * noise([p[0] * 6.0, p[1] * 210.0 + o, 5.5]);
    let fold = noise([p[0] * 11.0 + o, p[1] * 11.0, 9.5]);
    Raw {
        c: mul(tint, lerp(0.86, fine, k) * bands),
        r: 0.92,
        h: 0.000_11 * up * hole * k + 0.000_5 * fold,
    }
}

/// Leather: pebbles of grain with creases between them, over felted fibre.
pub(super) fn leather(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    if a.face != Face::Finished || a.n[2] < 0.5 {
        let f = noise([p[0] * 700.0 + o, p[1] * 260.0, p[2] * 1900.0])
            + 0.6 * noise([p[0] * 300.0, p[1] * 1100.0 + o, p[2] * 2600.0]);
        return Raw {
            c: mul(mix(tint, [0.50, 0.35, 0.22], 0.55), 1.0 + 0.14 * f),
            r: 0.98,
            h: 0.000_25 * f,
        };
    }
    // the grain runs in drifts: longer and finer where the hide was stretched
    let d = [
        noise([p[0] * 40.0 + o, p[1] * 40.0, 1.5]),
        noise([p[0] * 40.0, p[1] * 40.0 + o, 5.5]),
    ];
    let g = grains([
        p[0] * 620.0 + 2.2 * d[0] + o,
        p[1] * 980.0 + 2.2 * d[1],
        0.5,
    ]);
    let small = grains([p[0] * 1500.0 + 1.5 * d[1], p[1] * 1900.0 + o, 2.5]);
    let k = keep(0.0014, a.px);
    let crease = ss(0.13, 0.0, g[0]);
    let fine = ss(0.12, 0.0, small[0]) * keep(0.0007, a.px);
    let cloud = fbm3([p[0] * 13.0 + o, p[1] * 13.0, 3.5]);
    let rub = ss(0.15, 0.9, fbm3([p[0] * 8.0, p[1] * 8.0 + o, 8.5]));
    // wax wears off the tops, so they go paler while the creases keep the dye
    let shade =
        1.0 + 0.20 * cloud - lerp(0.075, 0.34 * crease + 0.10 * fine, k) + 0.10 * (g[1] - 0.5) * k;
    let c = mix(
        mul(tint, shade),
        mul([0.42, 0.24, 0.135], shade),
        0.35 * rub * (1.0 - crease * k),
    );
    // a few old scratches
    let line = ss(0.010, 0.0, noise([p[0] * 26.0 + o, p[1] * 7.0, 2.5]).abs())
        * ss(0.45, 0.65, noise([p[0] * 19.0, p[1] * 19.0 + o, 6.5]));
    let c = mix(c, [0.46, 0.29, 0.18], 0.22 * line * k);
    Raw {
        c,
        r: 0.48 + 0.10 * rub + 0.08 * crease,
        h: -0.000_10 * crease * k - 0.000_022 * fine + 0.000_6 * cloud,
    }
}

/// Granite: interlocked crystals of feldspar (`tint`), glassy quartz and black mica.
pub(super) fn granite(a: &At, p: V, tint: V) -> Raw {
    let o = [
        own(a.seed, 1) * 50.0,
        own(a.seed, 2) * 50.0,
        own(a.seed, 3) * 50.0,
    ];
    let q = add(p, o);
    let bend = [
        noise(mul(q, 230.0)),
        noise(add(mul(q, 230.0), [31.0, 0.0, 0.0])),
        noise(add(mul(q, 230.0), [0.0, 57.0, 0.0])),
    ];
    let big = grains(add(mul(q, 175.0), mul(bend, 0.55)));
    let small = grains(add(mul(q, 430.0), mul(bend, 0.7)));
    let (kb, ks) = (keep(0.0055, a.px), keep(0.0023, a.px));
    // feldspar comes from salmon to cream, zoned; quartz is grey and clear
    let zone = noise(mul(q, 90.0));
    // each crystal is cloudy and split along its own planes
    let cleave = noise([
        q[0] * 900.0 + big[2] * 30.0,
        (q[1] + q[2]) * 160.0,
        big[3] * 9.0,
    ]) * keep(0.0014, a.px);
    let feld = mul(
        mix(tint, [0.60, 0.53, 0.46], 0.65 * big[2] + 0.12 * zone),
        0.88 + 0.14 * zone + 0.16 * (small[2] - 0.5) * ks + 0.07 * cleave,
    );
    let quartz = mul([0.235, 0.225, 0.215], 0.80 + 0.4 * big[3] + 0.12 * cleave);
    let is_quartz = ss(0.68, 0.76, big[1]) * ss(0.0, 0.05, big[0]);
    let mut c = mix(feld, quartz, is_quartz);
    // mica gathers in chains between the bigger crystals
    let chain = noise(mul(q, 62.0)) + 0.35 * ss(0.22, 0.0, big[0]);
    let mica = ss(0.80, 0.86, small[1] + 0.40 * chain) * ss(0.0, 0.10, small[0]);
    c = mix(
        c,
        mul([0.026, 0.025, 0.026], 0.6 + 1.2 * small[3]),
        mica * 0.94,
    );
    let far = mix(
        mix(
            mix(tint, [0.60, 0.53, 0.46], 0.325),
            [0.235, 0.225, 0.215],
            0.25,
        ),
        [0.031, 0.030, 0.031],
        0.20,
    );
    c = mix(mul(far, 0.92), c, kb);
    match a.face {
        // polished: only the mica takes the shine a bit less
        Face::Finished => Raw {
            c,
            r: lerp(0.07, 0.20, mica),
            h: -0.000_003 * mica * ks,
        },
        Face::Sawn => Raw {
            c: mix(mul(c, 0.9), [0.36, 0.34, 0.32], 0.22),
            r: 0.62,
            h: 0.000_02 * noise([q[0] * 700.0, 3.5, 0.5]),
        },
        Face::Broken => {
            // snaps from crystal to crystal
            let step = (big[1] - 0.5) * ss(0.0, 0.25, big[0]) * 0.0024
                + (small[2] - 0.5) * ss(0.0, 0.25, small[0]) * 0.0009;
            Raw {
                c: mix(c, [0.42, 0.39, 0.36], 0.24),
                r: 0.85,
                h: step + 0.0018 * fbm3(mul(q, 32.0)),
            }
        }
    }
}

/// Engineered quartz: crushed stone and glass in tinted resin, the same all the way through.
pub(super) fn quartz(a: &At, p: V, tint: V) -> Raw {
    let q = add(
        p,
        [
            own(a.seed, 1) * 50.0,
            own(a.seed, 2) * 50.0,
            own(a.seed, 3) * 50.0,
        ],
    );
    let g = grains(mul(q, 640.0));
    let k = keep(0.0016, a.px);
    let inside = ss(0.02, 0.30, g[0]);
    let mut c = mul(
        tint,
        1.0 + 0.035 * fbm3(mul(q, 14.0)) + 0.10 * (g[1] - 0.5) * k,
    );
    // a few dark chips, a few clear ones
    c = mix(
        c,
        mul(tint, 0.42),
        ss(0.955, 0.965, g[2]) * inside * k * 0.75,
    );
    c = mix(c, mul(tint, 0.70), ss(0.90, 0.92, g[3]) * inside * k * 0.6);
    let far = lerp(0.975, 1.0, k);
    // a faint vein now and then, where two pours met
    let vein = ss(
        0.030,
        0.0,
        (noise(mul(q, 3.1)) + 0.30 * noise(mul(q, 17.0))).abs(),
    );
    c = mix(mul(c, far), mul(tint, 0.62), 0.22 * vein);
    match a.face {
        Face::Finished => Raw { c, r: 0.10, h: 0.0 },
        Face::Sawn => Raw {
            c: mul(c, 0.96),
            r: 0.6,
            h: 0.000_02 * noise([q[0] * 700.0, 3.5, 0.5]),
        },
        Face::Broken => Raw {
            c,
            r: 0.72,
            h: 0.0016 * fbm3(mul(q, 40.0)) + 0.000_5 * (g[1] - 0.5) * inside * k,
        },
    }
}

/// Vitreous china: basins, baths, lavatories. White to the core, with glass on the outside.
pub(super) fn porcelain(a: &At, p: V, tint: V) -> Raw {
    let q = add(p, [own(a.seed, 1) * 50.0, 0.0, 0.0]);
    if a.face == Face::Finished {
        let w = fbm3(mul(q, 11.0));
        return Raw {
            c: mul(tint, 1.0 + 0.008 * w),
            r: 0.055 + 0.01 * w.abs(),
            h: 0.000_05 * w,
        };
    }
    // shell-shaped breaks, a little sugary, with a line of glaze at the skin
    let skin = (a.half[2] - p[2].abs()).min((a.half[1] - p[1].abs()).min(a.half[0] - p[0].abs()));
    let glaze = ss(0.0010, 0.0008, skin);
    let shell = noise(mul(q, 46.0));
    let sugar = fbm3(mul(q, 900.0)) * keep(0.0011, a.px);
    let h = if a.face == Face::Broken {
        0.0022 * shell + 0.000_14 * (shell * 34.0).sin()
    } else {
        0.0
    };
    let c = mul(mix([0.70, 0.68, 0.635], tint, glaze), 1.0 + 0.04 * sugar);
    Raw {
        c,
        r: lerp(0.52, 0.06, glaze),
        h: (h + 0.000_03 * sugar) * (1.0 - 0.7 * glaze),
    }
}

/// Where rust sits on mill steel, 0..1.
pub(super) fn rust(a: &At, p: V) -> f32 {
    let q = add(p, [own(a.seed, 1) * 50.0, own(a.seed, 2) * 50.0, 0.0]);
    let edge = ss(0.010, 0.0, edge_near(a, p));
    ss(
        0.34,
        0.72,
        fbm3(mul(q, 15.0))
            + 0.35 * noise(mul(q, 160.0))
            + 0.30 * edge
            + 0.5 * (own(a.seed, 3) - 0.5),
    )
}

/// The metals. Their colour is what they reflect: see [`Look::metal`].
pub(super) fn metal(m: Matter, a: &At, p: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    let cloud = fbm3([p[0] * 7.0 + o, p[1] * 7.0, p[2] * 7.0]);
    if a.face != Face::Finished {
        let c = if m == Matter::Aluminium {
            [0.86, 0.87, 0.88]
        } else {
            [0.53, 0.52, 0.50]
        };
        if a.face == Face::Sawn {
            let s = noise([(p[0] + p[1] + p[2]) * 900.0, 1.5, o])
                + 0.5 * noise([(p[0] + p[1] + p[2]) * 2300.0, 4.5, o]);
            return Raw {
                c: mul(c, 0.96 + 0.04 * s),
                r: 0.34,
                h: 0.000_016 * s * keep(0.0011, a.px),
            };
        }
        // torn metal: dull grey dimples
        let g = grains(mul(add(p, [o, 0.0, 0.0]), 900.0));
        return Raw {
            c: mul(c, 0.55 + 0.3 * g[1]),
            r: 0.68,
            h: (0.000_35 * ss(0.0, 0.5, g[0]) + 0.000_3 * (g[2] - 0.5)) * keep(0.0011, a.px)
                + 0.0012 * cloud,
        };
    }
    match m {
        Matter::BrushedSteel => {
            // the belt ran along x: scratches of every length, none across
            let s = noise([p[0] * 7.0 + o, p[1] * 3600.0, p[2] * 3600.0])
                + 0.8 * noise([p[0] * 23.0, p[1] * 7300.0 + o, p[2] * 7300.0]) * keep(0.0004, a.px);
            let broad = noise([p[0] * 2.5, p[1] * 420.0 + o, p[2] * 420.0]);
            Raw {
                c: mul(
                    [0.555, 0.545, 0.525],
                    1.0 + 0.045 * s * keep(0.0006, a.px) + 0.025 * broad,
                ),
                r: 0.29 + 0.03 * cloud,
                h: 0.000_005 * s * keep(0.0006, a.px),
            }
        }
        Matter::Chrome => Raw {
            c: [0.55, 0.556, 0.554],
            r: 0.045 + 0.02 * ss(0.1, 0.9, cloud),
            h: 0.0,
        },
        Matter::Aluminium => {
            // pressed through a die: long shallow lines, a satin skin
            let s = noise([p[0] * 0.8 + o, p[1] * 900.0, p[2] * 900.0]);
            Raw {
                c: mul([0.84, 0.85, 0.86], 1.0 + 0.02 * s + 0.02 * cloud),
                r: 0.36 + 0.04 * cloud,
                h: 0.000_006 * s * keep(0.0014, a.px),
            }
        }
        _ => {
            // hot-rolled: blue-black scale, flaking to rust
            let r = rust(a, p);
            let grit = fbm3(add(mul(p, 620.0), [o, 0.0, 0.0])) * keep(0.0016, a.px);
            let flake = noise(add(mul(p, 75.0), [0.0, o, 0.0]));
            let scale = mul([0.150, 0.155, 0.170], 1.0 + 0.22 * cloud + 0.10 * flake);
            let red = mul(
                mix(
                    [0.205, 0.075, 0.028],
                    [0.095, 0.036, 0.020],
                    ss(-0.4, 0.5, flake),
                ),
                1.0 + 0.30 * grit,
            );
            Raw {
                c: mix(scale, red, r),
                r: lerp(0.46 + 0.06 * cloud, 0.95, r),
                h: r * (0.000_08 + 0.000_09 * grit) + 0.000_02 * flake,
            }
        }
    }
}

/// Roofing felt: rag and glass fibre soaked in asphalt, in ripples from the roll.
pub(super) fn felt(a: &At, p: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    let f = noise([p[0] * 500.0 + o, p[1] * 1500.0, p[2] * 2200.0])
        + 0.7 * noise([p[0] * 1700.0, p[1] * 420.0 + o, p[2] * 2200.0]);
    let k = keep(0.0011, a.px);
    let crepe = noise([p[0] * 5.0 + o, p[1] * 70.0, 2.5]);
    let dust = ss(0.0, 0.9, fbm3([p[0] * 6.0, p[1] * 6.0 + o, 5.5]));
    let c = mix(
        mul([0.021, 0.020, 0.019], 1.0 + 0.32 * f * k),
        [0.10, 0.092, 0.080],
        0.16 * dust,
    );
    let torn = if a.face == Face::Broken { 0.000_6 } else { 0.0 };
    Raw {
        c,
        r: 0.88,
        h: 0.000_035 * f * k + 0.000_30 * crepe + torn * f,
    }
}

/// Housewrap: flash-spun plastic fibre, white, pressed flat, crackling with small folds.
pub(super) fn housewrap(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    let w = [
        p[0] + 0.004 * noise([p[0] * 90.0 + o, p[1] * 90.0, 1.5]),
        p[1] + 0.004 * noise([p[0] * 90.0, p[1] * 90.0 + o, 4.5]),
    ];
    // swirls of fibre: folded noise at two sizes
    let t1 = 1.0
        - (noise([w[0] * 190.0 + o, w[1] * 190.0, 2.5]) * 5.0)
            .abs()
            .min(1.0);
    let t2 = 1.0
        - (noise([w[0] * 520.0, w[1] * 520.0 + o, 6.5]) * 5.0)
            .abs()
            .min(1.0);
    let web = 0.6 * t1 * keep(0.003, a.px) + 0.5 * t2 * keep(0.0012, a.px);
    let cloud = fbm3([p[0] * 45.0 + o, p[1] * 45.0, 7.5]);
    // creases: sharp ridges in a few directions
    let skew = [p[0] + 0.3 * p[1], p[1] - 0.2 * p[0]];
    let f1 = 1.0
        - (noise([skew[0] * 2.0 + o, skew[1] * 17.0, 3.5]) * 5.0)
            .abs()
            .min(1.0);
    let f2 = 1.0
        - (noise([skew[0] * 13.0, skew[1] * 1.7 + o, 5.5]) * 5.0)
            .abs()
            .min(1.0);
    let fold = f1.max(f2);
    let tear = if a.face == Face::Broken { 0.0006 } else { 0.0 };
    Raw {
        c: mul(tint, 0.95 + 0.05 * web + 0.025 * cloud),
        r: 0.42,
        h: 0.000_012 * web + 0.0008 * fold * fold + tear * t1,
    }
}

/// Split-faced stone for a veneer: beds of silt and lime, broken back by hand.
pub(super) fn stone(a: &At, p: V, tint: V) -> Raw {
    let s = a.seed;
    let q = add(p, [own(s, 1) * 50.0, own(s, 2) * 50.0, own(s, 3) * 50.0]);
    // no two stones from quite the same bed
    let hue = own(s, 4);
    let base: V = std::array::from_fn(|k| {
        tint[k]
            * lerp(0.72, 1.28, own(s, 5))
            * lerp([1.18, 1.0, 0.78][k], [0.90, 1.0, 1.12][k], hue)
    });
    let lift = q[1] + 0.006 * noise(mul(q, 14.0)) + 0.10 * (own(s, 6) - 0.5) * q[0];
    let bed = noise([q[0] * 4.0, lift * 95.0, q[2] * 4.0])
        + 0.5 * noise([q[0] * 9.0, lift * 260.0, q[2] * 9.0]);
    let cloud = fbm3(mul(q, 21.0));
    let sand = grains(mul(q, 1050.0));
    let ks = keep(0.0010, a.px);
    let mut c = mul(
        base,
        1.0 + 0.17 * bed + 0.20 * cloud + 0.34 * (sand[1] - 0.5) * ks,
    );
    // iron came in along the beds
    c = mix(
        c,
        [0.30, 0.155, 0.062],
        0.34 * ss(0.25, 0.95, cloud + 0.5 * bed),
    );
    if a.face == Face::Sawn {
        return Raw {
            c: mul(c, 1.05),
            r: 0.80,
            h: 0.000_03 * noise([q[0] * 600.0, 2.5, 0.5]),
        };
    }
    let chip = grains(add(
        [q[0] * 38.0, lift * 80.0, q[2] * 38.0],
        mul([cloud, bed, 0.0], 0.35),
    ));
    let h = 0.0042 * cloud
        + 0.0011 * bed
        + 0.0042 * (chip[1] - 0.5) * ss(0.0, 0.22, chip[0])
        + 0.000_16 * (sand[0] - 0.3) * ks
        + 0.000_25 * fbm3(mul(q, 260.0)) * keep(0.003, a.px);
    // dirt and lichen rest in the low places of an old face, not of a fresh one
    if a.face == Face::Finished {
        c = mul(c, 1.0 - 0.22 * ss(0.0, -0.0045, h));
    }
    Raw { c, r: 0.93, h }
}
