//! The directions the tracer lights a model's corners along.
//!
//! *Approximation, traced only* (docs/re/PIXEL_RUNTIME.md). A model stores a
//! direction for each corner, often one for all the walls that meet there.
//! Retail lights the corners alone and spreads that light between them, so a
//! direction pointing behind one of its walls only darkens a corner of it.
//! The tracer lights every point of a wall along the directions round it:
//! there it showed rings, halves and hard-edged wedges of light (the alien
//! base's yard, the factories' lamp walls, the sandbag walls).
//!
//! So such a direction is turned until it stands in front of the wall, for
//! all walls alike that meet there at shallow angles: the light runs on over
//! the edges between them as before. Over a hard edge it breaks anyway, so a
//! wall beyond one is not turned along.
//!
//! And a surface whose walls mostly are flat, their directions leaning over
//! their edges and not round a curve, is marked: the shadow rays leave its
//! walls themselves, not the curve such directions would tell of. Its walls
//! are lit along directions turned most of the way to their own, as one in the
//! shade, lit like the roof above it, shone blue with the sky (the factories'
//! domes): all by the same share, or two panels nearly flush would be lit
//! unlike.
//!
//! All this comes from the model's own shape at rest, so nothing changes from
//! frame to frame; what a model moves at run time (a walker's legs) keeps its
//! stored directions.

use std::{cell::RefCell, rc::Rc};

use inf_formats::{ModelDiagnosticProjection, ModelDiagnosticRequest, ModelEntry};

use crate::{
    crystal_flares::{cross, dot},
    fast_hash::FastMap,
    scene_capture::traced_face,
};

/// Where a corner's direction leans less than the first out of a wall (1:
/// straight out, below 0: behind it), it is turned: until it stands in front
/// of the wall, and from the second to the third by degrees to the mean of
/// the ways the wall faces there.
const TURNED: [f32; 3] = [-0.05, -0.1, -0.25];
/// How much of the way to a flat surface's wall the directions that light it
/// are turned. Wholly, each wall would shine or darken as one; by half, they
/// showed wedges still.
const FLAT_TURN: f32 = 0.7;
/// How far in front of its walls a turned one stands at least.
const CLEAR: f32 = 0.02;
/// Walls whose ways differ by less than this cosine's angle, 60 degrees, are
/// turned together.
const SHALLOW: f32 = 0.5;
/// A wall is flat where a corner's direction leans out of it less than this,
const ALONG: f32 = 0.15;
/// or one stands straight out of it and another far off.
const STRAIGHT_AND_FAR: [f32; 2] = [0.94, 0.39];
/// The share of a surface's area its flat walls hold for it to be flat.
const FLAT_SHARE: f32 = 0.4;

type Point = [i32; 3];
/// A direction in the model's frame, 4096 long as the file's are; zero for a
/// corner without one, which the tracer lights straight out of its wall.
type Stored = [i16; 3];

/// How the tracer lights one face.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FaceDirections {
    /// Each corner's direction.
    pub(crate) corners: Vec<Stored>,
    /// Its surface is flat ([`crate::scene_feed::SceneTriangle::flat_wall`]).
    pub(crate) flat_wall: bool,
}

/// How the tracer lights a model's faces, by their commands' places in the
/// model and whether mirrored; the rest as they are stored.
#[derive(Debug, Default)]
pub(crate) struct CornerDirections(FastMap<(usize, bool), FaceDirections>);

impl CornerDirections {
    /// `model`'s, worked out once for its bytes in `source`; none where it
    /// keeps all it stores.
    pub(crate) fn of(model: &ModelEntry, source: &[u8]) -> Option<Rc<Self>> {
        type Known = (Box<[u8]>, Option<Rc<CornerDirections>>);
        thread_local! {
            static KNOWN: RefCell<FastMap<u16, Known>> = RefCell::default();
        }
        let bytes = model.span.get(source)?;
        KNOWN.with_borrow_mut(|known| {
            let known = known.entry(model.identity.global_index).or_default();
            if *known.0 != *bytes {
                let _scope = crate::cpu_profile::scope("models: corner directions");
                let directions = settled(walls(model, source));
                *known = (
                    bytes.into(),
                    (!directions.is_empty()).then(|| Rc::new(Self(directions))),
                );
            }
            known.1.clone()
        })
    }

    /// Those of the face the command at `place` in the model draws.
    pub(crate) fn face(&self, place: usize, mirrored: bool) -> Option<&FaceDirections> {
        self.0.get(&(place, mirrored))
    }
}

/// A face whose corners are lit along directions of their own.
struct Wall {
    face: (usize, bool),
    points: Vec<Point>,
    /// Each corner's stored direction.
    lit: Vec<Stored>,
    /// At each corner, the ways the triangles there face, whichever way the
    /// tracer cuts the wall.
    faces: Vec<Vec<[f32; 3]>>,
    area: f32,
    /// All its corners' directions point behind it.
    backward: bool,
}

impl Wall {
    /// The face with corners at `points`, stored directions `lit`, and seen
    /// from one side alone, if any (`reversed`: its corners run round it the
    /// other way there).
    fn new(
        face: (usize, bool),
        points: Vec<Point>,
        lit: Vec<Stored>,
        reversed: Option<bool>,
    ) -> Option<Self> {
        let count = points.len();
        let mut cuts: Vec<[usize; 3]> = (1..count - 1).map(|k| [0, k, k + 1]).collect();
        if count == 4 {
            cuts.extend([[1, 2, 3], [1, 3, 0]]);
        }
        let turn = if reversed == Some(true) { -0.5 } else { 0.5 };
        let across = cuts.iter().map(|&[a, b, c]| {
            let [ab, ac] = [b, c].map(|to| offset(points[a], points[to]));
            cross(ab, ac).map(|axis| axis * turn)
        });
        let across: Vec<[f32; 3]> = across.collect();
        let area = across[..count - 2]
            .iter()
            .map(|side| dot(*side, *side).sqrt())
            .sum();
        let whole = unit(sum(&across[..count - 2]))?;
        let mut faces = vec![Vec::new(); count];
        for (cut, side) in cuts.iter().zip(&across) {
            let side = unit(*side).unwrap_or(whole);
            let side = if dot(side, whole) < 0.0 {
                opposite(side)
            } else {
                side
            };
            for &corner in cut {
                faces[corner].push(side);
            }
        }
        let mut wall = Self {
            face,
            points,
            lit,
            faces,
            area,
            backward: false,
        };
        // One seen from both sides faces where its corners' directions do.
        if reversed.is_none() && wall.leans().iter().sum::<f32>() < 0.0 {
            wall.faces
                .iter_mut()
                .flatten()
                .for_each(|side| *side = opposite(*side));
        }
        wall.backward = wall.leans().iter().all(|lean| *lean < TURNED[1]);
        Some(wall)
    }

    /// How far its corners' directions lean out of the triangles there: 1
    /// straight out, below 0 behind them.
    fn leans(&self) -> Vec<f32> {
        let corners = self.lit.iter().zip(&self.faces);
        let lit = corners.filter_map(|(lit, faces)| Some((direction(*lit)?, faces)));
        lit.flat_map(|(lit, faces)| faces.iter().map(move |side| dot(lit, *side)))
            .collect()
    }

    fn is_flat(&self) -> bool {
        let mut leans = self.leans();
        if self.backward {
            leans.iter_mut().for_each(|lean| *lean = -*lean);
        }
        leans.extend(self.lit.contains(&[0; 3]).then_some(1.0));
        let [straight, far] = STRAIGHT_AND_FAR;
        leans.iter().any(|lean| *lean < ALONG)
            || leans.iter().any(|lean| lean.abs() > straight)
                && leans.iter().any(|lean| lean.abs() < far)
    }
}

/// The faces of `model` lit along more than one direction, both of a
/// mirrored pair, whose corners' places its shape at rest tells.
fn walls(model: &ModelEntry, source: &[u8]) -> Vec<Wall> {
    let ModelDiagnosticProjection::Ready(shape) =
        inf_formats::analyze_model_diagnostic(ModelDiagnosticRequest::unconditioned(model))
    else {
        return Vec::new();
    };
    // A slot written anew between two faces has no one place.
    let mut places: FastMap<u16, Option<Point>> = FastMap::default();
    for vertex in &shape.vertices {
        let place = places
            .entry(vertex.slot.raw())
            .or_insert(Some(vertex.position));
        *place = place.filter(|place| *place == vertex.position);
    }
    // As the model's lighting reads them (`model_lighting.rs`).
    let [single_end, end] = model.header.shade_ranges;
    let stored = |slot: u16| -> Option<Stored> {
        let mirrored = slot & 1 != 0;
        if slot >= end || (mirrored && slot < single_end) {
            return None;
        }
        let lit = model.normals.get(usize::from(slot / 2).checked_sub(1)?)?;
        let x = if mirrored {
            lit.x.wrapping_neg()
        } else {
            lit.x
        };
        // Equal directions are stored at different lengths.
        Some(direction([x, lit.y, lit.z]).map_or([0; 3], as_stored))
    };
    let name = model.name.as_ref().and_then(|name| name.raw(source));
    let mut walls = Vec::new();
    for instruction in &model.program.instructions {
        let Some(face) = traced_face(instruction, name) else {
            continue;
        };
        if face.slots.len() < 3 || face.lighting.iter().all(|slot| *slot == face.lighting[0]) {
            continue;
        }
        for mirrored in [false, true].into_iter().take(1 + usize::from(face.mirror)) {
            let raw = |slot: &inf_formats::ModelSlotRef| slot.raw() ^ u16::from(mirrored);
            let points = face
                .slots
                .iter()
                .map(|slot| *places.get(&raw(slot))?)
                .collect();
            let lit = face.lighting.iter().map(|slot| stored(raw(slot))).collect();
            let (Some(points), Some(lit)) = (points, lit) else {
                continue;
            };
            let reversed = face.one_sided.map(|reversed| reversed != mirrored);
            let place = instruction.span.start - model.span.start;
            walls.extend(Wall::new((place, mirrored), points, lit, reversed));
        }
    }
    walls
}

/// How to light those of `walls` that need other directions than they store,
/// or whose surface is flat.
fn settled(walls: Vec<Wall>) -> FastMap<(usize, bool), FaceDirections> {
    let mut shared: FastMap<(Point, Stored), Vec<(usize, usize)>> = FastMap::default();
    for (index, wall) in walls.iter().enumerate() {
        let corners = wall.points.iter().zip(&wall.lit).enumerate();
        for (corner, (point, lit)) in corners.filter(|(_, (_, lit))| **lit != [0; 3]) {
            shared
                .entry((*point, *lit))
                .or_default()
                .push((index, corner));
        }
    }
    // The walls that share a corner and its direction are one surface, known
    // by its first wall.
    let mut surface: Vec<usize> = (0..walls.len()).collect();
    let first = |surface: &[usize], mut wall: usize| {
        while surface[wall] != wall {
            wall = surface[wall];
        }
        wall
    };
    for pair in shared.values().flat_map(|users| users.windows(2)) {
        let [a, b] = [pair[0], pair[1]].map(|(wall, _)| first(&surface, wall));
        surface[a.max(b)] = a.min(b);
    }
    let mut areas = vec![[0.0; 2]; walls.len()];
    for (index, wall) in walls.iter().enumerate() {
        let [whole, flat] = &mut areas[first(&surface, index)];
        *whole += wall.area;
        *flat += if wall.is_flat() { wall.area } else { 0.0 };
    }
    let flat = |wall: usize| {
        let [whole, flat] = areas[first(&surface, wall)];
        flat >= whole * FLAT_SHARE
    };
    let mut corners: Vec<Vec<Stored>> = walls.iter().map(|wall| wall.lit.clone()).collect();
    for ((_, lit), users) in &shared {
        let Some(lit) = direction(*lit) else {
            continue;
        };
        let flat = flat(users[0].0);
        // The tracer lights a round surface's backward wall, a thin shell's
        // other side, from behind. A flat one's is lit as those beside it.
        let faces = users.iter().map(|&(wall, corner)| {
            let from_behind = walls[wall].backward && !flat;
            let faces = walls[wall].faces[corner].iter().copied();
            faces
                .map(|side| if from_behind { opposite(side) } else { side })
                .collect()
        });
        let faces: Vec<Vec<[f32; 3]>> = faces.collect();
        for group in together(&faces) {
            let all: Vec<[f32; 3]> = group
                .iter()
                .flat_map(|user| faces[*user].iter().copied())
                .collect();
            let shared = turned(lit, &all);
            for user in group {
                // Walls going round too far to share one get each its own.
                let mut own = shared.or_else(|| turned(lit, &faces[user]));
                if flat {
                    own = toward(own.unwrap_or(lit), &faces[user], FLAT_TURN).or(own);
                }
                if let Some(own) = own {
                    let (wall, corner) = users[user];
                    corners[wall][corner] = as_stored(own);
                }
            }
        }
    }
    let lights = walls.iter().zip(corners).enumerate();
    let lights = lights.filter_map(|(index, (wall, mut corners))| {
        let flat_wall = flat(index);
        if !flat_wall && corners == wall.lit {
            return None;
        }
        if wall.backward && !flat_wall {
            corners
                .iter_mut()
                .for_each(|lit| *lit = lit.map(i16::wrapping_neg));
        }
        Some((wall.face, FaceDirections { corners, flat_wall }))
    });
    lights.collect()
}

/// The walls at a corner (`faces`: the ways each one's triangles there face)
/// in groups that meet at shallow angles, one after the other.
fn together(faces: &[Vec<[f32; 3]>]) -> Vec<Vec<usize>> {
    let mut left: Vec<usize> = (0..faces.len()).collect();
    let mut groups = Vec::new();
    while let Some(first) = left.pop() {
        let mut group = vec![first];
        let mut next = 0;
        while let Some(&wall) = group.get(next) {
            let shallow =
                |side: &[f32; 3]| faces[wall].iter().any(|own| dot(*own, *side) >= SHALLOW);
            let (near, far): (Vec<_>, _) = left
                .into_iter()
                .partition(|other: &usize| faces[*other].iter().any(shallow));
            group.extend(near);
            left = far;
            next += 1;
        }
        groups.push(group);
    }
    groups
}

/// The direction that lights a corner of walls lit along `lit` together
/// (`faces`: the ways their triangles there face), turned as [`TURNED`] tells;
/// none where it leans out of them far enough, or they face too far apart to
/// share one.
fn turned(lit: [f32; 3], faces: &[[f32; 3]]) -> Option<[f32; 3]> {
    let ([kept, some, most], lean) = (TURNED, least(lit, faces));
    if lean >= kept {
        return None;
    }
    toward(lit, faces, ((lean - some) / (most - some)).clamp(0.0, 1.0))
}

/// `lit` in front of `faces`, turned `share` of the way to the mean of the ways
/// they face; none where they face too far apart to share one.
fn toward(lit: [f32; 3], faces: &[[f32; 3]], share: f32) -> Option<[f32; 3]> {
    let mean = unit(sum(faces)).filter(|mean| least(*mean, faces) >= CLEAR)?;
    let near = (share < 1.0)
        .then(|| in_front(lit, faces))
        .flatten()
        .unwrap_or(mean);
    unit(std::array::from_fn(|axis| {
        near[axis] + (mean[axis] - near[axis]) * share
    }))
}

/// The direction nearest `lit` that stands in front of all `faces`; none
/// where they face too far apart for one.
fn in_front(mut lit: [f32; 3], faces: &[[f32; 3]]) -> Option<[f32; 3]> {
    for _ in 0..64 {
        let leans = faces.iter().map(|side| (dot(lit, *side), *side));
        let (lean, side) = leans.min_by(|a, b| a.0.total_cmp(&b.0))?;
        if lean >= CLEAR - 1.0e-3 {
            return Some(lit);
        }
        let moved = std::array::from_fn(|axis| lit[axis] + side[axis] * (CLEAR - lean));
        lit = unit(moved).filter(|_| dot(moved, moved) > 0.0025)?;
    }
    None
}

/// How far `lit` leans out of the `faces` it leans least out of.
fn least(lit: [f32; 3], faces: &[[f32; 3]]) -> f32 {
    faces
        .iter()
        .map(|side| dot(lit, *side))
        .fold(f32::MAX, f32::min)
}

fn offset(from: Point, to: Point) -> [f32; 3] {
    std::array::from_fn(|axis| (to[axis] - from[axis]) as f32)
}

fn sum(directions: &[[f32; 3]]) -> [f32; 3] {
    directions.iter().fold([0.0; 3], |sum, own| {
        std::array::from_fn(|axis| sum[axis] + own[axis])
    })
}

fn opposite(direction: [f32; 3]) -> [f32; 3] {
    direction.map(|axis| -axis)
}

fn direction(stored: Stored) -> Option<[f32; 3]> {
    unit(stored.map(f32::from))
}

fn as_stored(direction: [f32; 3]) -> Stored {
    direction.map(|axis| (axis * 4096.0).round() as i16)
}

fn unit(v: [f32; 3]) -> Option<[f32; 3]> {
    let length = dot(v, v).sqrt();
    (length > 1.0e-6).then(|| v.map(|axis| axis / length))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRONT: Stored = [0, 0, -4096];
    const RIGHT: Stored = [4096, 0, 0];

    fn wall(place: usize, points: [Point; 4], lit: [Stored; 4]) -> Wall {
        Wall::new((place, false), points.to_vec(), lit.to_vec(), Some(false)).unwrap()
    }

    /// A wall facing -z, wide enough that one beside it makes no flat surface.
    fn wide(place: usize, lit: [Stored; 4]) -> Wall {
        let points = [[-200, 0, 0], [-200, 100, 0], [100, 100, 0], [100, 0, 0]];
        wall(place, points, lit)
    }

    /// Two walls that meet at a shallow angle, both lit there along a direction
    /// that points behind the second, get one that stands in front of both.
    #[test]
    fn a_direction_behind_a_wall_is_turned_for_all_it_lights() {
        let shared = [-3687, 0, -1784];
        let slanted = [2896, 0, -2896];
        let next = [[100, 0, 0], [100, 100, 0], [200, 100, 100], [200, 0, 100]];
        let table = settled(vec![
            wide(0, [FRONT, FRONT, shared, shared]),
            wall(1, next, [shared, shared, slanted, slanted]),
        ]);
        let between = [1567, 0, -3784];
        assert_eq!(table[&(0, false)].corners, [FRONT, FRONT, between, between]);
        assert_eq!(
            table[&(1, false)].corners,
            [between, between, slanted, slanted]
        );
    }

    /// The less one points behind a wall, the less it is turned: from only
    /// just behind it to just before it, from farther some of the way more.
    #[test]
    fn a_direction_just_behind_a_wall_is_turned_little() {
        let side = [2896, 0, -2896];
        let next = [[100, 0, 0], [100, 100, 0], [200, 100, 100], [200, 0, 100]];
        let turned = |shared: Stored| {
            let table = settled(vec![
                wide(0, [FRONT, FRONT, shared, shared]),
                wall(1, next, [shared, shared, side, side]),
            ]);
            let own = table[&(1, false)].corners[0];
            assert_eq!(table[&(0, false)].corners[2], own);
            let lean = |lit| dot(direction(lit).unwrap(), direction(side).unwrap());
            [lean(shared), lean(own)]
        };
        let [before, after] = turned([-3097, 0, -2681]);
        assert!((TURNED[1]..TURNED[0]).contains(&before));
        assert!((after - CLEAR).abs() < 1.0e-3);
        let [before, after] = turned([-3277, 0, -2458]);
        assert!((TURNED[2]..TURNED[1]).contains(&before));
        assert!((0.2..0.4).contains(&after));
    }

    /// Beyond a right angle only the wall the direction points behind is turned.
    #[test]
    fn a_wall_beyond_a_hard_edge_is_turned_alone() {
        let shared = [-2048, 0, -3547];
        let side = [[100, 0, 0], [100, 100, 0], [100, 100, 100], [100, 0, 100]];
        let table = settled(vec![
            wide(0, [FRONT, FRONT, shared, shared]),
            wall(1, side, [shared, shared, RIGHT, RIGHT]),
        ]);
        assert!(!table.contains_key(&(0, false)));
        assert_eq!(table[&(1, false)].corners, [RIGHT; 4]);
    }

    /// Only a flat wall is marked, and lit along directions turned towards its
    /// own; a corner without any stays so, which means that.
    #[test]
    fn a_flat_wall_is_told_from_a_round_one() {
        let [round, far] = [[2048, 0, -3547], [3900, 0, -1200]];
        assert!(settled(vec![wide(0, [FRONT, FRONT, round, round])]).is_empty());
        let table = settled(vec![wide(0, [[0; 3], FRONT, far, far])]);
        let expected = FaceDirections {
            corners: vec![[0; 3], FRONT, [1400, 0, -3849], [1400, 0, -3849]],
            flat_wall: true,
        };
        assert_eq!(table[&(0, false)], expected);
    }

    /// Two flat panels nearly flush, lit at their edge along one direction far
    /// off the first and nearer the second, break there no harder in light than
    /// in shape.
    #[test]
    fn flat_walls_nearly_flush_are_lit_alike() {
        let shared = [3277, 1996, -1434];
        let own = [803, 0, -4016];
        let next = [[100, 0, 0], [100, 100, 0], [200, 100, 20], [200, 0, 20]];
        let table = settled(vec![
            wide(0, [FRONT, FRONT, shared, shared]),
            wall(1, next, [shared, shared, own, own]),
        ]);
        let lean = |a, b| dot(direction(a).unwrap(), direction(b).unwrap());
        let [first, second] = [(0, 2), (1, 0)].map(|(wall, at)| table[&(wall, false)].corners[at]);
        assert!(lean(first, second) > lean(FRONT, own));
        assert!(lean(first, FRONT) > lean(shared, FRONT) + 0.5);
    }

    /// Nor do they where every direction of the second points behind it (the
    /// damaged silo's walls).
    #[test]
    fn a_flat_wall_lit_from_behind_is_lit_as_the_one_beside_it() {
        let [up, shared] = [[0, 4096, 0], [0, 3277, 2458]];
        let next = [[100, 0, 0], [100, 100, 0], [200, 100, 20], [200, 0, 20]];
        let table = settled(vec![
            wide(0, [up, up, shared, shared]),
            wall(1, next, [shared; 4]),
        ]);
        let own = [803, 0, -4016];
        let lean = |a, b| dot(direction(a).unwrap(), direction(b).unwrap());
        let [first, second] = [(0, 2), (1, 0)].map(|(wall, at)| table[&(wall, false)].corners[at]);
        assert!(lean(first, second) >= lean(FRONT, own) - 1.0e-3);
    }
}
