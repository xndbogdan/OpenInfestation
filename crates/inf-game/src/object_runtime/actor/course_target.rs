//! A course target (class 39): a destructible target on a course; it also holds
//! a Force Field up.
//!
//! Class 39, 0043B6D0 over 0040D800 over the shared actor (final
//! 00522398): a destructible course target. Construction, commands
//! 0043B7D0, postinitialization 0040E000, the 0043B720 after-load that links
//! it to other actors, and its 0043BDF0 messages are owned. Its damage,
//! death, update and fuse are in [`course`].

use std::sync::Arc;

use inf_formats::{InstanceCommandPayload, InstanceCommandTarget, InstanceCommandView};

use super::{
    intro_stage::{
        InstanceCommandAllocation, InstanceCommandAllocationError, RetainedInstanceCommand,
    },
    structure::{FamilyLinkChange, StructureState},
    ActorCommandContext, ActorCommandError, ActorConstructionError, ActorConstructionRequest,
    ActorExtension, FactoryError, FactoryStaffHost,
};
use crate::object_runtime::{
    world_load::world_completion_bit, GrantOwner, LiveGrantOperation, LiveGrantRequest,
    ObjectArena, ObjectError, ObjectId, WorldLoadError,
};

mod course;
pub use course::{
    CourseTargetCountdown, CourseTargetDeathHost, CourseTargetError, CourseTargetHost,
    CourseTargetMissionWrite, CourseTargetUpdateHost, FUSE_SOUND,
};

/// 0043B6D0's writes after 0040D800.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseTargetState {
    pub intermediate: StructureState,
    /// Code 21's retained operand: a count and a relocated array of
    /// one-based placement references, rewritten to handles at after-load.
    pub retained_158: Option<RetainedInstanceCommand>,
    pub word_15c: u32,
    /// +160 (retail): the seconds of the destruction countdown; zero takes
    /// 0040DB40 instead.
    pub countdown_seconds: u8,
    pub byte_161: u8,
    /// A completed target with this flag sets session byte G+1C3.
    pub byte_162: u8,
    pub byte_163: u8,
    /// Messages 0xB/0xC clear or set it.
    pub byte_164: u8,
    /// Disables the player-proximity effects of the update.
    pub byte_165: u8,
    /// Messages 0x14/0x15 add or subtract their argument.
    pub byte_166: u8,
}

impl CourseTargetState {
    fn new() -> Self {
        Self {
            intermediate: StructureState::new(),
            retained_158: None,
            word_15c: 0,
            countdown_seconds: 0,
            byte_161: 0,
            byte_162: 0,
            byte_163: 0,
            byte_164: 0,
            byte_165: 0,
            byte_166: 0,
        }
    }
}

/// One 0047DD40 delivery from the after-load, recorded for the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CourseTargetLinkDelivery {
    pub target: ObjectId,
    pub code: i32,
    pub change: FamilyLinkChange,
}

/// What 0043B720 reached for one target.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CourseTargetAfterLoad {
    pub deliveries: Vec<CourseTargetLinkDelivery>,
    /// Native writes session byte G+1C3 = 1 here.
    pub sets_session_1c3: bool,
    pub disposed: bool,
}

impl ObjectArena {
    /// Builds a course-target actor.
    pub fn allocate_course_target(
        &mut self,
        request: ActorConstructionRequest<'_>,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_actor(request)?;
        self.actor_mut(object)?.extension =
            ActorExtension::CourseTarget(Box::new(CourseTargetState::new()));
        Ok(object)
    }

    /// The `CourseTargetState` of this object, or an error if the object is not of this kind.
    pub fn course_target(&self, object: ObjectId) -> Result<&CourseTargetState, ObjectError> {
        match &self.actor(object)?.extension {
            ActorExtension::CourseTarget(state) => Ok(state),
            _ => Err(ObjectError::NotCourseTarget(object)),
        }
    }

    pub(in crate::object_runtime) fn course_target_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut CourseTargetState, ObjectError> {
        match &mut self.actor_mut(object)?.extension {
            ActorExtension::CourseTarget(state) => Ok(state),
            _ => Err(ObjectError::NotCourseTarget(object)),
        }
    }

    /// `00468160`'s target arm against a course target, whose `+D0` is
    /// `0043BEA0`: the family's staff take (`0040DAB0`), and a take that
    /// fills a target that had room grants its nonzero `+7A` to the first
    /// player (`00488AA0`'s `+9C`, `004750C0`). The Defence Satellite's
    /// hangar grants "Defence satellite captured" this way. A refusal sets
    /// the scientist's `+22E` bit 0.
    pub fn scientist_reaches_course_target<H: FactoryStaffHost>(
        &mut self,
        scientist: ObjectId,
        target: ObjectId,
        host: &mut H,
    ) -> Result<bool, FactoryError<H::Error>> {
        self.course_target(target)?;
        // 0043BEB8: SETG over +CC(0), the free staff as a signed count.
        let had_room = (self.free_staff(target, None)? as i32) > 0;
        if !self.take_scientist_staff(target, scientist, host)? {
            self.scientist_refused(scientist)?;
            return Ok(false);
        }
        let grant = self.actor(target)?.grant_id;
        if had_room && self.free_staff(target, None)? == 0 && grant != 0 {
            let player = self
                .first_player()
                .ok_or(FactoryError::CourseTargetFirstPlayer)?;
            self.mutate_live_grants(
                LiveGrantRequest {
                    target: GrantOwner::Player9c(player),
                    operation: LiveGrantOperation::SetRaw {
                        id: u32::from(grant),
                    },
                },
                &host.grants(),
            )?;
        }
        Ok(true)
    }

    /// 0043B7D0: shared commands through 15, 0040D9C0 below 21, then the
    /// class stores. It has no case 26 and returns zero for it.
    pub fn apply_course_target_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
        allocation: Option<&Arc<InstanceCommandAllocation>>,
    ) -> Result<bool, ActorCommandError> {
        if command.target != InstanceCommandTarget::Constructor(39) {
            return Err(ActorCommandError::WrongTarget);
        }
        self.course_target(object)?;
        let code = command.code.value;
        if code <= 15 {
            return self.apply_actor_command(object, command, context);
        }
        let state = self.course_target_mut(object)?;
        if let Some(result) = state.intermediate.apply_command(code, &command.payload) {
            let dirty_0200 = result.map_err(ActorCommandError::Payload)?;
            if dirty_0200 {
                self.owned_mut(object)?.state.base.dirty_word |= 0x0200;
            }
            return Ok(true);
        }
        use InstanceCommandPayload::*;
        match (code, &command.payload) {
            (21, RetainedPayloadPointer { allocation_offset }) => {
                let allocation = allocation.ok_or(InstanceCommandAllocationError::MissingOwner)?;
                if allocation_offset.checked_sub(4) != Some(command.command_offset)
                    || *allocation_offset as usize
                        > allocation.main_payload().end - allocation.main_payload().start
                {
                    return Err(InstanceCommandAllocationError::RetainedOffset {
                        allocation_offset: *allocation_offset,
                    }
                    .into());
                }
                state.retained_158 = Some(RetainedInstanceCommand::new(
                    Arc::clone(allocation),
                    *allocation_offset,
                ));
            }
            (22, CourseTargetDword15c(value)) => state.word_15c = value.value,
            (23, CourseTargetFlag(value)) => state.byte_162 = u8::from(value.value != 0),
            (24, CourseTargetByte160(value)) => state.countdown_seconds = value.value,
            (25, CourseTargetFlag(value)) => state.byte_163 = u8::from(value.value != 0),
            (27, CourseTargetFlag(value)) => state.byte_161 = u8::from(value.value != 0),
            (28, CourseTargetFlag(value)) => state.byte_165 = u8::from(value.value != 0),
            (21..=25 | 27 | 28, _) => return Err(ActorCommandError::Payload(code)),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 0043B720, class 39's +34. It tests the placement's completion
    /// (0048EA80 over signed +78) and clears +138. Each retained reference is
    /// resolved through 0047F7B0, stored back as a handle, and sent message 7
    /// through 0047DD40 (no range); a completed target also sends message 8.
    /// The count and array pointer are reread per row. A completed target
    /// then sets G+1C3 when +162 is set and disposes itself. The receiver's
    /// own 0047D670 runs inside its +98, so `apply` takes each delivery's
    /// state change before the next message.
    pub(crate) fn initialize_course_target_after_load(
        &mut self,
        object: ObjectId,
        world_completion: &[u32; 4],
        apply: &mut dyn FnMut(
            &mut ObjectArena,
            &CourseTargetLinkDelivery,
        ) -> Result<(), WorldLoadError>,
    ) -> Result<CourseTargetAfterLoad, WorldLoadError> {
        let index = self.actor(object)?.death_index as i8;
        let completed = world_completion_bit(world_completion, index);
        let state = self.course_target_mut(object)?;
        state.intermediate.byte_138 = 0;
        let retained = state.retained_158.clone();
        let mut reached = CourseTargetAfterLoad::default();
        if let Some(retained) = retained {
            let owner = retained.allocation();
            let image = owner.runtime_allocation();
            let base = retained.allocation_offset;
            let mut row = 0_u32;
            while (row as i32) < image.dword(base)? as i32 {
                let field = base.checked_add(4).ok_or(WorldLoadError::OffsetOverflow)?;
                let at = super::intro_stage::intro_stage_row(owner, field, row)?;
                let reference = image.dword(at)? as i32;
                let handle = self.actor_handle_by_placement(reference)?;
                image.write_dword(at, handle.raw())?;
                for code in [7, 8].into_iter().take(if completed { 2 } else { 1 }) {
                    if let Some(delivery) = self.deliver_link_message(handle, code)? {
                        apply(self, &delivery)?;
                        reached.deliveries.push(delivery);
                    }
                }
                row += 1;
            }
        }
        if completed {
            reached.sets_session_1c3 = self.course_target(object)?.byte_162 != 0;
            self.dispose(object)?;
            reached.disposed = true;
        }
        Ok(reached)
    }

    /// 0047DD40 with zero range from an after-load: resolve the handle
    /// (0047AD90), then the target's +98. Selectors 2 and 66 stay explicit
    /// boundaries: selector 2's 00420BE0 looks up the player first.
    fn deliver_link_message(
        &mut self,
        handle: crate::object_runtime::ActorHandle,
        code: i32,
    ) -> Result<Option<CourseTargetLinkDelivery>, WorldLoadError> {
        let Some(target) = self.resolve_actor_handle(handle)? else {
            return Ok(None);
        };
        use super::DerivedActorClass;
        let change = match &self.actor(target)?.extension {
            ActorExtension::Factory(_) => self.factory_message(target, code)?,
            ActorExtension::Warpgate(_) => self.warpgate_message(target, code)?,
            ActorExtension::TerrainBridge(_) => self.terrain_bridge_message(target, code)?,
            // 0047FE10 passes links 7 and 8 to the family's 0040DE70.
            ActorExtension::Siren(_) => self.structure_message(target, code)?,
            ActorExtension::CourseTarget(_) => self.course_target_message(target, code)?,
            // 004546F0: the mining rig's links.
            ActorExtension::MiningRig(_) => {
                self.mining_rig_message(target, code)?;
                FamilyLinkChange::None
            }
            // 0042D6B0: the zone's links.
            ActorExtension::HelniazineZone(_) => {
                self.helniazine_zone_message(target, code)?;
                FamilyLinkChange::None
            }
            // 004787E0: the Force Field's links.
            ActorExtension::ForceField(_) => {
                self.force_field_message(target, code)?;
                FamilyLinkChange::None
            }
            // 004864B0 retires the Powerball on 5 alone.
            ActorExtension::Powerball if code == super::POWERBALL_RETIRE_MESSAGE => {
                return Err(ObjectError::LinkMessageBoundary(target).into())
            }
            ActorExtension::Powerball => FamilyLinkChange::None,
            // 00454160 retires the rock on 5 alone.
            ActorExtension::FallingRock(_) if code == super::ROCK_RETIRE_MESSAGE => {
                return Err(ObjectError::LinkMessageBoundary(target).into())
            }
            ActorExtension::FallingRock(_) => FamilyLinkChange::None,
            // 00527908 keeps the family's own +98, 0040DE70.
            ActorExtension::SeismicStabiliser(_) => self.structure_message(target, code)?,
            ActorExtension::Barrier(_) => match self.barrier_message(target, code)? {
                super::BarrierMessage::Done => FamilyLinkChange::None,
                super::BarrierMessage::Release { grant } => FamilyLinkChange::Release { grant },
            },
            // 004045F0, the shared and selector-16/59/73/84/88/90/93 +98,
            // returns zero; the spawner's 00454AB0 acts on 0xF only.
            ActorExtension::Shared
            | ActorExtension::EndingDirector(_)
            | ActorExtension::PursuitShip(_)
            | ActorExtension::AlienAttack(_)
            | ActorExtension::WorldCamera(_)
            | ActorExtension::Boulders(_)
            | ActorExtension::EcmUnit(_)
            | ActorExtension::RemoteBeamer(_)
            | ActorExtension::PrisonUnit(_)
            | ActorExtension::Receiver
            | ActorExtension::CaptureNode(_)
            | ActorExtension::IntroStage(_)
            | ActorExtension::CinematicHelper(_)
            | ActorExtension::PickupSpawner(_)
            | ActorExtension::Banner(_)
            | ActorExtension::BannerBase
            | ActorExtension::AttractDemoActor(_) => FamilyLinkChange::None,
            ActorExtension::Derived(derived) => match &derived.class {
                DerivedActorClass::Turret(_) => self.turret_link_message(target, code)?,
                DerivedActorClass::Objectives(_) => self.objectives_link_message(target, code)?,
                // 004270B0 (central derived, the family/probe/4236 bases and
                // selectors 10/34/35/36/77) and scientist's 00468BE0 act
                // only on codes 0xD and 0x16.
                DerivedActorClass::Base
                | DerivedActorClass::Eye(_)
                | DerivedActorClass::AiUnit(_) => FamilyLinkChange::None,
                DerivedActorClass::AcamVehicle(_) => {
                    return Err(ObjectError::LinkMessageBoundary(target).into())
                }
            },
            ActorExtension::DyingEffect(_) | ActorExtension::BehaviorResource(_) => {
                return Err(ObjectError::LinkMessageBoundary(target).into())
            }
        };
        Ok(Some(CourseTargetLinkDelivery {
            target,
            code,
            change,
        }))
    }

    /// 0043BDF0, class 39's +98, for the link codes. Messages 0xB/0xC
    /// set +164 and, with +160 set, retire the actor through 0047CE90;
    /// 0x14/0x15 adjust +166 by the argument. Those need the world's
    /// services and stay boundaries here; every other code is 0040DE70.
    pub(super) fn course_target_message(
        &mut self,
        object: ObjectId,
        code: i32,
    ) -> Result<FamilyLinkChange, ObjectError> {
        if matches!(code, 0xb | 0xc | 0x14 | 0x15) {
            return Err(ObjectError::LinkMessageBoundary(object));
        }
        self.structure_message(object, code)
    }
}

#[cfg(test)]
#[path = "course_target_tests.rs"]
mod tests;
