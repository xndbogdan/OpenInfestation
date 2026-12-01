//! How a pership dies: its entry draws no random numbers and its update runs the
//! shared status visual.
//!
//! class 34 (pership) dying: virtual +120 entry 00434130 and +11C update 004341A0,
//! reached through the shared descriptor wrappers 0043FE40/00435240. Unlike
//! class 35 (alien ship)'s 0043DEB0, the entry draws no RNG, and the update runs the
//! shared status visual 0047DFD0 instead of its own particles.

use thiserror::Error;

use crate::object_runtime::{
    ActorServiceAllocationRequest, ActorServiceResourceKind, ActorStateChangeRequest,
    DerivedActorError, FixedPositionTarget, NativeTarget, NativeTargetClass, NativeTargetError,
    ObjectArena, ObjectError, ObjectId, TargetNullHandleSource,
};

#[cfg(test)]
mod tests;

/// One call into a pership's dying behaviour: a change of state or an update tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PershipDyingRequest {
    /// 00434130 tests only the low byte of its argument.
    Change {
        entering: u32,
    },
    /// Update the dying behaviour for the elapsed microseconds.
    Update {
        microseconds: u32,
    },
}

/// An effect a dying pership asks the game to produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PershipDyingEffect {
    /// 0047DFD0 with the update's delta.
    StatusVisual { microseconds: u32 },
    /// 0047D670(0, process NULL, 0) once the descriptor has run 15 s.
    ChangeState(ActorStateChangeRequest),
}

/// What a dying pership needs from the game to produce its effects.
pub trait PershipDyingHost: TargetNullHandleSource {
    /// The error type these services fail with.
    type Error;
    /// Produces a dying effect for the pership.
    fn effect(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        effect: PershipDyingEffect,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
}

/// The ways pership dying can fail.
#[derive(Debug, Error)]
pub enum PershipDyingError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Class(#[from] DerivedActorError),
    /// Passed up unchanged from `NativeTargetError`.
    #[error(transparent)]
    Target(#[from] NativeTargetError),
    /// Class 34 (pership) actor requires field +offset at address.
    #[error("class 34 (pership) {actor:?} requires field +{offset:X} at {address:08X}")]
    RequiredField {
        actor: ObjectId,
        offset: u16,
        address: u32,
    },
    /// Class 34 (pership) requires current process NULL at address.
    #[error("class 34 (pership) requires current process NULL at {address:08X}")]
    MissingProcessNull { address: u32 },
    /// Class 34 (pership) dying service at address failed: error.
    #[error("class 34 (pership) dying service at {address:08X} failed: {error}")]
    Service { address: u32, error: E },
}

/// The descriptor's elapsed time +188 above which the actor leaves state 1.
const DYING_MICROSECONDS: i32 = 15_000_000;
/// 004341E7: the dive point's Y WORD (-5000).
const DIVE_Y: u16 = 0xec78;

impl ObjectArena {
    /// Runs one call of a pership's dying behaviour and returns the effects it produced.
    pub fn run_pership_dying<H: PershipDyingHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        request: PershipDyingRequest,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), PershipDyingError<H::Error>> {
        self.pership_actor(actor)?;
        match request {
            PershipDyingRequest::Change { entering } => {
                if entering as u8 == 0 {
                    return Ok(());
                }
                self.ai_unit_actor_mut(actor)?.status = 0x0053_0d3c;
                let target = match self
                    .allocate_actor_service(ActorServiceAllocationRequest {
                        kind: ActorServiceResourceKind::Target(NativeTargetClass::FixedPosition),
                    })
                    .map_err(NativeTargetError::from)?
                {
                    Some(reference) => {
                        // 00434153 reads 0054E894 only after the allocation.
                        let source = host
                            .target_null_handle()
                            .ok_or(PershipDyingError::MissingProcessNull { address: 0x43_4153 })?;
                        let position = self.pership_dying_position(actor)?;
                        self.construct_native_target(
                            reference,
                            NativeTarget::FixedPosition(FixedPositionTarget::from_point(
                                source,
                                Some(position),
                            )),
                        )?;
                        Some(reference)
                    }
                    None => None,
                };
                // 00434181 overwrites +148 without destroying its old target.
                self.derived_actor_mut(actor)?.target = target;
                let state = self.pership_actor_mut(actor)?;
                state.byte_238 = 0;
                state.word_230 = 0;
                Ok(())
            }
            PershipDyingRequest::Update { microseconds } => {
                let elapsed = self.ai_unit_actor(actor)?.descriptor_words[0].ok_or(
                    PershipDyingError::RequiredField {
                        actor,
                        offset: 0x188,
                        address: 0x43_41a6,
                    },
                )?;
                if elapsed as i32 > DYING_MICROSECONDS {
                    let source = host
                        .target_null_handle()
                        .ok_or(PershipDyingError::MissingProcessNull { address: 0x43_41b2 })?;
                    return self.pership_dying_effect(
                        actor,
                        PershipDyingEffect::ChangeState(ActorStateChangeRequest {
                            target_state: 0,
                            argument: 0,
                            source,
                        }),
                        0x43_41bc,
                        host,
                        rng,
                    );
                }
                self.pership_dying_effect(
                    actor,
                    PershipDyingEffect::StatusVisual { microseconds },
                    0x43_41cf,
                    host,
                    rng,
                )?;
                // X/Z are read after the visual; a NULL +148 faults natively.
                let [x, _, z] = self.pership_dying_position(actor)?;
                let reference =
                    self.derived_actor(actor)?
                        .target
                        .ok_or(PershipDyingError::RequiredField {
                            actor,
                            offset: 0x148,
                            address: 0x43_41ee,
                        })?;
                let mut target = self.native_target(reference)?;
                if target.kind_word() == 8 {
                    target.set_focus_08_words([x, DIVE_Y, z]);
                    self.write_native_target(reference, target)?;
                }
                Ok(())
            }
        }
    }

    fn pership_dying_position<E>(&self, actor: ObjectId) -> Result<[u16; 3], PershipDyingError<E>> {
        self.object(actor)?
            .base
            .position_words
            .ok_or(ObjectError::ActorPositionUnknown(actor).into())
    }

    fn pership_dying_effect<H: PershipDyingHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        effect: PershipDyingEffect,
        address: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), PershipDyingError<H::Error>> {
        host.effect(self, actor, effect, rng)
            .map_err(|error| PershipDyingError::Service { address, error })
    }
}
