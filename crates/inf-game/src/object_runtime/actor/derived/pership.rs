//! The allied ship (class 34, retail model name `pership`): it flies on the
//! shared AI-unit behaviors, trails an engine ribbon, and plays its engine
//! sound.
//!
//! Retail: constructors 00433B20, 00433C00, 00433C90 and 00434FA0, vtable
//! 00521EAC. The destructor (00433B90) leaves any selected behavior
//! descriptor (table 005329F8) and then hands over to the AI-unit destructor
//! (00428750); the ship does not release its ribbon (+25C). Each frame
//! (00434210) runs the flyer prefix shared with the alien ship (class 35),
//! then +D8 (00435050), the controls, the motion (+118, 00434C10) and the
//! engine audio.

mod attack;
mod audio;
mod controls;
mod destruction;
mod dying;
mod motion;
pub use attack::{PershipAttackContext, PershipAttackError};
pub use audio::PershipPersistentAudioError;
pub use controls::{PershipControlsError, PershipControlsRequest, PershipMotionControls};
pub use dying::{PershipDyingEffect, PershipDyingError, PershipDyingHost, PershipDyingRequest};
pub use motion::{PershipMotionError, PershipMotionHost, PershipMotionRequest};

use std::sync::Arc;

use inf_formats::{native_basis::NativeBasisMath, InstanceCommandTarget, InstanceCommandView};

use super::super::behavior::select_actor_behavior;
use super::{ai_unit::AiUnitClass, DerivedActorConstructionRequest, DerivedActorError};
use crate::{
    object_runtime::{
        ActorCommandContext, ActorCommandError, ActorConstructionError, ActorInitializationRequest,
        ObjectArena, ObjectId, RuntimeAllocation,
    },
    terrain_runtime::TerrainRuntime,
    ResidentRuntime,
};

/// Data a pership keeps from its allocation: the shared runtime allocation and its offset.
#[derive(Clone, Debug)]
pub struct RetainedPershipData {
    allocation: Arc<RuntimeAllocation>,
    pub allocation_offset: u32,
}

impl RetainedPershipData {
    /// The runtime allocation this pership's data lives in.
    pub fn allocation(&self) -> &Arc<RuntimeAllocation> {
        &self.allocation
    }
}

impl PartialEq for RetainedPershipData {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.allocation, &other.allocation)
            && self.allocation_offset == other.allocation_offset
    }
}
impl Eq for RetainedPershipData {}

/// Class 34 (constructor 00433B20, table 00521EAC): the allied ship's own state, after the AI unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PershipState {
    pub word_230: u32,
    pub word_234: u32,
    pub byte_238: u8,
    pub byte_239: u8,
    pub retained_23c: Option<RetainedPershipData>,
    pub word_240: u32,
    pub words_244_248: [Option<u32>; 2],
    /// Controls' local direction WORDs +244/+246/+248. Native writes only
    /// LOWORD+248, so the DWORD view above keeps +24A's upper WORD separate.
    pub local_direction_244: Option<[u16; 3]>,
    /// Executable data identities, never dereferenceable host pointers.
    pub table_24c: Option<u32>,
    pub table_250: Option<u32>,
    pub table_254: Option<u32>,
    pub table_258: Option<u32>,
    /// Ribbon owner 005286D8 created and updated by motion; None is NULL.
    pub trail_25c: Option<ObjectId>,
}

/// Everything needed to initialise a pership: the actor's own request and the allocation.
#[derive(Clone, Copy, Debug)]
pub struct PershipInitializationRequest<'a> {
    pub actor: ActorInitializationRequest<'a>,
    pub allocation: &'a Arc<RuntimeAllocation>,
    pub payload_offset: u32,
}

impl ObjectArena {
    /// Builds a pership actor.
    pub fn allocate_pership_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_ai_unit_actor(request, rng)?;
        self.ai_unit_actor_mut(object)?.class = AiUnitClass::Pership(Box::new(PershipState {
            word_230: 500,
            word_234: 512,
            byte_238: 1,
            byte_239: 0,
            retained_23c: None,
            word_240: 750,
            words_244_248: [None; 2],
            local_direction_244: None,
            table_24c: None,
            table_250: None,
            table_254: None,
            table_258: None,
            trail_25c: None,
        }));
        Ok(object)
    }

    /// The pership state of this actor, or an error if it is not a pership.
    pub fn pership_actor(&self, object: ObjectId) -> Result<&PershipState, DerivedActorError> {
        match &self.ai_unit_actor(object)?.class {
            AiUnitClass::Pership(state) => Ok(state),
            _ => Err(DerivedActorError::NotPership(object)),
        }
    }

    pub(super) fn pership_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut PershipState, DerivedActorError> {
        match &mut self.ai_unit_actor_mut(object)?.class {
            AiUnitClass::Pership(state) => Ok(state),
            _ => Err(DerivedActorError::NotPership(object)),
        }
    }

    /// 00433C70 invokes virtual +08 before 00433C00. The subsequent admission
    /// guard replaces this intermediate home Y with the current actor Y.
    pub fn initialize_pership_actor(
        &mut self,
        object: ObjectId,
        request: PershipInitializationRequest<'_>,
        runtime: &ResidentRuntime,
        math: &NativeBasisMath,
    ) -> Result<(), DerivedActorError> {
        self.pership_actor(object)?;
        let payload = request
            .actor
            .payload
            .pership
            .as_ref()
            .ok_or(DerivedActorError::MissingPershipPayload)?;
        if request.payload_offset.checked_add(0x58) != Some(payload.retained_58_offset) {
            return Err(DerivedActorError::MissingPershipPayload);
        }
        self.initialize_derived_actor(object, request.actor, runtime, math)?;
        self.pership_actor_mut(object)?.table_250 = Some(0x0053_29e8);
        self.set_pership_retained(object, request.allocation, payload.retained_58_offset)?;
        let [x, y, z] = self
            .object(object)?
            .base
            .position_words
            .ok_or(DerivedActorError::MissingPosition(object))?;
        self.ai_unit_actor_mut(object)?.home_position = Some([x, y.wrapping_add(0x400), z]);
        let state = self.pership_actor_mut(object)?;
        state.table_24c = Some(0x0053_29f0);
        state.table_254 = Some(0x0053_29e0);
        state.table_258 = Some(0x0053_29d0);
        Ok(())
    }

    /// Code23 retains the operand address without reading its contents.
    pub fn set_pership_retained(
        &mut self,
        object: ObjectId,
        allocation: &Arc<RuntimeAllocation>,
        allocation_offset: u32,
    ) -> Result<(), DerivedActorError> {
        self.pership_actor(object)?;
        allocation.validate_range(allocation_offset, 0)?;
        self.pership_actor_mut(object)?.retained_23c = Some(RetainedPershipData {
            allocation: Arc::clone(allocation),
            allocation_offset,
        });
        Ok(())
    }

    /// Applies a command to a pership.
    pub fn apply_pership_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        if command.target != InstanceCommandTarget::Constructor(34) {
            return Err(ActorCommandError::WrongTarget);
        }
        self.pership_actor(object)?;
        match command.code.value {
            ..=22 => self.apply_ai_unit_command(object, command, context),
            // The enclosing command walk supplies the retained allocation.
            23 => Err(ActorCommandError::Payload(23)),
            _ => Ok(false),
        }
    }

    /// 00434FA0: behavior selection, lazy ratio/flag, shared postinit, then
    /// optional signed terrain floor. The direct Y write does not dirty state.
    pub fn finish_pership_initialization(
        &mut self,
        object: ObjectId,
        terrain: Option<&TerrainRuntime>,
    ) -> Result<(), DerivedActorError> {
        self.pership_actor(object)?;
        let flags = self.object(object)?.base.flags;
        let selector = self.actor(object)?.team;
        if let Some(behavior) = &mut self.derived_actor_mut(object)?.behavior {
            select_actor_behavior(behavior, flags, selector);
        }
        let retained = self
            .pership_actor(object)?
            .retained_23c
            .clone()
            .ok_or(DerivedActorError::MissingPershipPayload)?;
        let denominator = retained.allocation.word(retained.allocation_offset)?;
        if denominator != 0 {
            let at = retained
                .allocation_offset
                .checked_add(0x0e)
                .ok_or(DerivedActorError::MissingPershipPayload)?;
            let numerator = u32::from(retained.allocation.word(at)?) << 10;
            self.ai_unit_actor_mut(object)?.word_214 = numerator / u32::from(denominator);
            // 1000 does not intersect the native low-nine-bit dirty mask.
            self.owned_mut(object)?.state.base.flags |= 0x1000;
        }
        self.finish_actor_initialization(object)?;
        if self.object(object)?.base.flags & 0x0020_0000 != 0 {
            let terrain = terrain.ok_or(DerivedActorError::MissingPershipTerrain)?;
            let [x, y, z] = self
                .object(object)?
                .base
                .position_words
                .ok_or(DerivedActorError::MissingPosition(object))?;
            let radius = self.actor(object)?.rotating.visual.radius_word;
            let floor = i32::from(terrain.height_at([x, z])) + i32::from(radius >> 2);
            if i32::from(y as i16) < floor {
                self.owned_mut(object)?.state.base.position_words = Some([x, floor as u16, z]);
            }
        }
        Ok(())
    }
}
