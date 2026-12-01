//! The Flying Escort behaviour of the perships and alien ships: its score, how it
//! starts and its update.
//!
//! The Flying Escort descriptor of class 34 (pership) and 35 (index 7 of
//! `005329F8`, index 9 of `00533D38`): score `0043FCE0` over the escort
//! source `00428990`, change `00435220` over the actor's `+E4`, which is
//! `00428AB0` on both tables, and update `0043FD20` over `00428B80`.

use thiserror::Error;

use super::{AiUnitClass, DerivedActorError};
use crate::object_runtime::{ActorHandle, FollowTargetRequest, ObjectArena, ObjectError, ObjectId};

/// `00428AD6`: the status at `+228`, "Flying Escort".
pub const FLYING_ESCORT_STATUS: u32 = 0x0053_1210;
/// `00428B2B`/`00428B52`: the least reach and span the change stores.
const LEAST_REACH: i32 = 0xa4;
const LEAST_SPAN: i32 = 0xfa;

/// The ways flying escort can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FlyingEscortError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// `00428B12` calls the new target's `+10` without a NULL test.
    #[error("actor {0:?}'s escort target allocation returned NULL, whose +10 retail calls")]
    NullTarget(ObjectId),
    /// Actor's escort update reads its unwritten +offset.
    #[error("actor {actor:?}'s escort update reads its unwritten +{offset:X}")]
    Uninitialized { actor: ObjectId, offset: u16 },
}

impl ObjectArena {
    /// `00428AB0`, the escort's `+E4`. Entering, `+228` names it, a follow
    /// target on the `+20C` actor (`004825D0(+20C, 0)`) replaces `+148`
    /// (the old one is not released), and with that actor resolved (its
    /// `+10`) `+234` becomes its radius WORD `+28`, at least `0xA4`, and
    /// `+230` that plus twice the escort's own, at least `0xFA`. Leaving
    /// does nothing.
    pub fn change_flying_escort(
        &mut self,
        actor: ObjectId,
        entering: bool,
    ) -> Result<(), FlyingEscortError> {
        if !entering {
            return Ok(());
        }
        self.ai_unit_actor_mut(actor)?.status = FLYING_ESCORT_STATUS;
        let handle = ActorHandle::from_raw(self.ai_unit_actor(actor)?.placement_reference);
        let target = self
            .follow_target_resource(FollowTargetRequest::resolve_actor(handle))?
            .ok_or(FlyingEscortError::NullTarget(actor))?;
        self.derived_actor_mut(actor)?.target = Some(target);
        let data = self.native_target(target)?;
        let Some(escorted) = self.resolve_target_actor(&data)? else {
            return Ok(());
        };
        let reach = i32::from(self.object(escorted)?.base.size).max(LEAST_REACH);
        let own = i32::from(self.object(actor)?.base.size);
        let span = reach.wrapping_add(own.wrapping_mul(2)).max(LEAST_SPAN);
        let (reach, span) = (reach as u32, span as u32);
        match &mut self.ai_unit_actor_mut(actor)?.class {
            AiUnitClass::AlienShip(state) => (state.word_234, state.word_230) = (reach, span),
            AiUnitClass::Pership(state) => (state.word_234, state.word_230) = (reach, span),
            _ => return Err(DerivedActorError::NotAlienShip(actor).into()),
        }
        Ok(())
    }

    /// `00428B80`, the escort's update: past half a second in it (`+188`,
    /// signed) and within 500 of its target (`+14C`, signed), the escort
    /// asks for a new choice (`+22E |= 1`).
    pub fn update_flying_escort(&mut self, actor: ObjectId) -> Result<(), FlyingEscortError> {
        let unknown = |offset| FlyingEscortError::Uninitialized { actor, offset };
        let elapsed = self.ai_unit_actor(actor)?.descriptor_words[0].ok_or(unknown(0x188))?;
        if (elapsed as i32) <= 500_000 {
            return Ok(());
        }
        let distance = self
            .derived_actor(actor)?
            .target_distance
            .ok_or(unknown(0x14c))?;
        if (distance as i32) < 500 {
            self.ai_unit_actor_mut(actor)?.change_flags |= 1;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "descriptor_escort_tests.rs"]
mod tests;
