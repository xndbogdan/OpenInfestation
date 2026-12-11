//! The power transformer's plasma under path tracing (the user, 2026-12-10:
//! the thing in the transformer "looks like plasma, so maybe it should
//! behave in a flowy or wavy superheated way"). The light its core casts
//! slowly swells, and ripples rise up the core, each transformer in a phase
//! of its own (`pt_trace.comp`'s `plasma`); the core itself is redrawn over
//! the traced world in retail's place, its hot middle swaying and swelling
//! and bands of it rising up it with the same ripples ([`fans`]), and the air
//! round and over it shimmers ([`heat`], `pt_composite.frag`). Only the
//! look: its clock is the animation clock the world's draw already read,
//! which nothing here writes, and nothing here reaches the game.

use std::f32::consts::TAU;

use crate::d3d_viewport::D3dTlVertex;
use crate::scene_feed::{SceneCamera, SceneCore};
use crate::scene_gate::{corner, project};

/// The plasma's clock repeats every this many microseconds: each of its
/// rates is a whole number of cycles in it, so it never jumps.
const PERIOD: u64 = 120_000_000;
/// The swell's two rates and the ripples' rise, in cycles a period (3.75 s,
/// 2.3 s and 1.9 s a cycle), and how far the swell moves the light from its
/// mean.
const SWELLS: [f32; 2] = [32.0, 52.0];
const RISE: f32 = 63.0;
const SWELL: f32 = 0.25;
/// How far the ripples move the light from the swell, and their length up
/// the core in world units (`pt_trace.comp`'s `PLASMA_RIPPLE` and
/// `PLASMA_WAVE`): half a wave over the core's light, so its light drifts
/// up and down it.
pub const RIPPLE: f32 = 0.3;
pub const WAVE: f32 = 260.0;

/// The plasma's phase at world `x`, `z`, 0 to 1: each transformer its own,
/// the same from wherever it is seen.
pub fn phase(x: f64, z: f64) -> f32 {
    // Smooth in where it stands: the feed gives a core back a unit or two
    // off from frame to frame (the farther, the more), which must not move
    // it. A step of 256 along x moves it near 1 - 1/golden ratio of a cycle,
    // so no two in a row burn in step; whole cycles across the world's
    // 65536 units, so it runs on over the world's edge.
    ((98.0 * x + 30.0 * z) / 65_536.0).rem_euclid(1.0) as f32
}

/// The plasma at animation time `clock` (microseconds) in `phase`: how
/// brightly it burns before its ripples (1 on average), and where the
/// ripples stand (cycles).
pub fn flow(clock: u64, phase: f32) -> [f32; 2] {
    let t = period_share(clock);
    let swell = 0.6 * (TAU * (SWELLS[0] * t + phase)).sin()
        + 0.4 * (TAU * (SWELLS[1] * t + 1.7 * phase)).sin();
    [
        1.0 + SWELL * swell,
        (2.3 * phase - RISE * t).rem_euclid(1.0),
    ]
}

/// The share of the plasma's period animation time `clock` has run, 0 to 1:
/// the air's shimmer (`pt_composite.frag`) turns whole cycles in it too.
pub fn period_share(clock: u64) -> f32 {
    (clock % PERIOD) as f32 / PERIOD as f32
}

/// The cores whose air shimmers at once (`pt_frame.glsl`'s `HEAT_CORES`).
pub const MOST_HEAT: usize = 4;

/// The air over `cores` that shimmers (`pt_composite.frag`'s
/// `heat_shimmer`), the nearest [`MOST_HEAT`] first: each core's ends
/// (eye-relative), the first with the core's half-width after it, the
/// second its phase. A core retail's raster drew no command for has none.
pub fn heat(camera: &SceneCamera, cores: &[SceneCore]) -> Vec<[f32; 8]> {
    let mut heat: Vec<(f32, [f32; 8])> = cores
        .iter()
        .filter(|core| core.tint != [[0.0; 3]; 2])
        .map(|core| {
            let [a, b] = core.ends;
            let middle: [f32; 3] = std::array::from_fn(|axis| 0.5 * (a[axis] + b[axis]));
            let phase = phase(
                camera.eye[0] + f64::from(middle[0]),
                camera.eye[2] + f64::from(middle[2]),
            );
            let away = middle.iter().map(|axis| axis * axis).sum();
            (
                away,
                [a[0], a[1], a[2], core.half_width, b[0], b[1], b[2], phase],
            )
        })
        .collect();
    heat.sort_by(|x, y| x.0.total_cmp(&y.0));
    heat.into_iter()
        .take(MOST_HEAT)
        .map(|(_, core)| core)
        .collect()
}

/// How brightly the plasma of `flow` burns at world height `height`: 1 on
/// average at every height.
pub fn brightness([swell, ripple]: [f32; 2], height: f32) -> f32 {
    swell + RIPPLE * (TAU * (height / WAVE + ripple)).sin()
}

/// Points along a core its redraw takes, and across it.
const POINTS: usize = 24;
const ACROSS: usize = 11;

/// The share of a cycle a wave `cycles` times a period has turned at
/// `clock`.
fn turned(clock: u64, cycles: u64) -> f32 {
    ((clock % PERIOD) * cycles % PERIOD) as f32 / PERIOD as f32
}

/// The plasma across a core at world height `height`: how brightly it
/// burns there (the light's [`brightness`], finer bands rising through
/// it), how far its middle sways (a share of the core's half-width) and how
/// wide its middle swells (1: as retail's sprite has it).
fn across(flow: [f32; 2], clock: u64, phase: f32, height: f32) -> [f32; 3] {
    // Waves `length` world units long rising `cycles` times a period.
    let wave = |length: f32, cycles: u64, shift: f32| {
        (TAU * (height / length - turned(clock, cycles) + shift)).sin()
    };
    let glow = brightness(flow, height) * (1.0 + 0.2 * wave(70.0, 132, 3.1 * phase));
    let sway = 0.2 * wave(200.0, 54, phase) + 0.08 * wave(75.0, 102, 1.9 * phase);
    let swell = 1.0 + 0.2 * wave(110.0, 84, 2.7 * phase);
    [glow, sway, swell]
}

/// Where across retail's sprite (-1 to 1) the point `out` across a core
/// takes its texels from: its middle swayed by `sway` and widened by
/// `swell`, its edges held, so the plasma moves within the tube.
fn sampled(out: f32, sway: f32, swell: f32) -> f32 {
    let held = 1.0 - out.abs();
    ((out - sway * held) / (1.0 + (swell - 1.0) * held)).clamp(-1.0, 1.0)
}

/// `texture`'s colour (0 to 1, filtered) where retail's edge strip lays it
/// `along` its points (0 to 1) and `across` it (-1 to 1): the sprite's
/// width runs along, its height across, and the middle (width - height) of
/// it lies between the points (`model_primitives/edge.rs`).
pub fn strip_texel(
    texture: &crate::d3d_texture::CpuTexture,
    [along, across]: [f32; 2],
) -> [f32; 3] {
    let [width, height] = texture.dimensions.map(f32::from);
    let cap = if width > height { 0.5 * height } else { 0.0 };
    let x = cap + along * (width - 2.0 * cap) - 0.5;
    let y = 0.5 * (across + 1.0) * height - 0.5;
    // The texels inside the upload's one-texel border; keyed ones add none.
    let texel = |x: f32, y: f32| -> [f32; 3] {
        let at = |v: f32, size: f32| v.clamp(0.0, size - 1.0) as u32 + 1;
        match texture.texel(at(x, width), at(y, height)) {
            Some([r, g, b, a]) if a > 0 => [r, g, b].map(|c| f32::from(c) / 255.0),
            _ => [0.0; 3],
        }
    };
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
    };
    let (left, top) = (x.floor(), y.floor());
    let (dx, dy) = (x - left, y - top);
    mix(
        mix(texel(left, top), texel(left + 1.0, top), dx),
        mix(texel(left, top + 1.0), texel(left + 1.0, top + 1.0), dx),
        dy,
    )
}

/// The fans that redraw `cores` under `camera` at animation time `clock`,
/// each where retail's strip lies, in its sprite's texels (`texel` gives a
/// core's sprite's colour along and across it, as [`strip_texel`]) and in
/// the colour retail drew it with: its middle sways and swells within the
/// tube, bands of it rise, and it burns as bright on average as retail's
/// and as the light it casts.
pub fn fans(
    camera: &SceneCamera,
    cores: &[SceneCore],
    clock: u64,
    texel: impl Fn(u32, [f32; 2]) -> [f32; 3],
) -> Vec<Vec<D3dTlVertex>> {
    let mut fans = Vec::new();
    // A core retail's raster drew no command for draws none.
    for core in cores.iter().filter(|core| core.tint != [[0.0; 3]; 2]) {
        let [start, end] = core.ends;
        let at = |along: f32| -> [f32; 3] {
            std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * along)
        };
        let middle = at(0.5);
        let phase = phase(
            camera.eye[0] + f64::from(middle[0]),
            camera.eye[2] + f64::from(middle[2]),
        );
        let flow = flow(clock, phase);
        let seen: Vec<Option<[f32; 3]>> = (0..=POINTS)
            .map(|index| project(camera, at(index as f32 / POINTS as f32)))
            .collect();
        let (Some(first), Some(last)) =
            (seen.iter().flatten().next(), seen.iter().flatten().last())
        else {
            continue;
        };
        // Across the core on screen (seen end on, any way across).
        let run = [last[0] - first[0], last[1] - first[1]];
        let length = run[0].hypot(run[1]);
        let normal = if length > 0.0 {
            [-run[1] / length, run[0] / length]
        } else {
            [1.0, 0.0]
        };
        let rows: Vec<Option<[D3dTlVertex; ACROSS]>> = seen
            .iter()
            .enumerate()
            .map(|(index, seen)| {
                let [x, y, depth] = (*seen)?;
                let along = index as f32 / POINTS as f32;
                let point = at(along);
                let [glow, sway, swell] =
                    across(flow, clock, phase, camera.eye[1] as f32 + point[1]);
                let [from, to] = core.tint;
                let tint: [f32; 3] = std::array::from_fn(|channel| {
                    from[channel] + (to[channel] - from[channel]) * along
                });
                // Retail's strip: its half-width each side at this depth.
                let half = core.half_width * camera.focal[0] / depth;
                Some(std::array::from_fn(|lane| {
                    let out = 2.0 * lane as f32 / (ACROSS - 1) as f32 - 1.0;
                    let colour = texel(core.sprite, [along, sampled(out, sway, swell)]);
                    corner(
                        camera,
                        [x + normal[0] * out * half, y + normal[1] * out * half],
                        depth,
                        std::array::from_fn(|channel| colour[channel] * tint[channel] * glow),
                    )
                }))
            })
            .collect();
        for pair in rows.windows(2) {
            let (Some(from), Some(to)) = (pair[0], pair[1]) else {
                continue;
            };
            for lane in 0..ACROSS - 1 {
                fans.push(vec![from[lane], from[lane + 1], to[lane + 1], to[lane]]);
            }
        }
    }
    fans
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over its period the plasma burns as bright as the light it moves
    /// (1 on average at any height), never out and never near twice as
    /// bright, and it runs on across the clock's turn without a jump.
    #[test]
    fn the_plasma_keeps_its_mean_and_never_jumps() {
        for height in [0.0, 150.0, 282.0, 1000.0] {
            let steps = 12_000;
            let mut sum = 0.0_f64;
            let mut last = brightness(flow(0, 0.37), height);
            for step in 0..=steps {
                let clock = PERIOD * step / steps;
                let now = brightness(flow(clock, 0.37), height);
                assert!((0.4..1.6).contains(&now), "{now}");
                // 10 ms apart: a slow swell, never a flicker.
                assert!((now - last).abs() < 0.05, "{last} to {now}");
                last = now;
                sum += f64::from(now);
            }
            assert!((sum / f64::from(steps as u32 + 1) - 1.0).abs() < 1.0e-3);
        }
        // 1 ms either side of the turn: no further apart than 1 ms anywhere.
        let near_turn = brightness(flow(PERIOD - 1_000, 0.6), 200.0);
        let past_turn = brightness(flow(PERIOD + 1_000, 0.6), 200.0);
        assert!(
            (near_turn - past_turn).abs() < 0.005,
            "{near_turn} to {past_turn}"
        );
    }

    /// Luna Azine's row of six (two rows of three, 512 apart; where the
    /// feed put their cores) does not pulse in unison: each beside the next
    /// a fifth of a cycle or more apart in the slower swell (and further in
    /// the faster one and the ripples), and as good as the same phase two
    /// units off, as the feed gives a far core back, or across the world's
    /// edge.
    #[test]
    fn the_row_of_six_burns_out_of_step() {
        let row = [
            (28_166.0, 26_356.0),
            (28_678.0, 26_356.0),
            (29_190.0, 26_356.0),
            (29_446.0, 27_124.0),
            (29_958.0, 27_124.0),
            (30_470.0, 27_124.0),
        ];
        let apart = |a: f32, b: f32| {
            let apart = (a - b).rem_euclid(1.0);
            apart.min(1.0 - apart)
        };
        let phases: Vec<f32> = row.iter().map(|&(x, z)| phase(x, z)).collect();
        for [a, b] in [[0, 1], [1, 2], [2, 3], [3, 4], [4, 5]] {
            assert!(apart(phases[a], phases[b]) > 0.2, "{phases:?}");
        }
        for &(x, z) in &row {
            assert!(apart(phase(x + 2.0, z - 2.0), phase(x, z)) < 0.005);
            assert!(apart(phase(x - 65_536.0, z + 65_536.0), phase(x, z)) < 1.0e-6);
        }
    }

    /// The ripples rise: 100 ms on, each stands RISE / PERIOD of a cycle
    /// (13.65 units) higher up the core.
    #[test]
    fn the_ripples_rise_up_the_core() {
        let (before, after) = (flow(7_000_000, 0.3), flow(7_100_000, 0.3));
        for height in [100.0, 180.0, 260.0] {
            let then = brightness(before, height) - before[0];
            let now = brightness(after, height + 0.1e6 * RISE / PERIOD as f32 * WAVE) - after[0];
            assert!((now - then).abs() < 1.0e-3, "{then} to {now}");
        }
    }

    /// Across a core the plasma burns as bright as its light on average,
    /// its middle sways and swells within the tube, and nothing jumps from
    /// one 10 ms to the next.
    #[test]
    fn the_core_burns_as_its_light_and_keeps_within_its_tube() {
        for height in [120.0, 200.0, 280.0] {
            let steps = 12_000;
            let mut sum = 0.0_f64;
            let mut last = across(flow(0, 0.7), 0, 0.7, height);
            for step in 0..=steps {
                let clock = PERIOD * step / steps;
                let now = across(flow(clock, 0.7), clock, 0.7, height);
                let [glow, sway, swell] = now;
                assert!(
                    sway.abs() <= 0.28 + 1.0e-6 && (0.8..=1.2).contains(&swell),
                    "{now:?}"
                );
                for (was, is) in last.iter().zip(now) {
                    assert!((is - was).abs() < 0.06, "{last:?} to {now:?}");
                }
                last = now;
                sum += f64::from(glow);
            }
            assert!((sum / f64::from(steps as u32 + 1) - 1.0).abs() < 0.01);
        }
        // The sprite's edges stay where retail's are; between them it is
        // taken in order, however far the middle sways and swells.
        for sway in [-0.28, 0.0, 0.28] {
            for swell in [0.8, 1.0, 1.2] {
                assert_eq!(sampled(-1.0, sway, swell), -1.0);
                assert_eq!(sampled(1.0, sway, swell), 1.0);
                let taken: Vec<f32> = (0..=40)
                    .map(|step| sampled(step as f32 / 20.0 - 1.0, sway, swell))
                    .collect();
                assert!(taken.windows(2).all(|pair| pair[1] > pair[0]), "{taken:?}");
            }
        }
    }

    /// Retail's strip lays the middle (width - height) of its sprite
    /// between its points and its height across it: the core's sprite
    /// (64 by 18) from texel 9 to 55 along and 0 to 18 across.
    #[test]
    fn the_strip_takes_retails_texels() {
        let texture = crate::d3d_texture::test_texture([64, 18], |x, y| {
            [(x * 4) as u8, (y * 14) as u8, 0, 255]
        });
        let near = |a: [f32; 3], b: [f32; 2]| {
            (a[0] * 255.0 - b[0]).abs() < 1.0 && (a[1] * 255.0 - b[1]).abs() < 1.0
        };
        // The texel centres (8.5 and 9.5 apart, so between) at the start,
        // the middle row (8.5 and 9.5) across the middle, the last row.
        let start = strip_texel(&texture, [0.0, 0.0]);
        assert!(near(start, [4.0 * 8.5, 14.0 * 8.5]), "{start:?}");
        let end = strip_texel(&texture, [1.0, 1.0]);
        assert!(near(end, [4.0 * 54.5, 14.0 * 17.0]), "{end:?}");
        let keyed = crate::d3d_texture::test_texture([64, 18], |_, _| [255, 255, 255, 0]);
        assert_eq!(strip_texel(&keyed, [0.5, 0.0]), [0.0; 3]);
    }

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

    /// A core before the eye is redrawn just where retail's strip lies,
    /// its outline the same from moment to moment while its colours move;
    /// one behind the eye, or one retail drew no command for, draws
    /// nothing.
    #[test]
    fn a_core_flows_within_its_strip() {
        let core = SceneCore {
            ends: [[0.0, 100.0, 600.0], [0.0, -100.0, 600.0]],
            half_width: 12.0,
            sprite: 0,
            tint: [[1.0; 3], [0.5; 3]],
        };
        // A sprite brightest along its middle.
        let texel = |_: u32, [_, across]: [f32; 2]| [1.0 - across.abs(), 0.5, 0.0];
        let draw = |core: SceneCore, clock| fans(&camera(), &[core], clock, texel);
        assert!(draw(
            SceneCore {
                tint: [[0.0; 3]; 2],
                ..core
            },
            0
        )
        .is_empty());
        let (now, later) = (draw(core, 0), draw(core, 250_000));
        assert_eq!(now.len(), POINTS * (ACROSS - 1));
        // 12 units each side 600 deep: 19.2 pixels either side of x 960,
        // and 160 pixels up and down from y 540.
        for corner in now.iter().flatten() {
            assert!((corner.x - 960.0).abs() <= 19.2 + 1.0e-3, "{}", corner.x);
            assert!((corner.y - 540.0).abs() <= 160.0 + 1.0e-3, "{}", corner.y);
        }
        let outline = |fans: &[Vec<D3dTlVertex>]| -> Vec<[f32; 2]> {
            fans.iter()
                .flatten()
                .map(|corner| [corner.x, corner.y])
                .collect()
        };
        assert_eq!(outline(&now), outline(&later));
        assert_ne!(now, later);
        let behind = SceneCore {
            ends: [[0.0, 100.0, -600.0], [0.0, -100.0, -600.0]],
            ..core
        };
        assert!(draw(behind, 0).is_empty());
    }

    /// The air shimmers over the nearest cores retail drew, at most
    /// MOST_HEAT of them, each with its half-width and its own phase.
    #[test]
    fn the_air_shimmers_over_the_nearest_drawn_cores() {
        let core = |z: f32, tint: f32| SceneCore {
            ends: [[0.0, 0.0, z], [0.0, 180.0, z]],
            half_width: 12.0,
            sprite: 0,
            tint: [[tint; 3]; 2],
        };
        let cores: Vec<SceneCore> = [900.0, 300.0, 700.0, 100.0, 500.0, 200.0]
            .iter()
            .enumerate()
            .map(|(index, &z)| core(z, if index == 5 { 0.0 } else { 1.0 }))
            .collect();
        let heat = heat(&camera(), &cores);
        let nearest: Vec<f32> = heat.iter().map(|core| core[2]).collect();
        assert_eq!(nearest, [100.0, 300.0, 500.0, 700.0]);
        assert!(heat.iter().all(|core| core[3] == 12.0 && core[5] == 180.0));
        assert_eq!(heat[0][7], phase(0.0, 100.0));
    }
}
