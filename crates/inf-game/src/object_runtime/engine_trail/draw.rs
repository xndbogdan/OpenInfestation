//! How the engine trail ribbon is drawn: each segment between nodes is one quad,
//! widened across the screen and faded along the trail.
//!
//! 00486B30, the ribbon's +2C. Each segment between consecutive nodes is one
//! quad: both ends are projected through the context's local projection at
//! the context position (0048FE60), widened across the screen direction by a
//! depth-scaled half width and faded along the trail. The packets carry grey
//! corner levels; the far D6 quad 0044EA70 also carries both ends' fog, else
//! it is the near effect quad 0040EF30.

use inf_formats::native_basis::isqrt_48efc0;
use thiserror::Error;

use crate::model_primitives::{
    PrimitiveCallback, PrimitiveCommand, TextureSortError, TextureSortIdentity,
};
use crate::model_projection::ModelProjectionBackend;
use crate::model_vertices::{ModelVertexInput, ModelVertexProjection, ModelVertexProjector};
use crate::object_runtime::{ObjectArena, ObjectError, ObjectId};
use crate::render_resources::{RenderResource, RenderResourceData, RenderResourceError};
use crate::screen_line::{line_parts, near_fade, WHOLE};

#[cfg(test)]
mod tests;

/// One packed corner: XY WORDs and the sign-extended low WORD of its depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RibbonCorner {
    pub xy: u32,
    pub depth: i32,
}

/// One quad of an engine trail ribbon, with the choice of near or far draw routine.
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonQuad {
    /// 0044EA70 when either end carries fog, else 0040EF30.
    pub far: bool,
    /// The ends' average depth, before material sorting.
    pub depth: u32,
    /// Native order: previous - offset, current - offset, current + offset,
    /// previous + offset (+00..+1F).
    pub corners: [RibbonCorner; 4],
    /// Grey levels at +28, +2C, +30 and +34, each stored as R, G and B.
    pub levels: [u8; 4],
    /// +3C..+3F of a far quad: previous, current, current, previous.
    pub fog: [u8; 4],
    /// Port option: how far along its segment it starts and ends, where the
    /// segment is cut ([`RibbonDrawInput::whole`]).
    pub along: Option<[f32; 2]>,
}

/// The ways ribbon draw can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RibbonDrawError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Engine trail ribbon ... divides by its zero kept length +54.
    #[error("engine trail ribbon {0:?} divides by its zero kept length +54")]
    ZeroLength(ObjectId),
    /// Engine trail ribbon ... divides by a zero screen length.
    #[error("engine trail ribbon {0:?} divides by a zero screen length")]
    ZeroScreenLength(ObjectId),
    /// Engine trail ribbon ... reads unwritten projection byte value.
    #[error("engine trail ribbon {0:?} reads unwritten projection byte {1}")]
    UnwrittenProjection(ObjectId, usize),
}

/// [0053C568], the packets' mode word; it also picks the sorting selector.
pub const RIBBON_MODE_0053C568: u32 = 0x0053_c568;

impl RibbonQuad {
    /// 00486F7A..00486FFD (far) and 004870CF..00487134 (near): four
    /// blocks for both kinds, although the near consumer reads three.
    pub fn command<'r>(
        &self,
        sort: u32,
        mode: u32,
        texture: Option<RenderResource<'r>>,
        far_color: u32,
    ) -> PrimitiveCommand<'r> {
        let callback = if self.far {
            PrimitiveCallback::D6QuadFar
        } else {
            PrimitiveCallback::EffectQuadNear
        };
        let mut command = PrimitiveCommand::new(callback, sort, 4);
        for (index, corner) in self.corners.iter().enumerate() {
            command.write_u32(index * 8, corner.xy);
            command.write_u32(index * 8 + 4, corner.depth as u32);
        }
        command.write_u32(0x20, mode);
        command.write_texture(0x24, texture);
        for (index, level) in self.levels.iter().enumerate() {
            command.write_rgb(0x28 + index * 4, [*level; 3]);
        }
        if self.far {
            command.write_u32(0x38, far_color);
            for (index, fog) in self.fog.iter().enumerate() {
                command.write_byte(0x3c + index, *fog);
            }
        }
        command.part = self.along.map(|along| Box::new([along, [0.0, 1.0]]));
        command
    }
}

/// The ways ribbon sort can fail.
#[derive(Debug, Error)]
pub enum RibbonSortError<E> {
    /// Passed up unchanged from `RenderResourceError`.
    #[error(transparent)]
    Resource(#[from] RenderResourceError),
    /// Passed up unchanged from `TextureSortError`.
    #[error(transparent)]
    Sort(#[from] TextureSortError),
    /// Ribbon sort identity failed (the underlying error is carried along).
    #[error("ribbon sort identity failed: {0}")]
    Host(E),
}

/// 00486EC7..00486F48: with material sorting and a texture, the average
/// depth becomes its translucent half or the descriptor's opaque key. The
/// selector byte sits at the entry + (mode & 1).
pub fn ribbon_sort_key<'r, E>(
    depth: u32,
    mode: u32,
    texture: Option<RenderResource<'r>>,
    sorting: bool,
    identity: impl FnOnce(RenderResource<'r>) -> Result<TextureSortIdentity, E>,
) -> Result<u32, RibbonSortError<E>> {
    let Some(texture) = texture.filter(|_| sorting) else {
        return Ok(depth);
    };
    let RenderResourceData::Sprite(entry) = texture.data else {
        return Err(RenderResourceError::Registration {
            request: texture.request,
        }
        .into());
    };
    let selector = if mode & 1 == 0 {
        entry.selectors.mode0
    } else {
        entry.selectors.mode1
    };
    ribbon_sort_word(
        depth,
        selector,
        |selector| {
            entry
                .variants
                .get(usize::from(selector))
                .map(|variant| variant.flags.raw())
                .ok_or(RenderResourceError::Registration {
                    request: texture.request,
                })
        },
        || identity(texture),
    )
}

/// The decision itself: selector FF or variant flags 39 keep the
/// translucent half `(depth >> 1) + C0000000`; otherwise the descriptor's
/// opaque sort word.
pub fn ribbon_sort_word<E>(
    depth: u32,
    selector: u8,
    flags: impl FnOnce(u8) -> Result<u16, RenderResourceError>,
    identity: impl FnOnce() -> Result<TextureSortIdentity, E>,
) -> Result<u32, RibbonSortError<E>> {
    let translucent = (depth >> 1).wrapping_add(0xc000_0000);
    if selector == 255 || flags(selector)? & 0x39 != 0 {
        return Ok(translucent);
    }
    Ok(identity()
        .map_err(RibbonSortError::Host)?
        .sort_word(selector)?)
}

/// The context fields 00486B30 reads.
pub struct RibbonDrawInput {
    /// Context+50's projection with 0048FE60's transform at the context
    /// position: identity object basis, current view.
    pub projector: ModelProjectionBackend,
    /// Context+04/+08/+0C low WORDs, subtracted from each node as WORDs.
    pub origin: [u16; 3],
    /// Context+38, the horizontal focal length that scales the width.
    pub focal_x: i32,
    /// Port option, under Vulkan: a segment that comes near the eye goes on up
    /// to it and fades out there ([`line_parts`]), where retail leaves it out
    /// whole once an end is nearer than 64.
    pub whole: bool,
}

struct Projected {
    xy: u32,
    depth: i32,
    clip: u8,
    fog: Option<u8>,
    /// Its exact view point, under [`RibbonDrawInput::whole`].
    view: Option<[f64; 3]>,
}

impl ObjectArena {
    /// 00486B62: the H3 sprite slot by +44.
    pub fn engine_trail_texture_slot(&self, ribbon: ObjectId) -> Result<i32, ObjectError> {
        Ok(match self.engine_trail(ribbon)?.word_44 as i16 {
            0 => 0x29d,
            1 => 0x38b,
            _ => 1,
        })
    }

    /// The quads 00486B30 submits, in order. A list without a second node
    /// draws nothing.
    pub fn engine_trail_draw_quads(
        &self,
        ribbon: ObjectId,
        input: &mut RibbonDrawInput,
    ) -> Result<Vec<RibbonQuad>, RibbonDrawError> {
        let state = self.engine_trail(ribbon)?;
        let nodes = &state.nodes;
        if nodes.len() < 2 {
            return Ok(Vec::new());
        }
        let total = state.dword_54 as i32;
        let projector = input.projector;
        let projection = projector.projection;
        let mut project = |point: [u16; 3]| -> Result<Projected, RibbonDrawError> {
            let local = std::array::from_fn(|axis| {
                i32::from(point[axis].wrapping_sub(input.origin[axis]) as i16)
            });
            let mut output = ModelVertexProjection::default();
            let depth = match input
                .projector
                .project(ModelVertexInput::Local(local), &mut output)
            {
                Ok(depth) => depth as i32,
                Err(error) => match error {},
            };
            Ok(Projected {
                xy: output
                    .read_u32(0)
                    .ok_or(RibbonDrawError::UnwrittenProjection(ribbon, 0))?,
                depth,
                clip: output.bytes[8].ok_or(RibbonDrawError::UnwrittenProjection(ribbon, 8))?,
                fog: output.bytes[9],
                view: if input.whole {
                    let exact = point.map(f64::from);
                    input
                        .projector
                        .exact_view_point(ModelVertexInput::World([0; 3]), exact)
                } else {
                    None
                },
            })
        };
        let mut previous = project(nodes[0].point)?;
        // 00486C81 adds the head's length before the loop, and the first
        // iteration adds it again before it advances.
        let mut walked = i32::from(nodes[0].length);
        let mut previous_level = 0x80;
        let mut previous_factor = 0;
        let mut offset = [0_u16; 2];
        let mut quads = Vec::new();
        for index in 0..nodes.len() - 1 {
            walked = walked.wrapping_add(i32::from(nodes[index].length));
            let previous_offset = offset;
            if total == 0 {
                return Err(RibbonDrawError::ZeroLength(ribbon));
            }
            let level = (0x80 - walked.wrapping_mul(130) / total).max(0);
            let current = project(nodes[index + 1].point)?;
            let factor = if walked < total {
                (total.wrapping_sub(walked) << 7) / total + 1
            } else {
                1
            };
            let half = if current.depth > 0 {
                (input.focal_x.wrapping_mul(factor) / current.depth + 1).min(200)
            } else {
                200
            };
            // The screen direction turned a quarter: (previous Y - current Y,
            // current X - previous X), scaled to the half width.
            let across = (previous.xy >> 16).wrapping_sub(current.xy >> 16) as u16 as i16;
            let along = current.xy.wrapping_sub(previous.xy) as u16 as i16;
            offset = [across as u16, along as u16];
            let squared = i32::from(across)
                .wrapping_mul(i32::from(across))
                .wrapping_add(i32::from(along).wrapping_mul(i32::from(along)));
            if squared != 0 {
                let length = isqrt_48efc0(squared) as i32;
                if length == 0 {
                    return Err(RibbonDrawError::ZeroScreenLength(ribbon));
                }
                offset = [
                    (i32::from(across).wrapping_mul(half) / length) as u16,
                    (i32::from(along).wrapping_mul(half) / length) as u16,
                ];
            }
            let near = previous
                .view
                .zip(current.view)
                .filter(|(one, other)| one[2].min(other[2]) < WHOLE);
            let drawn = (previous.clip | current.clip) != 0
                && previous.depth > 0x40
                && current.depth > 0x40;
            if let Some((one, other)) = near {
                let run =
                    |from: i32, to: i32, share: f64| f64::from(from) + share * f64::from(to - from);
                let mut before = previous_offset.map(|axis| f64::from(axis as i16));
                offset = [0; 2];
                for [(from, start), (to, end)] in line_parts([one, other], &projection) {
                    let [across, along] = [start[1] - end[1], end[0] - start[0]];
                    let length = across.hypot(along).max(f64::MIN_POSITIVE);
                    let side = |share: f64, depth: f64| {
                        let wide = run(previous_factor, factor, share);
                        let half = (f64::from(input.focal_x) * wide / depth + 1.0).min(200.0);
                        [across, along].map(|axis| axis * half / length)
                    };
                    if from != 0.0 {
                        before = side(from, start[2]);
                    }
                    let after = side(to, end[2]);
                    let corner = |[x, y, depth]: [f64; 3], [across, along]: [f64; 2], sign: f64| {
                        let whole = |axis: f64| axis.round().clamp(-32766.0, 32766.0) as i32 as u16;
                        RibbonCorner {
                            xy: u32::from(whole(x + sign * across))
                                | (u32::from(whole(y + sign * along)) << 16),
                            depth: depth.round() as i32,
                        }
                    };
                    let fog = [start, end]
                        .map(|point| projector.fog(point[2] as i32).max(near_fade(point[2])));
                    let levels = [from, to].map(|share| run(previous_level, level, share) as u8);
                    quads.push(RibbonQuad {
                        far: true,
                        depth: (0.5 * (start[2] + end[2])) as u32,
                        corners: [
                            corner(start, before, -1.0),
                            corner(end, after, -1.0),
                            corner(end, after, 1.0),
                            corner(start, before, 1.0),
                        ],
                        levels: [levels[0], levels[1], levels[1], levels[0]],
                        fog: [fog[0], fog[1], fog[1], fog[0]],
                        along: Some([from as f32, to as f32]),
                    });
                    before = after;
                    offset = after.map(|axis| axis.round() as i32 as u16);
                }
            } else if drawn {
                let fog = [previous.fog, current.fog];
                let [Some(previous_fog), Some(current_fog)] = fog else {
                    return Err(RibbonDrawError::UnwrittenProjection(ribbon, 9));
                };
                let corner = |xy: u32, offset: [u16; 2], sign: bool, depth: i32| {
                    let apply = |value: u16, delta: u16| {
                        if sign {
                            value.wrapping_add(delta)
                        } else {
                            value.wrapping_sub(delta)
                        }
                    };
                    RibbonCorner {
                        xy: u32::from(apply(xy as u16, offset[0]))
                            | (u32::from(apply((xy >> 16) as u16, offset[1])) << 16),
                        depth: i32::from(depth as i16),
                    }
                };
                quads.push(RibbonQuad {
                    far: (previous_fog | current_fog) != 0,
                    depth: (previous.depth.wrapping_add(current.depth) / 2) as u32,
                    corners: [
                        corner(previous.xy, previous_offset, false, previous.depth),
                        corner(current.xy, offset, false, current.depth),
                        corner(current.xy, offset, true, current.depth),
                        corner(previous.xy, previous_offset, true, previous.depth),
                    ],
                    levels: [
                        previous_level as u8,
                        level as u8,
                        level as u8,
                        previous_level as u8,
                    ],
                    fog: [previous_fog, current_fog, current_fog, previous_fog],
                    along: None,
                });
            }
            previous = current;
            previous_level = level;
            previous_factor = factor;
        }
        Ok(quads)
    }
}
