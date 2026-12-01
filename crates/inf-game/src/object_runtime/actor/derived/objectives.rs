//! The world's objective owner (class 60): its list of goals, their
//! per-frame progress, and the command slots that drive them. It spawns
//! actors as goals advance.
//!
//! Retail: construction 00480800, retained command 00480B30, after-load
//! 00480BB0, and row lifetime 00480460, 00480500 and 00480880. The update
//! and the spawning live in the `update` child module, over the same
//! retained row allocations.

use std::sync::Arc;

use thiserror::Error;

use super::{DerivedActorClass, DerivedActorConstructionRequest};
use crate::object_runtime::{
    actor::{structure::FamilyLinkChange, ActorStateChangeRequest},
    allocation::{ObjectivesRowId, RuntimePointer},
    ActorConstructionError, ActorHandle, InstanceCommandAllocation, ObjectArena, ObjectError,
    ObjectId, RuntimeAllocationError,
};

mod update;
pub use update::{
    ObjectivesSpawnResult, ObjectivesSpawnRow, ObjectivesUpdateError, ObjectivesUpdateHost,
};

/// The spawn list an objectives actor keeps, with the allocation it lives in.
#[derive(Clone, Debug)]
pub struct RetainedSpawnList {
    allocation: Arc<InstanceCommandAllocation>,
    pub allocation_offset: u32,
}

impl RetainedSpawnList {
    /// The allocation holding the spawn list.
    pub fn allocation(&self) -> &Arc<InstanceCommandAllocation> {
        &self.allocation
    }

    fn count(&self) -> Result<i32, ObjectivesError> {
        Ok(self
            .allocation
            .runtime_allocation()
            .dword(add(self.allocation_offset, 4)?)? as i32)
    }

    fn row_offset(&self, index: u32) -> Result<u32, ObjectivesError> {
        let field = add(self.allocation_offset, 8)?;
        let value = self.allocation.runtime_allocation().dword(field)?;
        let main = self.allocation.main_payload();
        if !self.allocation.relocations().iter().any(|relocation| {
            relocation.field_offset == field
                && relocation.field_span.start == main.start + field as usize
                && relocation.field_span.end == main.start + field as usize + 4
                && relocation.target_offset == value
        }) {
            return Err(ObjectivesError::MissingRowRelocation { field });
        }
        add(
            value,
            index
                .checked_mul(0x18)
                .ok_or(ObjectivesError::OffsetOverflow)?,
        )
    }
}

impl PartialEq for RetainedSpawnList {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.allocation, &other.allocation)
            && self.allocation_offset == other.allocation_offset
    }
}
impl Eq for RetainedSpawnList {}

/// Class 60 (constructor 00480800, table 00527DE8): the world's objective owner and its goal rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectivesState {
    /// Portable per-allocation containment; never an emulated native byte.
    pub update_stopped: bool,
    pub byte_184: u8,
    pub byte_188: u8,
    pub byte_189: u8,
    pub word_18a: u16,
    pub word_18c: u32,
    pub retained_190: Option<RetainedSpawnList>,
    pub word_194: u32,
    pub position_198: Option<[u16; 3]>,
    pub word_19e: u16,
    pub word_1a0: u16,
    pub word_1a4: u32,
    pub byte_1a8: u8,
}

impl ObjectivesState {
    fn new() -> Self {
        Self {
            update_stopped: false,
            byte_184: 0,
            byte_188: 0,
            byte_189: 0,
            word_18a: 1,
            word_18c: 1000,
            retained_190: None,
            word_194: 0,
            position_198: None,
            word_19e: 0,
            word_1a0: 0,
            word_1a4: 0,
            byte_1a8: 0,
        }
    }
}

/// Real 20-byte row state, plus owned native +8 handle storage. Padding
/// +2/+3 is unwritten and intentionally has no fabricated scalar value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectivesRow {
    pub byte_00: u8,
    pub byte_01: u8,
    pub word_04: u32,
    pub handles_08: Vec<ActorHandle>,
    pub word_0c: u32,
    pub word_10: u32,
}

/// Allocations have independent heap lifetime. Overwriting a shared row
/// pointer leaks the old native row; dropping an object cannot reclaim it.
#[derive(Clone, Debug, Default)]
pub(in crate::object_runtime) struct ObjectivesRows(Vec<Option<ObjectivesRow>>);

/// The ways objectives can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ObjectivesError {
    /// Object ... is not a class 60 (objectives) actor.
    #[error("object {0:?} is not a class 60 (objectives) actor")]
    NotObjectives(ObjectId),
    /// Class 60 (objectives) operation reached invalid object value.
    #[error("class 60 (objectives) operation reached invalid object {0:?}")]
    InvalidObject(ObjectId),
    /// Class 60 (objectives) row construction requires the arena actor registry.
    #[error("class 60 (objectives) row construction requires the arena actor registry")]
    MissingRegistry,
    /// Class 60 (objectives) command 19 requires an owned command allocation.
    #[error("class 60 (objectives) command 19 requires an owned command allocation")]
    MissingCommandOwner,
    /// Class 60 (objectives) rows pointer field lacks its exact relocation.
    #[error("class 60 (objectives) rows pointer field {field:#x} lacks its exact relocation")]
    MissingRowRelocation { field: u32 },
    /// Class 60 (objectives) retained address arithmetic overflow.
    #[error("class 60 (objectives) retained address arithmetic overflow")]
    OffsetOverflow,
    /// Class 60 (objectives) signed capacity ... requests unsupported negative-size allocation.
    #[error(
        "class 60 (objectives) signed capacity {0} requests unsupported negative-size allocation"
    )]
    NegativeCapacity(i16),
    /// Class 60 (objectives) row would store an initial actor handle outside zero capacity.
    #[error("class 60 (objectives) row would store an initial actor handle outside zero capacity")]
    InitialHandleOutsideCapacity,
    /// Class 60 (objectives) row ... is foreign, absent or already freed.
    #[error("class 60 (objectives) row {0:?} is foreign, absent or already freed")]
    UnknownRow(ObjectivesRowId),
    /// Passed up unchanged from `RuntimeAllocationError`.
    #[error(transparent)]
    Allocation(#[from] RuntimeAllocationError),
}

fn add(offset: u32, amount: u32) -> Result<u32, ObjectivesError> {
    offset
        .checked_add(amount)
        .ok_or(ObjectivesError::OffsetOverflow)
}

impl ObjectArena {
    /// 00480F40, class 60 (objectives)'s +98, for the link codes. Message 7 counts a
    /// link in DWORD +1A4, sets byte +1A8 and, in state 2, locks through
    /// 0047D670(0, +84, 3). Message 8 uncounts; the last link of a linked
    /// actor in state 3 unlocks through 0047D670(0, +84, 2).
    pub(in crate::object_runtime) fn objectives_link_message(
        &mut self,
        object: ObjectId,
        code: i32,
    ) -> Result<FamilyLinkChange, ObjectError> {
        let lifecycle = self.actor(object)?.life_state as i32;
        let source = self.actor(object)?.handle;
        let DerivedActorClass::Objectives(state) = &mut self.derived_actor_mut(object)?.class
        else {
            return Err(ObjectError::LinkMessageBoundary(object));
        };
        let request = |target_state| ActorStateChangeRequest {
            target_state,
            argument: 0,
            source,
        };
        match code {
            7 => {
                state.byte_1a8 = 1;
                state.word_1a4 = state.word_1a4.wrapping_add(1);
                if lifecycle == 2 && (state.word_1a4 as i32) > 0 {
                    return Ok(FamilyLinkChange::Lock(request(3)));
                }
            }
            8 => {
                state.word_1a4 = state.word_1a4.wrapping_sub(1);
                if (state.word_1a4 as i32) < 1 && state.byte_1a8 != 0 && lifecycle == 3 {
                    return Ok(FamilyLinkChange::Unlock(request(2)));
                }
            }
            _ => return Err(ObjectError::LinkMessageBoundary(object)),
        }
        Ok(FamilyLinkChange::None)
    }

    /// Builds an objectives actor.
    pub fn allocate_objectives_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_derived_actor(request, rng)?;
        self.derived_actor_mut(object)?.class =
            DerivedActorClass::Objectives(Box::new(ObjectivesState::new()));
        Ok(object)
    }

    /// The objectives state of this actor, or an error if it is not an objectives actor.
    pub fn objectives_actor(&self, object: ObjectId) -> Result<&ObjectivesState, ObjectivesError> {
        match &self
            .derived_actor(object)
            .map_err(|_| ObjectivesError::NotObjectives(object))?
            .class
        {
            DerivedActorClass::Objectives(state) => Ok(state),
            _ => Err(ObjectivesError::NotObjectives(object)),
        }
    }

    fn objectives_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut ObjectivesState, ObjectivesError> {
        match &mut self
            .derived_actor_mut(object)
            .map_err(|_| ObjectivesError::NotObjectives(object))?
            .class
        {
            DerivedActorClass::Objectives(state) => Ok(state),
            _ => Err(ObjectivesError::NotObjectives(object)),
        }
    }

    /// 00480C80, class 60 (objectives)'s +B4, before the derived reaction 004283E0.
    /// With a retained spawn list +190 it clears +144 and switches on the
    /// list's first WORD: 0 never reacts, 2 reacts while byte +188 is set, 3
    /// while WORD +18A is zero and 4 while byte +189 is set. 1, any other
    /// value (a negative WORD compares above 4) and no list react.
    pub fn objectives_reacts_to_damage(
        &mut self,
        object: ObjectId,
    ) -> Result<bool, ObjectivesError> {
        let Some(list) = self.objectives_actor(object)?.retained_190.clone() else {
            return Ok(true);
        };
        self.derived_actor_mut(object)
            .map_err(|_| ObjectivesError::NotObjectives(object))?
            .delay = 0;
        let mode = list
            .allocation
            .runtime_allocation()
            .word(list.allocation_offset)? as i16;
        let state = self.objectives_actor(object)?;
        Ok(match mode {
            0 => false,
            2 => state.byte_188 != 0,
            3 => state.word_18a == 0,
            4 => state.byte_189 != 0,
            _ => true,
        })
    }

    /// The caller has already read code 19 and authenticated allocation
    /// custody. No inspection-time row snapshot drives runtime mutation.
    pub fn set_objectives_spawn_list(
        &mut self,
        object: ObjectId,
        allocation: &Arc<InstanceCommandAllocation>,
        operand_offset: u32,
    ) -> Result<(), ObjectivesError> {
        self.objectives_actor(object)?;
        let retained = RetainedSpawnList {
            allocation: Arc::clone(allocation),
            allocation_offset: operand_offset,
        };
        // 00480B5D retains the address before even its first count read.
        // Later rejection preserves this retention and all earlier writes.
        self.objectives_actor_mut(object)?.retained_190 = Some(retained.clone());
        let image = allocation.runtime_allocation();
        let mut index = 0_u32;
        while index < retained.count()?.max(0) as u32 {
            let capacity = add(retained.row_offset(index)?, 6)?;
            if image.word(capacity)? == 0 {
                image.write_word(capacity, 1)?;
            }
            // 00480B86 reloads the retained header's pointer after the WORD
            // write. The following zero clears only the shared pointer slot;
            // an earlier allocated runtime row is not freed here.
            let pointer = add(retained.row_offset(index)?, 0x14)?;
            image.write_dword(pointer, 0)?;
            index += 1;
        }
        Ok(())
    }

    /// One row of the objectives table by id, or an error if the id does not belong to this arena.
    pub fn objectives_row(&self, id: ObjectivesRowId) -> Result<&ObjectivesRow, ObjectivesError> {
        if id.arena != self.identity {
            return Err(ObjectivesError::UnknownRow(id));
        }
        self.objectives_rows
            .0
            .get(id.index)
            .and_then(Option::as_ref)
            .ok_or(ObjectivesError::UnknownRow(id))
    }

    /// How many objective rows are alive.
    pub fn objectives_live_rows(&self) -> usize {
        self.objectives_rows
            .0
            .iter()
            .filter(|row| row.is_some())
            .count()
    }

    fn construct_objectives_row(
        &mut self,
        retained: &RetainedSpawnList,
        row: u32,
    ) -> Result<ObjectivesRowId, ObjectivesError> {
        let image = retained.allocation.runtime_allocation();
        let timer = image.word(add(row, 0x0a)?)? as i16 as i32 as u32;
        let capacity = image.word(add(row, 6)?)? as i16;
        if capacity < 0 {
            return Err(ObjectivesError::NegativeCapacity(capacity));
        }
        let reference = image.dword(row)? as i32;
        let null = self
            .actor_handles()
            .ok_or(ObjectivesError::MissingRegistry)?
            .null_handle();
        let handle = self
            .actor_handle_by_placement(reference)
            .map_err(|_| ObjectivesError::MissingRegistry)?;
        // 0047AD90 resolves through the real registry, including its cache.
        let actor = self
            .resolve_actor_handle(handle)
            .map_err(|_| ObjectivesError::MissingRegistry)?;
        let flags = image.byte(add(row, 0x10)?)?;
        if flags & 2 != 0 && actor.is_some() && capacity == 0 {
            return Err(ObjectivesError::InitialHandleOutsideCapacity);
        }
        let mut handles = vec![null; capacity as usize];
        let mut live = 0;
        if let Some(actor) = actor {
            if flags & 2 != 0 {
                handles[0] = self
                    .actor_handle_by_placement(reference)
                    .map_err(|_| ObjectivesError::MissingRegistry)?;
                live = 1;
            } else {
                self.dispose(actor)
                    .map_err(|_| ObjectivesError::InvalidObject(actor))?;
            }
        }
        let id = ObjectivesRowId {
            arena: self.identity,
            index: self.objectives_rows.0.len(),
        };
        self.objectives_rows.0.push(Some(ObjectivesRow {
            byte_00: 0,
            byte_01: 0,
            word_04: timer,
            handles_08: handles,
            word_0c: live,
            word_10: 0,
        }));
        Ok(id)
    }

    /// Exact +34 body. The enclosing 00401320 wrapper publishes 00800000
    /// only after this returns. Missing retained input queues real disposal.
    pub fn initialize_objectives_after_load(
        &mut self,
        object: ObjectId,
    ) -> Result<(), ObjectivesError> {
        let Some(retained) = self.objectives_actor(object)?.retained_190.clone() else {
            self.dispose(object)
                .map_err(|_| ObjectivesError::InvalidObject(object))?;
            return Ok(());
        };
        let mut index = 0_u32;
        while index < retained.count()?.max(0) as u32 {
            let row = retained.row_offset(index)?;
            let id = self.construct_objectives_row(&retained, row)?;
            // Replacing a prior row pointer does not free that prior row.
            let pointer = add(retained.row_offset(index)?, 0x14)?;
            retained
                .allocation
                .runtime_allocation()
                .set_runtime_pointer(pointer, RuntimePointer::ObjectivesRow(id))?;
            index += 1;
        }
        self.owned_mut(object)
            .map_err(|_| ObjectivesError::InvalidObject(object))?
            .state
            .base
            .flags |= 0x0100_0000;
        Ok(())
    }

    /// 00480880 visits the CURRENT shared row pointers before derived/shared
    /// actor destruction. Freed pointer slots remain dangling, as in native;
    /// a second alias's deletion returns an explicit error instead of a fake
    /// successful free. Prior frees are not rolled back on a later failure.
    pub(in crate::object_runtime) fn destroy_objectives_rows(
        &mut self,
        object: ObjectId,
    ) -> Result<(), ObjectivesError> {
        let Some(retained) = self.objectives_actor(object)?.retained_190.clone() else {
            return Ok(());
        };
        let mut index = 0_u32;
        while index < retained.count()?.max(0) as u32 {
            let pointer = add(retained.row_offset(index)?, 0x14)?;
            if let Some(RuntimePointer::ObjectivesRow(id)) = retained
                .allocation
                .runtime_allocation()
                .runtime_pointer(pointer)?
            {
                self.objectives_row(id)?;
                self.objectives_rows.0[id.index].take();
            }
            index += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "objectives_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "objectives_native_tests.rs"]
mod native_tests;
