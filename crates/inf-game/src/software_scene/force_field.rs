//! Draws a Force Field's dome in the software scene: its quads join the shared
//! command arena like other deferred packets.
//!
//! The Force Field's dome 004777A0 on this scene, after its +2C 00477370
//! has set the light: the quads enter the shared command arena like other
//! deferred packets.
use super::*;
use crate::model_context::{ModelContext, ModelDispatch};
use crate::model_vertices::{ModelVertexInput, ModelVertexProjection, ModelVertexProjector};
use crate::object_runtime::{
    force_field_dome, force_field_shell, ribbon_sort_key, DomeFace, DomePoint, ForceFieldDome,
    ForceFieldDrawError, ObjectArena, ObjectDrawCallbackBoundary, ObjectDrawContext,
    ObjectDrawServiceError, ObjectId, FORCE_FIELD_BAND_SPRITE, FORCE_FIELD_BOTTOM_SPRITE,
    FORCE_FIELD_DECAL_SPRITE, FORCE_FIELD_FADE, FORCE_FIELD_LIGHT_GREY, FORCE_FIELD_MODE,
};
use crate::render_resources::RenderResource;
use crate::scene_feed::{SceneSurface, SceneVertex};
use crate::terrain_runtime::{TerrainRuntime, TerrainWaterSurfaceRequest};

fn stopped<E>(reason: impl ToString) -> ObjectDrawServiceError<E> {
    ObjectDrawServiceError::UnownedCallback(ObjectDrawCallbackBoundary::ForceFieldForceFieldDraw {
        reason: reason.to_string(),
    })
}

/// The world values 004777A0 reads besides the field.
pub(super) struct ForceFieldWorld<'a> {
    /// H12/0, which 004774E0 samples for the ground.
    pub terrain: &'a TerrainRuntime,
    /// H14/0 +4, whose 0x40 lets 00410F60 wave.
    pub world_flags: u32,
    /// Settings +70.
    pub detail: u32,
    /// The animation clock 005471C0.
    pub clock: u32,
}

impl SoftwareScene<'_, '_> {
    /// `004777A0` at the field (`0048FE60`): the three sprites, each NULL
    /// past the H3 count, then each quad sorted against the renderer's
    /// current material policy.
    pub(super) fn draw_force_field(
        &mut self,
        arena: &ObjectArena,
        field: ObjectId,
        context: &ObjectDrawContext,
        world: ForceFieldWorld<'_>,
    ) -> Result<(), ObjectDrawServiceError<SoftwareSceneError>> {
        let state = arena.force_field(field).map_err(stopped)?;
        let position = arena
            .object(field)
            .map_err(stopped)?
            .base
            .position_words
            .ok_or_else(|| stopped("the field's position is unknown"))?;
        let sprite = |slot: i32| {
            if slot as usize > self.resources.pool_capacity(RenderResourceKind::Sprite) {
                return Ok(None);
            }
            self.resources
                .resolve(RenderResourceRequest {
                    kind: RenderResourceKind::Sprite,
                    argument: slot,
                })
                .map(Some)
                .map_err(|error| ObjectDrawServiceError::Backend(error.into()))
        };
        let band = sprite(FORCE_FIELD_BAND_SPRITE)?;
        let bottom = sprite(FORCE_FIELD_BOTTOM_SPRITE)?;
        let decal = sprite(FORCE_FIELD_DECAL_SPRITE)?;
        // 0055F26C, which 00490030 has just set from the ambient and the
        // grey; its fourth byte is never written.
        let ambient = self.environment.lighting.ambient_word.to_le_bytes();
        let light = u32::from_le_bytes([
            ambient[0].saturating_add(FORCE_FIELD_LIGHT_GREY),
            ambient[1].saturating_add(FORCE_FIELD_LIGHT_GREY),
            ambient[2].saturating_add(FORCE_FIELD_LIGHT_GREY),
            0,
        ]);
        let (segments, meridians) = ForceFieldDome::rings(world.detail);
        let dome = ForceFieldDome {
            position,
            radius: state.radius_154,
            height: state.height_158,
            fade: state.fade_160,
            segments,
            meridians,
            clock: world.clock,
            light,
        };
        let environment = self.environment;
        // 0048FE60 receives the field's sign-extended WORDs.
        let mut projector = crate::model_projection::ModelProjectionBackend {
            transform: ModelContext::new(
                position.map(|value| i32::from(value as i16)),
                crate::menu::MenuBasis::INITIAL,
            )
            .publish(context.view, environment.coordinate_shift),
            view: context.view,
            projection: environment.projection,
            dispatch: ModelDispatch::Far,
            coordinate_shift: environment.coordinate_shift,
            fog_factor: environment.fog_factor,
        };
        let sine = *self.sine_table();
        // 004776AA..004776F5: the higher of the ground and its water at
        // clock 0.
        let ground = |x: u16, z: u16| -> Result<i16, String> {
            let terrain = world.terrain.height_at([x, z]);
            let water = world.terrain.water_surface_height(
                TerrainWaterSurfaceRequest {
                    xz: [x, z],
                    wave_clock: 0,
                    world_flags: world.world_flags,
                    terrain_height: terrain,
                },
                &sine,
            );
            Ok(terrain.max(water))
        };
        let failed = |error: ForceFieldDrawError<String>| match error {
            ForceFieldDrawError::Host(error) => stopped(error),
            other => stopped(other),
        };
        let whole = self.draws_exact();
        let mut quads = Vec::new();
        force_field_dome(
            &dome,
            &sine,
            ground,
            |local| {
                let mut output = ModelVertexProjection::default();
                let depth = match projector.project(ModelVertexInput::Local(local), &mut output) {
                    Ok(depth) => depth,
                    Err(error) => match error {},
                };
                Ok(DomePoint {
                    xy: output
                        .read_u32(0)
                        .ok_or("the projection left its XY unwritten")?,
                    depth,
                    clip: output.bytes[8].ok_or("the projection left byte 8 unwritten")?,
                    fog: output.bytes[9],
                    // Port option, under Vulkan: a quad that passes the eye
                    // is cut there, where retail leaves it out.
                    view: whole
                        .then(|| {
                            let centre = position.map(f64::from);
                            projector.exact_view_point(ModelVertexInput::Local(local), centre)
                        })
                        .flatten(),
                })
            },
            |quad| {
                quads.push(quad);
                Ok(())
            },
        )
        .map_err(failed)?;
        let texture_of = |sprite: i32| match sprite {
            FORCE_FIELD_DECAL_SPRITE => decal,
            FORCE_FIELD_BOTTOM_SPRITE => bottom,
            _ => band,
        };
        // Port option, the path tracer's: the whole dome, in 3D, so its
        // reflections need not be in view; the quads the raster draws then
        // give no mirrored discs of their own.
        let mut fed_sprites = [false; 3];
        if let Some(builder) = self.scene_feed.as_mut() {
            let mut faces = Vec::new();
            force_field_shell(&dome, &sine, ground, |face| {
                faces.push(face);
                Ok(())
            })
            .map_err(failed)?;
            fed_sprites = feed_force_field_shell(builder, &dome, &faces, texture_of);
        }
        for quad in quads {
            let texture = texture_of(quad.sprite);
            let sorting = self.material_sorting();
            let sort = ribbon_sort_key(quad.depth, FORCE_FIELD_MODE, texture, sorting, |texture| {
                self.texture_identities.resolve(texture)
            })
            .map_err(stopped)?;
            let commands = if quad.passes_eye() {
                quad.pieces(sort, texture, context.far_color, &environment.projection)
            } else {
                vec![quad.command(sort, texture, light, context.far_color)]
            };
            for mut command in commands {
                command.glow_fed = fed_sprites[shell_sprite(quad.sprite)];
                self.queue
                    .submit(DrawSubmission {
                        depth: command.depth,
                        payload_blocks: command.payload_blocks,
                        receiver_offset: 0,
                        command,
                    })
                    .map_err(|error| ObjectDrawServiceError::Backend(error.into()))?;
            }
        }
        Ok(())
    }
}

/// The dome's three sprites' places in [`feed_force_field_shell`]'s list.
fn shell_sprite(sprite: i32) -> usize {
    match sprite {
        FORCE_FIELD_DECAL_SPRITE => 0,
        FORCE_FIELD_BOTTOM_SPRITE => 1,
        _ => 2,
    }
}

/// Port option, the path tracer's: the whole dome's `faces` as the tracer's
/// glows ([`SceneSurface::Glow`]), which its reflections see in or out of
/// view, in each sprite that adds light (`texture_of` gives a sprite's
/// resource), and the dome itself ([`crate::scene_feed::SceneDome`]),
/// whose surface lights what is near it. Both take the hue of the light
/// 00477370 sets, at its full brightness as the raster's discs of it
/// mirrored (2026-12-08: the user's choice, over the quads' own shade at
/// their depth, which the metal mirrored too faintly to see), faded in and
/// out with the field (+160). A face wholly past the view's far distance,
/// which retail's fog takes whole, is left out. Gives which of the sprites
/// (by [`shell_sprite`]) it fed.
fn feed_force_field_shell<'r>(
    builder: &mut crate::scene_feed::SceneFeedBuilder<'r>,
    dome: &ForceFieldDome,
    faces: &[DomeFace],
    texture_of: impl Fn(i32) -> Option<RenderResource<'r>>,
) -> [bool; 3] {
    let light = dome.light.to_le_bytes();
    let peak = light[..3].iter().copied().max().unwrap_or(0).max(1);
    let hue: [f32; 3] = std::array::from_fn(|channel| f32::from(light[channel]) / f32::from(peak));
    let shown = (dome.fade as f32 / FORCE_FIELD_FADE as f32).clamp(0.0, 1.0);
    if shown <= 0.0 {
        return [false; 3];
    }
    let mode = crate::d3d_textured::sprite_mode(FORCE_FIELD_MODE);
    let sprites = [
        FORCE_FIELD_DECAL_SPRITE,
        FORCE_FIELD_BOTTOM_SPRITE,
        FORCE_FIELD_BAND_SPRITE,
    ]
    .map(|sprite| {
        texture_of(sprite)
            .filter(|resource| crate::scene_capture::adds_light(resource, FORCE_FIELD_MODE))
            .map(|resource| builder.sprite(sprite as i16, resource, mode))
    });
    let camera = builder.feed.camera;
    let eye = camera.eye.map(|axis| axis as i32);
    let centre = dome.position.map(|word| i32::from(word as i16));
    let relative = |point: [i32; 3]| -> [f32; 3] {
        std::array::from_fn(|axis| f32::from(point[axis].wrapping_sub(eye[axis]) as i16))
    };
    let [r, g, b] = hue.map(|channel| (channel * shown * 255.0).round() as u8);
    builder.feed.domes.push(crate::scene_feed::SceneDome {
        centre: relative(centre),
        radius: dome.radius as f32,
        height: dome.height as f32,
        hue: hue.map(|channel| channel * shown),
        texture: sprites[shell_sprite(FORCE_FIELD_BAND_SPRITE)],
    });
    // Corner k's sprite coordinates, P[j] (0, 0) round to P[j+1] (0, 1).
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for face in faces {
        let Some(texture) = sprites[shell_sprite(face.sprite)] else {
            continue;
        };
        let positions: [[f32; 3]; 4] = face.corners.map(|local| {
            relative(std::array::from_fn(|axis| {
                centre[axis].wrapping_add(local[axis])
            }))
        });
        if positions.iter().all(|position| {
            position.iter().map(|axis| axis * axis).sum::<f32>().sqrt() > camera.far
        }) {
            continue;
        }
        // From corner 1, as the D6 quad splits it in mode 4 (prepare_d6's
        // k), so the diagonal is the raster's.
        let vertices = [1, 2, 3, 0].map(|corner| SceneVertex {
            position: positions[corner],
            uv: uvs[corner],
            color: [r, g, b, 255],
            ..SceneVertex::default()
        });
        builder.face(
            &vertices,
            Some(texture),
            SceneSurface::Glow,
            None,
            None,
            false,
        );
    }
    sprites.map(|sprite| sprite.is_some())
}
