//! The shared AI unit: the base that owns a unit's home position, behavior
//! descriptors and target handles (the "shared AI mover" of the walkers,
//! tanks, scientists and flying ships).
//!
//! Retail: construction 00428650, admission 004270E0, commands 004276B0 and
//! after-load 004277E0. The update and the resource creation are a separate
//! boundary.

use inf_formats::{InstanceCommandPayload, InstanceCommandTarget, InstanceCommandView};

use super::alien_ship::AlienShipState;
use super::pership::PershipState;
use super::probe_unit::ProbeUnitState;
use super::FamilyHelperHistoryRecord;
use super::{DerivedActorClass, DerivedActorConstructionRequest, DerivedActorError};
use crate::object_runtime::{
    ActorCommandContext, ActorCommandError, ActorConstructionError, ActorHandle, ObjectArena,
    ObjectError, ObjectId,
};

/// The kind of AI unit an actor is, with its class data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiUnitClass {
    /// A plain AI unit.
    Base,
    /// A probe unit.
    ProbeUnit(Box<ProbeUnitState>),
    /// A pership.
    Pership(Box<PershipState>),
    /// An alien ship.
    AlienShip(Box<AlienShipState>),
}

/// One entry in an AI unit's family handle table: an actor handle and the word stored with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyHandleEntry {
    pub handle: ActorHandle,
    pub word_04: u32,
    pub word_08: u32,
}

/// Unwritten holes have no portable value. Six owned target pointers retain
/// their separate score words. Native constructor 00428650 writes null and
/// zero; the shared publishers preserve later resource/score asymmetries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiUnitState {
    pub class: AiUnitClass,
    /// +184 (retail): the active behavior descriptor; -1 means none.
    pub behavior_index: i32,
    /// +188..+19C (retail): per-descriptor scratch words. +188 is the elapsed
    /// time, +18C the period and +19C the reselection timer.
    pub descriptor_words: [Option<u32>; 6],
    /// +1A0 (retail): how many handle entries are in use.
    pub entry_count: u32,
    /// +1A4 (retail): four 12-byte handle records.
    pub handle_entries: [FamilyHandleEntry; 4],
    /// +1D4..+1FC (retail): six target pointer and scalar pairs.
    pub target_slots: [Option<crate::object_runtime::NativeHeapRef>; 6],

    /// +1D8..+200 (retail): the score of each of the six target slots.
    pub target_scores: [u32; 6],
    pub words_204_208: [Option<u32>; 2],
    /// +20C (retail): the placement reference. A raw DWORD that becomes an
    /// actor handle after load; the same value is read before and after +34,
    /// so a prior handle is reinterpreted as a signed placement reference.
    /// There is no phase sentinel.
    pub placement_reference: u32,
    /// +210 (retail): the actor the placement reference resolved to.
    pub placement_target: u32,
    pub word_214: u32,
    /// +218 (retail): the helper allocation (constructor 00482FF0).
    pub helper: Option<Box<UnitHelper482ff0>>,
    /// +21C (retail): reselection delay in microseconds,
    /// `(draw & 0xFFFF) * 4 + 250000`.
    pub reselect_delay_micros: u32,
    /// +220 (retail): the word in front of the home position.
    pub home_word: Option<u16>,
    /// +222 (retail): the home position, three words (X, Y, Z).
    pub home_position: Option<[u16; 3]>,
    /// +228 (retail): address of the status table (Dying is 00530D3C).
    pub status: u32,
    /// +22C (retail): set when the target resolved to an actor.
    pub target_is_actor: u8,
    pub byte_22d: Option<u8>,
    /// +22E (retail): change flags. Bit 0 asks for a behavior choice at the
    /// next update; 0x8000 is the other flag.
    pub change_flags: u16,
}

/// The distinct 0x5C allocation at +218. Original 00482FF0 writes only +08;
/// allocation backing for +00 is explicit; +04 and history remain independent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitHelper482ff0 {
    pub words_00_04: [Option<u32>; 2],
    pub word_08: u32,
    pub records: [FamilyHelperHistoryRecord; 4],
}

impl UnitHelper482ff0 {
    pub(super) fn new(initial_handle: Option<u32>) -> Self {
        let mut helper = Self {
            words_00_04: [initial_handle, None],
            word_08: 0,
            records: [FamilyHelperHistoryRecord::UNKNOWN; 4],
        };
        helper.initialize();
        helper
    }

    /// 00482FF0 initializes only the count, preserving supplied allocation
    /// custody for every header/record span.
    pub fn initialize(&mut self) {
        self.word_08 = 0;
    }
}

impl ObjectArena {
    /// Builds an AI unit actor from a derived-actor construction request.
    pub fn allocate_ai_unit_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_derived_actor(request, rng)?;
        let null = self
            .actor_handles()
            .expect("constructed actor registry")
            .null_handle();
        let word_220 = self.actor_allocation.initial_word();
        let word_18c = self
            .actor_allocation
            .initial_dword(super::super::allocation::ActorAllocationDwordCarry::DescriptorPeriod18c);
        let word_19c = self
            .actor_allocation
            .initial_dword(super::super::allocation::ActorAllocationDwordCarry::ReselectionTimer19c);
        self.derived_actor_mut(object)?.class = DerivedActorClass::AiUnit(Box::new(AiUnitState {
            class: AiUnitClass::Base,
            behavior_index: -1,
            // +188 and +190..+198 stay unknown; only the descriptor period
            // +18C and reselection timer +19C have a selected allocation source.
            descriptor_words: [None, word_18c, None, None, None, word_19c],
            // 00482D20: count 0, four records of the process NULL and two zeros.
            entry_count: 0,
            handle_entries: [FamilyHandleEntry {
                handle: null,
                word_04: 0,
                word_08: 0,
            }; 4],
            target_slots: [None; 6],

            target_scores: [0; 6],
            words_204_208: [None; 2],
            placement_reference: null.raw(),
            placement_target: 0,
            word_214: 0x100,
            helper: None,
            reselect_delay_micros: 0,
            home_word: word_220,
            home_position: None,
            status: 0,
            target_is_actor: 0,
            byte_22d: None,
            change_flags: 0,
        }));
        Ok(object)
    }

    /// The `AiUnitState` of this object, or an error if the object is not of this kind.
    pub fn ai_unit_actor(&self, object: ObjectId) -> Result<&AiUnitState, ObjectError> {
        match &self.derived_actor(object)?.class {
            DerivedActorClass::AiUnit(state) => Ok(state),
            _ => Err(ObjectError::NotAiUnit(object)),
        }
    }

    pub(in crate::object_runtime::actor) fn ai_unit_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut AiUnitState, ObjectError> {
        match &mut self.derived_actor_mut(object)?.class {
            DerivedActorClass::AiUnit(state) => Ok(state),
            _ => Err(ObjectError::NotAiUnit(object)),
        }
    }

    /// Port fix (`PortFixes::paced_actors`):
    /// +22E bit 0, the request for a behaviour choice at the next update,
    /// put back as it was before a contact bump on a tick the paced actor
    /// skips, so bumps are sampled once each 30 fps step, as retail's were.
    pub(crate) fn keep_choice_request(
        &mut self,
        object: ObjectId,
        was: bool,
    ) -> Result<(), ObjectError> {
        let state = self.ai_unit_actor_mut(object)?;
        if was {
            state.change_flags |= 1;
        } else {
            state.change_flags &= !1;
        }
        Ok(())
    }

    /// An active descriptor +184, for tests that stage a behavior.
    #[cfg(test)]
    pub(crate) fn set_family_descriptor_for_tests(&mut self, object: ObjectId, index: i32) {
        self.ai_unit_actor_mut(object).unwrap().behavior_index = index;
    }

    /// 004270E0 copies position only after successful central admission.
    /// Missing position preserves any earlier behavior replacement.
    pub fn admit_ai_unit_actor(&mut self, object: ObjectId) -> Result<bool, DerivedActorError> {
        self.ai_unit_actor(object)?;
        if !self.admit_derived_actor(object)? {
            return Ok(false);
        }
        let position = self
            .object(object)?
            .base
            .position_words
            .ok_or(DerivedActorError::MissingPosition(object))?;
        self.ai_unit_actor_mut(object)?.home_position = Some(position);
        Ok(true)
    }

    /// Applies a command to an AI unit actor.
    pub fn apply_ai_unit_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        self.ai_unit_actor(object)?;
        if !matches!(
            command.target,
            InstanceCommandTarget::AiUnit
                | InstanceCommandTarget::GroundUnit
                | InstanceCommandTarget::Constructor(9 | 10 | 12 | 21 | 34 | 35 | 36)
        ) {
            return Err(ActorCommandError::WrongTarget);
        }
        let code = command.code.value;
        if code <= 18 {
            return self.apply_derived_actor_command(object, command, context);
        }
        use InstanceCommandPayload::*;
        match (code, &command.payload) {
            (19, NoPayloadRead) => {}
            (20, FamilyHomeTerrainXZ(value)) => {
                let terrain = context.terrain.ok_or(ActorCommandError::MissingTerrain)?;
                let [x, z] = value.value;
                self.ai_unit_actor_mut(object)?.home_position =
                    Some([x, terrain.height_at([x, z]) as u16, z]);
            }
            (21, FamilyHomeTerrainXYZ(value)) => {
                let terrain = context.terrain.ok_or(ActorCommandError::MissingTerrain)?;
                let [x, y, z] = value.value;
                self.ai_unit_actor_mut(object)?.home_position =
                    Some([x, y.wrapping_add(terrain.height_at([x, z]) as u16), z]);
            }
            (22, FamilyPlacementReference(value)) => {
                self.ai_unit_actor_mut(object)?.placement_reference = value.value
            }
            (19..=22, _) => return Err(ActorCommandError::Payload(code)),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Finishes an AI unit after its world has loaded, resolving the placement reference saved with
    /// it.
    pub fn initialize_ai_unit_after_load(&mut self, object: ObjectId) -> Result<(), ObjectError> {
        let value = self.ai_unit_actor(object)?.placement_reference;
        if value != 0 {
            let handle = self
                .actor_handle_by_placement(value as i32)
                .expect("live family actor retains registry and valid published actor nodes");
            self.ai_unit_actor_mut(object)?.placement_reference = handle.raw();
        }
        Ok(())
    }
}

#[cfg(test)]
impl ObjectArena {
    /// Test-only: forget the extended `+18C` carry so a session test can
    /// observe which descriptor owner first requires the period.
    pub(crate) fn forget_family_period_18c(
        &mut self,
        actor: ObjectId,
    ) -> Result<(), DerivedActorError> {
        self.ai_unit_actor_mut(actor)?.descriptor_words[1] = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "ai_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ai_unit_native_tests.rs"]
mod native_tests;

#[cfg(test)]
#[path = "pership_native_tests.rs"]
mod pership_native_tests;

#[cfg(test)]
#[path = "tracked_tank_native_tests.rs"]
mod tracked_tank_native_tests;

#[cfg(test)]
#[path = "walker_native_tests.rs"]
mod walker_native_tests;
