//! The engine trail (class 67): the ribbon trail behind each allied ship (class
//! 34).
//!
//! EngineTrail ribbon 005286D8, the Pership engine trail: the base class
//! with its own destructor 00486570/00486590 (which frees the nodes), update
//! +24 004866A0 and draw +2C 00486B30. Pership motion creates it through
//! 00486600 (constructor 00486530, then 004600F0 admission with H13 resource
//! 4) and drives it each frame through 004869B0.

use inf_formats::{native_basis::isqrt_48efc0, FrontendExecutable, FrontendExecutableError};
use thiserror::Error;

use super::{
    ActorHandle, ObjectArena, ObjectClass, ObjectConstructionError, ObjectConstructionOutcome,
    ObjectError, ObjectId, ObjectList, ObjectNodeKind,
};
use crate::process_particles::factories::ParticleFactoryProcessState;
use crate::ResidentRuntime;

mod draw;
pub use draw::{
    ribbon_sort_key, ribbon_sort_word, RibbonCorner, RibbonDrawError, RibbonDrawInput, RibbonQuad,
    RibbonSortError, RIBBON_MODE_0053C568,
};

#[cfg(test)]
mod tests;

/// .data DWORDs that only these functions read: the segment length (200)
/// and the jump that splits a ribbon (750).
const SEGMENT_0053C558: u32 = 0x0053_c558;
const SPLIT_0053C55C: u32 = 0x0053_c55c;

/// EngineTrailPositionApproximation: the position +32 of a ribbon
/// `00486600(process NULL)` creates. Its constructor `00486530` never writes
/// it; a ship's ribbon takes its head point at its first `004869B0`, a
/// split's never, yet the ribbon's own +24 reads it for the radius +28 and
/// the world draw's distance test for visibility, a new ship's ribbon from
/// the first frame. Infest03 and Infest04 split 23 times
/// (`ribbon-split.js`): retail's +32 held allocator residue, halves of heap
/// pointers from the block's earlier use such as `(0, F030, 37D)` and
/// `(392, 1474, 392)`, and zero in three. The port starts it at zero, a
/// fresh heap's value. Before this, a split ribbon's update stopped there
/// and its trail stayed in the world, and a new ship's ribbon was left out
/// of the draw until its first point.
pub const ENGINE_TRAIL_POSITION_APPROXIMATION: [u16; 3] = [0; 3];

fn log_position_approximation() {
    static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        eprintln!("Selector67PositionApproximation: 00486600 leaves a ribbon's position +32 to allocator residue; the port starts it at 0 (SELECTOR67_RUNTIME.md)");
    }
}

/// One 0xC-byte node: +0 next, +4 point, +A length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RibbonNode {
    pub point: [u16; 3],
    /// The length credited to the segment from this node to the next.
    pub length: u16,
}

/// State of an engine trail: the fields of the exhaust ribbon behind a vehicle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineTrailState {
    /// +40: the floor of +48.
    pub word_40: u16,
    /// +42: subtracted from the length +48 eases toward; cleared once.
    pub word_42: u16,
    /// +44: the draw's texture selector; nonzero prevents a split.
    pub word_44: u16,
    /// +46: countdown, reset to 2 by every ship update.
    pub word_46: u16,
    /// +48: the eased length the tail recedes by.
    pub dword_48: u32,
    /// +4C: the node list, head (newest) first; empty is NULL.
    pub nodes: Vec<RibbonNode>,
    /// +50: the owner; the process NULL until admission stores the source.
    pub owner_50: ActorHandle,
    /// +54: the total length, then the length the cut keeps.
    pub dword_54: u32,
}

impl EngineTrailState {
    /// 00486530's fields.
    pub(super) fn new(process_null: ActorHandle) -> Self {
        Self {
            word_40: 0x96,
            word_42: 0xdac,
            word_44: 0,
            word_46: 2,
            dword_48: 0xfa,
            nodes: Vec::new(),
            owner_50: process_null,
            dword_54: 0,
        }
    }
}

/// What an engine trail needs from the game: creating new trail segments and the other services it
/// calls.
pub trait EngineTrailHost {
    /// The error type these services fail with.
    type Error;
    /// 00486600 with the current process NULL as the source: a new admitted
    /// ribbon, or NULL.
    fn split_ribbon(&mut self, arena: &mut ObjectArena) -> Result<Option<ObjectId>, Self::Error>;
    /// 0047AD90: whether the owner handle still resolves.
    fn owner_resolves(
        &mut self,
        arena: &mut ObjectArena,
        owner: ActorHandle,
    ) -> Result<bool, Self::Error>;
}

/// The ways engine trail can fail.
#[derive(Debug, Error)]
pub enum EngineTrailError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `FrontendExecutableError`.
    #[error(transparent)]
    Executable(#[from] FrontendExecutableError),
    /// A split ribbon keeps 00486600's unwritten +32, which its +24 reads.
    #[error("engine trail ribbon {0:?} reads its unwritten position +32")]
    UnwrittenPosition(ObjectId),
    /// Engine trail ribbon service at address failed: error.
    #[error("engine trail ribbon service at {address:08X} failed: {error}")]
    Service { address: u32, error: E },
}

/// H13 resource 00486600 admits the ribbon with.
const RIBBON_RESOURCE: u32 = 4;

/// A request to create an engine trail: the runtime, the process state and the other inputs.
pub struct EngineTrailFactoryRequest<'a> {
    pub runtime: &'a ResidentRuntime,
    pub process: &'a ParticleFactoryProcessState,
    /// 0055F448: a nonzero flag also runs the base +40 0047E320.
    pub network_active: bool,
}

/// The ways engine trail factory can fail.
#[derive(Debug, Error)]
pub enum EngineTrailFactoryError {
    /// Engine trail ribbon construction requires the current process NULL.
    #[error("engine trail ribbon construction requires the current process NULL")]
    MissingProcessNull,
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Engine trail ribbon object admission stopped after publication: source.
    #[error("engine trail ribbon {object:?} admission stopped after publication: {source}")]
    Admission {
        object: ObjectId,
        #[source]
        source: ObjectConstructionError,
    },
}

/// 00486600: new 0x5C and 00486530 (the ribbon's fields, +50 the process
/// NULL), then 004600F0 mode 0 with H13 resource 4. A rejected admission
/// deletes the ribbon (virtual +00 with 1) and returns NULL; otherwise +50
/// takes the source. Allocation itself never fails here.
pub fn construct_engine_trail_ribbon(
    arena: &mut ObjectArena,
    request: &EngineTrailFactoryRequest<'_>,
    source: ActorHandle,
) -> Result<Option<ObjectId>, EngineTrailFactoryError> {
    let process_null = request
        .process
        .process_null_handle
        .ok_or(EngineTrailFactoryError::MissingProcessNull)?;
    let ribbon = arena.allocate_engine_trail(process_null);
    let outcome = super::construction::admit_constructed_engine_trail(
        arena,
        request.runtime,
        ribbon,
        RIBBON_RESOURCE,
        request.network_active,
    )
    .map_err(|source| EngineTrailFactoryError::Admission {
        object: ribbon,
        source,
    })?;
    match outcome {
        ObjectConstructionOutcome::Constructed(_) => {
            arena.set_engine_trail_owner(ribbon, source)?;
            log_position_approximation();
            arena.owned_mut(ribbon)?.state.base.position_words =
                Some(ENGINE_TRAIL_POSITION_APPROXIMATION);
            Ok(Some(ribbon))
        }
        ObjectConstructionOutcome::Rejected { .. } => {
            arena.destroy(super::ObjectDestructionRequest {
                object: ribbon,
                sound: super::SoundTeardownService::RequiredAtReach,
            })?;
            Ok(None)
        }
    }
}

/// Wrapped DWORD sum of the squared signed WORD differences.
fn squared_distance(from: [u16; 3], to: [u16; 3]) -> i32 {
    (0..3).fold(0_i32, |sum, axis| {
        let difference = i32::from(from[axis].wrapping_sub(to[axis]) as i16);
        sum.wrapping_add(difference.wrapping_mul(difference))
    })
}

impl ObjectArena {
    /// 00479C60 and 00486530; admission belongs to the caller.
    pub(crate) fn allocate_engine_trail(&mut self, process_null: ActorHandle) -> ObjectId {
        let object = self.allocate(super::ObjectClassKind::Base);
        self.owned_mut(object)
            .expect("fresh allocation")
            .state
            .class = ObjectClass::EngineTrail(EngineTrailState::new(process_null));
        object
    }

    /// The `EngineTrailState` of this object, or an error if the object is not of this kind.
    pub fn engine_trail(&self, object: ObjectId) -> Result<&EngineTrailState, ObjectError> {
        match &self.object(object)?.class {
            ObjectClass::EngineTrail(state) => Ok(state),
            _ => Err(ObjectError::NotEngineTrail(object)),
        }
    }

    /// WORD +40 of a ribbon, which class 62's state 2 clears (004643ED).
    pub(in crate::object_runtime) fn set_engine_trail_word_40(
        &mut self,
        ribbon: ObjectId,
        value: u16,
    ) -> Result<(), ObjectError> {
        self.engine_trail_mut(ribbon)?.word_40 = value;
        Ok(())
    }

    /// WORD +44 of a ribbon, which class 62 sets on each it raises
    /// (004643C3).
    pub(in crate::object_runtime) fn set_engine_trail_word_44(
        &mut self,
        ribbon: ObjectId,
        value: u16,
    ) -> Result<(), ObjectError> {
        self.engine_trail_mut(ribbon)?.word_44 = value;
        Ok(())
    }

    fn engine_trail_mut(&mut self, object: ObjectId) -> Result<&mut EngineTrailState, ObjectError> {
        match &mut self.owned_mut(object)?.state.class {
            ObjectClass::EngineTrail(state) => Ok(state),
            _ => Err(ObjectError::NotEngineTrail(object)),
        }
    }

    pub(crate) fn set_engine_trail_owner(
        &mut self,
        object: ObjectId,
        owner: ActorHandle,
    ) -> Result<(), ObjectError> {
        self.engine_trail_mut(object)?.owner_50 = owner;
        Ok(())
    }

    /// 00479040: a flag-1 object moves to the end of the alternate list,
    /// so the current pass no longer reaches it.
    pub fn append_flag1_alternate(&mut self, object: ObjectId) -> Result<(), ObjectError> {
        if self.object(object)?.base.flags & 2 != 0 {
            self.move_node(object, ObjectNodeKind::Flag1, ObjectList::Flag1Secondary);
        }
        Ok(())
    }

    /// 004868F0: the list becomes two nodes at the point, and so does +32.
    fn engine_trail_first_points(
        &mut self,
        ribbon: ObjectId,
        point: [u16; 3],
    ) -> Result<(), ObjectError> {
        self.engine_trail_mut(ribbon)?.nodes = vec![RibbonNode { point, length: 0 }; 2];
        self.owned_mut(ribbon)?.state.base.position_words = Some(point);
        Ok(())
    }

    fn engine_trail_position<E>(&self, ribbon: ObjectId) -> Result<[u16; 3], EngineTrailError<E>> {
        self.object(ribbon)?
            .base
            .position_words
            .ok_or(EngineTrailError::UnwrittenPosition(ribbon))
    }

    /// 004869B0, Pership motion's call with the ship's position. Within
    /// 200 the head follows the ship; beyond, +32 takes the head's point and
    /// a new head is pushed. Beyond 750 with +44 clear, a new ribbon takes
    /// the old nodes and this one restarts at the ship. Then the own +24.
    pub fn update_engine_trail_from_ship<H: EngineTrailHost>(
        &mut self,
        ribbon: ObjectId,
        microseconds: u32,
        point: [u16; 3],
        executable: FrontendExecutable<'_>,
        host: &mut H,
    ) -> Result<(), EngineTrailError<H::Error>> {
        self.engine_trail(ribbon)?;
        self.append_flag1_alternate(ribbon)?;
        self.engine_trail_mut(ribbon)?.word_46 = 2;
        if self.engine_trail(ribbon)?.nodes.is_empty() {
            self.engine_trail_first_points(ribbon, point)?;
        }
        let squared = squared_distance(self.engine_trail_position(ribbon)?, point);
        // A sum with bit 31 set is quartered before the root, then doubled.
        let distance = if squared < 0 {
            isqrt_48efc0(((squared as u32) >> 2) as i32) << 1
        } else {
            isqrt_48efc0(squared)
        } as i32;
        if distance <= executable.word(SEGMENT_0053C558)? as i32 {
            let head = &mut self.engine_trail_mut(ribbon)?.nodes[0];
            head.point = point;
            head.length = distance as u16;
        } else {
            if distance > executable.word(SPLIT_0053C55C)? as i32
                && self.engine_trail(ribbon)?.word_44 == 0
            {
                let created =
                    host.split_ribbon(self)
                        .map_err(|error| EngineTrailError::Service {
                            address: 0x0048_6a72,
                            error,
                        })?;
                if let Some(created) = created {
                    let old = self.engine_trail_mut(ribbon)?;
                    let nodes = std::mem::take(&mut old.nodes);
                    let (word_44, dword_48, word_40) = (old.word_44, old.dword_48, old.word_40);
                    let new = self.engine_trail_mut(created)?;
                    new.nodes = nodes;
                    new.word_44 = word_44;
                    new.dword_48 = dword_48;
                    new.word_40 = word_40;
                    log_position_approximation();
                    self.owned_mut(created)?.state.base.position_words =
                        Some(ENGINE_TRAIL_POSITION_APPROXIMATION);
                }
                // Without a new ribbon the old nodes are freed here.
                self.engine_trail_first_points(ribbon, point)?;
            }
            let head = self.engine_trail(ribbon)?.nodes[0].point;
            self.owned_mut(ribbon)?.state.base.position_words = Some(head);
            self.engine_trail_mut(ribbon)?.nodes.insert(
                0,
                RibbonNode {
                    point,
                    length: distance as u16,
                },
            );
        }
        self.tick_engine_trail(ribbon, microseconds, executable, host)
    }

    /// 004866A0, virtual +24. Fewer than two nodes only reach the owner
    /// check. Otherwise the total length and the largest squared distance
    /// from +32 (at least 64) give +54 and the radius +28; the countdown
    /// +46, then the one-shot +42 (raising +40 to 200), then a total under
    /// 400 (disposal) are tested in turn. +48 eases by (total - +42) and is
    /// clamped to [+40, total]; the tail recedes by +48 scaled by the
    /// interval, moving the node at the cut and freeing the rest (00486500).
    /// Only a cut that walks off the end reaches the owner check.
    pub fn tick_engine_trail<H: EngineTrailHost>(
        &mut self,
        ribbon: ObjectId,
        microseconds: u32,
        executable: FrontendExecutable<'_>,
        host: &mut H,
    ) -> Result<(), EngineTrailError<H::Error>> {
        self.engine_trail_mut(ribbon)?.dword_54 = 0;
        match self.engine_trail(ribbon)?.nodes.len() {
            0 => {
                self.owned_mut(ribbon)?.state.base.size = 0;
                return self.engine_trail_owner_check(ribbon, host);
            }
            1 => return self.engine_trail_owner_check(ribbon, host),
            _ => {}
        }
        let position = self.engine_trail_position(ribbon)?;
        let mut total = 0_u32;
        let mut spread = 0x40_u32;
        for node in &self.engine_trail(ribbon)?.nodes {
            total = total.wrapping_add(u32::from(node.length));
            spread = spread.max(squared_distance(position, node.point) as u32);
        }
        let segment = executable.word(SEGMENT_0053C558)? as i32;
        let state = self.engine_trail_mut(ribbon)?;
        state.dword_54 = total;
        if state.word_46 != 0 {
            state.word_46 -= 1;
        } else if state.word_42 != 0 {
            state.word_42 = 0;
            if segment > i32::from(state.word_40) {
                state.word_40 = segment as u16;
            }
        } else if (total as i32 >> 1) < segment {
            // 00479FA0 queues disposal; the update continues.
            self.dispose(ribbon)?;
        }
        let step = (microseconds >> 5) as i32;
        let state = self.engine_trail_mut(ribbon)?;
        let ease = (total as i32)
            .wrapping_sub(i32::from(state.word_42 as i16))
            .wrapping_mul(step)
            >> 15;
        let eased = (state.dword_48 as i32).wrapping_add(i32::from(ease as i16));
        state.dword_48 = if eased < i32::from(state.word_40) {
            u32::from(state.word_40)
        } else if eased > total as i32 {
            total
        } else {
            eased as u32
        };
        let shrink = i32::from((step.wrapping_mul(state.dword_48 as i32) >> 15) as i16);
        let cut = (total as i32).wrapping_sub(shrink);
        let radius = isqrt_48efc0(spread as i32).wrapping_add(16);
        self.owned_mut(ribbon)?.state.base.size = radius as u16;
        let state = self.engine_trail_mut(ribbon)?;
        let mut kept = 0_i32;
        let mut index = 0;
        let stopped = loop {
            if index >= state.nodes.len() {
                break None;
            }
            if kept >= cut {
                break Some(index);
            }
            let length = i32::from(state.nodes[index].length);
            kept = kept.wrapping_add(length);
            if kept < cut {
                index += 1;
                continue;
            }
            let overshoot = kept.wrapping_sub(cut);
            if overshoot >= length || length == 0 || index + 1 == state.nodes.len() {
                continue;
            }
            // The next node moves to the cut along this segment.
            let keep = length - overshoot;
            let from = state.nodes[index].point;
            let to = state.nodes[index + 1].point;
            state.nodes[index + 1].point = std::array::from_fn(|axis| {
                let offset = i32::from(to[axis].wrapping_sub(from[axis]) as i16);
                from[axis].wrapping_add((offset.wrapping_mul(keep) / length) as u16)
            });
            state.nodes[index].length = keep as u16;
            index += 1;
        };
        state.dword_54 = cut as u32;
        if let Some(index) = stopped {
            // 00486500: the stopping node ends the list with length 0.
            state.nodes[index].length = 0;
            state.nodes.truncate(index + 1);
            return Ok(());
        }
        self.engine_trail_owner_check(ribbon, host)
    }

    fn engine_trail_owner_check<H: EngineTrailHost>(
        &mut self,
        ribbon: ObjectId,
        host: &mut H,
    ) -> Result<(), EngineTrailError<H::Error>> {
        let owner = self.engine_trail(ribbon)?.owner_50;
        let resolves =
            host.owner_resolves(self, owner)
                .map_err(|error| EngineTrailError::Service {
                    address: 0x0048_68cd,
                    error,
                })?;
        if !resolves {
            self.dispose(ribbon)?;
        }
        Ok(())
    }
}
