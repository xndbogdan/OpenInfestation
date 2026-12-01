//! A course gate (class 64).
//!
//! Class 64: constructor 004407C0 over 004404F0 (the rotating visual
//! 0047A490 plus an animation DWORD +6C and bytes +70..+72), final vtable
//! 00522A28, a course gate.
//!
//! The update +24 (00440520) eases +6C, the model value (004407B0), up to
//! 0xFFFF once the gate is passed and down to 0 before. While the first
//! player's primary actor is alive (+C4 = 3) and nearer than the gate's +28
//! extent, it records which side of the gate the actor is on (0047A660:
//! local Z above zero sets +70, otherwise +71). Seeing both sides passes the
//! gate through virtual +4C (00440810), once: a player's actor gets a 5000
//! repair (0046B2B0 kind 4) and sound 1 at the gate, and the linked actor
//! message 0x15 with the operand's second DWORD. The draw +2C (00440640)
//! lights the model with the world's H12 light, X and Z quartered, in style
//! 0x0E, or 0x28 once passed.

use std::sync::Arc;

use super::{
    ActorExtension, ActorMessage, ObjectArena, ObjectClass, ObjectError, ObjectId,
    PlayerActorLookupContext, PlayerActorLookupError, PlayerActorLookupRequest,
    PlayerCommandContext, PlayerCommandError, PlayerCommandOperation, PlayerCommandRequest,
    PlayerId, RetainedInstanceCommand, RotatingVisual,
};

/// A gate's state past the rotating visual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseGateState {
    pub rotating: RotatingVisual,
    /// +6C, the animation the model reads; zeroed by 004404F0.
    pub animation_6c: i32,
    /// +70/+71: the actor was seen on the positive/other side.
    pub side_70: u8,
    pub side_71: u8,
    /// +72: the gate has been passed.
    pub passed_72: u8,
    /// +74, command 3's operand: a placement reference (an actor handle
    /// after load) and the message's argument.
    pub link_74: Option<RetainedInstanceCommand>,
}

impl CourseGateState {
    pub(super) fn new() -> Self {
        Self {
            rotating: RotatingVisual::new(),
            animation_6c: 0,
            side_70: 0,
            side_71: 0,
            passed_72: 0,
            link_74: None,
        }
    }

    /// 004407B0: every selector reads +6C's low WORD.
    pub(super) fn model_value(&self) -> u16 {
        self.animation_6c as u16
    }
}

/// The message the gate's +4C sends its linked actor.
pub const COURSE_GATE_LINK_MESSAGE: i32 = 0x15;

impl ObjectArena {
    /// The `CourseGateState` of this object, or an error if the object is not of this kind.
    pub fn course_gate(&self, object: ObjectId) -> Result<&CourseGateState, ObjectError> {
        match &self.object(object)?.class {
            ObjectClass::CourseGate(state) => Ok(state),
            _ => Err(ObjectError::NotCourseGate(object)),
        }
    }

    pub(super) fn course_gate_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut CourseGateState, ObjectError> {
        match &mut self.owned_mut(object)?.state.class {
            ObjectClass::CourseGate(state) => Ok(state),
            _ => Err(ObjectError::NotCourseGate(object)),
        }
    }

    /// 004407E0 code 3: +74 keeps the operand's address.
    pub(super) fn set_course_gate_link(
        &mut self,
        object: ObjectId,
        allocation: &Arc<crate::object_runtime::InstanceCommandAllocation>,
        allocation_offset: u32,
    ) -> Result<(), ObjectError> {
        self.course_gate_mut(object)?.link_74 = Some(RetainedInstanceCommand::new(
            Arc::clone(allocation),
            allocation_offset,
        ));
        Ok(())
    }

    /// 00440890, the after-load +34: the operand's placement reference
    /// becomes that placement's actor handle (0047F7B0), in place.
    pub(super) fn initialize_course_gate_after_load(
        &mut self,
        object: ObjectId,
    ) -> Result<(), ObjectError> {
        let Some(link) = self.course_gate(object)?.link_74.clone() else {
            return Ok(());
        };
        let image = link.allocation().runtime_allocation();
        let reference = image
            .dword(link.allocation_offset)
            .map_err(|_| ObjectError::CourseGateLink(object))? as i32;
        let handle = self
            .actor_handle_by_placement(reference)
            .map_err(|_| ObjectError::CourseGateLink(object))?;
        image
            .write_dword(link.allocation_offset, handle.raw())
            .map_err(|_| ObjectError::CourseGateLink(object))
    }

    /// The update 00440520. Returns the actor that passed the gate: the caller runs
    /// virtual +4C ([`ObjectArena::pass_course_gate_gate`]) with it, and the
    /// side bytes are already cleared, as they are after native +4C.
    pub fn tick_course_gate(
        &mut self,
        object: ObjectId,
        microseconds: u32,
    ) -> Result<Option<ObjectId>, ObjectError> {
        let step = (microseconds >> 4) as i32;
        let state = self.course_gate_mut(object)?;
        let animation = state.animation_6c;
        state.animation_6c = if state.passed_72 != 0 {
            let raised = step.wrapping_add(animation);
            if raised >= 0xffff {
                0xffff
            } else {
                raised
            }
        } else if animation > step {
            animation - step
        } else {
            0
        };
        let base = &self.object(object)?.base;
        let extent = base.size;
        let here = base
            .position_words
            .ok_or(ObjectError::CourseGatePositionUnknown(object))?;
        let actor = self
            .first_player_primary_actor()?
            .filter(|&actor| self.actor(actor).is_ok_and(|state| state.life_state == 3));
        let mut offset = [0i16; 3];
        let distance = match actor {
            Some(actor) => {
                let there = self
                    .object(actor)?
                    .base
                    .position_words
                    .ok_or(ObjectError::CourseGatePositionUnknown(actor))?;
                offset = std::array::from_fn(|axis| there[axis].wrapping_sub(here[axis]) as i16);
                let square = offset.iter().fold(0i32, |sum, &delta| {
                    sum.wrapping_add(i32::from(delta).wrapping_mul(i32::from(delta)))
                });
                if square < 0 {
                    crate::frontend_camera::integer_sqrt(((square as u32) >> 2) as i32) << 1
                } else {
                    crate::frontend_camera::integer_sqrt(square)
                }
            }
            None => 0x7fff,
        };
        let clear = |arena: &mut Self| -> Result<(), ObjectError> {
            let state = arena.course_gate_mut(object)?;
            state.side_70 = 0;
            state.side_71 = 0;
            Ok(())
        };
        if distance >= i32::from(extent) {
            clear(self)?;
            return Ok(None);
        }
        // Without a live actor native still enters here when +28 exceeds
        // 0x7FFF, then transforms its stale stack offset.
        let actor = actor.ok_or(ObjectError::CourseGateStaleOffset(object))?;
        let local = self
            .course_gate(object)?
            .rotating
            .basis
            .inverse_words(offset);
        let state = self.course_gate_mut(object)?;
        if local[2] > 0 {
            state.side_70 = 1;
        } else {
            state.side_71 = 1;
        }
        if state.side_70 == 0 || state.side_71 == 0 {
            return Ok(None);
        }
        clear(self)?;
        Ok(Some(actor))
    }
}

/// The services the gate's +4C reaches.
pub trait CourseGatePassHost {
    /// `0044087E`: the linked actor's `+98(NULL, 0, 0x15, argument)` through
    /// the shared dispatcher ([`ObjectArena::receive_actor_message`]), with
    /// the effects its reply leaves to the world: a turret retires
    /// (`00402420`), a barrier grants its `+7A` and goes (`00411CE0`).
    fn message(
        &mut self,
        arena: &mut ObjectArena,
        target: ObjectId,
        message: ActorMessage,
    ) -> Result<(), String>;
    /// 0046B090 needs the process null handle.
    fn process(&self) -> Option<&crate::process_particles::factories::ParticleFactoryProcessState>;
    /// 0046B2B0(4, 5000) on the player whose actor passed, with the notice
    /// and pickup text it delivers.
    fn repair(&mut self, arena: &mut ObjectArena, player: PlayerId) -> Result<(), String>;
    /// 00487F10(1, gate position, 0x10000, 0x10000), then 004923C0.
    fn sound(&mut self, position: [u16; 3]) -> Result<(), String>;
    /// The setter context for the first player's command a message sets.
    fn command_context(&self) -> PlayerCommandContext<'_>;
}

/// The ways course gate pass can fail.
#[derive(Debug, thiserror::Error)]
pub enum CourseGatePassError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `PlayerActorLookupError`.
    #[error(transparent)]
    Lookup(#[from] PlayerActorLookupError),
    /// Passed up unchanged from `PlayerCommandError`.
    #[error(transparent)]
    Command(#[from] PlayerCommandError),
    /// Gate pass service failed: reason.
    #[error("gate {gate:?} pass service failed: {reason}")]
    Service { gate: ObjectId, reason: String },
}

impl ObjectArena {
    /// 00440810, virtual +4C, once per gate: a player's actor is repaired
    /// and the gate sounds; then the linked actor gets message 0x15 with
    /// the operand's second DWORD, and +72 is set.
    pub fn pass_course_gate_gate<H: CourseGatePassHost>(
        &mut self,
        gate: ObjectId,
        actor: ObjectId,
        host: &mut H,
    ) -> Result<(), CourseGatePassError> {
        if self.course_gate(gate)?.passed_72 != 0 {
            return Ok(());
        }
        let service = |reason| CourseGatePassError::Service { gate, reason };
        let handle = self.actor(actor)?.handle;
        let player = self.find_player_for_actor_handle(
            PlayerActorLookupRequest { handle },
            PlayerActorLookupContext {
                process: host.process(),
            },
        )?;
        if let Some(player) = player {
            host.repair(self, player).map_err(service)?;
            let position = self
                .object(gate)?
                .base
                .position_words
                .ok_or(ObjectError::CourseGatePositionUnknown(gate))?;
            host.sound(position).map_err(service)?;
        }
        if let Some(link) = self.course_gate(gate)?.link_74.clone() {
            let image = link.allocation().runtime_allocation();
            let read = |offset: u32| {
                image
                    .dword(offset)
                    .map_err(|_| CourseGatePassError::from(ObjectError::CourseGateLink(gate)))
            };
            let handle = read(link.allocation_offset)?;
            let argument = read(link.allocation_offset.wrapping_add(4))?;
            let target = self
                .resolve_actor_handle(crate::object_runtime::ActorHandle::from_raw(handle))
                .map_err(|_| ObjectError::CourseGateLink(gate))?;
            if let Some(target) = target {
                self.deliver_gate_message(gate, target, argument, host)?;
            }
        }
        self.course_gate_mut(gate)?.passed_72 = 1;
        Ok(())
    }

    /// The target's +98 with code 0x15. Class 30's 0048C470 counts
    /// +164 down by the argument and, at 0 or below, sets the first
    /// player's silent command 9. Every other class answers through the
    /// shared dispatcher: Shak'tahh's turrets retire and Defence
    /// Satellite's barriers go, and the rest ignore it.
    fn deliver_gate_message<H: CourseGatePassHost>(
        &mut self,
        gate: ObjectId,
        target: ObjectId,
        argument: u32,
        host: &mut H,
    ) -> Result<(), CourseGatePassError> {
        match &self.actor(target)?.extension {
            ActorExtension::Warpgate(_) => {
                if self.warpgate_count_down(target, argument)? {
                    if let Some(first) = self.first_player() {
                        self.apply_player_command(
                            PlayerCommandRequest {
                                player: first,
                                operation: PlayerCommandOperation::Set {
                                    raw_id: 9,
                                    silent: 1,
                                },
                            },
                            &host.command_context(),
                        )?;
                    }
                }
                Ok(())
            }
            _ => host
                .message(
                    self,
                    target,
                    ActorMessage {
                        sender: None,
                        distance_squared: 0,
                        code: COURSE_GATE_LINK_MESSAGE,
                        argument,
                    },
                )
                .map_err(|reason| CourseGatePassError::Service { gate, reason }),
        }
    }
}

#[cfg(test)]
#[path = "course_gate_tests.rs"]
mod tests;
