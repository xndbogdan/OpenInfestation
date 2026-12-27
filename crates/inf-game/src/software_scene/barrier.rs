//! Draws a barrier in the software scene: each bolt's spark, and its beams as
//! quads in the shared command arena.
//!
//! The barrier's +2C 00411570 on this scene: each bolt's spark through the
//! caller, its beams into the shared command arena like other deferred
//! packets.
use super::*;
use crate::model_context::{ModelContext, ModelDispatch, ModelProjection};
use crate::model_vertices::{ModelVertexInput, ModelVertexProjector};
use crate::object_runtime::{
    barrier_draw, ribbon_sort_key, BarrierBolt, BarrierDrawError, BarrierProjected, ObjectArena,
    ObjectDrawCallbackBoundary, ObjectDrawContext, ObjectDrawServiceError, ObjectId,
    BARRIER_BEAM_WIDTH, BARRIER_MODE_0052F628,
};
use crate::screen_line::{line_parts, near_fade, LineQuad};

#[cfg(test)]
#[path = "barrier_tests.rs"]
mod tests;

fn stopped<E>(reason: impl ToString) -> ObjectDrawServiceError<E> {
    ObjectDrawServiceError::UnownedCallback(ObjectDrawCallbackBoundary::BarrierBarrierDraw {
        reason: reason.to_string(),
    })
}

/// What a beam from the first of `ends` (view points: across, up, depth) to
/// the second shows of itself ([`line_parts`]), as wide as retail draws it at
/// each depth ([`crate::object_runtime::barrier_beam_width`]): each part's two
/// sides, from the light's middle to its edge, its farther end first. As wide
/// at both ends though not as deep, a quad is not true where the raster cuts
/// it, from its second corner to its fourth: the light's middle bent across
/// one whole, and with the other corners cut a side loses half its light at
/// its thinnest place.
fn beam_parts(ends: [[f64; 3]; 2], projection: &ModelProjection) -> Vec<LineQuad> {
    let focal = f64::from(projection.focal[0]);
    let widest = f64::from(BARRIER_BEAM_WIDTH);
    line_parts(ends, projection)
        .filter_map(|mut part| {
            let [(_, post), (_, bolt)] = part;
            let [run, rise] = [bolt[0] - post[0], bolt[1] - post[1]];
            let length = run.hypot(rise);
            // Seen end on it has no side to widen to, as in retail.
            if length <= 1.0 {
                return None;
            }
            let corner = |[x, y, depth]: [f64; 3], side: f64| {
                let width = side * (focal * widest / depth + 1.0).min(widest) / length;
                [x + width * rise, y - width * run, depth]
            };
            part.sort_by(|one, other| other.1[2].total_cmp(&one.1[2]));
            let [(from, far), (to, near)] = part;
            Some([0.0, 1.0].map(|edge| {
                let side = 2.0 * edge - 1.0;
                LineQuad {
                    corners: [far, near, corner(near, side), corner(far, side)],
                    along: [from, to],
                    across: [0.5, edge],
                }
            }))
        })
        .flatten()
        .collect()
}

impl<'r> SoftwareScene<'_, 'r> {
    /// `00411570` after its bolts: H3 sprite 0 (`0055EDA8`), both posts
    /// projected through the context's projection at the context position
    /// (`0048FE60`) and sized, then for each bolt its spark (`spark`), its
    /// projection and, deeper than 0x40, its beams. Each beam sorts against
    /// the renderer's current material policy.
    ///
    /// Under Vulkan each beam is the line between its ends that it stands
    /// for ([`beam_parts`]): retail joins the two on the screen, and so
    /// leaves a beam out once either lies behind the eye.
    pub(super) fn draw_barrier(
        &mut self,
        arena: &ObjectArena,
        barrier: ObjectId,
        context: &ObjectDrawContext,
        bolts: &[BarrierBolt],
        executable: inf_formats::FrontendExecutable<'_>,
        mut spark: impl FnMut([u16; 3]) -> Result<(), String>,
    ) -> Result<(), ObjectDrawServiceError<SoftwareSceneError>> {
        let sprite = self
            .resources
            .resolve(RenderResourceRequest {
                kind: RenderResourceKind::Sprite,
                argument: 0,
            })
            .map_err(|error| ObjectDrawServiceError::Backend(error.into()))?;
        let texture = Some(sprite);
        let posts = arena.barrier_posts(barrier).map_err(stopped)?;
        let mode = executable.word(BARRIER_MODE_0052F628).map_err(stopped)?;
        // 0048FE60 receives the context position's sign-extended low WORDs.
        let origin = context.view.eye.map(|value| value as u16);
        let environment = self.environment;
        let mut projector = crate::model_projection::ModelProjectionBackend {
            transform: ModelContext::new(
                origin.map(|value| i32::from(value as i16)),
                crate::menu::MenuBasis::INITIAL,
            )
            .publish(context.view, environment.coordinate_shift),
            view: context.view,
            projection: environment.projection,
            dispatch: ModelDispatch::Far,
            coordinate_shift: environment.coordinate_shift,
            fog_factor: environment.fog_factor,
        };
        // The renderer's +4 material-sorting query reads fields this draw
        // never writes.
        let sorting = self.material_sorting();
        let whole = self.draws_exact();
        let queue = &mut self.queue;
        let identities = &mut self.texture_identities;
        let effect_color = self.primitive_state.effect_color;
        let mut sort_key = |depth: u32| {
            ribbon_sort_key(depth, mode, texture, sorting, |texture| {
                identities.resolve(texture)
            })
            .map_err(stopped)
        };
        let mut submit = |command: PrimitiveCommand<'r>| {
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
        if whole {
            for bolt in bolts {
                if bolt.spark {
                    spark(bolt.point).map_err(stopped)?;
                }
                for post in posts {
                    let ends = [post, bolt.point].map(|point| {
                        projector
                            .exact_view_point(ModelVertexInput::World([0; 3]), point.map(f64::from))
                            .expect("this projector's points are exact")
                    });
                    for part in beam_parts(ends, &environment.projection) {
                        let depths = [part.corners[0][2], part.corners[1][2]];
                        let fog =
                            depths.map(|depth| projector.fog(depth as i32).max(near_fade(depth)));
                        let mut command = part.command(
                            sort_key((0.5 * (depths[0] + depths[1])) as u32)?,
                            mode,
                            sprite,
                            effect_color,
                            (fog != [0; 2]).then_some((context.far_color, fog)),
                        );
                        command.shaft = true;
                        // The tracer takes it below, whole.
                        command.glow_fed = true;
                        submit(command)?;
                    }
                }
            }
        } else {
            let mut project = |point: [u16; 3]| -> Result<BarrierProjected, String> {
                let local = std::array::from_fn(|axis| {
                    i32::from(point[axis].wrapping_sub(origin[axis]) as i16)
                });
                let mut output = crate::model_vertices::ModelVertexProjection::default();
                let depth = match projector.project(ModelVertexInput::Local(local), &mut output) {
                    Ok(depth) => depth as i32,
                    Err(error) => match error {},
                };
                Ok(BarrierProjected {
                    xy: output
                        .read_u32(0)
                        .ok_or("the projection left its XY unwritten")?,
                    depth,
                    clip: output.bytes[8].ok_or("the projection left byte 8 unwritten")?,
                    fog: output.bytes[9],
                })
            };
            barrier_draw(
                posts,
                bolts,
                environment.projection.focal[0],
                |point| project(point).map_err(stopped),
                |point| spark(point).map_err(stopped),
                |quad| {
                    let sort = sort_key(quad.depth)?;
                    submit(quad.command(sort, mode, texture, effect_color, context.far_color))
                },
            )
            .map_err(|error| match error {
                BarrierDrawError::Fog(error) => stopped(error),
                BarrierDrawError::Host(error) => error,
            })?;
        }
        // Under the tracer the water and metal mirror both beams of a bolt,
        // and the beams light what stands round them, in the colour they are
        // drawn in: one line of light a bolt, to its farther post. Its other
        // beam's added nothing that showed, at twice the cost.
        let (strength, reach) = crate::modern_tuning::current().materials().barriers;
        if let (Some(resource), Some(builder)) = (texture, self.scene_feed_mut()) {
            let sprite = builder.sprite(0, resource, inf_formats::SpriteRenderMode::Mode0);
            let fog_end = builder.feed.fog.end;
            let from_eye = |point: [u16; 3]| -> [f32; 3] {
                std::array::from_fn(|axis| f32::from(point[axis].wrapping_sub(origin[axis]) as i16))
            };
            let squared = |vector: [f32; 3]| vector.map(|axis| axis * axis).iter().sum::<f32>();
            let posts = posts.map(from_eye);
            let [r, g, b, _] = effect_color.to_le_bytes();
            let [r, g, b] = crate::d3d_effect::scaled_effect_rgb([r, g, b], 255.0 / 128.0);
            let peak = f32::from(r.max(g).max(b).max(1));
            for bolt in bolts {
                let at = from_eye(bolt.point);
                let spans = posts.map(|post| std::array::from_fn(|axis| at[axis] - post[axis]));
                for (post, span) in posts.into_iter().zip(spans) {
                    let middle = std::array::from_fn(|axis| post[axis] + 0.5 * span[axis]);
                    // Past the fog's end only the sky shows.
                    if squared(middle) <= fog_end * fog_end {
                        builder.feed.emitters.push(crate::scene_feed::SceneEmitter {
                            position: post,
                            span,
                            radius: BARRIER_BEAM_WIDTH as f32,
                            texture: Some(sprite),
                            color: [r, g, b].map(|c| (f32::from(c) * 255.0 / peak).round() as u8),
                            shaft: true,
                        });
                    }
                }
                let [first, second] = spans.map(squared);
                if strength > 0.0 && reach > 0.0 {
                    builder.lone_glow(
                        at,
                        crate::scene_feed::SceneGlow {
                            end: Some(posts[usize::from(second > first)]),
                            texture: Some(sprite),
                            color: [r, g, b, 255],
                            // By its length, in retail's tones.
                            strength: strength
                                * (first.max(second).sqrt() / 1000.0).powf(1.0 / 2.2),
                            reach,
                            shaft: true,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        Ok(())
    }
}
