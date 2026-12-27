//! A warpgate's lightning, sparks and dust under Vulkan
//! ([the plan](../../../docs/rt-plans/warpgate-effect.md),
//! [`crate::scene_warpgate`]): while it wakes, jagged bolts its emitters
//! throw inward, hair-thin and white-hot in a faint bloom, forking, a new
//! shape seventeen times a second, lengthening until they meet in the
//! middle; open, arcs that writhe along the ring without a pause, and leap
//! to ground that stands in the opening, and, now and then, a bolt to the
//! ground outside with a glow where it lands; closing,
//! bolts following the surface in; and the sparks, the dust drawn
//! in and the puffs of the breach's ring of dust. They are drawn over the
//! world and the gate's surface, added and depth-tested, after any
//! upscaler. Retail's own arcs and flares are left out of the picture under
//! Vulkan; the gate's program still runs every instruction, its random
//! numbers included.

use crate::d3d_viewport::D3dTlVertex;
use crate::scene_feed::SceneCamera;
use crate::scene_warpgate::{gate_name, unit, Kind, Particle, SceneGate, Stage, COLD, SHAPES};

/// Segments along an arc, a power of two: its shape halves its steps.
const SEGMENTS: usize = 32;
/// Each finer step of an arc's shape strays this share of the last, so
/// the fine kinks of lightning stay.
const FINER: f32 = 0.7;
/// Nothing nearer the eye than this many near planes is drawn.
const NEAREST: f32 = 1.5;
/// How far a fork strays, a share of its length.
const FORK_JAG: f32 = 0.17;
/// The thinnest streak or ray, in native pixels.
const THINNEST: f32 = 0.6;
/// A bolt's white-hot middle; its bloom is [`COLD`].
const HOT: [f32; 3] = [1.0, 1.0, 1.0];
/// A bolt's forks: how many, and the shares of its length each runs.
const FORKS: u64 = 2;
const FORK_RUNS: [f32; 2] = [0.16, 0.34];
/// How many shapes a second the arcs along the ring flow through.
const WRITHES: f64 = 6.0;
/// The dust's colour.
const DUST: [f32; 3] = [0.92, 0.8, 0.51];

type Point = [f32; 3];

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scaled(a: Point, by: f32) -> Point {
    a.map(|v| v * by)
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

use crate::scene_warpgate::hash;

/// A value in -1..1 for `seed`.
fn signed(seed: u64) -> f32 {
    (hash(seed) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// Two offsets across a line at each of its points, in its lengths.
type Kinks = [[f32; 2]; SEGMENTS + 1];

/// A line's kinks by midpoint displacement: the first step `amplitude` at
/// most and each after it [`FINER`] of the last, none at either end.
fn offsets(amplitude: f32, seed: u64) -> Kinks {
    let mut offsets = [[0.0_f32; 2]; SEGMENTS + 1];
    let mut step = SEGMENTS;
    let mut amplitude = amplitude;
    while step > 1 {
        let half = step / 2;
        for start in (0..SEGMENTS).step_by(step) {
            let middle = start + half;
            for axis in 0..2 {
                offsets[middle][axis] = 0.5 * (offsets[start][axis] + offsets[start + step][axis])
                    + amplitude * signed(seed ^ (((middle * 2 + axis) as u64) << 8));
            }
        }
        amplitude *= FINER;
        step = half;
    }
    offsets
}

/// An arc's kinks at `clock`, by `seed`: great ones that flow from one
/// shape into the next, and finer ones over them that jump.
fn writhing(amplitude: f32, seed: u64, clock: f64) -> Kinks {
    let beat = clock * WRITHES;
    let part = beat.fract() as f32;
    let part = part * part * (3.0 - 2.0 * part);
    let [now, next] = [0, 1].map(|on| offsets(amplitude, hash(seed ^ (beat as u64 + on))));
    let fine = offsets(
        0.4 * amplitude,
        hash(seed ^ ((clock * SHAPES) as u64) << 20),
    );
    std::array::from_fn(|at| {
        std::array::from_fn(|axis| {
            now[at][axis] + (next[at][axis] - now[at][axis]) * part + fine[at][axis]
        })
    })
}

/// Where `camera` sees eye-relative `point`: native pixels and view depth,
/// none at or behind the nearest drawn.
pub(crate) fn project(camera: &SceneCamera, point: Point) -> Option<[f32; 3]> {
    let [right, up, forward] = camera.basis;
    let depth = dot(point, forward);
    if depth < camera.near.max(1.0) * NEAREST {
        return None;
    }
    Some([
        camera.centre[0] + camera.focal[0] * dot(point, right) / depth,
        camera.centre[1] - camera.focal[1] * dot(point, up) / depth,
        depth,
    ])
}

/// A raster corner at native `x`, `y` and view depth `depth`, in `colour`
/// (0 to 1, added to what lies behind).
pub(crate) fn corner(
    camera: &SceneCamera,
    [x, y]: [f32; 2],
    depth: f32,
    colour: [f32; 3],
) -> D3dTlVertex {
    let [r, g, b] = colour.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
    D3dTlVertex {
        x,
        y,
        depth: 1.0 - camera.near.max(1.0) / depth,
        rhw: 1.0 / depth,
        diffuse: [r, g, b, 255],
        specular: 0xff00_0000,
        uv: [0.0, 0.0],
    }
}

/// A bolt's look: its core's and halo's half-widths (world units) and
/// colours, and whether it fades out towards its far end (a fork).
struct Strand {
    core: f32,
    halo: f32,
    core_colour: [f32; 3],
    halo_colour: [f32; 3],
    fades: bool,
}

/// How many points of a strand there are to each of its halo's: along the
/// finest kinks a wide halo would fold over itself.
const STEADY: usize = 2;
/// The shares of a strand's length its halo narrows over at each end.
const TAPER: f32 = 0.15;
/// The least half-width of a core, in native pixels: under a pixel it breaks
/// up into dots.
const HAIR: f32 = 1.0;

/// The fans of a line through `points` (native pixels and view depths, none
/// out of sight), of each one's half-width in native pixels and colour as
/// `look` has it: the colour along its middle, nothing at its edges. The
/// edges of two stretches meet, but where it doubles back.
fn ribbon(
    camera: &SceneCamera,
    points: &[Option<[f32; 3]>],
    look: impl Fn(usize, f32) -> (f32, [f32; 3]),
    fans: &mut Vec<Vec<D3dTlVertex>>,
) {
    let normals: Vec<Option<[f32; 2]>> = points
        .windows(2)
        .map(|pair| {
            let (from, to) = (pair[0]?, pair[1]?);
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            let length = dx.hypot(dy);
            (length > 1.0e-3).then(|| [-dy / length, dx / length])
        })
        .collect();
    for (index, normal) in normals.iter().enumerate() {
        let (Some(normal), Some(from), Some(to)) = (*normal, points[index], points[index + 1])
        else {
            continue;
        };
        let end = |at: usize, [x, y, depth]: [f32; 3], beside: Option<usize>| {
            let (half, colour) = look(at, depth);
            let beside = beside.and_then(|beside| *normals.get(beside)?);
            let out = beside
                .map(|other| (other, normal[0] * other[0] + normal[1] * other[1]))
                .filter(|&(_, same)| same > 0.0)
                .map_or(normal, |(other, same)| {
                    [0, 1].map(|axis| (normal[axis] + other[axis]) / (1.0 + same))
                });
            [(-half, [0.0; 3]), (0.0, colour), (half, [0.0; 3])].map(|(by, colour)| {
                corner(camera, [x + out[0] * by, y + out[1] * by], depth, colour)
            })
        };
        let from = end(index, from, index.checked_sub(1));
        let to = end(index + 1, to, Some(index + 1));
        for lane in 0..2 {
            fans.push(vec![from[lane], from[lane + 1], to[lane + 1], to[lane]]);
        }
    }
}

/// The fans of a strand along `points`: its halo, and its core over it.
fn strand(
    camera: &SceneCamera,
    points: &[Point; SEGMENTS + 1],
    look: &Strand,
    fans: &mut Vec<Vec<D3dTlVertex>>,
) {
    let seen = points.map(|point| project(camera, point));
    let (Some(first), Some(last)) = (seen.iter().flatten().next(), seen.iter().flatten().last())
    else {
        return;
    };
    let faded = |colour: [f32; 3], along: f32| {
        colour.map(|channel| channel * if look.fades { 1.0 - along } else { 1.0 })
    };
    // A strand seen end on is shorter than its halo is wide: it has none.
    let run = (last[0] - first[0]).hypot(last[1] - first[1]);
    let wide = look.halo * camera.focal[0] / (0.5 * (first[2] + last[2]));
    let halo_colour = look
        .halo_colour
        .map(|channel| channel * (run / wide - 1.0).clamp(0.0, 1.0));
    let steady: Vec<Option<[f32; 3]>> = (0..=SEGMENTS)
        .step_by(STEADY)
        .map(|at| {
            let near = &seen[at.saturating_sub(STEADY / 2)..=(at + STEADY / 2).min(SEGMENTS)];
            let near: Vec<[f32; 3]> = near.iter().copied().collect::<Option<_>>()?;
            Some(std::array::from_fn(|axis| {
                near.iter().map(|at| at[axis]).sum::<f32>() / near.len() as f32
            }))
        })
        .collect();
    let halo = |at: usize, depth: f32| {
        let along = (at * STEADY) as f32 / SEGMENTS as f32;
        let taper = (along / TAPER).min((1.0 - along) / TAPER).clamp(0.2, 1.0);
        let half = (look.halo * taper * camera.focal[0] / depth).max(3.0 * HAIR);
        (half, faded(halo_colour, along))
    };
    ribbon(camera, &steady, halo, fans);
    let core = |at: usize, depth: f32| {
        let half = (look.core * camera.focal[0] / depth).max(HAIR);
        (half, faded(look.core_colour, at as f32 / SEGMENTS as f32))
    };
    ribbon(camera, &seen, core, fans);
}

/// A star at native `[x, y]` and view depth `depth`, `radius` native pixels
/// across, in `colour` at `brightness`, its rays turned by `turn`: a disc in
/// the colour itself (a flare's at the hub keeps retail's cycle through the
/// spokes' white), a small hot middle, and four fine rays.
#[allow(clippy::too_many_arguments)]
pub(crate) fn star(
    camera: &SceneCamera,
    [x, y]: [f32; 2],
    depth: f32,
    radius: f32,
    colour: [f32; 3],
    brightness: f32,
    turn: f32,
    fans: &mut Vec<Vec<D3dTlVertex>>,
) {
    let disc = |reach: f32, colour: [f32; 3], fans: &mut Vec<Vec<D3dTlVertex>>| {
        let mut fan = vec![corner(camera, [x, y], depth, colour)];
        for step in 0..=8 {
            let angle = step as f32 * std::f32::consts::TAU / 8.0;
            fan.push(corner(
                camera,
                [x + reach * angle.cos(), y + reach * angle.sin()],
                depth,
                [0.0; 3],
            ));
        }
        fans.push(fan);
    };
    disc(
        radius * 0.5,
        colour.map(|channel| channel * 0.9 * brightness),
        fans,
    );
    disc(
        radius * 0.12,
        colour.map(|channel| (0.5 + 0.5 * channel) * brightness),
        fans,
    );
    let middle = corner(
        camera,
        [x, y],
        depth,
        colour.map(|channel| channel * 0.7 * brightness),
    );
    let half = colour.map(|channel| channel * 0.5 * brightness);
    for ray in 0..4 {
        let angle = turn + ray as f32 * std::f32::consts::FRAC_PI_2;
        let (along, side) = ([angle.cos(), angle.sin()], [-angle.sin(), angle.cos()]);
        let reach = radius * if ray % 2 == 0 { 1.0 } else { 0.7 };
        let base = radius * 0.12;
        let width = (radius * 0.03).max(THINNEST);
        let at = |out: f32, wide: f32| {
            [
                x + along[0] * out + side[0] * wide,
                y + along[1] * out + side[1] * wide,
            ]
        };
        fans.push(vec![
            middle,
            corner(camera, at(base, width), depth, half),
            corner(camera, at(reach, 0.0), depth, [0.0; 3]),
            corner(camera, at(base, -width), depth, half),
        ]);
    }
}

/// A jagged bolt from `from` to `to` (eye-relative), its kinks `jag` of
/// its length at most and shaped by `seed`, `width` sketch pixels wide
/// (`pixel` world units each) at `brightness`.
#[allow(clippy::too_many_arguments)]
fn bolt(
    camera: &SceneCamera,
    from: Point,
    to: Point,
    seed: u64,
    jag: f32,
    width: f32,
    pixel: f32,
    brightness: f32,
    fans: &mut Vec<Vec<D3dTlVertex>>,
) {
    let kinks = offsets(0.4 * jag, seed);
    lightning(
        camera,
        straight(from, to),
        &kinks,
        seed,
        width,
        pixel,
        brightness,
        fans,
    );
}

/// Lightning along `path` ([`jagged`]) with its `kinks`, its forks shaped by
/// `seed`, `width` sketch pixels wide (`pixel` world units each) at
/// `brightness`.
#[allow(clippy::too_many_arguments)]
fn lightning(
    camera: &SceneCamera,
    path: [Point; 3],
    kinks: &Kinks,
    seed: u64,
    width: f32,
    pixel: f32,
    brightness: f32,
    fans: &mut Vec<Vec<D3dTlVertex>>,
) {
    let Some((points, length)) = jagged(path, kinks) else {
        return;
    };
    // Hair-thin and white-hot, in a soft faint bloom.
    let look = |thin: f32, fades: bool| Strand {
        core: 0.25 * width * pixel * thin,
        halo: 2.4 * width * pixel * thin,
        core_colour: HOT.map(|channel| channel * brightness),
        halo_colour: COLD.map(|channel| channel * 0.2 * brightness),
        fades,
    };
    strand(camera, &points, &look(1.0, false), fans);
    // Its forks: each leaves it somewhere along it, leaning off its way,
    // and fades out.
    for fork in 0..FORKS {
        let seed = hash(seed ^ (fork + 1) << 20);
        let at = 5 + (unit(seed) * (SEGMENTS - 12) as f32) as usize;
        let way = add(points[at + 2], scaled(points[at - 2], -1.0));
        let way = scaled(way, 1.0 / dot(way, way).sqrt().max(1.0e-6));
        let lean: Point = std::array::from_fn(|axis| signed(seed ^ (axis as u64 + 7) << 4));
        let aside = cross(way, lean);
        let aside = scaled(aside, 1.0 / dot(aside, aside).sqrt().max(1.0e-6));
        let run = length * (FORK_RUNS[0] + (FORK_RUNS[1] - FORK_RUNS[0]) * unit(seed ^ 0x33));
        let end = add(
            points[at],
            scaled(add(scaled(way, 0.75), scaled(aside, 0.66)), run),
        );
        let kinks = offsets(FORK_JAG, seed ^ 0x77);
        if let Some((points, _)) = jagged(straight(points[at], end), &kinks) {
            strand(camera, &points, &look(0.7, true), fans);
        }
    }
}

/// The straight way from `from` to `to`, as [`jagged`] takes one.
fn straight(from: Point, to: Point) -> [Point; 3] {
    [from, scaled(add(from, to), 0.5), to]
}

/// The points of a line from the first of `path` to its last, bent toward its
/// middle one, with its `kinks`; and how far apart its ends are. None for no
/// line.
fn jagged([from, bow, to]: [Point; 3], kinks: &Kinks) -> Option<([Point; SEGMENTS + 1], f32)> {
    let along = add(to, scaled(from, -1.0));
    let length = dot(along, along).sqrt();
    if length < 1.0 {
        return None;
    }
    let way = scaled(along, 1.0 / length);
    let lean = if way[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let side = cross(way, lean);
    let side = scaled(side, 1.0 / dot(side, side).sqrt().max(1.0e-6));
    let other = cross(way, side);
    // Off the straight way by twice what its middle one is, at its middle.
    let bend = add(bow, scaled(add(from, to), -0.5));
    let points = std::array::from_fn(|index| {
        let share = index as f32 / SEGMENTS as f32;
        let [a, b] = kinks[index].map(|kink| kink * length);
        add(
            add(
                from,
                add(
                    scaled(along, share),
                    scaled(bend, 2.0 * share * (1.0 - share)),
                ),
            ),
            add(scaled(side, a), scaled(other, b)),
        )
    });
    Some((points, length))
}

/// A soft disc at eye-relative `at`, `radius` world units across its
/// half, facing the eye, `colour` at its middle and nothing at its edge.
fn glow(
    camera: &SceneCamera,
    at: Point,
    radius: f32,
    colour: [f32; 3],
    fans: &mut Vec<Vec<D3dTlVertex>>,
) {
    let Some([x, y, depth]) = project(camera, at) else {
        return;
    };
    let reach = radius * camera.focal[0] / depth;
    if reach < 0.5 {
        return;
    }
    // Its nearest side's depth: at its middle's, the ground before one that
    // lies on it cut it off along a straight line.
    let depth = (depth - radius).max(camera.near.max(1.0) * NEAREST);
    let mut fan = vec![corner(camera, [x, y], depth, colour)];
    for step in 0..=12 {
        let angle = step as f32 * std::f32::consts::TAU / 12.0;
        fan.push(corner(
            camera,
            [x + reach * angle.cos(), y + reach * angle.sin()],
            depth,
            [0.0; 3],
        ));
    }
    fans.push(fan);
}

/// The fans of `gate`'s lightning under `camera`: the waking bolts, the
/// open ring's arcs, the bolt to the ground, and the closing bolts;
/// `brightness` the tuning's.
pub fn bolts(camera: &SceneCamera, gate: &SceneGate, brightness: f32) -> Vec<Vec<D3dTlVertex>> {
    let mut fans = Vec::new();
    let radius = gate.radius();
    let pixel = radius / 84.0;
    let turn = (gate.clock * SHAPES) as u64;
    let name = gate_name(gate.key);
    let roll = |salt: u64| unit(name ^ turn.wrapping_mul(0x1_0001) ^ (salt << 40));
    let seed = |salt: u64| hash(name ^ turn ^ (salt << 48));
    // The bolts die away as the film splashes out between them.
    let (wake, left) = match gate.stage {
        Stage::Waking(wake) => (wake, 1.0),
        Stage::Breach(_) => (1.0, 1.0 - gate.open / 0.25),
        _ => (0.0, 0.0),
    };
    match gate.stage {
        // The emitters' bolts, more of them and longer as the gate wakes,
        // until they meet in the middle.
        Stage::Waking(_) | Stage::Breach(_) if wake >= 0.31 && left > 0.0 => {
            let brightness = brightness * left;
            let reach = ((wake - 0.32) / 0.5).clamp(0.0, 1.0);
            let stray = (1.0 - reach) * radius;
            for (emitter, angle) in gate.emitters() {
                let salt = emitter as u64;
                if roll(salt) >= 0.25 + 0.75 * wake {
                    continue;
                }
                let from = gate.ring(angle, 1.0);
                let inward = scaled(add(gate.centre, scaled(from, -1.0)), reach);
                let astray = add(
                    scaled(gate.across, (roll(salt + 16) - 0.5) * stray / radius),
                    scaled(gate.up, (roll(salt + 32) - 0.5) * stray / radius),
                );
                let to = add(add(from, inward), astray);
                bolt(
                    camera,
                    from,
                    to,
                    seed(salt),
                    0.3,
                    1.1 + wake,
                    pixel,
                    brightness,
                    &mut fans,
                );
            }
        }
        Stage::Closing(_) => {
            // To the film's edge, as far in as it has drawn.
            let edge = 0.9 * (gate.open / 0.6).min(1.0).powf(1.2);
            for (emitter, angle) in gate.emitters() {
                let salt = emitter as u64;
                if roll(salt) >= 0.5 {
                    continue;
                }
                let (from, to) = (gate.ring(angle, 1.0), gate.ring(angle, edge));
                bolt(
                    camera,
                    from,
                    to,
                    seed(salt),
                    0.3,
                    1.4,
                    pixel,
                    brightness,
                    &mut fans,
                );
            }
        }
        _ => {}
    }
    // The arcs along the ring and into the ground: each flares as it strikes,
    // flickers and thins out as it breaks, and glows where it stands.
    for arc in gate.arcs.iter().filter(|arc| arc.lives()) {
        let brightness = brightness * arc.bright(gate.clock);
        let [from, to, bow] = [arc.ends[0], arc.ends[1], arc.bow].map(|at| add(gate.centre, at));
        let kinks = writhing(0.13, arc.seed, gate.clock);
        let shape = arc.shape(gate.clock);
        lightning(
            camera,
            [from, bow, to],
            &kinks,
            shape,
            1.1,
            pixel,
            brightness,
            &mut fans,
        );
        for (at, wide, bright) in [(from, 13.0, 0.5), (to, 9.0, 0.35)] {
            let colour = COLD.map(|channel| bright * channel * brightness);
            glow(camera, at, wide * pixel, colour, &mut fans);
        }
    }
    if let Some(strike) = gate.strike {
        // The bolt to the ground flickers, a new shape thirty times a
        // second; the hot point where it lands fades with it.
        let beat = (gate.clock * 30.0) as u64;
        let foot = add(gate.centre, strike.ground);
        if unit(name ^ beat ^ 0x51) < 0.8 {
            let from = add(gate.centre, strike.from);
            bolt(
                camera,
                from,
                foot,
                hash(name ^ beat ^ strike.seed),
                0.22,
                2.4,
                pixel,
                brightness,
                &mut fans,
            );
        }
        let colour = HOT.map(|channel| channel * strike.left * brightness);
        glow(camera, foot, 14.0 * pixel, colour, &mut fans);
    }
    fans
}

/// The fans of a gate's sparks, dust and puffs under `camera`, the gate's
/// middle at eye-relative `centre`, its light on them `light` (its dust and
/// puffs show by it); those behind the film of `gate`, where the frame shows
/// it, are hidden by it.
pub fn motes(
    camera: &SceneCamera,
    centre: Point,
    particles: &[Particle],
    light: [f32; 3],
    gate: Option<&SceneGate>,
) -> Vec<Vec<D3dTlVertex>> {
    let mut fans = Vec::new();
    for particle in particles {
        let at = add(centre, particle.at);
        if gate.is_some_and(|gate| gate.hides(at)) {
            continue;
        }
        let left = ((1.0 - particle.life / particle.span) * 1.6).clamp(0.0, 1.0);
        let speed = dot(particle.velocity, particle.velocity).sqrt();
        // A streak back along its way, or a puff.
        let (trail, colour, width) = match particle.kind {
            Kind::Spark => (
                0.026,
                [0.62 + 0.38 * left, 0.76 + 0.24 * left, 1.0].map(|channel| channel * left),
                0.8,
            ),
            Kind::Dust => {
                // It shows as it starts to move, in the gate's light.
                let shown = (speed / 175.0).min(1.0) * 0.6 * (particle.life * 3.0).min(1.0);
                let colour: [f32; 3] = std::array::from_fn(|channel| {
                    DUST[channel] * (0.2 + 0.8 * light[channel].min(1.5)) * shown
                });
                (0.035, colour, 1.3)
            }
            Kind::Puff => {
                let radius = 14.0 + particle.life * 60.0;
                let colour = std::array::from_fn(|channel| {
                    DUST[channel] * 0.1 * left * (0.3 + 0.7 * light[channel].min(2.5))
                });
                glow(camera, at, radius, colour, &mut fans);
                continue;
            }
        };
        let tail = add(at, scaled(particle.velocity, -trail));
        let (Some(head), Some(tail)) = (project(camera, at), project(camera, tail)) else {
            continue;
        };
        let (dx, dy) = (head[0] - tail[0], head[1] - tail[1]);
        let long = dx.hypot(dy);
        let half = (width * 1.5 * camera.focal[0] / head[2]).max(THINNEST);
        let (nx, ny) = if long > 1.0e-3 {
            (-dy / long * half, dx / long * half)
        } else {
            (half, 0.0)
        };
        let dark = [0.0; 3];
        // Bright along its middle, nothing at its sides and its tail.
        fans.push(vec![
            corner(camera, [head[0], head[1]], head[2], colour),
            corner(camera, [head[0] + nx, head[1] + ny], head[2], dark),
            corner(camera, [tail[0], tail[1]], tail[2], dark),
            corner(camera, [head[0] - nx, head[1] - ny], head[2], dark),
        ]);
    }
    fans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_warpgate::{GateRing, RimArc};

    fn camera() -> SceneCamera {
        SceneCamera {
            basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            focal: [960.0, 960.0],
            centre: [960.0, 540.0],
            native: [1920, 1080],
            near: 16.0,
            far: 30000.0,
            ..SceneCamera::default()
        }
    }

    fn gate(stage: Stage, clock: f64) -> SceneGate {
        SceneGate {
            centre: [0.0, 0.0, 1200.0],
            across: [200.0, 0.0, 0.0],
            up: [0.0, 200.0, 0.0],
            stage,
            open: if stage == Stage::Open { 1.0 } else { 0.0 },
            clock,
            shape: GateRing {
                first: -18.0,
                sides: 10,
                corners: 7,
                ..GateRing::default()
            },
            ..SceneGate::default()
        }
    }

    /// Where the fans' brightest corners lie on screen.
    fn lit(fans: &[Vec<D3dTlVertex>]) -> Vec<[f32; 2]> {
        fans.iter()
            .flatten()
            .filter(|corner| corner.diffuse[2] > 200)
            .map(|corner| [corner.x, corner.y])
            .collect()
    }

    /// Asleep there is no lightning; early in the waking none yet; later
    /// the bolts start on the rim and, fully woken, reach the middle.
    #[test]
    fn the_waking_bolts_lengthen_to_the_middle() {
        let camera = camera();
        assert!(bolts(&camera, &gate(Stage::Asleep, 3.0), 1.0).is_empty());
        assert!(bolts(&camera, &gate(Stage::Waking(0.2), 3.0), 1.0).is_empty());
        let nearest = |wake: f32| {
            (0..40)
                .flat_map(|turn| {
                    lit(&bolts(
                        &camera,
                        &gate(Stage::Waking(wake), turn as f64 / 17.0),
                        1.0,
                    ))
                })
                .map(|[x, y]| (x - 960.0).hypot(y - 540.0))
                .fold(f32::INFINITY, f32::min)
        };
        // The ring is 160 pixels out; a young bolt strays, but stays out by
        // it.
        assert!(nearest(0.4) > 50.0);
        assert!(nearest(0.99) < 12.0);
    }

    /// While it lives an arc runs from one of its ends to the other, bowed
    /// between them, never the same way for long.
    #[test]
    fn an_arc_writhes_between_its_ends() {
        let camera = camera();
        let mut arc = RimArc::default();
        arc.ends = [[200.0, 0.0, 0.0], [0.0, 200.0, 0.0]];
        arc.bow = [200.0, 200.0, 0.0];
        arc.span = 1.0;
        let drawn = |arc: RimArc, clock: f64| {
            let mut gate = gate(Stage::Open, clock);
            gate.arcs[0] = arc;
            lit(&bolts(&camera, &gate, 1.0))
        };
        let (now, next) = (drawn(arc, 3.0), drawn(arc, 3.1));
        // 200 units are 160 pixels there; it bows halfway to its corner.
        for at in [[1120.0, 540.0], [960.0, 380.0], [1080.0, 420.0]] {
            let near = |[x, y]: &[f32; 2]| (x - at[0]).hypot(y - at[1]) < 40.0;
            assert!(now.iter().any(near) && next.iter().any(near), "{at:?}");
        }
        assert!(now.contains(&[1120.0, 540.0]) && now.contains(&[960.0, 380.0]));
        assert_ne!(now, next);
        arc.life = arc.span;
        assert!(drawn(arc, 3.0).is_empty());
    }

    /// The edges of a line's stretches meet at a bend, keep their width where
    /// it doubles back, and break off where it goes out of sight.
    #[test]
    fn a_ribbons_edges_meet() {
        let camera = camera();
        let drawn = |points: [Option<[f32; 2]>; 3]| {
            let points = points.map(|point| point.map(|[x, y]| [x, y, 100.0]));
            let mut fans = Vec::new();
            ribbon(&camera, &points, |_, _| (2.0, [1.0; 3]), &mut fans);
            fans
        };
        let at = |corner: &D3dTlVertex| [corner.x, corner.y];
        let (first, middle) = (Some([100.0, 100.0]), Some([200.0, 100.0]));
        let bent = drawn([first, middle, Some([300.0, 200.0])]);
        assert_eq!(bent.len(), 4);
        assert_eq!(at(&bent[0][3]), at(&bent[2][0]));
        assert_eq!(at(&bent[1][2]), at(&bent[3][1]));
        assert!(at(&bent[0][3])[0] > 200.5 && at(&bent[1][2])[0] < 199.5);
        for fan in drawn([first, middle, Some([100.0, 110.0])]) {
            for pair in fan.chunks(2) {
                let wide = (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y);
                assert!((wide - 2.0).abs() < 1.0e-3, "{wide}");
            }
        }
        assert_eq!(drawn([None, middle, first]).len(), 2);
    }

    /// A spark is a streak along its way, a puff a disc; what lies behind
    /// the eye or the open film is not drawn.
    #[test]
    fn sparks_streak_and_only_ahead() {
        let camera = camera();
        let spark = Particle {
            kind: Kind::Spark,
            at: [100.0, 0.0, 0.0],
            velocity: [600.0, 0.0, 0.0],
            life: 0.1,
            span: 0.6,
        };
        let fans = motes(&camera, [0.0, 0.0, 1200.0], &[spark], [1.0; 3], None);
        assert_eq!(fans.len(), 1);
        assert!(fans[0][0].x > fans[0][2].x + 5.0);
        assert!(motes(&camera, [0.0, 0.0, -1200.0], &[spark], [1.0; 3], None).is_empty());
        let behind = Particle {
            at: [100.0, 0.0, 300.0],
            ..spark
        };
        let open = gate(Stage::Open, 0.0);
        assert!(motes(&camera, open.centre, &[behind], [1.0; 3], Some(&open)).is_empty());
        let puff = Particle {
            kind: Kind::Puff,
            ..spark
        };
        assert_eq!(
            motes(&camera, [0.0, 0.0, 1200.0], &[puff], [1.0; 3], None)[0].len(),
            14
        );
    }
}
