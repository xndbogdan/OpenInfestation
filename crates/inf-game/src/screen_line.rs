//! Port option, under Vulkan: a line in the world (a barrier's beam, a
//! model's edge, a trail) drawn on the screen as the line it is, all of it
//! that lies before the eye. Retail joins a line's two ends on the screen,
//! and so leaves it out once either lies behind the eye. The same for a flat
//! piece (a wall's triangle, a dome's quad), which retail leaves out with one
//! corner behind the eye ([`before_eye`]).

use crate::{
    model_context::ModelProjection,
    model_primitives::{PrimitiveCallback, PrimitiveCommand},
    render_resources::RenderResource,
};

/// Where a line that passes the eye is cut (retail's near clip), and from how
/// far on it shows whole: between the two one of light fades, so that no cut
/// end stands in the view.
pub(crate) const NEAREST: f64 = 64.0;
pub(crate) const WHOLE: f64 = 192.0;

/// How much of its light a line of light loses at `depth`, as a far quad's
/// fog byte takes it: all of it where the line is cut.
pub(crate) fn near_fade(depth: f64) -> u8 {
    (255.0 * (WHOLE - depth) / (WHOLE - NEAREST)) as u8
}

/// What lies before [`NEAREST`] of a flat piece with `corners`, each a view
/// point (across, up, depth) and what runs evenly over the piece between them
/// (its shade, its sprite's coordinates), corner after corner: nothing, or one
/// corner more at the most. With each, which of `corners` it is, where it is
/// none of the cut's.
pub(crate) fn before_eye<const N: usize>(
    corners: &[([f64; 3], [f64; N])],
) -> Vec<(Option<usize>, [f64; 3], [f64; N])> {
    let mut kept = Vec::with_capacity(corners.len() + 1);
    for (at, &(to, to_runs)) in corners.iter().enumerate() {
        let (from, from_runs) = corners[(at + corners.len() - 1) % corners.len()];
        if (from[2] < NEAREST) != (to[2] < NEAREST) {
            let share = (NEAREST - from[2]) / (to[2] - from[2]);
            let mix = |from: f64, to: f64| from + share * (to - from);
            kept.push((
                None,
                [mix(from[0], to[0]), mix(from[1], to[1]), NEAREST],
                std::array::from_fn(|run| mix(from_runs[run], to_runs[run])),
            ));
        }
        if to[2] >= NEAREST {
            kept.push((Some(at), to, to_runs));
        }
    }
    kept
}

/// Where the view point `[x, y, depth]` draws: the native screen point and
/// depth, unrounded, and before them the packed whole ones a packet names
/// them by. Each of a triangle's corners has a depth word of its `own`, so
/// that none is taken for another.
pub(crate) fn placed(
    [x, y, depth]: [f64; 3],
    projection: &ModelProjection,
    own: usize,
) -> ([u32; 2], [f64; 3]) {
    let [focal, centre] = [projection.focal, projection.center].map(|axes| axes.map(f64::from));
    let exact = [
        centre[0] + focal[0] * x / depth,
        centre[1] - focal[1] * y / depth,
        depth,
    ];
    let [whole_x, whole_y] =
        [exact[0], exact[1]].map(|axis| axis.round().clamp(-32766.0, 32766.0) as i32);
    let xy = u32::from(whole_x as u16) | (u32::from(whole_y as u16) << 16);
    ([xy, depth as u32 + own as u32], exact)
}

/// A point of a line: how far from its first end to its second it lies, and
/// where it draws: its native screen point and depth, unrounded.
pub(crate) type LinePoint = (f64, [f64; 3]);

/// What the line from the first of `ends` (view points: across, up, depth) to
/// the second shows of itself: all of it before [`NEAREST`], parted at
/// [`WHOLE`], each part from its end nearer the first to its other.
pub(crate) fn line_parts(
    ends: [[f64; 3]; 2],
    projection: &ModelProjection,
) -> impl Iterator<Item = [LinePoint; 2]> {
    let [focal, centre] = [projection.focal, projection.center].map(|axes| axes.map(f64::from));
    let at = move |share: f64| -> [f64; 3] {
        std::array::from_fn(|axis| ends[0][axis] + share * (ends[1][axis] - ends[0][axis]))
    };
    let share_at = |depth: f64| ((depth - ends[0][2]) / (ends[1][2] - ends[0][2])).clamp(0.0, 1.0);
    let mut cuts = [0.0, 1.0, share_at(NEAREST), share_at(WHOLE)];
    // A line as deep all along divides by none: its cuts sort last.
    cuts.sort_by(f64::total_cmp);
    [[cuts[0], cuts[1]], [cuts[1], cuts[2]], [cuts[2], cuts[3]]]
        .into_iter()
        .filter(move |[from, to]| from < to && at(0.5 * (from + to))[2] > NEAREST)
        .map(move |part| {
            part.map(|share| {
                let [x, y, depth] = at(share);
                let depth = depth.max(NEAREST);
                let screen = [
                    centre[0] + focal[0] * x / depth,
                    centre[1] - focal[1] * y / depth,
                    depth,
                ];
                (share, screen)
            })
        })
}

/// A quad of a part of a line, or of one side of it.
pub(crate) struct LineQuad {
    /// One end's one side, the other end's, its other side and the first
    /// end's: native screen points and depths, unrounded.
    pub corners: [[f64; 3]; 4],
    /// How far along the line those two ends are.
    pub along: [f64; 2],
    /// How far from the line's one side to the other the two sides are.
    pub across: [f64; 2],
}

impl LineQuad {
    /// Its effect quad: a far one with the two ends' `fog`, else a near one.
    pub fn command<'r>(
        &self,
        sort: u32,
        mode: u32,
        texture: RenderResource<'r>,
        effect_color: u32,
        far: Option<(u32, [u8; 2])>,
    ) -> PrimitiveCommand<'r> {
        let mut command = match far {
            Some(_) => PrimitiveCommand::new(PrimitiveCallback::EffectQuadFar, sort, 4),
            None => PrimitiveCommand::new(PrimitiveCallback::EffectQuadNear, sort, 3),
        };
        for (index, corner) in self.corners.into_iter().enumerate() {
            let [x, y, depth] = corner.map(|axis| axis.round() as i32);
            let whole = [
                u32::from(x as u16) | (u32::from(y as u16) << 16),
                depth as u32,
            ];
            command.write_u32(index * 8, whole[0]);
            command.write_u32(index * 8 + 4, whole[1]);
            command.exact_corners.push((whole, corner));
        }
        command.write_u32(0x20, mode);
        command.write_texture(0x24, Some(texture));
        command.write_u32(0x28, effect_color);
        if let Some((far_color, [from, to])) = far {
            command.write_u32(0x2c, far_color);
            for (index, fog) in [from, to, to, from].into_iter().enumerate() {
                command.write_byte(0x30 + index, fog);
            }
        }
        command.part = Some(Box::new(
            [self.along, self.across].map(|ends| ends.map(|share| share as f32)),
        ));
        command
    }
}
