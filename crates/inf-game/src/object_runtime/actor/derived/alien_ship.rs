//! The flying alien ship (class 35, model 448): it roams, follows trails,
//! attacks, rescues and lands.
//!
//! Retail: constructors 0043D070, 0043D1C0, 0043D270 and 0043F760, vtable
//! 0052273C. The flyer prefix shared with class 34 (004293D0) adds scalar
//! state on top of the AI unit (00428650). Construction, payload, commands
//! and post-initialization all leave the active behavior (+184) at -1. The
//! descriptor and movement modules own the later dispatch and the timed
//! continuation; construction does not supply the allocator-carried initial
//! reselection timer (+19C).

use inf_formats::{
    native_basis::NativeBasisMath, InstanceCommandPayload, InstanceCommandTarget,
    InstanceCommandView,
};
use std::sync::Arc;

mod audio;
mod descriptor;
mod destruction;
mod lifecycle;
mod motion;
mod pickup;
mod tail;
pub use audio::AlienShipPersistentAudioError;
pub use descriptor::{
    AlienShipDescriptorContext, AlienShipDescriptorError, AlienShipDescriptorRequest,
    AlienShipRouteProcessState,
};
pub use lifecycle::{
    AlienShipLifecycleEffect, AlienShipLifecycleError, AlienShipLifecycleHost,
    AlienShipLifecycleRequest,
};
pub use motion::{AlienShipMotionControls, AlienShipMotionError, AlienShipMotionRequest};
pub use pickup::AlienShipPickupError;
pub use tail::{AlienShipClearanceHost, AlienShipTailError, AlienShipTailRequest};

use super::ai_unit::AiUnitClass;
use super::{DerivedActorConstructionRequest, DerivedActorError};
use crate::{
    object_runtime::{
        ActorCommandContext, ActorCommandError, ActorConstructionError, ActorHandle,
        ActorInitializationRequest, ObjectArena, ObjectId, RuntimeAllocation,
    },
    ResidentRuntime,
};

/// Data an alien ship keeps from its allocation: the shared runtime allocation and its offset.
#[derive(Clone, Debug)]
pub struct RetainedAlienShipData {
    allocation: Arc<RuntimeAllocation>,
    pub allocation_offset: u32,
}
impl RetainedAlienShipData {
    /// The runtime allocation this ship's data lives in.
    pub fn allocation(&self) -> &Arc<RuntimeAllocation> {
        &self.allocation
    }
}
impl PartialEq for RetainedAlienShipData {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.allocation, &other.allocation)
            && self.allocation_offset == other.allocation_offset
    }
}
impl Eq for RetainedAlienShipData {}

/// Class 35 (constructor 0043D070, table 0052273C): the flying alien ship's own state, after the AI unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlienShipState {
    pub word_230: u32,
    pub word_234: u32,
    pub byte_238: u8,
    pub byte_239: u8,
    pub retained_23c: Option<RetainedAlienShipData>,
    /// Only +242/+243 are initialized. Code24 writes all four bytes, then
    /// explicitly clears +243 while preserving +242 from the input DWORD.
    pub bytes_240: [Option<u8>; 4],
    pub word_244: u32,
    pub word_248: u32,
    pub byte_250: u8,
    pub byte_251: Option<u8>,
    pub word_254: u32,
    pub word_258: Option<u32>,
    pub word_25c: Option<u32>,
    pub word_260: Option<u32>,
    pub word_264: u32,
    pub handle_268: ActorHandle,
    pub byte_26c: u8,
    /// Stable retail static-table identity, never a dereferenceable host pointer.
    pub table_270: Option<u32>,
}

/// Everything needed to initialise an alien ship: the actor's own initialisation request and the
/// allocation.
#[derive(Clone, Copy, Debug)]
pub struct AlienShipInitializationRequest<'a> {
    pub actor: ActorInitializationRequest<'a>,
    pub allocation: &'a Arc<RuntimeAllocation>,
    pub payload_offset: u32,
}

impl ObjectArena {
    /// Builds an alien ship actor.
    pub fn allocate_alien_ship_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_ai_unit_actor(request, rng)?;
        let null = self
            .actor_handles()
            .expect("constructed actor registry")
            .null_handle();
        let word_260 = self
            .actor_allocation
            .initial_dword(super::super::allocation::ActorAllocationDwordCarry::AlienShipRoute260);
        self.ai_unit_actor_mut(object)?.class = AiUnitClass::AlienShip(Box::new(AlienShipState {
            word_230: 500,
            word_234: 512,
            byte_238: 1,
            byte_239: 0,
            retained_23c: None,
            bytes_240: [None, None, Some(0), Some(0)],
            word_244: 0,
            word_248: 0,
            byte_250: 0,
            byte_251: None,
            word_254: 250,
            word_258: None,
            word_25c: None,
            word_260,
            word_264: 0,
            handle_268: null,
            byte_26c: 0,
            table_270: None,
        }));
        Ok(object)
    }

    /// The alien ship state of this actor, or an error if it is not an alien ship.
    pub fn alien_ship_actor(&self, object: ObjectId) -> Result<&AlienShipState, DerivedActorError> {
        match &self.ai_unit_actor(object)?.class {
            AiUnitClass::AlienShip(state) => Ok(state),
            _ => Err(DerivedActorError::NotAlienShip(object)),
        }
    }
    pub(crate) fn alien_ship_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut AlienShipState, DerivedActorError> {
        match &mut self.ai_unit_actor_mut(object)?.class {
            AiUnitClass::AlienShip(state) => Ok(state),
            _ => Err(DerivedActorError::NotAlienShip(object)),
        }
    }

    /// Initialises an alien ship after construction.
    pub fn initialize_alien_ship_actor(
        &mut self,
        object: ObjectId,
        request: AlienShipInitializationRequest<'_>,
        runtime: &ResidentRuntime,
        math: &NativeBasisMath,
    ) -> Result<(), DerivedActorError> {
        self.alien_ship_actor(object)?;
        let payload = request
            .actor
            .payload
            .alien_ship
            .as_ref()
            .ok_or(DerivedActorError::MissingAlienShipPayload)?;
        if request.payload_offset.checked_add(0x58) != Some(payload.retained_58_offset) {
            return Err(DerivedActorError::MissingAlienShipPayload);
        }
        self.initialize_derived_actor(object, request.actor, runtime, math)?;
        let alternate = payload.dword_70.value != 0;
        {
            let state = self.alien_ship_actor_mut(object)?;
            state.byte_251 = Some(u8::from(alternate));
            state.table_270 = Some(if alternate { 0x0053_3d70 } else { 0x0053_3d68 });
        }
        self.set_alien_ship_retained(object, request.allocation, payload.retained_58_offset)?;
        let [x, y, z] = self
            .object(object)?
            .base
            .position_words
            .ok_or(DerivedActorError::MissingPosition(object))?;
        self.ai_unit_actor_mut(object)?.home_position = Some([x, y.wrapping_add(0x400), z]);
        let value = payload.dword_6c.value.wrapping_mul(0x3d0) >> 8;
        let state = self.alien_ship_actor_mut(object)?;
        state.word_258 = Some(value);
        state.word_25c = Some(value.wrapping_mul(value));
        Ok(())
    }

    /// 0043D2CA stores the operand address, without reading any operand.
    pub fn set_alien_ship_retained(
        &mut self,
        object: ObjectId,
        allocation: &Arc<RuntimeAllocation>,
        allocation_offset: u32,
    ) -> Result<(), DerivedActorError> {
        self.alien_ship_actor(object)?;
        allocation.validate_range(allocation_offset, 0)?;
        self.alien_ship_actor_mut(object)?.retained_23c = Some(RetainedAlienShipData {
            allocation: Arc::clone(allocation),
            allocation_offset,
        });
        Ok(())
    }

    /// Applies a command to an alien ship.
    pub fn apply_alien_ship_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        if command.target != InstanceCommandTarget::Constructor(35) {
            return Err(ActorCommandError::WrongTarget);
        }
        self.alien_ship_actor(object)?;
        let code = command.code.value;
        if code <= 22 {
            return self.apply_ai_unit_command(object, command, context);
        }
        match (code, &command.payload) {
            (24, InstanceCommandPayload::AlienShipPacked240(value)) => {
                let [a, b, c, _] = value.value.to_le_bytes();
                self.alien_ship_actor_mut(object)?.bytes_240 = [Some(a), Some(b), Some(c), Some(0)];
                self.owned_mut(object)?.state.base.flags |= 0x1000_0000;
                Ok(true)
            }
            (23, _) => Err(ActorCommandError::Payload(code)),
            (24, _) => Err(ActorCommandError::Payload(code)),
            _ => Ok(false),
        }
    }

    /// Finishes an alien ship's initialisation once its world is available.
    pub fn finish_alien_ship_initialization(
        &mut self,
        object: ObjectId,
    ) -> Result<(), DerivedActorError> {
        let retained = self
            .alien_ship_actor(object)?
            .retained_23c
            .clone()
            .ok_or(DerivedActorError::MissingAlienShipPayload)?;
        let denominator = retained.allocation.word(retained.allocation_offset)?;
        if denominator != 0 {
            let at = retained
                .allocation_offset
                .checked_add(0x10)
                .ok_or(DerivedActorError::MissingAlienShipPayload)?;
            let numerator = u32::from(retained.allocation.word(at)?) << 10;
            self.ai_unit_actor_mut(object)?.word_214 = numerator / u32::from(denominator);
        }
        self.finish_actor_initialization(object)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "alien_ship_tests.rs"]
mod tests;
