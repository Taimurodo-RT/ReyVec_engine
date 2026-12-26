//! Finishes people have lived with: brushed paint that chips, floors that were walked on.
use super::*;

/// Paint put on by hand over wood. `wear` takes it off the edges first, then in chips.
pub(super) fn brushed(a: &At, p: V, tint: V) -> Raw {
    let s = a.seed;
    let q = add(p, [own(s, 31) * 40.0, own(s, 32) * 40.0, own(s, 33) * 40.0]);
    let wood = wood(&PINE, a, p);
    // A brush leaves strokes about as wide as itself: bristle lines that wander a little, heavy
    // where the brush was full, with a low ridge where one stroke laps the next.
    let across = q[1] + q[2] + 0.0025 * noise([q[0] * 6.0, 1.5, q[2] * 3.0]);
    let lane = across / 0.043 + 0.25 * noise([q[0] * 2.3, 5.5, 0.5]);
    let id = lane.floor();
    let side = (lane - id - 0.5).abs();
    let full = ss(-0.5, 0.5, noise([q[0] * 3.4 + id * 7.3, id * 1.7, 2.5]));
    let bristle = noise([q[0] * 6.0 + id * 3.1, across * 780.0, 0.5]) * keep(0.0013, a.px)
        + 0.7 * noise([q[0] * 2.5 + id * 5.7, across * 330.0, 4.5]) * keep(0.003, a.px);
    let lap = ss(0.44, 0.5, side) * keep(0.004, a.px);
    let mut h = 0.000_045 * bristle * (0.45 + 0.75 * full) + 0.000_022 * lap + 0.4 * wood.h;
    let cloud = 0.5 * fbm3(mul(q, 3.0));
    let mut c = mul(tint, 1.0 + 0.03 * cloud + 0.018 * bristle);
    let mut r = 0.36 + 0.05 * cloud + 0.04 * (1.0 - full);
    if a.wear > 0.0 {
        let e = edge_near(a, p);
        let rag = fbm3(mul(q, 70.0));
        // hands leave a brown film near the edges
        let film = a.wear * ss(0.035, 0.0, e) * (0.55 + 0.45 * cloud);
        c = tone(c, mix([1.0; 3], [0.80, 0.735, 0.63], film));
        // how far the paint is gone from here; negative inside a bare patch
        let gone = e - a.wear
            * (0.0016 + 0.012 * ss(-0.35, 1.0, rag) * ss(-0.45, 0.6, noise(mul(q, 9.0))));
        let bend = [
            noise(mul(q, 160.0)),
            noise(add(mul(q, 160.0), [31.0, 0.0, 0.0])),
            0.0,
        ];
        let g = grains(add(mul(q, 62.0), mul(bend, 0.35)));
        let chip = (0.55 - 0.40 * g[2] - g[0]) * 0.016
            + if g[1] > 1.0 - 0.20 * a.wear * lerp(1.0, 0.18, ss(0.004, 0.030, e)) {
                0.0
            } else {
                1.0
            };
        let gone = gone.min(chip);
        // under the paint a line of primer, under that the wood, rubbed dark
        let primer = ss(0.000_9, 0.000_5, gone);
        let bare = ss(0.000_2, -0.000_2, gone);
        c = mix(c, mul([0.60, 0.585, 0.54], 1.0 + 0.08 * rag), primer);
        c = mix(c, tone(wood.c, [0.66, 0.57, 0.46]), bare);
        h += -0.000_07 * primer - 0.000_10 * bare + 0.6 * wood.h * bare;
        r = lerp(lerp(r + 0.10 * a.wear, 0.70, primer), 0.66, bare);
    }
    Raw { c, r, h }
}

/// A clear floor finish that feet have dulled along the way they walk.
pub(super) fn scuffed(a: &At, p: V, mut w: Raw) -> Raw {
    if a.wear > 0.0 {
        let q = add(p, [own(a.seed, 34) * 40.0, 0.0, 0.0]);
        let rub = a.wear * ss(-0.35, 0.55, fbm3([q[0] * 3.0, q[1] * 8.0, q[2] * 8.0]));
        w.c = mix(w.c, [0.40, 0.31, 0.215], 0.16 * rub);
        w.c = mul(w.c, 1.0 - 0.35 * a.wear * ss(0.0025, 0.0, edge_near(a, p)));
        w.r = lerp(w.r, 0.64, rub);
    }
    w
}

/// An old plank floor: every board from another log, in another shade, with its own damage.
pub(super) fn floorboard(a: &At, p: V, tint: V) -> Raw {
    let s = a.seed;
    let kind = Wood {
        ring: lerp(0.0015, 0.0042, own(s, 60)),
        knots: lerp(0.3, 2.6, own(s, 61) * own(s, 61)),
        ..PINE
    };
    let w = wood(&kind, a, p);
    if a.face != Face::Finished {
        return worked(a, p, w);
    }
    let q = add(p, [own(s, 62) * 40.0, own(s, 63) * 40.0, 0.0]);
    // a century of oil, sun and floor wax, taken differently by each board
    let hue = own(s, 64);
    let shade = lerp(0.70, 1.30, own(s, 65));
    let aged: V = std::array::from_fn(|k| {
        tint[k] * shade * lerp([1.10, 1.0, 0.84][k], [0.93, 1.0, 1.12][k], hue)
    });
    let mut c = tone(w.c.map(|v| v.powf(1.12)), aged);
    let grey = 0.42 * own(s, 66) * own(s, 66);
    let l = 0.30 * c[0] + 0.60 * c[1] + 0.10 * c[2];
    c = mix(c, mul([1.12, 1.0, 0.82], l), grey);
    // black where water stood, in long tongues
    let water = ss(
        0.58,
        0.86,
        fbm3([q[0] * 5.0, q[1] * 17.0, 1.5])
            + 0.12 * noise([q[0] * 60.0, q[1] * 300.0, 1.5])
            + 0.5 * (own(s, 67) - 0.62),
    );
    c = mix(c, [0.055, 0.043, 0.032], 0.60 * water);
    // the finish is left near the walls of the board, gone where feet go
    let path = fbm3([q[0] * 2.4, q[1] * 9.0, 4.5]);
    let rub = ss(-0.25, 0.75, path + 1.1 * a.wear - 0.25);
    c = mix(c, mul(mix(c, [0.36, 0.27, 0.185], 0.35), 1.04), rub);
    let mut r = lerp(0.36, 0.68, rub);
    let mut h = w.h + 0.000_03 * noise([q[0] * 30.0, q[1] * 160.0, 0.5]) * keep(0.006, a.px);

    // scratches, most of them nearly along the board
    let k1 = keep(0.0008, a.px);
    let s1 = ss(
        0.030,
        0.0,
        noise([q[0] * 5.0 + q[1] * 40.0, q[1] * 330.0, 2.5]).abs(),
    ) * ss(0.10, 0.45, noise([q[0] * 9.0, q[1] * 30.0, 6.5]));
    let s2 = ss(
        0.030,
        0.0,
        noise([(q[0] + 1.7 * q[1]) * 260.0, (q[1] - 0.6 * q[0]) * 6.0, 8.5]).abs(),
    ) * ss(0.28, 0.55, noise([q[0] * 11.0, q[1] * 11.0, 3.5]));
    let scratch = s1.max(s2) * k1;
    c = mix(
        c,
        add(mul(c, 1.35), [0.05, 0.04, 0.028]),
        0.70 * scratch * (1.0 - water),
    );
    h -= 0.000_04 * scratch;
    // dents
    let dent = ss(0.62, 0.95, noise([q[0] * 55.0, q[1] * 75.0, 7.5]));
    h -= 0.000_45 * dent;
    c = mul(c, 1.0 - 0.12 * dent);
    // drying splits along the grain, full of dirt
    let split = ss(0.020, 0.004, noise([q[0] * 1.9, q[1] * 62.0, 5.5]).abs())
        * ss(0.35, 0.60, noise([q[0] * 3.1, q[1] * 14.0, 9.5]))
        * keep(0.0016, a.px);
    c = mix(c, [0.020, 0.015, 0.011], 0.85 * split);
    h -= 0.000_6 * split;

    // Two cut nails at every joist, 16 inches apart from the board's end, so boards cut to that
    // length line up. Iron has bled into the wood along the grain.
    let u = p[0] + a.half[0] - 0.020;
    let joist = (u / 0.4064).round();
    let row = if p[1] < 0.0 { -1 } else { 1 };
    let j = three(hash(joist as i32, row, s as i32));
    let dx = u - joist * 0.4064 - (j[0] - 0.5) * 0.010;
    let dy = p[1].abs() - (a.half[1] - 0.020).max(0.0) - (j[1] - 0.5) * 0.008;
    let bleed = (-(dx * dx * 0.05 + dy * dy) / (0.0042f32 * 0.0042)).exp();
    let nail = ss(0.0026, 0.0021, dx.abs().max(dy.abs() * 1.6));
    c = mul(c, 1.0 - 0.62 * bleed);
    c = mix(c, [0.060, 0.045, 0.036], nail);
    h -= 0.000_5 * nail;
    r = lerp(r, 0.6, nail);

    // edges rounded by feet and brooms, dirt in the joint; the board has cupped a little
    let e = edge_near(a, p) + 0.0012 * noise([q[0] * 35.0, q[1] * 35.0, 2.5]);
    let round = ss(0.005, 0.0, e);
    h -= 0.0011 * round * round;
    let cup = p[1] / a.half[1].max(1e-4);
    h += 0.000_5 * (own(s, 68) - 0.25) * cup * cup;
    c = mix(c, [0.028, 0.021, 0.015], 0.80 * ss(0.0026, 0.0, e));
    r = lerp(r, 0.85, ss(0.003, 0.0, e));
    Raw { c, r, h }
}
