//! Draws the laser and its beam in the software scene: its quads join the shared
//! command arena, and its jitter uses the shared random generator.
//!
//! The laser's 0048FE60 and beam 00485520 on this scene: its quads enter the
//! shared command arena like the barrier's, and its jitter draws the
//! process RNG.
use super::*;
use crate::model_context::{ModelContext, ModelDispatch, ModelProjection};
use crate::model_vertices::{ModelVertexInput, ModelVertexProjector};
use crate::object_runtime::{
    laser_draw, ribbon_sort_key, BarrierProjected, BarrierQuad, LaserDrawError, ObjectArena,
    ObjectDrawCallbackBoundary, ObjectDrawContext, ObjectDrawServiceError, ObjectId, RibbonCorner,
    LASER_MODE, LASER_NEGATIVE_TEXTURE_SLOT, LASER_TEXTURE_SLOT,
};
use crate::screen_line::{line_parts, near_fade, WHOLE};

fn stopped<E>(reason: impl ToString) -> ObjectDrawServiceError<E> {
    ObjectDrawServiceError::UnownedCallback(ObjectDrawCallbackBoundary::LaserLaserDraw {
        reason: reason.to_string(),
    })
}

/// Whether a beam's segment comes near the eye, by its ends' whole depths:
/// [`near_segments`] draws it, else retail's quad.
fn near(depths: [i32; 2]) -> bool {
    f64::from(depths[0].min(depths[1])) < WHOLE
}

/// Port option, under Vulkan: of a beam's strip through `points` (view points
/// and whole depths), the segments that come [`near`] the eye, up to it and
/// fading out there ([`line_parts`]), as wide as retail's and to the same
/// side, each with how far along its segment it starts and ends. Retail leaves
/// out one with an end nearer than 64, which a beam from a first-person craft
/// starts with.
fn near_segments(
    points: &[([f64; 3], i32)],
    projection: &ModelProjection,
) -> Vec<(BarrierQuad, [f32; 2])> {
    let mut quads = Vec::new();
    let mut widths = [6.0; 2];
    for pair in points.windows(2) {
        let (ends, depths) = ([pair[0].0, pair[1].0], [pair[0].1, pair[1].1]);
        for [(from, start), (to, end)] in line_parts(ends, projection) {
            let [run, rise] = [0, 1].map(|axis: usize| (end[axis] - start[axis]).abs());
            let after = [6.0 * rise / run, 6.0 * run / rise].map(|wide| wide.min(6.0));
            if near(depths) {
                let corner = |[x, y, depth]: [f64; 3], [right, down]: [f64; 2]| {
                    let whole = |axis: f64| axis.round().clamp(-32766.0, 32766.0) as i32 as u16;
                    RibbonCorner {
                        xy: u32::from(whole(x + right)) | (u32::from(whole(y + down)) << 16),
                        depth: depth.round() as i32,
                    }
                };
                let fog = [start, end].map(|point| near_fade(point[2]));
                let quad = BarrierQuad {
                    far: true,
                    depth: start[2] as u32,
                    corners: [
                        corner(start, widths),
                        corner(start, [0.0; 2]),
                        corner(end, [0.0; 2]),
                        corner(end, after),
                    ],
                    fog: [fog[0], fog[0], fog[1], fog[1]],
                };
                quads.push((quad, [from as f32, to as f32]));
            }
            widths = after;
        }
    }
    quads
}

impl SoftwareScene<'_, '_> {
    /// The sprite lookups come first, as at 00485529..004855AB; the context
    /// then projects at the laser's position, and each quad sorts against
    /// the renderer's current material policy.
    pub(super) fn draw_laser(
        &mut self,
        arena: &ObjectArena,
        laser: ObjectId,
        context: &ObjectDrawContext,
        rng: &mut u32,
    ) -> Result<(), ObjectDrawServiceError<SoftwareSceneError>> {
        let beam = arena.laser_beam::<String>(laser).map_err(stopped)?;
        let slot = if beam.negative {
            LASER_NEGATIVE_TEXTURE_SLOT
        } else {
            LASER_TEXTURE_SLOT
        };
        let texture = if slot as usize > self.resources.pool_capacity(RenderResourceKind::Sprite) {
            None
        } else {
            Some(
                self.resources
                    .resolve(RenderResourceRequest {
                        kind: RenderResourceKind::Sprite,
                        argument: slot,
                    })
                    .map_err(|error| ObjectDrawServiceError::Backend(error.into()))?,
            )
        };
        // 0048FE60 receives the laser position's sign-extended WORDs.
        let origin = arena
            .object(laser)
            .map_err(stopped)?
            .base
            .position_words
            .ok_or_else(|| stopped("the laser's position +32"))?
            .map(|word| i32::from(word as i16));
        let environment = self.environment;
        let mut projector = crate::model_projection::ModelProjectionBackend {
            transform: ModelContext::new(origin, crate::menu::MenuBasis::INITIAL)
                .publish(context.view, environment.coordinate_shift),
            view: context.view,
            projection: environment.projection,
            dispatch: ModelDispatch::Far,
            coordinate_shift: environment.coordinate_shift,
            fog_factor: environment.fog_factor,
        };
        let mut points = Vec::with_capacity(34);
        let project = |point: [i32; 3]| -> Result<BarrierProjected, ObjectDrawServiceError<_>> {
            let mut output = crate::model_vertices::ModelVertexProjection::default();
            let depth = match projector.project(ModelVertexInput::Local(point), &mut output) {
                Ok(depth) => depth as i32,
                Err(error) => match error {},
            };
            points.push((point, depth));
            Ok(BarrierProjected {
                xy: output
                    .read_u32(0)
                    .ok_or_else(|| stopped("the projection left its XY unwritten"))?,
                depth,
                clip: output.bytes[8]
                    .ok_or_else(|| stopped("the projection left byte 8 unwritten"))?,
                fog: output.bytes[9],
            })
        };
        let sorting = self.material_sorting();
        let whole = self.draws_exact();
        let queue = &mut self.queue;
        let identities = &mut self.texture_identities;
        let effect_color = self.primitive_state.effect_color;
        let mut submit = |quad: BarrierQuad, along: Option<[f32; 2]>| {
            let sort = ribbon_sort_key(quad.depth, LASER_MODE, texture, sorting, |texture| {
                identities.resolve(texture)
            })
            .map_err(stopped)?;
            let mut command =
                quad.command(sort, LASER_MODE, texture, effect_color, context.far_color);
            command.glow_fed = true;
            command.part = along.map(|along| Box::new([[0.0, 1.0], along]));
            queue
                .submit(DrawSubmission {
                    depth: command.depth,
                    payload_blocks: command.payload_blocks,
                    receiver_offset: 0,
                    command,
                })
                .map(|_| ())
                .map_err(|error| ObjectDrawServiceError::Backend(error.into()))
        };
        laser_draw(
            beam,
            &self.tables.sine_table,
            &self.tables.clip_acceptance,
            rng,
            project,
            |quad| {
                // Its first corner is of the one end, its third of the other.
                if whole && near([quad.corners[0].depth, quad.corners[2].depth]) {
                    return Ok(());
                }
                submit(quad, None)
            },
        )
        .map_err(|error| match error {
            LaserDrawError::Host(error) => error,
            other => stopped(other),
        })?;
        if whole {
            for strip in points.chunks_exact(17) {
                let strip: Vec<_> = strip
                    .iter()
                    .filter_map(|&(point, depth)| {
                        let origin = origin.map(f64::from);
                        let view =
                            projector.exact_view_point(ModelVertexInput::Local(point), origin)?;
                        Some((view, depth))
                    })
                    .collect();
                for (quad, along) in near_segments(&strip, &environment.projection) {
                    submit(quad, Some(along))?;
                }
            }
        }
        // Under the tracer the beam lights and glints as a continuous line
        // along its aim, and its two 16-segment 3D strips enter the mirrored
        // emitters whole (even when the muzzle starts behind the near plane
        // in first person or a segment lies off screen).
        let (strength, reach) = crate::modern_tuning::current().materials().shots;
        if let (Some(resource), Some(builder)) = (texture, self.scene_feed_mut()) {
            let sprite =
                builder.sprite(slot as i16, resource, inf_formats::SpriteRenderMode::Mode0);
            let eye = builder.feed.camera.eye;
            let focal = builder.feed.camera.focal[0].max(1.0);
            let fog_end = builder.feed.fog.end;
            let wrapped = |value: f64| (value + 32768.0).rem_euclid(65536.0) - 32768.0;
            let to_eye = |point: [i32; 3]| -> [f32; 3] {
                let world: [f64; 3] =
                    std::array::from_fn(|axis| f64::from(origin[axis] + point[axis]));
                [
                    wrapped(world[0] - eye[0]) as f32,
                    (world[1] - eye[1]) as f32,
                    wrapped(world[2] - eye[2]) as f32,
                ]
            };
            if strength > 0.0 && reach > 0.0 {
                let along = |share: f64| -> [f32; 3] {
                    let world: [f64; 3] = std::array::from_fn(|axis| {
                        f64::from(origin[axis]) + f64::from(beam.aim[axis]) * share
                    });
                    [
                        wrapped(world[0] - eye[0]) as f32,
                        (world[1] - eye[1]) as f32,
                        wrapped(world[2] - eye[2]) as f32,
                    ]
                };
                builder.lone_glow(
                    along(0.15),
                    crate::scene_feed::SceneGlow {
                        end: Some(along(0.98)),
                        texture: Some(sprite),
                        color: [255; 4],
                        strength: strength * 1.5,
                        reach: reach * 1.25,
                        model: crate::world_scene::SHOT_GLOWS,
                        ..Default::default()
                    },
                );
            }
            for strip in points.chunks_exact(17) {
                for pair in strip.windows(2) {
                    let a = to_eye(pair[0].0);
                    let b = to_eye(pair[1].0);
                    let mid: [f32; 3] = std::array::from_fn(|axis| 0.5 * (a[axis] + b[axis]));
                    let d2: f32 = mid.iter().map(|axis| axis * axis).sum();
                    if d2 > fog_end * fog_end {
                        continue;
                    }
                    let radius = (3.5 * d2.sqrt() / focal).clamp(6.0, 28.0);
                    builder.feed.emitters.push(crate::scene_feed::SceneEmitter {
                        position: a,
                        span: std::array::from_fn(|axis| b[axis] - a[axis]),
                        radius,
                        texture: Some(sprite),
                        color: [255; 3],
                        shaft: false,
                    });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A beam from the eye on, 20 beside it: from 64 before the eye, where it
    /// has faded out, to the end of the segment that reaches 192, each part
    /// from where the last ends; the next segment is retail's, as is one that
    /// comes to 192 by its whole depths alone, which retail's quad goes by.
    #[test]
    fn a_beam_shows_from_the_near_clip_on() {
        let projection = ModelProjection {
            focal: [512, 512],
            viewport: [1024, 768],
            center: [512, 384],
            fade: [4000, 8000],
        };
        let points = [
            (0.0, 0),
            (100.0, 100),
            (200.0, 200),
            (191.6, 192),
            (300.0, 300),
        ]
        .map(|(depth, whole)| ([20.0, -30.0, depth], whole));
        let parts = near_segments(&points, &projection);
        let depths: Vec<_> = parts
            .iter()
            .map(|(quad, _)| [quad.corners[0].depth, quad.corners[2].depth])
            .collect();
        assert_eq!(depths, [[64, 100], [100, 192], [192, 200]]);
        assert_eq!((parts[0].0.fog[0], parts[2].0.fog), (255, [0; 4]));
        for pair in parts.windows(2) {
            let [(one, _), (next, _)] = pair else {
                unreachable!()
            };
            assert_eq!(
                [one.corners[2], one.corners[3]],
                [next.corners[1], next.corners[0]]
            );
            assert_eq!(one.fog[2], next.fog[0]);
        }
    }
}
