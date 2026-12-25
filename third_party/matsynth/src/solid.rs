//! Materials that go all the way through.
//!
//! A texture is a picture on a skin, so it has nothing to show when a board is sawn or a wall is
//! smashed. A solid is a function of the point *inside* the piece: a board has the growth rings
//! of the log it was cut from, drywall has paper over gypsum, a shingle has asphalt under its
//! granules. Any face, finished, sawn or broken, just shows what is there, and two pieces with
//! different seeds never match.
//!
//! ```
//! use matsynth::solid::{At, Face, Matter, look};
//! let at = At { p: [0.4, 0.02, 0.01], n: [0.0, 0.0, 1.0], half: [1.2, 0.045, 0.019], seed: 7, ..At::default() };
//! let top = look(Matter::Pine, &at);
//! let end = look(Matter::Pine, &At { p: [1.2, 0.02, 0.01], n: [1.0, 0.0, 0.0], face: Face::Sawn, ..at });
//! assert!(top.albedo[0] > top.albedo[2] && end.rough > 0.5);
//! ```
//!
//! The piece's own space, metres, origin in its middle: `x` along its length (the grain of a
//! board, the course of a brick or shingle, the machine direction of a sheet), `y` across it (up
//! the slope for a shingle, up the wall for siding), `z` through its thickness, `+z` the good side.

type V = [f32; 3];

mod fittings;
use fittings::{
    carpet, felt, granite, housewrap, leather, linen, metal, porcelain, quartz, rust, stone,
};
mod worn;
use worn::{brushed, floorboard, scuffed};

/// The same materials for a graphics card, WGSL without bindings: `solid_look(SolidAt) -> SolidLook`.
/// Every name starts with `solid_` or `Solid`, so it can be pasted beside any other shader. Fill
/// `SolidAt::tint` with [`Matter::tint`] when nobody chose a colour.
pub const SOLID_WGSL: &str = concat!(
    include_str!("shaders/tools.wgsl"),
    include_str!("shaders/solid.wgsl")
);

/// Only the noise and helpers at the top of [`SOLID_WGSL`], for a shader that wants
/// [`crate::earth::EARTH_WGSL`] without the building materials.
pub const TOOLS_WGSL: &str = include_str!("shaders/tools.wgsl");

/// What made the face being looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Face {
    /// As it left the factory or the finisher: planed, glazed, painted, rolled.
    #[default]
    Finished,
    /// Cut with a saw: flat, with its marks, no finish on it.
    Sawn,
    /// Torn or snapped: rough, fresh, no finish on it.
    Broken,
}

macro_rules! matters {
    ($($(#[$doc:meta])* $name:ident = $text:literal,)*) => {
        /// The materials.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u32)]
        pub enum Matter { $($(#[$doc])* $name,)* }
        impl Matter {
            /// Every material, in the order of its number.
            pub const ALL: &[Matter] = &[$(Matter::$name,)*];
            /// Its name in files.
            pub fn name(self) -> &'static str { match self { $(Matter::$name => $text,)* } }
        }
    };
}
matters! {
    /// Framing lumber: planed spruce or pine, with knots.
    Pine = "pine",
    /// Oak with a satin floor finish.
    Oak = "oak",
    /// Maple with a clear cabinet finish.
    Maple = "maple",
    /// Wood under paint: trim, doors, shaker cabinets. `tint` is the paint.
    PaintedWood = "painted_wood",
    /// Fibre-cement lap siding with a pressed grain, painted. `tint` is the paint.
    FibreCement = "fibre_cement",
    /// Oriented strand board.
    Osb = "osb",
    /// Paper, gypsum, paper, with rolled paint on `+z`. `tint` is the paint.
    Drywall = "drywall",
    /// Fired clay brick. `tint` is the clay.
    Brick = "brick",
    /// Sand and cement between bricks.
    Mortar = "mortar",
    /// Poured concrete, broom finished across `x` on `+z`.
    Concrete = "concrete",
    /// Asphalt shingle: mineral granules on a felted asphalt mat. `tint` is the blend.
    Shingle = "shingle",
    /// Glazed ceramic tile. `tint` is the glaze.
    Tile = "tile",
    /// Glass-wool batt between the studs, pink, with its kraft paper on `+z`. `tint` is the wool.
    Batt = "batt",
    /// Cut-pile carpet on a woven back. `tint` is the yarn.
    Carpet = "carpet",
    /// Plain-woven cloth: curtains, sheets, upholstery. `tint` is the yarn.
    Linen = "linen",
    /// Upholstery leather. `tint` is the dye.
    Leather = "leather",
    /// Polished granite counter. `tint` is its feldspar.
    Granite = "granite",
    /// Engineered quartz counter. `tint` is the resin.
    Quartz = "quartz",
    /// Glazed china for sanitary ware. `tint` is the glaze.
    Porcelain = "porcelain",
    /// Stainless steel brushed along `x`: kitchen appliances.
    BrushedSteel = "brushed_steel",
    /// Chrome plate: taps, handles.
    Chrome = "chrome",
    /// Extruded aluminium: window and door frames.
    Aluminium = "aluminium",
    /// Hot-rolled structural steel with its mill scale, rusting in patches.
    MillSteel = "mill_steel",
    /// Asphalt-saturated roofing felt.
    Felt = "felt",
    /// White plastic wrap under the siding. `tint` is the sheet.
    Housewrap = "housewrap",
    /// Split-faced veneer stone, its beds along `x`. `tint` is the stone.
    Stone = "stone",
    /// Old plank floor, nailed and walked on. `tint` is its age: what it does to fresh pine.
    Floorboard = "floorboard",
}

impl Matter {
    /// The number the shader knows it by.
    pub fn id(self) -> u32 {
        self as u32
    }
    /// Bare metal, which mirrors in its own colour instead of having one.
    pub fn is_metal(self) -> bool {
        matches!(
            self,
            Matter::BrushedSteel | Matter::Chrome | Matter::Aluminium | Matter::MillSteel
        )
    }
    /// The colour it has when nobody chooses one (linear).
    pub fn tint(self) -> V {
        match self {
            Matter::PaintedWood => [0.78, 0.77, 0.73],
            Matter::FibreCement => [0.42, 0.47, 0.50],
            Matter::Drywall => [0.72, 0.69, 0.63],
            Matter::Brick => [0.245, 0.095, 0.058],
            Matter::Shingle => [0.085, 0.078, 0.072],
            Matter::Tile => [0.80, 0.80, 0.78],
            Matter::Batt => [0.80, 0.33, 0.40],
            Matter::Carpet => [0.42, 0.35, 0.27],
            Matter::Linen => [0.56, 0.51, 0.43],
            Matter::Leather => [0.21, 0.091, 0.046],
            Matter::Granite => [0.44, 0.31, 0.235],
            Matter::Quartz => [0.72, 0.71, 0.68],
            Matter::Porcelain => [0.80, 0.80, 0.78],
            Matter::Housewrap => [0.80, 0.81, 0.82],
            Matter::Stone => [0.30, 0.255, 0.20],
            Matter::Floorboard => [0.60, 0.50, 0.40],
            _ => [1.0; 3],
        }
    }
}

/// A point on a piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct At {
    /// Where, in the piece's own space (m).
    pub p: V,
    /// The surface normal there, same space.
    pub n: V,
    /// Half the size of the whole piece as it was made, before anything was cut off (m).
    pub half: V,
    /// The piece's random number. Fragments keep the number of the piece they came from.
    pub seed: u32,
    /// Width of a pixel there (m). Detail finer than this fades out instead of flickering.
    pub px: f32,
    /// What made this face.
    pub face: Face,
    /// Paint, glaze or clay colour (linear), for the materials that take one.
    pub tint: Option<V>,
    /// Fire: 0 none, 0.3 scorched brown, 1 charred through.
    pub burn: f32,
    /// Water soaked in: 0 dry, 1 full.
    pub wet: f32,
    /// Years of hands and feet: 0 new, 1 worn out. Paint goes from the edges of a
    /// [`Matter::PaintedWood`] piece and chips; oak, maple and floorboards lose their finish.
    pub wear: f32,
}

impl Default for At {
    fn default() -> Self {
        Self {
            p: [0.0; 3],
            n: [0.0, 0.0, 1.0],
            half: [0.5, 0.05, 0.01],
            seed: 1,
            px: 0.0002,
            face: Face::Finished,
            tint: None,
            burn: 0.0,
            wet: 0.0,
            wear: 0.0,
        }
    }
}

/// What a point looks like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Linear. For a metal, the colour of its reflection.
    pub albedo: V,
    /// The normal with the fine relief in it, same space as `At::n`.
    pub normal: V,
    pub rough: f32,
    /// Height of the relief above the face (m).
    pub height: f32,
    /// 1 for bare metal, 0 for everything else and for rust and soot on a metal.
    pub metal: f32,
}

// ---------------------------------------------------------------------------------------------
// Small tools. The shader has the same ones, line for line.

pub(crate) fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn mul(a: V, k: f32) -> V {
    a.map(|v| v * k)
}
pub(crate) fn tone(a: V, b: V) -> V {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
pub(crate) fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn mix(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub(crate) fn ss(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub(crate) fn hash(x: i32, y: i32, z: i32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(0x8da6_b343)
        .wrapping_add((y as u32).wrapping_mul(0xd816_3841))
        .wrapping_add((z as u32).wrapping_mul(0xcb1a_b31f));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}
pub(crate) fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}
/// A random number of the piece.
fn own(seed: u32, k: i32) -> f32 {
    unit(hash(seed as i32, k, 4177))
}
pub(crate) fn three(h: u32) -> V {
    [
        (h & 1023) as f32 / 1023.0,
        ((h >> 10) & 1023) as f32 / 1023.0,
        ((h >> 20) & 1023) as f32 / 1023.0,
    ]
}
/// Gradient noise, about -1..1.
pub(crate) fn noise(p: V) -> f32 {
    let i = p.map(|v| v.floor());
    let f: V = std::array::from_fn(|k| p[k] - i[k]);
    let u = f.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let c = i.map(|v| v as i32);
    let g = |x: i32, y: i32, z: i32| {
        let r = three(hash(c[0] + x, c[1] + y, c[2] + z));
        2.8 * ((r[0] - 0.5) * (f[0] - x as f32)
            + (r[1] - 0.5) * (f[1] - y as f32)
            + (r[2] - 0.5) * (f[2] - z as f32))
    };
    let a = lerp(
        lerp(g(0, 0, 0), g(1, 0, 0), u[0]),
        lerp(g(0, 1, 0), g(1, 1, 0), u[0]),
        u[1],
    );
    let b = lerp(
        lerp(g(0, 0, 1), g(1, 0, 1), u[0]),
        lerp(g(0, 1, 1), g(1, 1, 1), u[0]),
        u[1],
    );
    lerp(a, b, u[2])
}
pub(crate) fn fbm3(p: V) -> f32 {
    noise(p)
        + 0.5 * noise(add(mul(p, 2.03), [17.3, 5.1, 9.7]))
        + 0.25 * noise(add(mul(p, 4.11), [3.7, 41.3, 23.9]))
}
/// Detail of wavelength `w` fades before it gets finer than the pixels.
pub(crate) fn keep(w: f32, px: f32) -> f32 {
    ss(1.0, 3.0, w / px.max(1e-6))
}
/// Grains packed tight: distance to the nearest border (cells), then three random numbers.
pub(crate) fn grains(p: V) -> [f32; 4] {
    let i = p.map(|v| v.floor());
    let f: V = std::array::from_fn(|k| p[k] - i[k]);
    let c = i.map(|v| v as i32);
    let (mut a, mut b, mut id) = (9.0f32, 9.0f32, 0u32);
    for k in 0..27 {
        let o = [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1];
        let h = hash(c[0] + o[0], c[1] + o[1], c[2] + o[2]);
        let r = three(h);
        let d: V = std::array::from_fn(|k| o[k] as f32 + r[k] - f[k]);
        let d = dot(d, d);
        if d < a {
            b = a;
            a = d;
            id = h;
        } else if d < b {
            b = d;
        }
    }
    let r = three(id.wrapping_mul(0x9e37_79b1) ^ (id >> 13));
    [b.sqrt() - a.sqrt(), r[0], r[1], r[2]]
}

/// Colour, roughness and height at a point, before the height is turned into a normal.
#[derive(Clone, Copy)]
pub(crate) struct Raw {
    pub(crate) c: V,
    pub(crate) r: f32,
    pub(crate) h: f32,
}

// ---------------------------------------------------------------------------------------------
// Wood

/// What sets one wood from another. Lengths in metres.
struct Wood {
    ring: f32,
    /// Early (pale, soft) and late (dark, hard) wood of a ring, and the knots.
    early: V,
    late: V,
    knot: V,
    /// How broad and how strong the late band is, and how suddenly it ends.
    band: f32,
    fall: f32,
    /// Rows of open pores in the early wood (oak), and how deep they are.
    pores: f32,
    /// Broad pale flecks where the cut runs along the rays.
    rays: f32,
    /// Knots per metre of board.
    knots: f32,
}
const PINE: Wood = Wood {
    ring: 0.0034,
    early: [0.62, 0.41, 0.205],
    late: [0.40, 0.195, 0.070],
    knot: [0.135, 0.055, 0.020],
    band: 0.62,
    fall: 0.03,
    pores: 0.0,
    rays: 0.0,
    knots: 2.6,
};
const OAK: Wood = Wood {
    ring: 0.0026,
    early: [0.33, 0.185, 0.082],
    late: [0.46, 0.275, 0.135],
    knot: [0.12, 0.055, 0.024],
    band: 0.55,
    fall: 0.10,
    pores: 1.0,
    rays: 1.0,
    knots: 0.25,
};
const MAPLE: Wood = Wood {
    ring: 0.0030,
    early: [0.60, 0.42, 0.26],
    late: [0.50, 0.32, 0.175],
    knot: [0.22, 0.11, 0.05],
    band: 0.30,
    fall: 0.04,
    pores: 0.12,
    rays: 0.35,
    knots: 0.15,
};

fn wood(w: &Wood, a: &At, p: V) -> Raw {
    let s = a.seed;
    let off = [own(s, 1) * 90.0, own(s, 2) * 90.0, own(s, 3) * 90.0];
    // Where the board sat in the log: the pith is some way off, mostly below the face, and the
    // log leans and tapers a little against the saw, which is what draws the arches.
    let away = lerp(0.015, 0.13, own(s, 4)) + a.half[2];
    let turn = (own(s, 5) - 0.5) * 2.4;
    let lean = [(own(s, 6) - 0.5) * 0.05, (own(s, 7) - 0.5) * 0.07];
    let x = p[0];
    let bow = 0.006 * noise([x * 1.7 + off[0], off[1], 0.5]);
    let y = p[1] - away * turn.sin() - lean[0] * x - bow;
    let z = p[2] + away * turn.cos() - lean[1] * x - 0.7 * bow;
    let mut r = (y * y + z * z).sqrt().max(1e-5);
    let (cy, cz) = (y / r, z / r);

    // Knots: branches ran out from the pith; the rings swell round them.
    let mut knot = 0.0;
    let mut knot_ring = 0.0;
    let gap = 1.0 / w.knots;
    let kx = ((x + off[2]) / gap).floor() as i32;
    for k in -1..=1 {
        let h = hash(kx + k, s as i32, 91);
        let q = three(h);
        // most of them point at the good side or there would be nothing to see
        let at = (kx + k) as f32 * gap + gap * q[0] - off[2];
        let dir = q[1] * std::f32::consts::TAU;
        let (dy, dz) = (dir.cos(), dir.sin());
        let along = y * dy + z * dz;
        if along <= 0.0 {
            continue;
        }
        let size = lerp(0.004, 0.012, q[2]) * (along / 0.06).min(1.3);
        let side = y * dz - z * dy;
        let dx = x - at - 0.35 * along;
        let wob = 1.0 + 0.22 * noise([dx * 90.0, side * 90.0, h as f32 * 1e-8]);
        // seen along the board a knot pulls the grain further than across it
        let d = (dx * dx * 0.55 + side * side).sqrt() * wob;
        r += 1.9 * size * (-(d / (1.9 * size)).powi(2)).exp();
        let inside = ss(size * 1.08, size * 0.90, d);
        if inside > knot {
            knot = inside;
            knot_ring = d / 0.0011;
        }
    }

    // Growth rings, wide in good years, never quite round.
    let wave = noise([x * 2.2 + off[0], cy * 2.0 + off[1], cz * 2.0]) * 1.1
        + noise([x * 9.0 + off[1], cy * 7.0, cz * 7.0 + off[2]]) * 0.22;
    let t = r / w.ring + wave;
    let t = t + 0.9 * noise([t * 0.23, off[2], 3.5]);
    let year = t.floor();
    let f = t - year;
    let good = unit(hash(year as i32, s as i32, 17));
    // pale wood darkens slowly, then stops at a hard line
    let k_ring = keep(w.ring, a.px);
    let late = ss(1.0 - w.band * lerp(0.7, 1.25, good), 1.0 - w.fall, f) * ss(1.0, 1.0 - w.fall, f);
    let late = lerp(w.band * 0.42, late, k_ring) * lerp(0.65, 1.0, good);
    let mut c = mix(w.early, w.late, late);
    let mut h = late * 0.000_02;

    // Fibres: fine streaks along the grain.
    let q = [x * 9.0 + off[0], p[1] * 1500.0 + off[1], p[2] * 1500.0];
    let fibre = noise(q) * keep(0.0007, a.px)
        + 0.8 * noise([x * 4.0 + off[2], p[1] * 420.0, p[2] * 420.0 + off[0]]) * keep(0.0024, a.px);
    let streak = noise([x * 1.6 + off[1], p[1] * 130.0 + off[2], p[2] * 130.0]);
    c = mul(c, 1.0 + 0.085 * fibre + 0.055 * streak);
    h += 0.000_006 * fibre;

    // Oak: the first wood of each year is a row of open tubes, cut into long dark dashes.
    if w.pores > 0.0 {
        let row = if w.pores > 0.5 {
            ss(0.42, 0.10, f)
        } else {
            1.0
        };
        let kp = keep(0.0005, a.px);
        let u = [
            x * 62.0 + off[1],
            r * 2600.0,
            (cy.atan2(cz)) * r.max(0.02) * 2600.0,
        ];
        let tube = ss(0.16, 0.46, noise(u)) * row * w.pores;
        c = mul(c, 1.0 - 0.52 * lerp(0.22 * row * w.pores, tube, kp));
        // from further off the dashes clump into short dark ticks
        let tick = ss(
            0.05,
            0.5,
            noise([
                x * 34.0 + off[2],
                r * 900.0,
                cy.atan2(cz) * r.max(0.02) * 900.0,
            ]),
        ) * row
            * w.pores
            * keep(0.0011, a.px);
        c = mul(c, 1.0 - 0.26 * tick);
        h -= 0.000_05 * tube * kp;
    }
    // Rays: thin sheets from the pith outward. A cut along one shows it broad and shiny.
    if w.rays > 0.0 {
        let around = cy.atan2(cz) * r.max(0.02);
        let sheet = noise([x * 40.0 + off[0], r * 95.0, around * 1500.0]);
        let fleck = ss(0.38, 0.60, sheet) * w.rays * keep(0.0007, a.px);
        c = mix(c, mul(add(w.late, [0.05, 0.05, 0.04]), 1.05), 0.42 * fleck);
    }
    // Every board its own shade, with slow drifts along it.
    let shade =
        1.0 + 0.24 * (own(s, 8) - 0.5) + 0.07 * noise([x * 3.0 + off[2], p[1] * 14.0, p[2] * 14.0]);
    c = mul(c, shade);
    c[2] *= 1.0 + 0.16 * (own(s, 9) - 0.5);

    if knot > 0.0 {
        let rings = 0.5
            + 0.5
                * (knot_ring * std::f32::consts::TAU * 0.5
                    + 2.0 * noise([x * 160.0, p[1] * 160.0, p[2] * 160.0]))
                .sin();
        let kc = mix(w.knot, mul(add(w.knot, w.late), 0.62), rings * 0.55);
        c = mix(c, kc, knot * 0.92);
        // the bark that grew in leaves a black rim
        c = mul(c, 1.0 - 0.45 * knot * (1.0 - knot) * 4.0);
        h += knot * 0.000_03;
    }
    Raw {
        c,
        r: 0.62 - 0.06 * late,
        h,
    }
}

/// What the tool that made the face did to bare wood.
fn worked(a: &At, p: V, mut w: Raw) -> Raw {
    let end = a.n[0].abs();
    match a.face {
        Face::Finished => {}
        Face::Sawn => {
            // a circular saw leaves arcs a few millimetres apart; across the grain it burns a little
            let run = if end > 0.7 {
                p[1] + p[2] * p[2] * 0.8
            } else {
                p[0] + p[1] * p[1] * 0.9
            };
            let mark = noise([run * 420.0, own(a.seed, 21) * 50.0, 0.5])
                + 0.5 * noise([run * 1100.0, 9.5, own(a.seed, 22) * 50.0]);
            w.h += 0.000_05 * mark * keep(0.0024, a.px);
            w.c = mul(
                w.c,
                (0.93 + 0.05 * mark) * lerp(1.0, 0.72, ss(0.5, 0.9, end)),
            );
            w.r = 0.86;
        }
        Face::Broken => {
            // it tears along the fibres: long splinters, pale fresh wood
            let o = own(a.seed, 23) * 40.0;
            let g = grains([
                p[0] * 7.0 + o,
                p[1] * 260.0 + 0.8 * noise([o, p[1] * 300.0, p[2] * 300.0]),
                p[2] * 330.0,
            ]);
            let fine = grains([p[0] * 16.0 + o, p[1] * 520.0, p[2] * 700.0]);
            // each splinter stands at its own height and has its own shade
            let tear = noise([p[0] * 14.0, p[1] * 95.0 + o, p[2] * 95.0]);
            w.h += (0.0030 * tear
                + 0.0017 * (g[1] - 0.5) * ss(0.0, 0.25, g[0])
                + 0.0011 * (fine[1] - 0.5) * ss(0.0, 0.2, fine[0]))
                * keep(0.002, a.px);
            let shade = (1.0 + 0.28 * tear + 0.30 * (g[1] - 0.5) + 0.22 * (fine[1] - 0.5))
                * lerp(0.84, 1.0, ss(0.0, 0.14, g[0]));
            w.c = mul(mix(w.c, [0.62, 0.45, 0.26], 0.25), shade);
            w.r = 0.93;
        }
    }
    w
}

/// Clear finish over wood: it wets the colour, fills the pores part way and shines.
fn varnish(mut w: Raw, rough: f32, fill: f32) -> Raw {
    w.c = std::array::from_fn(|i| w.c[i].powf(1.12) * 1.02);
    w.h *= 1.0 - fill;
    w.r = rough;
    w
}

/// Paint: brush or roller texture over whatever is beneath, whose relief shows through softly.
fn paint(a: &At, p: V, tint: V, under: f32, brush: bool) -> Raw {
    let o = own(a.seed, 31) * 40.0;
    let (h, w) = if brush {
        // bristles drag along x and stop and start
        let n = noise([p[0] * 7.0 + o, p[1] * 900.0, p[2] * 900.0])
            + 0.6 * noise([p[0] * 3.0, p[1] * 2100.0 + o, p[2] * 2100.0]);
        (0.000_010 * n, 0.0011)
    } else {
        // a roller pulls the wet paint into short soft peaks
        let n = noise([p[0] * 520.0 + o, p[1] * 520.0, 1.5])
            + 0.6 * noise([p[0] * 1150.0, p[1] * 1150.0 + o, 7.5]);
        (0.000_045 * n, 0.0019)
    };
    let dirt = 0.5 * fbm3([p[0] * 3.0 + o, p[1] * 3.0, p[2] * 3.0]);
    Raw {
        c: mul(tint, 1.0 + 0.035 * dirt),
        r: 0.42 + 0.05 * dirt,
        h: h * keep(w, a.px) + under,
    }
}

// ---------------------------------------------------------------------------------------------
// The rest of the house

fn osb(a: &At, p: V) -> Raw {
    // Flakes 8 to 15 cm long and a couple of centimetres wide, thrown flat in layers less than a
    // millimetre thick, those near the faces mostly along x. The top one at a point is the one seen.
    let o = [own(a.seed, 1) * 60.0, own(a.seed, 2) * 60.0];
    let flat = a.n[2].abs();
    let (mut c, mut h, mut top) = ([0.42, 0.26, 0.135], -0.0006, -1.0f32);
    let core = ss(0.0, 0.004, a.half[2] - p[2].abs());
    let ply = (p[2] / 0.0007).floor() as i32;
    for layer in 0..6 {
        for k in 0..9 {
            // cells 6.5 x 3.2 cm, each with a flake in each layer
            let l = if flat > 0.5 { layer } else { layer + ply * 6 };
            let g = [
                ((p[0] + o[0]) / 0.065).floor() as i32 + k % 3 - 1,
                ((p[1] + o[1]) / 0.032).floor() as i32 + k / 3 - 1,
            ];
            let id = hash(g[0], g[1], l * 131 + a.seed as i32 % 977);
            let (q, e) = (three(id), three(id.wrapping_mul(0x9e37_79b1) ^ (id >> 11)));
            let turn = (q[2] - 0.5) * lerp(1.1, 3.1, core);
            let d = [
                p[0] + o[0] - (g[0] as f32 + q[0]) * 0.065,
                p[1] + o[1] - (g[1] as f32 + q[1]) * 0.032,
            ];
            let (sn, cs) = turn.sin_cos();
            let (u, v) = (d[0] * cs + d[1] * sn, d[1] * cs - d[0] * sn);
            let (lu, lv) = (lerp(0.022, 0.056, e[0]), lerp(0.0016, 0.0115, e[1] * e[1]));
            let over = e[2] + layer as f32 * 0.35;
            // most flakes are nowhere near: skip their noise
            if over <= top || u.abs() > lu + 0.006 || v.abs() > lv + 0.002 {
                continue;
            }
            // split ends, straight sides
            let ragged = 0.0045 * noise([v * 130.0, l as f32 * 7.7, e[2] * 30.0])
                + 0.0012 * noise([v * 900.0, 4.5, e[2] * 30.0]);
            let edge = (lu - u.abs() + ragged)
                .min(lv - v.abs() + 0.0012 * noise([u * 45.0, 3.3, e[0] * 50.0]));
            if edge > 0.0 {
                top = over;
                let grain = noise([u * 14.0 + q[0] * 50.0, v * 900.0, 0.5]) * keep(0.0011, a.px)
                    + 0.9 * noise([u * 6.0, v * 260.0, e[1] * 40.0]);
                let kind = e[0] * 0.55 + q[1] * 0.45;
                let base = mix(
                    [0.66, 0.46, 0.255],
                    [0.52, 0.285, 0.145],
                    ss(0.35, 0.65, kind),
                );
                let base = mix(base, [0.27, 0.125, 0.065], ss(0.84, 0.92, kind));
                let stain = noise([u * 22.0 + q[0] * 90.0, v * 75.0, e[2] * 60.0]);
                c = mul(
                    base,
                    (1.0 + 0.10 * grain + 0.22 * stain)
                        * lerp(0.86, 1.1, q[2])
                        * lerp(0.84, 1.0, ss(0.0, 0.0010, edge)),
                );
                h = -0.000_45
                    + 0.000_14 * over
                    + 0.000_03 * grain
                    + 0.000_08 * ss(0.0, 0.001, edge);
            }
        }
    }
    // dust, bark and splinters pressed in between the flakes, in drifts
    let bits = grains([
        p[0] * 150.0 + o[0] + 0.8 * noise([p[0] * 90.0, p[1] * 90.0, 2.5]),
        p[1] * 620.0 + o[1] + 2.0 * noise([p[0] * 60.0, p[1] * 60.0, 9.5]),
        0.5,
    ]);
    let drift = ss(-0.15, 0.55, noise([p[0] * 23.0 + o[1], p[1] * 34.0, 5.5]));
    let bit = ss(0.02, 0.25, bits[0]) * keep(0.0016, a.px) * drift;
    c = mix(
        c,
        [0.13, 0.075, 0.042],
        0.55 * bit * ss(0.80, 0.90, bits[1]),
    );
    c = mix(c, [0.62, 0.43, 0.235], 0.45 * bit * ss(0.60, 0.80, bits[2]));
    if flat < 0.5 {
        // the edge shows the flakes end on: thin wavy lines with gaps
        let line = noise([p[0] * 60.0, p[1] * 60.0, p[2] * 1900.0]);
        c = mul(c, 0.72 + 0.34 * line);
        return Raw {
            c,
            r: 0.9,
            h: 0.000_12 * line,
        };
    }
    if a.face == Face::Broken {
        let t = noise([p[0] * 130.0, p[1] * 300.0, p[2] * 700.0]);
        return Raw {
            c: mul(c, 1.05 + 0.2 * t),
            r: 0.95,
            h: h + 0.0012 * t,
        };
    }
    // wax and resin give the pressed face a dull shine
    Raw { c, r: 0.58, h }
}

fn drywall(a: &At, p: V, tint: V) -> Raw {
    let deep = a.half[2] - p[2].abs();
    let o = own(a.seed, 1) * 40.0;
    if a.n[2].abs() > 0.7 && a.face == Face::Finished {
        if p[2] > 0.0 {
            // orange peel under the paint: spat drops flattened by the roller
            let d = [p[0] * 210.0 + o, p[1] * 210.0, 2.5];
            let peel = ss(
                -0.10,
                0.45,
                noise(d) + 0.45 * noise([p[0] * 470.0, p[1] * 470.0 + o, 5.5]),
            );
            let mut w = paint(a, p, tint, 0.000_10 * peel * keep(0.004, a.px), false);
            w.r = 0.60;
            return w;
        }
        // the back paper is grey-brown recycled fibre
        let f = noise([p[0] * 300.0, p[1] * 1400.0 + o, 4.5])
            + noise([p[0] * 900.0 + o, p[1] * 700.0, 8.5]);
        return Raw {
            c: mul([0.33, 0.27, 0.205], 1.0 + 0.10 * f * keep(0.0012, a.px)),
            r: 0.93,
            h: 0.000_012 * f,
        };
    }
    // the inside: chalk white with air bubbles, paper 0.4 mm thick on both sides
    let q = mul(p, 640.0);
    let b = grains([q[0] + o, q[1], q[2]]);
    let hole = ss(0.42, 0.72, b[0]) * (b[1] * 1.6).min(1.0) * keep(0.0016, a.px);
    let crumb = fbm3([p[0] * 190.0 + o, p[1] * 190.0, p[2] * 190.0]);
    let glass = ss(
        0.55,
        0.62,
        noise([p[0] * 60.0, p[1] * 1300.0, p[2] * 1300.0]),
    );
    let mut c = mul(
        [0.74, 0.73, 0.70],
        (1.0 - 0.30 * hole) * (1.0 + 0.05 * crumb),
    );
    c = mix(c, [0.80, 0.80, 0.80], 0.3 * glass);
    let mut h = -0.000_25 * hole;
    if a.face == Face::Broken {
        h += 0.0013 * crumb;
    }
    // torn paper stands out past the gypsum
    let paper = ss(0.000_46, 0.000_38, deep);
    let pc = if p[2] > 0.0 {
        [0.62, 0.60, 0.54]
    } else {
        [0.33, 0.27, 0.205]
    };
    c = mix(c, mul(pc, 0.92 + 0.15 * noise(mul(p, 1500.0))), paper);
    Raw {
        c,
        r: 0.95,
        h: h + 0.000_3 * paper,
    }
}

fn brick(a: &At, p: V, tint: V) -> Raw {
    let s = a.seed;
    let o = [own(s, 1) * 50.0, own(s, 2) * 50.0, own(s, 3) * 50.0];
    let q = add(p, o);
    // each brick sat somewhere else in the kiln: some pale, some nearly black
    let fired = own(s, 4);
    let mut clay = mul(tint, lerp(1.28, 0.72, fired));
    clay = mix(clay, [0.060, 0.030, 0.028], ss(0.82, 1.0, own(s, 5)) * 0.7);
    // hotter or airier, the iron in it turns from orange to plum
    let hue = own(s, 8);
    clay =
        std::array::from_fn(|k| clay[k] * lerp([0.88, 0.82, 1.05][k], [1.20, 1.48, 1.30][k], hue));
    // iron and lime in the clay
    let cloud = fbm3(mul(q, 26.0));
    let speck = grains(mul(q, 520.0));
    let big = grains(add(
        mul(q, 330.0),
        mul(
            [
                noise(mul(q, 700.0)),
                noise(add(mul(q, 700.0), [7.0, 0.0, 0.0])),
                0.0,
            ],
            0.5,
        ),
    ));
    let ks = keep(0.0019, a.px);
    let mut c = mul(clay, 1.0 + 0.24 * cloud + 0.26 * (speck[1] - 0.5) * ks);
    c = mix(
        c,
        [0.045, 0.026, 0.024],
        ss(0.95, 0.97, big[1]) * ss(0.05, 0.4, big[0]) * 0.6,
    );
    c = mix(
        c,
        [0.40, 0.29, 0.21],
        ss(0.982, 0.99, big[2]) * ss(0.08, 0.4, big[0]) * 0.45,
    );
    let grit = (speck[0] - 0.35) * ks;
    let mut h = 0.000_10 * grit;
    let mut r = 0.90;
    match a.face {
        Face::Finished => {
            // sand and the drag of the wire on the outside, flame flashes across the face
            let drag = noise([q[0] * 190.0, q[1] * 60.0, q[2] * 60.0]) * 0.6
                + noise([q[0] * 60.0, q[1] * 260.0, q[2] * 260.0]);
            let crease = ss(0.34, 0.50, noise([q[0] * 24.0, q[1] * 95.0, q[2] * 95.0]))
                * ss(-0.1, 0.4, noise(mul(q, 14.0)));
            let flash = ss(
                0.05,
                0.75,
                noise([q[0] * 11.0, q[1] * 17.0, q[2] * 17.0]) + 0.5 * (own(s, 6) - 0.3),
            );
            c = mix(
                c,
                mul([0.085, 0.040, 0.036], 1.0 + 0.4 * cloud),
                0.62 * flash,
            );
            c = mul(c, (1.0 + 0.10 * drag) * (1.0 - 0.45 * crease));
            // salts dry white near the edges
            let rim = edge_near(a, p);
            let bloom =
                ss(0.012, 0.0, rim + 0.007 * cloud) * ss(0.1, 0.5, noise(mul(q, 60.0))) * own(s, 7);
            c = mix(c, [0.46, 0.41, 0.36], 0.40 * bloom);
            // hollows and drags of a pressed or cut face, deep enough to catch a low sun
            let dent = fbm3([q[0] * 70.0, q[1] * 110.0, q[2] * 110.0]);
            c = mul(c, 1.0 + 0.10 * dent);
            h += 0.000_4 * dent + 0.000_16 * drag * keep(0.004, a.px) - 0.000_9 * crease
                + 0.000_5 * cloud;
            r = 0.86;
        }
        Face::Sawn => c = mul(c, 1.06),
        Face::Broken => {
            // fresh clay is brighter, and it breaks round its grit
            c = mul(c, 1.22);
            let step = grains(mul(q, 75.0));
            c = mul(c, 0.88 + 0.24 * step[1]);
            h += 0.0020 * cloud
                + 0.0030 * (step[1] - 0.5) * ss(0.0, 0.25, step[0])
                + 0.000_5 * (big[0] - 0.3);
            r = 0.96;
        }
    }
    Raw { c, r, h }
}

fn mortar(a: &At, p: V) -> Raw {
    let q = add(p, [own(a.seed, 1) * 50.0, own(a.seed, 2) * 50.0, 0.0]);
    let sand = grains(mul(q, 1150.0));
    let cloud = fbm3(mul(q, 45.0));
    let k = keep(0.0012, a.px);
    let base = mix([0.235, 0.220, 0.195], [0.31, 0.285, 0.24], own(a.seed, 3));
    let mut c = mul(base, 1.0 + 0.13 * cloud);
    // grains of sand sit in the cement: clear, brown and black
    let g = mix(
        [0.40, 0.33, 0.24],
        [0.10, 0.085, 0.07],
        ss(0.72, 0.80, sand[1]),
    );
    c = mix(
        c,
        g,
        0.30 * ss(0.05, 0.35, sand[0]) * ss(0.35, 0.60, sand[2]) * k,
    );
    let rough = if a.face == Face::Broken {
        0.0016 * cloud
    } else {
        0.000_3 * cloud
    };
    Raw {
        c,
        r: 0.95,
        h: 0.000_14 * (sand[0] - 0.3) * k + rough,
    }
}

fn concrete(a: &At, p: V) -> Raw {
    let q = add(
        p,
        [
            own(a.seed, 1) * 50.0,
            own(a.seed, 2) * 50.0,
            own(a.seed, 3) * 50.0,
        ],
    );
    let cloud = fbm3(mul(q, 3.1));
    let blot = fbm3(mul(q, 19.0));
    let fine = fbm3(mul(q, 130.0)) * keep(0.005, a.px);
    let sand = grains(mul(q, 700.0));
    let k = keep(0.0014, a.px);
    let paste = mix([0.285, 0.270, 0.240], [0.33, 0.305, 0.262], own(a.seed, 4));
    let mut c = mul(
        paste,
        1.0 + 0.14 * cloud + 0.15 * blot + 0.13 * fine + 0.14 * (sand[1] - 0.5) * k,
    );
    if a.face == Face::Finished {
        // the slab was pulled with a stiff broom while it set: grooves in bundles, a bit wavy
        let mut h = 0.000_04 * (sand[0] - 0.3) * k + 0.000_25 * cloud;
        if a.n[2] > 0.7 {
            let x = q[0] + 0.004 * noise([q[1] * 3.0, 1.5, 0.5]);
            let g = noise([x * 330.0, q[1] * 2.6, 2.5]) + 0.7 * noise([x * 720.0, q[1] * 5.0, 6.5]);
            let press = 0.55 + 0.45 * ss(-0.4, 0.4, noise([x * 9.0, q[1] * 1.3, 8.5]));
            let kg = keep(0.003, a.px);
            h += 0.000_34 * g * press * kg;
            c = mul(c, 1.0 + 0.11 * g * press * kg);
        }
        // air holes
        let air = noise(mul(q, 260.0));
        let pit = ss(0.60, 0.70, air) * ss(0.0, 0.3, noise(mul(q, 13.0))) * keep(0.004, a.px);
        c = mul(c, 1.0 - 0.45 * pit);
        return Raw {
            c,
            r: 0.88,
            h: h - 0.000_7 * pit,
        };
    }
    // inside: stones up to 2 cm held in the paste, cut through by a saw, pulled out by a break
    let bend = [
        noise(mul(q, 120.0)),
        noise(add(mul(q, 120.0), [31.0, 0.0, 0.0])),
        noise(add(mul(q, 120.0), [0.0, 57.0, 0.0])),
    ];
    let st = grains(add(mul(q, 82.0), mul(bend, 0.30)));
    let least = lerp(0.12, 0.62, st[3] * st[3]);
    let stone = ss(least, least + 0.07, st[0]) * ss(0.30, 0.32, st[1]);
    let sc = mix([0.17, 0.165, 0.155], [0.36, 0.30, 0.23], st[2]);
    let sc = mul(sc, 0.9 + 0.35 * (st[3] - 0.5) + 0.12 * blot);
    c = mix(c, sc, stone);
    if a.face == Face::Sawn {
        return Raw {
            c,
            r: lerp(0.8, 0.5, stone),
            h: -0.000_05 * (1.0 - stone),
        };
    }
    let out = if st[2] > 0.5 { 1.0 } else { -1.0 };
    Raw {
        c: mul(c, 1.08),
        r: 0.95,
        h: 0.0022 * blot + 0.0032 * out * stone * ss(least, least + 0.4, st[0]),
    }
}

fn shingle(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    let deep = a.half[2] - p[2];
    if (a.n[2] < 0.5 || a.face != Face::Finished) && deep > 0.0011 || a.n[2] < -0.5 {
        // asphalt round a glass mat
        let g = ss(
            0.35,
            0.5,
            noise([p[0] * 90.0 + o, p[1] * 1700.0, p[2] * 1700.0]),
        );
        let b = fbm3(mul(add(p, [o, 0.0, 0.0]), 160.0));
        let c = mix(
            mul([0.016, 0.015, 0.014], 1.0 + 0.3 * b),
            [0.12, 0.115, 0.105],
            0.35 * g,
        );
        return Raw {
            c,
            r: 0.62,
            h: 0.000_4 * b,
        };
    }
    // Crushed rock with a fired colour coat, about 1.5 mm, pressed into the hot asphalt. Makers mix
    // several colours and drop them in blends, so a course fades from one to the next.
    let q = [p[0] * 690.0 + o, p[1] * 690.0, 0.5];
    let g = grains(q);
    let k = keep(0.0014, a.px);
    let blend = ss(
        -0.45,
        0.45,
        noise([p[0] * 7.0 + o, p[1] * 5.0, 3.5]) + 1.3 * (own(a.seed, 2) - 0.5),
    );
    let warm = [tint[0] * 1.75, tint[1] * 1.45, tint[2] * 1.12];
    let pale = add(mul(tint, 2.1), [0.03, 0.03, 0.03]);
    let dark = mul(tint, 0.34);
    let (w1, w2) = (lerp(0.16, 0.44, blend), lerp(0.10, 0.22, 1.0 - blend));
    let mut c = tint;
    let edge = |t: f32| ss(t - 0.01, t + 0.01, g[1]);
    c = mix(c, warm, edge(1.0 - w1));
    c = mix(c, pale, edge(1.0 - w2 * 0.6));
    c = mix(dark, c, edge(0.30));
    c = mul(c, 0.75 + 0.5 * g[2]);
    // mean of the same mixture, for when a grain is smaller than a pixel
    let mean = mix(mix(mix(tint, warm, w1), pale, w2 * 0.6), dark, 0.30);
    c = mix(mean, c, k);
    // each grain is a chip with its own tilt; asphalt shows black between
    let gap = ss(0.10, 0.0, g[0]);
    c = mul(c, 1.0 - lerp(0.10, 0.72 * gap, k));
    let f: V = std::array::from_fn(|i| q[i] - q[i].floor() - 0.5);
    let h = k
        * (0.000_55 * ss(0.0, 0.45, g[0]) + 0.000_22 * ((g[2] - 0.5) * f[0] + (g[3] - 0.5) * f[1]));
    // tar runs through and scuffs
    let worn = ss(0.42, 0.7, noise([p[0] * 40.0, p[1] * 40.0 + o, 9.5]));
    c = mix(c, [0.030, 0.028, 0.026], 0.35 * worn);
    Raw { c, r: 0.93, h }
}

fn tile(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    let skin = a.half[2] - p[2];
    if (a.n[2] > 0.5 || skin < 0.0007) && a.face == Face::Finished {
        // glaze pools a little, thins at the rounded edge and shows the biscuit there
        let w = fbm3([p[0] * 28.0 + o, p[1] * 28.0, 1.5]);
        let rim = (a.half[0] - p[0].abs()).min(a.half[1] - p[1].abs());
        let thin = ss(0.0018, 0.0, rim);
        let c = mul(
            tint,
            (1.0 + 0.018 * w) * lerp(1.0, 0.90, thin) * (1.0 + 0.05 * (own(a.seed, 2) - 0.5)),
        );
        let pin = ss(0.80, 0.86, noise([p[0] * 900.0, p[1] * 900.0 + o, 6.5]));
        return Raw {
            c: mul(c, 1.0 - 0.25 * pin),
            r: 0.09 + 0.02 * w.abs(),
            h: 0.000_035 * w - 0.000_9 * thin * thin,
        };
    }
    // the biscuit: fine fired clay, and the glaze as a line of glass along its top
    let g = grains(mul(add(p, [o, 0.0, 0.0]), 1500.0));
    let b = fbm3(mul(add(p, [o, 0.0, 0.0]), 150.0));
    let mut c = mul(
        [0.55, 0.40, 0.29],
        1.0 + 0.10 * b + 0.14 * (g[1] - 0.5) * keep(0.0007, a.px),
    );
    let glass = ss(0.000_75, 0.000_60, skin);
    c = mix(c, tint, glass);
    let h = if a.face == Face::Broken {
        0.000_9 * b
    } else {
        0.0
    };
    Raw {
        c,
        r: lerp(0.93, 0.15, glass),
        h: h * (1.0 - glass),
    }
}

fn batt(a: &At, p: V, tint: V) -> Raw {
    let o = own(a.seed, 1) * 50.0;
    if a.n[2] > 0.7 && a.face == Face::Finished {
        // brown kraft paper with a stripe of tar behind it
        let f = noise([p[0] * 1300.0 + o, p[1] * 260.0, 1.5])
            + noise([p[0] * 420.0, p[1] * 900.0 + o, 4.5]);
        let fold = fbm3([p[0] * 14.0 + o, p[1] * 14.0, 2.5]);
        return Raw {
            c: mul([0.33, 0.205, 0.105], 1.0 + 0.09 * f + 0.10 * fold),
            r: 0.80,
            h: 0.0012 * fold + 0.000_02 * f,
        };
    }
    // wool: curls of glass laid down in loose sheets, clumped, darker where the light sinks in
    let q = add(p, [o, 0.0, 0.0]);
    let curl = [
        noise(mul(q, 70.0)),
        noise(add(mul(q, 70.0), [31.0, 0.0, 0.0])),
        noise(add(mul(q, 70.0), [0.0, 57.0, 0.0])),
    ];
    let w = add(q, mul(curl, 0.006));
    let clump = fbm3([w[0] * 36.0, w[1] * 36.0, w[2] * 90.0]);
    // threads: thin ridges of folded noise, two sizes
    let t1 = 1.0
        - (noise([w[0] * 420.0, w[1] * 420.0, w[2] * 700.0]) * 4.0)
            .abs()
            .min(1.0);
    let t2 = 1.0
        - (noise([w[0] * 1100.0, w[1] * 1100.0, w[2] * 1500.0]) * 4.0)
            .abs()
            .min(1.0);
    let thread = 0.6 * t1 * keep(0.0016, a.px) + 0.5 * t2 * keep(0.0007, a.px);
    let lit = (0.74 + 0.34 * clump + 0.30 * thread).clamp(0.25, 1.25);
    // thin wool lets light through, so its shade is a deeper pink, not a grey
    let c = [
        tint[0] * lit.powf(0.55),
        tint[1] * lit.powf(1.35),
        tint[2] * lit.powf(1.2),
    ];
    Raw {
        c: mix(c, [0.86, 0.72, 0.72], 0.28 * thread),
        r: 1.0,
        h: 0.0035 * clump + 0.000_6 * thread,
    }
}

/// How near the point is to the nearest edge of the face it is on.
fn edge_near(a: &At, p: V) -> f32 {
    let mut e = 9.0f32;
    for i in 0..3 {
        if a.n[i].abs() < 0.7 {
            e = e.min(a.half[i] - p[i].abs());
        }
    }
    e
}

/// Fire and water, after everything else.
fn weather(m: Matter, a: &At, p: V, mut w: Raw) -> Raw {
    if a.burn > 0.0 {
        // it takes hold in patches
        let at = add(p, [own(a.seed, 51) * 30.0, 0.0, 0.0]);
        let b =
            (a.burn * 1.25 + 0.28 * fbm3(mul(at, 11.0)) * (a.burn * 6.0).min(1.0)).clamp(0.0, 1.0);
        let wood = matches!(
            m,
            Matter::Pine
                | Matter::Oak
                | Matter::Maple
                | Matter::PaintedWood
                | Matter::Osb
                | Matter::Floorboard
        );
        let paper = m == Matter::Drywall || m == Matter::Batt;
        let mineral = matches!(
            m,
            Matter::Brick
                | Matter::Mortar
                | Matter::Concrete
                | Matter::Tile
                | Matter::Granite
                | Matter::Quartz
                | Matter::Porcelain
                | Matter::Stone
        );
        let cloth = matches!(
            m,
            Matter::Carpet | Matter::Linen | Matter::Leather | Matter::Felt | Matter::Housewrap
        );
        if wood {
            // paint blisters and goes first, wood browns, then chars and splits into small blocks
            w.c = mix(w.c, mul(w.c, 0.55), ss(0.05, 0.3, b));
            w.c = mix(w.c, [0.075, 0.034, 0.016], ss(0.15, 0.45, b) * 0.85);
            let q = [at[0] * 62.0, at[1] * 120.0, at[2] * 120.0];
            let g = grains(add(
                q,
                mul(
                    [
                        noise(mul(q, 0.9)),
                        noise(add(mul(q, 0.9), [9.0, 0.0, 0.0])),
                        0.0,
                    ],
                    0.3,
                ),
            ));
            let split = ss(0.13, 0.0, g[0]);
            let char = ss(0.45, 0.75, b);
            let coal = mix(
                mul([0.017, 0.016, 0.017], 0.8 + 0.6 * g[1]),
                [0.004; 3],
                split,
            );
            w.c = mix(w.c, coal, char);
            // ash where it burned longest
            w.c = mix(
                w.c,
                [0.30, 0.29, 0.28],
                ss(0.94, 1.0, b) * ss(0.2, 0.7, noise(mul(at, 70.0))) * 0.35,
            );
            w.h += char * (0.0016 * ss(0.0, 0.35, g[0]) - 0.0010);
            w.r = lerp(w.r, 0.55, char * (1.0 - split));
        } else if mineral {
            // soot
            w.c = mix(w.c, [0.018, 0.017, 0.016], ss(0.1, 0.8, b) * 0.88);
            w.r = lerp(w.r, 0.95, ss(0.1, 0.5, b));
        } else if paper {
            let gone = ss(0.42, 0.55, b);
            w.c = mix(w.c, [0.090, 0.045, 0.020], ss(0.08, 0.38, b));
            w.c = mix(w.c, [0.012, 0.011, 0.011], ss(0.30, 0.44, b));
            // under the burned paper the gypsum is left, grey and crazed; wool melts to dark beads
            let craze = if m == Matter::Drywall {
                ss(
                    0.030,
                    0.0,
                    grains(add(mul(at, 32.0), [0.4 * noise(mul(at, 60.0)), 0.0, 0.0]))[0],
                )
            } else {
                0.0
            };
            let soot = 0.8 + 0.3 * noise(mul(at, 9.0));
            let under = if m == Matter::Drywall {
                mul([0.40, 0.385, 0.37], (1.0 - 0.45 * craze) * soot)
            } else {
                mul([0.045, 0.035, 0.034], soot)
            };
            w.c = mix(w.c, under, gone);
            w.h -= gone * (0.000_35 + 0.000_3 * craze);
            w.r = lerp(w.r, 0.95, gone);
        } else if m.is_metal() {
            // straw, then blue, then dull oxide under soot
            w.c = mix(w.c, tone(w.c, [0.95, 0.68, 0.32]), ss(0.10, 0.28, b) * 0.6);
            w.c = mix(w.c, tone(w.c, [0.34, 0.44, 0.78]), ss(0.28, 0.46, b) * 0.7);
            w.c = mix(w.c, [0.040, 0.036, 0.034], ss(0.45, 0.80, b));
            w.r = lerp(w.r, 0.85, ss(0.35, 0.80, b));
        } else if cloth {
            // browns, blackens, shrinks into a crust
            let crust = ss(0.40, 0.70, b);
            let lump = fbm3(mul(at, 85.0));
            w.c = mix(w.c, mul(w.c, 0.5), ss(0.04, 0.22, b));
            let brown = std::array::from_fn(|k| w.c[k].min([0.055, 0.028, 0.014][k]));
            w.c = mix(w.c, brown, ss(0.14, 0.40, b) * 0.85);
            w.c = mix(w.c, mul([0.013, 0.012, 0.012], 1.0 + 0.5 * lump), crust);
            w.h += crust * 0.0010 * lump;
            w.r = lerp(w.r, 0.70, crust);
        } else {
            // asphalt runs, siding paint goes and the board turns grey
            let last = if m == Matter::Shingle {
                [0.012, 0.011, 0.011]
            } else {
                [0.13, 0.125, 0.12]
            };
            w.c = mix(w.c, [0.045, 0.030, 0.022], ss(0.1, 0.45, b));
            w.c = mix(w.c, last, ss(0.45, 0.8, b));
            w.r = lerp(
                w.r,
                if m == Matter::Shingle { 0.45 } else { 0.95 },
                ss(0.4, 0.8, b),
            );
        }
    }
    if a.wet > 0.0 {
        // water in the pores darkens and deepens the colour; glaze and paint hardly take any
        let drinks = match m {
            _ if m.is_metal() => 0.0,
            Matter::Tile | Matter::Porcelain | Matter::Housewrap => 0.0,
            Matter::Granite | Matter::Quartz if a.face == Face::Finished => 0.15,
            Matter::Felt => 0.3,
            Matter::PaintedWood | Matter::FibreCement | Matter::Oak | Matter::Maple
                if a.face == Face::Finished =>
            {
                0.15
            }
            Matter::Shingle => 0.5,
            Matter::Drywall | Matter::Mortar | Matter::Concrete | Matter::Brick | Matter::Stone => {
                1.0
            }
            _ => 0.8,
        };
        let k = drinks * a.wet.min(1.0);
        w.c = w.c.map(|v| lerp(v, v.powf(1.25) * 0.72, k));
        w.r = lerp(w.r, w.r.min(0.25), ss(0.6, 1.0, a.wet) * 0.8);
    }
    w
}

/// Wood grain pressed into siding by the roller, from the oak above it was copied from.
fn pressed(a: &At, p: V) -> f32 {
    let b = At {
        seed: a.seed % 7 + 3,
        half: [1.8, 0.1, 0.004],
        ..*a
    };
    let q = [p[0] * 0.9, p[1] * 0.45, 0.0];
    let w = wood(
        &Wood {
            ring: 0.0075,
            band: 0.8,
            fall: 0.35,
            pores: 0.0,
            rays: 0.0,
            knots: 0.5,
            ..OAK
        },
        &b,
        q,
    );
    let line = noise([p[0] * 11.0, p[1] * 420.0, 4.5]);
    (w.h / 0.000_02 - 0.4) * 0.000_22 + 0.000_07 * line * keep(0.0024, a.px)
}

fn raw(m: Matter, a: &At, p: V) -> Raw {
    weather(m, a, p, plain(m, a, p))
}

fn plain(m: Matter, a: &At, p: V) -> Raw {
    let tint = a.tint.unwrap_or(m.tint());
    let bare = a.face != Face::Finished;
    match m {
        Matter::Pine => worked(a, p, wood(&PINE, a, p)),
        Matter::Oak if bare => worked(a, p, wood(&OAK, a, p)),
        Matter::Oak => scuffed(a, p, varnish(wood(&OAK, a, p), 0.34, 0.55)),
        Matter::Maple if bare => worked(a, p, wood(&MAPLE, a, p)),
        Matter::Maple => scuffed(a, p, varnish(wood(&MAPLE, a, p), 0.30, 0.8)),
        Matter::PaintedWood if bare => worked(a, p, wood(&PINE, a, p)),
        Matter::PaintedWood => brushed(a, p, tint),
        Matter::FibreCement if bare || a.n[2] < 0.5 => {
            // grey cement with cellulose fibre in thin sheets
            let l = noise([p[0] * 50.0, p[1] * 50.0, p[2] * 2600.0]);
            let f = fbm3(mul(p, 230.0));
            Raw {
                c: mul([0.30, 0.29, 0.265], 1.0 + 0.10 * l + 0.10 * f),
                r: 0.94,
                h: if a.face == Face::Broken {
                    0.0008 * f + 0.000_4 * l
                } else {
                    0.0
                },
            }
        }
        Matter::FibreCement => {
            let g = pressed(a, p);
            let mut w = paint(a, p, tint, g, true);
            // dust lies in the grain, and rain draws it down
            let run = fbm3([p[0] * 22.0, p[1] * 3.0, own(a.seed, 41) * 30.0]);
            w.c = mix(
                w.c,
                [0.20, 0.185, 0.155],
                (0.07 * ss(0.000_06, -0.000_06, g) + 0.05 * ss(0.0, 0.8, run)).min(0.2),
            );
            w.r = 0.58;
            w
        }
        Matter::Osb => osb(a, p),
        Matter::Drywall => drywall(a, p, tint),
        Matter::Brick => brick(a, p, tint),
        Matter::Mortar => mortar(a, p),
        Matter::Concrete => concrete(a, p),
        Matter::Shingle => shingle(a, p, tint),
        Matter::Tile => tile(a, p, tint),
        Matter::Batt => batt(a, p, tint),
        Matter::Carpet => carpet(a, p, tint),
        Matter::Linen => linen(a, p, tint),
        Matter::Leather => leather(a, p, tint),
        Matter::Granite => granite(a, p, tint),
        Matter::Quartz => quartz(a, p, tint),
        Matter::Porcelain => porcelain(a, p, tint),
        Matter::BrushedSteel | Matter::Chrome | Matter::Aluminium | Matter::MillSteel => {
            metal(m, a, p)
        }
        Matter::Felt => felt(a, p),
        Matter::Housewrap => housewrap(a, p, tint),
        Matter::Stone => stone(a, p, tint),
        Matter::Floorboard => floorboard(a, p, tint),
    }
}

/// How much of the surface at a point is bare metal.
fn metalness(m: Matter, a: &At) -> f32 {
    if !m.is_metal() {
        return 0.0;
    }
    let rusty = if m == Matter::MillSteel && a.face == Face::Finished {
        rust(a, a.p)
    } else {
        0.0
    };
    (1.0 - rusty) * (1.0 - ss(0.35, 0.65, a.burn))
}

/// What the piece looks like at a point.
pub fn look(m: Matter, a: &At) -> Look {
    let w = raw(m, a, a.p);
    // the slope of the relief, from two more looks a step along the face
    let e = a.px.max(0.000_12);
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
    let hu = (raw(m, a, add(a.p, mul(u, e))).h - w.h) / e;
    let hv = (raw(m, a, add(a.p, mul(v, e))).h - w.h) / e;
    let n = unit3(add(a.n, add(mul(u, -hu), mul(v, -hv))));
    Look {
        albedo: w.c.map(|v| v.clamp(0.003, 0.92)),
        normal: n,
        rough: w.r.clamp(0.04, 1.0),
        height: w.h,
        metal: metalness(m, a),
    }
}

pub(crate) fn unit3(a: V) -> V {
    mul(a, 1.0 / dot(a, a).sqrt().max(1e-9))
}
