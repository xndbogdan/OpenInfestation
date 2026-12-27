//! One drawing instruction of a model (opcode 01): a triangle fan. It rejects
//! fans that are off screen and queues the rest; clipping is left to the
//! renderer.
//!
//! Opcode01, near 004966F0 and far 00496C90. These handlers perform fan
//! rejection and queue original projected triangles; they do not geometrically
//! clip them. Clipping belongs to the selected renderer callback.
//!
//! A triangle with a corner nearer than the near clip (64) is rejected whole,
//! and its facing is judged from that corner's view coordinates as if they were
//! screen ones, so a wall beside the eye goes missing. Port option: from
//! Vulkan's exact view points it is cut at the clip instead ([`cut`]), but for
//! one of a model the eye is in.

use inf_formats::{ModelFanVertex, ModelFanVertexAttributes, ModelInstructionKind};

use super::{
    clip_or_skip,
    effect::screen_clip,
    flat_sort_depth, projected_vertex, shade_rgb, textured_sort_depth, vertex_depth, vertex_xy,
    NativeProjectedVertex, PrimitiveCallback, PrimitiveCommand, PrimitiveError, PrimitiveHost,
    PrimitiveOutcome, PrimitiveState, PrimitiveTables,
};
use crate::{
    model_context::ModelDispatch, model_execution::ModelPrimitiveRequest,
    render_resources::RenderResource, screen_line::{before_eye, placed},
};

/// Material acquisition happens once, before either mirror pass or any culling.
/// A rejected first triangle ends its instance only when original flag2 is set;
/// flag4 continues testing later triangles. Mirror1 precedes ordinary mirror0.
pub fn prepare_fan<'a, H: PrimitiveHost<'a>>(
    request: &ModelPrimitiveRequest<'_>,
    state: PrimitiveState,
    tables: &PrimitiveTables,
    host: &mut H,
) -> Result<PrimitiveOutcome, PrimitiveError<H::Error>> {
    let ModelInstructionKind::TriangleFan(fan) = &request.instruction.kind else {
        return Err(PrimitiveError::Record(request.instruction.span.start));
    };
    if request.instruction.raw_command as u8 != 1 || fan.vertices.len() < 3 {
        return Err(PrimitiveError::Record(request.instruction.span.start));
    }
    let textured = fan.flags.has_textured_records();
    let material = if textured {
        FanMaterial::Texture(
            host.texture(i32::from(fan.material.global_id))
                .map_err(PrimitiveError::Host)?,
        )
    } else {
        FanMaterial::Flat(
            host.material(i32::from(fan.material.global_id))
                .map_err(PrimitiveError::Host)?,
        )
    };
    let flags = fan.flags.raw();
    let mut outcome = PrimitiveOutcome::default();
    for mirror in (0..=((flags >> 4) & 1)).rev() {
        let first = corner(request, &fan.vertices[0], mirror, textured)?;
        let mut previous = corner(request, &fan.vertices[1], mirror, textured)?;
        let mut remaining_flags = flags;
        for record in &fan.vertices[2..] {
            // 004EBDE0 executes for this corner even if culling then rejects it.
            let current = corner(request, record, mirror, textured)?;
            let triangle = [first, previous, current];
            let passing = passing_eye(request, triangle);
            if remaining_flags & 6 != 0 {
                remaining_flags &= !2;
                let positive = match passing {
                    Some(views) => positive_side(views),
                    None => positive_area([
                        vertex_xy(request, first.index)?,
                        vertex_xy(request, previous.index)?,
                        vertex_xy(request, current.index)?,
                    ]),
                };
                if (u16::from(positive) ^ (remaining_flags & 1)) == mirror {
                    outcome.rejected += 1;
                    if flags & 2 != 0 {
                        break;
                    }
                    previous = current;
                    continue;
                }
            }
            if let Some(views) = passing {
                let placed = cut(request, state, triangle, views)?;
                let commands = outcome.commands;
                for last in 2..placed.len() {
                    let part = [placed[0], placed[last - 1], placed[last]];
                    let clip = part.iter().fold(0, |clip, at| clip | at.vertex.clip);
                    if tables.clip_acceptance[usize::from(clip)] == 0 {
                        continue;
                    }
                    let key = material.sort_depth(part[0].vertex.depth, state.mode, host)?;
                    let command = pack(request, state, material, part, key)?;
                    host.submit(command).map_err(PrimitiveError::Host)?;
                    outcome.commands += 1;
                }
                outcome.rejected += usize::from(outcome.commands == commands);
                previous = current;
                continue;
            }
            let (Some(first_clip), Some(previous_clip), Some(current_clip)) = (
                clip_or_skip(request, first.index)?,
                clip_or_skip(request, previous.index)?,
                clip_or_skip(request, current.index)?,
            ) else {
                // Unprojected dynamic slot: skip the face, keep the walk.
                outcome.rejected += 1;
                previous = current;
                continue;
            };
            let clip = first_clip | previous_clip | current_clip;
            if tables.clip_acceptance[usize::from(clip)] == 0 {
                outcome.rejected += 1;
                previous = current;
                continue;
            }

            let depth = vertex_depth(request, first.index)?;
            // Native captures mode and first depth before renderer virtual+4.
            // The common helpers query sorting on every accepted triangle,
            // including a texture whose lookup returned the native null value.
            let key = material.sort_depth(depth, state.mode, host)?;
            let placed = [
                PlacedCorner::native(request, first)?,
                PlacedCorner::native(request, previous)?,
                PlacedCorner::native(request, current)?,
            ];
            let command = pack(request, state, material, placed, key)?;
            host.submit(command).map_err(PrimitiveError::Host)?;
            outcome.commands += 1;
            previous = current;
        }
    }
    Ok(outcome)
}

#[derive(Clone, Copy)]
enum FanMaterial<'a> {
    Texture(Option<RenderResource<'a>>),
    Flat(u32),
}

impl<'a> FanMaterial<'a> {
    fn sort_depth<H: PrimitiveHost<'a>>(
        self,
        depth: u32,
        mode: u32,
        host: &mut H,
    ) -> Result<u32, PrimitiveError<H::Error>> {
        match self {
            FanMaterial::Texture(texture) => textured_sort_depth(depth, mode, texture, host),
            FanMaterial::Flat(_) => flat_sort_depth(depth, mode, host),
        }
    }
}

#[derive(Clone, Copy)]
struct FanCorner {
    index: usize,
    rgb: [u8; 3],
    uv: Option<[u16; 2]>,
}

/// A corner where it draws: at its slot's own projection, or where [`cut`]
/// put it, at a native screen point and depth, unrounded.
#[derive(Clone, Copy)]
struct PlacedCorner {
    corner: FanCorner,
    vertex: NativeProjectedVertex,
    exact: Option<[f64; 3]>,
}

impl PlacedCorner {
    fn native<E>(
        request: &ModelPrimitiveRequest<'_>,
        corner: FanCorner,
    ) -> Result<Self, PrimitiveError<E>> {
        Ok(Self {
            corner,
            vertex: projected_vertex(request, corner.index)?,
            exact: None,
        })
    }
}

/// Port option: the exact view points (across, up, depth) of a triangle with a
/// corner nearer than the near clip, where Vulkan keeps them and the eye is
/// not in its model.
fn passing_eye(
    request: &ModelPrimitiveRequest<'_>,
    corners: [FanCorner; 3],
) -> Option<[[f64; 3]; 3]> {
    if request.vertices.eye_past() <= 0.0 {
        return None;
    }
    let mut near = false;
    let mut views = [[0.0; 3]; 3];
    for (view, corner) in views.iter_mut().zip(corners) {
        near |= request.vertices.slots().get(corner.index)?.projection.bytes[8]? & 0x40 != 0;
        *view = request
            .vertices
            .exact_view(i16::try_from(corner.index).ok()?)?;
    }
    near.then_some(views)
}

/// [`positive_area`] of a triangle however it passes the eye: which side of
/// its plane the eye is on.
fn positive_side([a, b, c]: [[f64; 3]; 3]) -> bool {
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
        < 0.0
}

/// What lies before the near clip of the triangle at `views`, corner after
/// corner (none, three or four), its texture and shade running on along the
/// cut edges.
fn cut<E>(
    request: &ModelPrimitiveRequest<'_>,
    state: PrimitiveState,
    corners: [FanCorner; 3],
    views: [[f64; 3]; 3],
) -> Result<Vec<PlacedCorner>, PrimitiveError<E>> {
    let pieces: [_; 3] = std::array::from_fn(|at| {
        let FanCorner {
            rgb: [r, g, b], uv, ..
        } = corners[at];
        let [u, v] = uv.unwrap_or_default().map(f64::from);
        (views[at], [r.into(), g.into(), b.into(), u, v])
    });
    before_eye(&pieces)
        .into_iter()
        .enumerate()
        .map(|(own, (at, view, [r, g, b, u, v]))| {
            if let Some(at) = at {
                let native = PlacedCorner::native(request, corners[at])?;
                // One the whole units put before the clip has no screen point.
                if native.vertex.clip & 0x40 == 0 {
                    return Ok(native);
                }
            }
            let corner = FanCorner {
                index: corners[0].index,
                rgb: [r, g, b].map(|channel| channel.round() as u8),
                uv: corners[0]
                    .uv
                    .map(|_| [u, v].map(|axis| axis.round() as u16)),
            };
            Ok(place(state, corner, view, own))
        })
        .collect()
}

/// `corner` at the view point `view`, drawn from the exact point.
fn place(state: PrimitiveState, corner: FanCorner, view: [f64; 3], own: usize) -> PlacedCorner {
    let ([xy, depth], exact) = placed(view, &state.projection, own);
    PlacedCorner {
        corner,
        vertex: NativeProjectedVertex {
            xy,
            depth,
            clip: screen_clip(xy, state.projection.viewport),
            fog: Some(0),
        },
        exact: Some(exact),
    }
}

fn corner<E>(
    request: &ModelPrimitiveRequest<'_>,
    record: &ModelFanVertex,
    mirror: u16,
    textured: bool,
) -> Result<FanCorner, PrimitiveError<E>> {
    let (uv, factors) = match &record.attributes {
        ModelFanVertexAttributes::Textured {
            uv_words,
            lighting_and_end,
        } if textured => (Some(*uv_words), *lighting_and_end),
        ModelFanVertexAttributes::Untextured { lighting_and_end } if !textured => {
            (None, *lighting_and_end)
        }
        _ => return Err(PrimitiveError::Record(request.instruction.span.start)),
    };
    // MOVZX references, including indices above i16::MAX, then XOR parity.
    let index = usize::from(record.vertex.raw() ^ mirror);
    let shade = shade_rgb(request, usize::from(record.lighting_ref.raw() ^ mirror))?;
    let factors = [factors[0] as u8, (factors[0] >> 8) as u8, factors[1] as u8];
    let rgb = std::array::from_fn(|channel| {
        ((u32::from(shade[channel]) * u32::from(factors[channel])) >> 7).min(255) as u8
    });
    Ok(FanCorner { index, rgb, uv })
}

/// 0048FA60: signed16 screen components, wrapping32 products/subtraction, and
/// SETG. A zero or overflowed-negative determinant is not a positive face.
fn positive_area(points: [u32; 3]) -> bool {
    let coordinates = points.map(|word| [i32::from(word as i16), i32::from((word >> 16) as i16)]);
    let [[x0, y0], [x1, y1], [x2, y2]] = coordinates;
    (x1 - x0)
        .wrapping_mul(y2 - y0)
        .wrapping_sub((y1 - y0).wrapping_mul(x2 - x0))
        > 0
}

fn pack<'a, E>(
    request: &ModelPrimitiveRequest<'_>,
    state: PrimitiveState,
    material: FanMaterial<'a>,
    corners: [PlacedCorner; 3],
    depth: u32,
) -> Result<PrimitiveCommand<'a>, PrimitiveError<E>> {
    let textured = matches!(material, FanMaterial::Texture(_));
    let far = request.dispatch == ModelDispatch::Far;
    let (callback, blocks) = match (textured, far) {
        (true, false) => (PrimitiveCallback::TexturedTriangleNear, 5),
        (true, true) => (PrimitiveCallback::TexturedTriangleFar, 5),
        (false, false) => (PrimitiveCallback::FlatTriangleNear, 3),
        (false, true) => (PrimitiveCallback::FlatTriangleFar, 4),
    };
    let mut command = PrimitiveCommand::new(callback, depth, blocks);
    for (index, PlacedCorner { vertex, exact, .. }) in corners.iter().enumerate() {
        command.write_u32(index * 8, vertex.xy);
        command.write_u32(index * 8 + 4, vertex.depth);
        if let Some(exact) = exact {
            command
                .exact_corners
                .push(([vertex.xy, vertex.depth], *exact));
        }
    }
    command.write_u32(0x18, state.mode);
    match material {
        FanMaterial::Texture(texture) => command.write_texture(0x1c, texture),
        FanMaterial::Flat(word) => command.write_u32(0x1c, word),
    }
    for (index, PlacedCorner { corner, .. }) in corners.iter().enumerate() {
        // Only three bytes were initialized in each temporary color DWORD.
        command.write_rgb(0x20 + index * 4, corner.rgb);
        if let Some([u, v]) = corner.uv {
            command.write_u32(0x2c + index * 8, u32::from(u));
            command.write_u32(0x30 + index * 8, u32::from(v));
        }
    }
    if far {
        let color_offset = if textured { 0x44 } else { 0x2c };
        command.write_u32(color_offset, state.far_color);
        for (index, PlacedCorner { corner, vertex, .. }) in corners.iter().enumerate() {
            let fog = vertex.fog.ok_or(PrimitiveError::Unknown {
                field: "vertex fog byte",
                index: corner.index,
            })?;
            command.write_byte(color_offset + 4 + index, fog);
        }
    }
    Ok(command)
}

#[cfg(test)]
#[path = "fan_tests.rs"]
mod tests;
