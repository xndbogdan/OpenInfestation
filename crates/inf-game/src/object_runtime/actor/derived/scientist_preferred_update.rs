//! The scientist's preferred-target update: the target, terrain and grant
//! services are asked in order and an error stops the update where it reached.
//!
//! The Scientist's preferred-target update (469310 with +13C = 467660 and
//! 467720). The real target, terrain and grant owners keep every prefix they
//! reached when an error stops the update. The first nonzero grant may need
//! the +14C value the constructor leaves unwritten; nothing seeds it.
use crate::object_runtime::{
    terrain_furniture_grant, DerivedActorError, FamilyGrantGridError, FamilyGrantGridHost,
    FamilyTerrainGrantRequest, GrantOwner, LiveGrantContext, LiveGrantError, LiveGrantOperation,
    LiveGrantRequest, NativeHeapRef, ObjectArena, ObjectError, ObjectId,
};
use thiserror::Error;

/// Inputs for one preferred-target update of a scientist: elapsed microseconds and the live grants.
#[derive(Clone, Copy, Debug)]
pub struct ScientistPreferredUpdateRequest<'context, 'source> {
    pub microseconds: u32,
    pub live_grants: &'context LiveGrantContext<'source>,
}

/// The ways scientist preferred update can fail.
#[derive(Debug, Error)]
pub enum ScientistPreferredUpdateError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Class(#[from] DerivedActorError),
    /// Scientist actor requires retained field+offset.
    #[error("scientist {actor:?} requires retained field+{offset:X}")]
    RequiredField { actor: ObjectId, offset: u16 },
    /// Target requires retained WORD+offset.
    #[error("target {target:?} requires retained WORD+{offset:X}")]
    RequiredTargetField { target: NativeHeapRef, offset: u16 },
    /// Passed up unchanged from `FamilyGrantGridError<E>`.
    #[error(transparent)]
    Terrain(#[from] FamilyGrantGridError<E>),
    /// Passed up unchanged from `LiveGrantError`.
    #[error(transparent)]
    Grant(#[from] LiveGrantError),
}

impl ObjectArena {
    /// The supplied owner is the actual Scientist virtual. No profile, actor slot,
    /// mission or model selects behavior. This body reads148 once, never refreshes
    /// target+18 or computes a replacement for retained14C.
    pub fn update_scientist_preferred_target<H: FamilyGrantGridHost>(
        &mut self,
        actor: ObjectId,
        request: ScientistPreferredUpdateRequest<'_, '_>,
        host: &mut H,
    ) -> Result<(), ScientistPreferredUpdateError<H::Error>> {
        //Authenticate the represented complete Scientist receiver domain.
        self.scientist_actor(actor)?;
        let reference = self.derived_actor(actor)?.target.ok_or(
            ScientistPreferredUpdateError::RequiredField {
                actor,
                offset: 0x148,
            },
        )?;
        let target = self.native_target(reference)?;
        let grant = if target.kind_word() == 2 {
            //467677 uses the actual allocation's virtual10, not kind-based
            //reconstruction of a new follow target.
            match self.resolve_target_actor(&target)? {
                Some(referent) => self.actor(referent)?.grant_id,
                None => 0,
            }
        } else {
            //467684 reads Z before X. Whole-point backing preserves unknown
            //words as one existing Option; no virtual1C or referent substitution.
            let focus = target.raw_focus_08_words().ok_or(
                ScientistPreferredUpdateError::RequiredTargetField {
                    target: reference,
                    offset: 0x0c,
                },
            )?;
            let z = focus[2];
            let x = focus[0];
            terrain_furniture_grant(self, FamilyTerrainGrantRequest { actor, xz: [x, z] }, host)?
        };
        if grant == 0 {
            //467698 ORs lowBYTE only; the retained highBYTE is untouched.
            self.ai_unit_actor_mut(actor)?.change_flags |= 0x000c;
            return Ok(());
        }
        //4676A5 precedes198, which precedes190. The first entered update is
        //before the movement tail, so authentic constructorNone must survive.
        let distance = self.derived_actor(actor)?.target_distance.ok_or(
            ScientistPreferredUpdateError::RequiredField {
                actor,
                offset: 0x14c,
            },
        )?;
        let threshold = self.ai_unit_actor(actor)?.descriptor_words[4].ok_or(
            ScientistPreferredUpdateError::RequiredField {
                actor,
                offset: 0x198,
            },
        )?;
        let mut delta = request.microseconds;
        if (distance as i32) > (threshold as i32) {
            let difference = distance.wrapping_sub(threshold);
            let difference = if (difference as i32) > 920 {
                920
            } else {
                difference
            };
            let scaled = ((difference.wrapping_mul(delta) as i32) >> 10) as u32;
            delta = delta.wrapping_sub(scaled);
        }
        let remaining = self.ai_unit_actor(actor)?.descriptor_words[2].ok_or(
            ScientistPreferredUpdateError::RequiredField {
                actor,
                offset: 0x190,
            },
        )?;
        if (remaining as i32) > (delta as i32) {
            self.ai_unit_actor_mut(actor)?.descriptor_words[2] =
                Some(remaining.wrapping_sub(delta));
            return Ok(());
        }
        //4676E3 flags first, then190 and194 before actual embedded24C setter.
        self.ai_unit_actor_mut(actor)?.change_flags |= 0x000c;
        self.ai_unit_actor_mut(actor)?.descriptor_words[2] = Some(0);
        self.ai_unit_actor_mut(actor)?.descriptor_words[3] = Some(1);
        //MOV BX preserves native highEBX, but every represented setter/record/
        //query consumer uses LOWWORD. No unowned upper-register value is invented.
        self.mutate_live_grants(
            LiveGrantRequest {
                target: GrantOwner::ScientistActor24c(actor),
                operation: LiveGrantOperation::SetRaw {
                    id: u32::from(grant),
                },
            },
            request.live_grants,
        )?;
        self.notify_scientist_single_grant(actor, u32::from(grant))?;
        Ok(())
    }

    /// Complete467720, separate from the whole-grant event22 difference owner.
    /// Its first-player NULL branch precedes all receiver/mask authentication.
    fn notify_scientist_single_grant(
        &mut self,
        actor: ObjectId,
        raw_grant: u32,
    ) -> Result<(), LiveGrantError> {
        let Some(player) = self.first_player() else {
            return Ok(());
        };
        let owned = self.live_grant_has(GrantOwner::Player9c(player), raw_grant as u16)?;
        self.scientist_actor_mut(actor)?.lacks_grant = u8::from(!owned);
        Ok(())
    }
}

#[cfg(test)]
#[path = "scientist_preferred_update/native_guards.rs"]
mod native_guards;
#[cfg(test)]
#[path = "scientist_preferred_update/tests.rs"]
mod tests;
