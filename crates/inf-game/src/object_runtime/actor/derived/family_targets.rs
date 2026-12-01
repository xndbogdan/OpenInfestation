//! Family target storage and lifetime policies. Slot names retain native
//! offsets until each score producer's gameplay meaning is independently owned.

use super::{AiUnitClass, ProbeUnitClass};
use crate::object_runtime::{
    NativeTargetError, NativeWeightedTarget, ObjectArena, ObjectError, ObjectId,
    WeightedTargetRequest,
};

/// One of the target slots a family actor keeps; the number is its offset in the actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyTargetSlot {
    /// Target slot at +1D4.
    Target1d4,
    /// Target slot at +1DC.
    Target1dc,
    /// Target slot at +1E4.
    Target1e4,
    /// Target slot at +1EC.
    Target1ec,
    /// Target slot at +1F4.
    Target1f4,
    /// Target slot at +1FC.
    Target1fc,
    /// Target slot at +26C (scientists).
    Target26c,
    /// Target slot at +274 (scientists).
    Target274,
    /// Target slot at +27C (scientists).
    Target27c,
    /// Target slot at +284 (scientists).
    Target284,
}

impl FamilyTargetSlot {
    /// The six target slots ordinary family actors keep.
    pub const COMMON: [Self; 6] = [
        Self::Target1d4,
        Self::Target1dc,
        Self::Target1e4,
        Self::Target1ec,
        Self::Target1f4,
        Self::Target1fc,
    ];

    /// The four target slots scientists keep.
    pub const SCIENTIST: [Self; 4] = [
        Self::Target26c,
        Self::Target274,
        Self::Target27c,
        Self::Target284,
    ];

    fn storage(self) -> TargetStorage {
        match self {
            Self::Target1d4 => TargetStorage::Common(0),
            Self::Target1dc => TargetStorage::Common(1),
            Self::Target1e4 => TargetStorage::Common(2),
            Self::Target1ec => TargetStorage::Common(3),
            Self::Target1f4 => TargetStorage::Common(4),
            Self::Target1fc => TargetStorage::Common(5),
            Self::Target26c => TargetStorage::Scientist(0),
            Self::Target274 => TargetStorage::Scientist(1),
            Self::Target27c => TargetStorage::Scientist(2),
            Self::Target284 => TargetStorage::Scientist(3),
        }
    }

    /// Offset of this slot's pointer inside the actor.
    pub fn pointer_offset(self) -> u32 {
        match self.storage() {
            TargetStorage::Common(index) => 0x1d4 + index as u32 * 8,
            TargetStorage::Scientist(index) => 0x26c + index as u32 * 8,
        }
    }

    /// Offset of this slot's score, four bytes after its pointer.
    pub fn score_offset(self) -> u32 {
        self.pointer_offset() + 4
    }
}

#[derive(Clone, Copy)]
enum TargetStorage {
    Common(usize),
    Scientist(usize),
}

#[derive(Clone, Copy)]
enum TargetClearPolicy {
    CurrentOnly,
    GroundUnit,
    Scientist,
    Scalar293d0,
}

impl ObjectArena {
    /// The weighted target a family actor holds in a slot.
    pub fn family_weighted_target(
        &self,
        actor: ObjectId,
        slot: FamilyTargetSlot,
    ) -> Result<NativeWeightedTarget, ObjectError> {
        Ok(match slot.storage() {
            TargetStorage::Common(index) => {
                let family = self.ai_unit_actor(actor)?;
                NativeWeightedTarget {
                    target: family.target_slots[index],
                    score: family.target_scores[index],
                }
            }
            TargetStorage::Scientist(index) => {
                let ProbeUnitClass::Scientist(state) = &self.probe_unit_actor(actor)?.class else {
                    return Err(ObjectError::NotScientist(actor));
                };
                NativeWeightedTarget {
                    target: state.targets_26c_284[index],
                    score: [
                        state.word_270,
                        state.word_278,
                        state.word_280,
                        state.word_288,
                    ][index],
                }
            }
        })
    }

    /// One adapter for the common six and independent scientist four pairs. Preserve the
    /// shared publisher's early score/identity writes even when a reached
    /// referent read or allocation service fails.
    pub fn publish_family_target(
        &mut self,
        actor: ObjectId,
        slot: FamilyTargetSlot,
        request: WeightedTargetRequest<'_>,
    ) -> Result<bool, NativeTargetError> {
        let mut pair = self.family_weighted_target(actor, slot)?;
        let result = self.publish_weighted_target(&mut pair, request);
        match slot.storage() {
            TargetStorage::Common(index) => {
                let family = self.ai_unit_actor_mut(actor)?;
                family.target_slots[index] = pair.target;
                family.target_scores[index] = pair.score;
            }
            TargetStorage::Scientist(index) => {
                let ProbeUnitClass::Scientist(state) = &mut self.probe_unit_actor_mut(actor)?.class
                else {
                    return Err(ObjectError::NotScientist(actor).into());
                };
                state.targets_26c_284[index] = pair.target;
                *[
                    &mut state.word_270,
                    &mut state.word_278,
                    &mut state.word_280,
                    &mut state.word_288,
                ][index] = pair.score;
            }
        }
        result
    }

    /// Shared 00429460 destroys +148 then +154, clearing each pointer after
    /// deletion, then clears +22C. Weighted source slots and scores survive.
    pub fn clear_family_current_targets(&mut self, actor: ObjectId) -> Result<(), ObjectError> {
        self.ai_unit_actor(actor)?;
        if let Some(reference) = self.derived_actor(actor)?.target {
            self.release_actor_service(reference)?;
        }
        self.derived_actor_mut(actor)?.target = None;
        if let Some(reference) = self.derived_actor(actor)?.secondary_target {
            self.release_actor_service(reference)?;
        }
        self.derived_actor_mut(actor)?.secondary_target = None;
        self.ai_unit_actor_mut(actor)?.target_is_actor = 0;
        Ok(())
    }

    /// Actual virtual +10C policies. Base/probe-only classes invoke 00429460
    /// alone; ground unit/scientist and scalar293d0 classes have suffixes.
    pub fn clear_family_behavior_targets(&mut self, actor: ObjectId) -> Result<(), ObjectError> {
        let policy = match &self.ai_unit_actor(actor)?.class {
            AiUnitClass::Base => TargetClearPolicy::CurrentOnly,
            AiUnitClass::Pership(_) | AiUnitClass::AlienShip(_) => TargetClearPolicy::Scalar293d0,
            AiUnitClass::ProbeUnit(state) => match state.class {
                ProbeUnitClass::Base => TargetClearPolicy::CurrentOnly,
                ProbeUnitClass::GroundUnit(_) => TargetClearPolicy::GroundUnit,
                ProbeUnitClass::Scientist(_) => TargetClearPolicy::Scientist,
            },
        };
        self.clear_family_current_targets(actor)?;
        if matches!(policy, TargetClearPolicy::CurrentOnly) {
            return Ok(());
        }
        if matches!(policy, TargetClearPolicy::Scalar293d0) {
            let base = &mut self.owned_mut(actor)?.state.base;
            let old_flags = base.flags;
            base.flags &= !0x0400_0000;
            if (old_flags ^ base.flags) & 0x1ff != 0 {
                base.dirty_word |= 2;
            }
        }
        self.ai_unit_actor_mut(actor)?.words_204_208[1] = Some(0);
        match &mut self.ai_unit_actor_mut(actor)?.class {
            AiUnitClass::AlienShip(state) => {
                state.word_234 = 200;
                state.word_230 = 150;
                state.byte_238 = 1;
            }
            AiUnitClass::Pership(state) => {
                state.word_234 = 200;
                state.word_230 = 150;
                state.byte_238 = 1;
            }
            AiUnitClass::ProbeUnit(state) => {
                if let ProbeUnitClass::GroundUnit(state) = &mut state.class {
                    state.byte_260 = 1;
                }
            }
            _ => unreachable!("class checked before target deletion"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
