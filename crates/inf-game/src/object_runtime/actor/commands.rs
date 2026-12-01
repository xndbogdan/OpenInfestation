//! The commands an actor can be given, and how a command list is walked.
//!
//! Exact shared actor virtual +04, 0047ADA0, and its 00479E10 command walk.

use inf_formats::{
    grant_is_owned, ConditionalInstanceWord, GrantClosureError, InstanceCommandPayload,
    InstanceCommandTarget, InstanceCommandView, GRANT_MASK_WORDS,
};
use thiserror::Error;

use super::super::{
    construction::{run_commands, CommandPolicy},
    ObjectArena, ObjectCommandRejection, ObjectConstructionError, ObjectError, ObjectId,
    ObjectInstanceCommands,
};
use super::initialization::map_actor_selector;
use super::{ActorExtension, InstanceCommandAllocationError};
use crate::ResidentRuntime;

/// What an actor command borrows: the resident runtime and the first player's mask.
#[derive(Clone, Copy, Debug)]
pub struct ActorCommandContext<'a> {
    pub runtime: &'a ResidentRuntime,
    /// Actual first-player +A0 mask (PlayerSaveState::owner_a0), selected by
    /// 00488AA0's list lookup. None means no player, not an all-zero mask.
    pub first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
    /// Current H12 surface, consumed only by commands that sample terrain.
    pub terrain: Option<&'a crate::terrain_runtime::TerrainRuntime>,
}

/// The ways actor command can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ActorCommandError {
    /// Actor command requires the current terrain surface.
    #[error("actor command requires the current terrain surface")]
    MissingTerrain,
    /// Passed up unchanged from `super::WarpgateError`.
    #[error(transparent)]
    Warpgate(#[from] super::WarpgateError),
    /// Passed up unchanged from `super::DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] super::DerivedActorError),
    /// Passed up unchanged from `super::ObjectivesError`.
    #[error(transparent)]
    Objectives(#[from] super::ObjectivesError),
    /// Actor command decoder target does not match its implemented dispatch.
    #[error("actor command decoder target does not match its implemented dispatch")]
    WrongTarget,
    /// Command ... has an incompatible decoded payload.
    #[error("command {0} has an incompatible decoded payload")]
    Payload(i32),
    /// Command ... grants an ID and needs the executable grant table.
    #[error("command {0} grants an ID and needs the executable grant table")]
    MissingGrantTable(i32),
    /// Actor command code reached missing conditional WORD at allocation_offset.
    #[error("actor command {code} reached missing conditional WORD at {allocation_offset:#x}")]
    MissingConditionalWord { code: i32, allocation_offset: u32 },
    /// Actor command code reached missing conditional DWORD at allocation_offset.
    #[error("actor command {code} reached missing conditional DWORD at {allocation_offset:#x}")]
    MissingConditionalDword { code: i32, allocation_offset: u32 },
    /// Passed up unchanged from `GrantClosureError`.
    #[error(transparent)]
    Grant(#[from] GrantClosureError),
    /// Passed up unchanged from `InstanceCommandAllocationError`.
    #[error(transparent)]
    Allocation(#[from] InstanceCommandAllocationError),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
}

impl ObjectArena {
    /// Execute one shared command. False is native rejection; data/lifetime
    /// failures are explicit host errors. Disposal commands still return true.
    pub fn apply_actor_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        let actor = self.actor(object)?;
        let shared_dispatch = command.target == InstanceCommandTarget::SharedActor;
        let intro_stage_delegation = command.target == InstanceCommandTarget::Constructor(88)
            && matches!(actor.extension, ActorExtension::IntroStage(_))
            && command.code.value <= 15;
        // 00454A30, the pickup spawner's +04, passes codes through 15 on.
        let pickup_spawner_delegation = command.target == InstanceCommandTarget::Constructor(53)
            && matches!(actor.extension, ActorExtension::PickupSpawner(_))
            && command.code.value <= 15;
        // 00458C40, the Bomb's +04, passes codes through 15 on.
        let bomb_delegation = command.target == InstanceCommandTarget::Constructor(29)
            && matches!(&actor.extension, ActorExtension::BehaviorResource(state) if state.selector == 29)
            && command.code.value <= 15;
        // 00454880, the mining rig's +04, passes codes through 15 on.
        let mining_rig_delegation = command.target == InstanceCommandTarget::Constructor(52)
            && matches!(actor.extension, ActorExtension::MiningRig(_))
            && command.code.value <= 15;
        // 00405D10, the Boulders' +04, passes codes through 15 on.
        let boulders_delegation = command.target == InstanceCommandTarget::Constructor(59)
            && matches!(actor.extension, ActorExtension::Boulders(_))
            && command.code.value <= 15;
        // 0042D6F0, the zone's +04, passes codes through 15 on.
        let helniazine_zone_delegation = command.target == InstanceCommandTarget::Constructor(74)
            && matches!(actor.extension, ActorExtension::HelniazineZone(_))
            && command.code.value <= 15;
        // 0043C2A0, the capture node's +04, passes codes through 15 on.
        let capture_node_delegation = command.target == InstanceCommandTarget::Constructor(84)
            && matches!(actor.extension, ActorExtension::CaptureNode(_))
            && command.code.value <= 15;
        // 00478860, the Force Field's +04, passes codes through 15 on.
        let force_field_delegation = command.target == InstanceCommandTarget::Constructor(18)
            && matches!(actor.extension, ActorExtension::ForceField(_))
            && command.code.value <= 15;
        // 0046E4F0, the Prison Unit's +04, passes codes through 15 on; its
        // code 16, the radius, is not ported.
        let prison_unit_delegation = command.target == InstanceCommandTarget::Constructor(17)
            && matches!(actor.extension, ActorExtension::PrisonUnit(_))
            && command.code.value <= 15;
        // 00473F70, the Remote Beamer's +04, passes codes through 15 on;
        // its code 16, the range, is not ported.
        let remote_beamer_delegation = command.target == InstanceCommandTarget::Constructor(55)
            && matches!(actor.extension, ActorExtension::RemoteBeamer(_))
            && command.code.value <= 15;
        // 00411100, the barrier's +04, passes codes through 15 on.
        let barrier_delegation = command.target == InstanceCommandTarget::Constructor(69)
            && matches!(actor.extension, ActorExtension::Barrier(_))
            && command.code.value <= 15;
        // 0048BBF0, 0040A1D0 and 0043B7D0 reach 0047ADA0 through 0040D9C0.
        let structure_delegation = matches!(
            (command.target, &actor.extension),
            (
                InstanceCommandTarget::Constructor(15),
                ActorExtension::Factory(_)
            ) | (
                InstanceCommandTarget::Constructor(30),
                ActorExtension::Warpgate(_)
            ) | (
                InstanceCommandTarget::Constructor(37),
                ActorExtension::TerrainBridge(_)
            ) | (
                InstanceCommandTarget::Constructor(39),
                ActorExtension::CourseTarget(_)
            ) | (
                InstanceCommandTarget::Constructor(47),
                ActorExtension::Siren(_)
            ) | (
                InstanceCommandTarget::Constructor(49),
                ActorExtension::SeismicStabiliser(_)
            )
        ) && command.code.value <= 15;
        let derived_delegation = matches!(
            command.target,
            InstanceCommandTarget::DerivedActor
                | InstanceCommandTarget::AiUnit
                | InstanceCommandTarget::GroundUnit
                | InstanceCommandTarget::Constructor(
                    6 | 7 | 9 | 10 | 11 | 12 | 21 | 33 | 34 | 35 | 36 | 60 | 77
                )
        ) && matches!(actor.extension, ActorExtension::Derived(_))
            && command.code.value <= 15;
        if !shared_dispatch
            && !intro_stage_delegation
            && !pickup_spawner_delegation
            && !bomb_delegation
            && !mining_rig_delegation
            && !boulders_delegation
            && !helniazine_zone_delegation
            && !capture_node_delegation
            && !force_field_delegation
            && !barrier_delegation
            && !remote_beamer_delegation
            && !prison_unit_delegation
            && !structure_delegation
            && !derived_delegation
        {
            return Err(ActorCommandError::WrongTarget);
        }
        let code = command.code.value;
        if !(0..=15).contains(&code) {
            return Ok(false);
        }
        // 00488AA0 returns before the operand read. Even missing/invalid
        // operand bytes are irrelevant to this no-player branch.
        if matches!(code, 13 | 14) && context.first_player_grants.is_none() {
            return Ok(true);
        }
        use InstanceCommandPayload::*;
        match (code, &command.payload) {
            (0 | 1 | 3, NoPayloadRead) => {}
            (2, ModelSlot(model)) => {
                self.set_visual_model(object, model.raw.value, context.runtime)?
            }
            (4, ActorWords8e(value)) => self.actor_mut(object)?.velocity = value.value,
            (5, ActorWord8c(value)) => self.actor_mut(object)?.mass = value.value,
            (6, ActorSelectorB4(value)) => {
                self.actor_mut(object)?.team = map_actor_selector(value.value)
            }
            (7, ActorMaximumHealth(value)) => {
                self.actor_mut(object)?.maximum_health = Some(value.value)
            }
            (8, ActorCurrentHealth(value)) => self.actor_mut(object)?.health = value.value,
            (9, ActorWord7a(value)) => self.actor_mut(object)?.grant_id = value.value,
            (10, ActorShiftedByte7c(value)) => {
                self.actor_mut(object)?.retaliation_7c = (value.value >> 8) as u8
            }
            (11, ActorShiftedByte7d(value)) => {
                self.actor_mut(object)?.retaliation_7d = (value.value >> 8) as u8
            }
            (12, ActorStateC4(value)) => {
                self.actor_mut(object)?.life_state = value.value as u32;
                if value.value < 3 {
                    // Sticky 8000 is outside the low-nine-bit dirty mask.
                    self.owned_mut(object)?.state.base.flags |= 0x8000;
                }
            }
            (13, ActorDisableUnlessBit(value)) | (14, ActorDisableIfBit(value)) => {
                let index = match value {
                    ConditionalInstanceWord::Available(field) => field.value,
                    ConditionalInstanceWord::OutsideAllocation { allocation_offset } => {
                        return Err(ActorCommandError::MissingConditionalWord {
                            code,
                            allocation_offset: *allocation_offset,
                        });
                    }
                };
                let owned = grant_is_owned(context.first_player_grants.unwrap(), u32::from(index))?;
                if owned == (code == 14) {
                    self.dispose(object)?;
                }
            }
            (15, ActorWord76(value)) => self.actor_mut(object)?.word_76 = Some(value.value),
            _ => return Err(ActorCommandError::Payload(code)),
        }
        Ok(true)
    }

    /// 00479E10 for the exact shared vtable. Its +38 guard is 00401370
    /// (always true); derived guards remain separate. A rejection retains
    /// prior effects and the object: deletion belongs to enclosing completion
    /// owner 004602D0.
    pub fn run_actor_commands(
        &mut self,
        object: ObjectId,
        resource_argument: u32,
        suffix: Option<ObjectInstanceCommands<'_>>,
        context: ActorCommandContext<'_>,
    ) -> Result<Option<ObjectCommandRejection>, ObjectConstructionError> {
        self.actor(object)?;
        run_commands(
            self,
            context.runtime,
            object,
            CommandPolicy::SharedActor {
                first_player_grants: context.first_player_grants,
                allocation: None,
            },
            resource_argument,
            suffix,
        )
    }
}
