//! The tracked tank's source-owned prefix after the +D8 step (00481787 through
//! 00481A22). The real target refresh, aim and control publications come before
//! the counters. The phase it returns is an unfinished retail continuation, never
//! a completed virtual +24 callback.

use inf_formats::native_basis::{InverseSineQ31Error, NativeBasis, NativeBasisMath};
use inf_formats::{FrontendExecutable, FrontendExecutableError};
use thiserror::Error;

use super::super::behavior::{
    ActorBehaviorPositionError, ActorBehaviorPositionRequest, ActorBehaviorTickError,
};
use super::scientist_tail::TailAvoidance;
use super::{kinematics::ftol, GroundUnitClass, TrackedTankState};
use super::{
    FamilyAvoidanceError, FamilyObstacleScanError, FamilyTerrainProbeMissHost,
    ScientistTailProbeError,
};
use crate::object_runtime::{
    NativeHeapRef, ObjectArena, ObjectError, ObjectId, RuntimeAllocationError,
};

mod target;

/// Retained process motion input. Authored DWORD0053BDB4 has one recovered
/// direct reader and no recovered writer; it is distinct from tick delta.
/// Startup validates the source range once. No hash, parse, or file read runs
/// in an actor callback. A future recovered writer belongs to this owner.
#[derive(Debug)]
pub struct ProcessActorMotionState {
    tracked_tank_counter_multiplier: u32,
}

impl ProcessActorMotionState {
    /// Reads the tracked tank's tail constants from the retail executable.
    pub fn from_executable(
        executable: FrontendExecutable<'_>,
    ) -> Result<Self, FrontendExecutableError> {
        Ok(Self {
            tracked_tank_counter_multiplier: executable.word(0x0053_bdb4)?,
        })
    }
}

/// Inputs for the tail prefix of a tracked tank's tick: elapsed microseconds and the motion process
/// state.
pub struct TrackedTankTailPrefixRequest<'a, H> {
    pub microseconds: u32,
    pub process: &'a ProcessActorMotionState,
    pub settings_7c: u32,
    pub math: &'a NativeBasisMath,
    pub inverse_sine: &'a [i16; 1024],
    /// Actual retained547590 owner, read only after the yaw publication.
    pub shared_basis: &'a NativeBasis,
    pub random_state: &'a mut u32,
    pub behavior_tables: &'a mut crate::object_runtime::ProcessActorBehaviorTables,
    pub process_velocity: Option<[u16; 3]>,
    pub terrain: &'a mut H,
    pub child:
        &'a mut dyn crate::object_runtime::ActorChildHost<Error = TrackedTankChildServiceError>,
}

/// The ways tracked tank child service can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum TrackedTankChildServiceError {
    /// Dynamic child object retained after construction failure: reason.
    #[error("dynamic child {object:?} retained after construction failure: {reason}")]
    RetainedConstruction { object: ObjectId, reason: String },
    /// .
    #[error("{0}")]
    Owner(String),
}
impl From<String> for TrackedTankChildServiceError {
    fn from(error: String) -> Self {
        Self::Owner(error)
    }
}
impl From<&str> for TrackedTankChildServiceError {
    fn from(error: &str) -> Self {
        Self::Owner(error.to_owned())
    }
}

/// Actual next instruction phase after this visit's reached prefix. A caller
/// must continue from this phase or stop the feature; repeating the prefix in
/// the same visit would repeat its decay, shifts and counter publications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackedTankTailNextPhase {
    /// Counter, reached WeaponTick48D030, and fresh148 avoidance42A2C0 have
    /// returned normally. Actual+118=481C10 and later481B10 audio remain
    /// required; this is not Scientist motion467DF0 or virtual+24 completion.
    Motion { controls: [i32; 2] },
}

/// The ways tracked tank tail prefix can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum TrackedTankTailPrefixError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `super::DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] super::DerivedActorError),
    /// Actor ... does not own TrackedTank tail00481787.
    #[error("actor {0:?} does not own TrackedTank tail00481787")]
    UnsupportedClass(ObjectId),
    /// Actor requires field+offset at address.
    #[error("actor {actor:?} requires field+{offset:X} at {address:08X}")]
    RequiredField {
        actor: ObjectId,
        offset: u16,
        address: u32,
    },
    /// Target reference requires focus08 at address.
    #[error("target {reference:?} requires focus08 at {address:08X}")]
    RequiredTargetFocus {
        reference: NativeHeapRef,
        address: u32,
    },
    /// Passed up unchanged from `ActorBehaviorPositionError`.
    #[error(transparent)]
    BehaviorPosition(#[from] ActorBehaviorPositionError),
    /// Passed up unchanged from `ActorBehaviorTickError`.
    #[error(transparent)]
    BehaviorTick(#[from] ActorBehaviorTickError),
    /// Native class36 avoidance failed (the underlying error is carried along).
    #[error("native class36 avoidance failed: {0}")]
    Avoidance(FamilyAvoidanceError<FamilyObstacleScanError<ScientistTailProbeError<E>>>),
    /// Passed up unchanged from `RuntimeAllocationError`.
    #[error(transparent)]
    Allocation(#[from] RuntimeAllocationError),
    /// Passed up unchanged from `InverseSineQ31Error`.
    #[error(transparent)]
    InverseSine(#[from] InverseSineQ31Error),
    /// Passed up unchanged from `super::ActorMotionError`.
    #[error(transparent)]
    Division(#[from] super::ActorMotionError),
    /// Actor requires behavior entry index; current entries.
    #[error("actor {actor:?} requires behavior entry {index}; current {entries}")]
    BehaviorEntry {
        actor: ObjectId,
        index: i8,
        entries: usize,
    },
    /// Tracked_tank child creation failed after27E publication (the underlying error is carried along).
    #[error("tracked_tank child creation failed after27E publication: {0}")]
    Child(crate::object_runtime::ActorChildError<TrackedTankChildServiceError>),
    /// Passed up unchanged from `crate::object_runtime::ActorWeaponFireError`.
    #[error(transparent)]
    Firing(#[from] crate::object_runtime::ActorWeaponFireError),
}

impl ObjectArena {
    /// Called only after normal TrackedTank prefix/status/virtual+D8 return.
    /// Retains all reached writes; no target, weapon, avoidance, motion, audio
    /// or field initialization is synthesized beyond this native phase.
    pub fn tick_tracked_tank_tail_prefix<H: FamilyTerrainProbeMissHost>(
        &mut self,
        actor: ObjectId,
        mut request: TrackedTankTailPrefixRequest<'_, H>,
    ) -> Result<TrackedTankTailNextPhase, TrackedTankTailPrefixError<H::Error>> {
        self.object(actor)?;
        if self.tracked_tank_actor(actor).is_err() {
            return Err(TrackedTankTailPrefixError::UnsupportedClass(actor));
        }
        //00481787..004817AD: DWORD subtract, LOWWORD store, signedAX clamp.
        //A zero17A skips the subtraction even if delta>>10 has a set high bit.
        let value = self.derived_actor(actor)?.word_17a;
        if value != 0 {
            let value = value.wrapping_sub((request.microseconds >> 10) as u16);
            self.derived_actor_mut(actor)?.word_17a = if value as i16 >= 0 { value } else { 0 };
        }
        //Actual nonNULL148 refresh/aim/control path, before either counter.
        if let Some(captured) = self.derived_actor(actor)?.target {
            if let Some(controls) =
                self.tracked_tank_target_controls(actor, captured, &mut request)?
            {
                self.publish_tracked_tank_counters::<H::Error>(actor, request.process)?;
                return self.tracked_tank_counter_continuation(
                    actor,
                    controls,
                    request.microseconds,
                    request.terrain,
                );
            }
            //The genuine primary-distance0 lane joins the native shifts.
        }
        //004819E7: logical WORD268 shift;004819EE: logical WORD26E shift.
        //The neighboring halfwords are separate packed model parameters.
        {
            let state = self.tracked_tank_tail_state_mut::<H::Error>(actor)?;
            state.word_268 =
                (state.word_268 & 0xffff_0000) | u32::from((state.word_268 as u16) >> 1);
            state.word_26c = (state.word_26c & 0x0000_ffff)
                | (u32::from(((state.word_26c >> 16) as u16) >> 1) << 16);
        }
        self.publish_tracked_tank_counters::<H::Error>(actor, request.process)?;
        self.tracked_tank_counter_continuation(actor, [0; 2], request.microseconds, request.terrain)
    }

    fn tracked_tank_counter_continuation<H: FamilyTerrainProbeMissHost>(
        &mut self,
        actor: ObjectId,
        mut controls: [i32; 2],
        microseconds: u32,
        terrain: &mut H,
    ) -> Result<TrackedTankTailNextPhase, TrackedTankTailPrefixError<H::Error>> {
        //4819FC fresh140 follows counters. Only its actual nonNULL branch
        //calls48D030; that service may clear cached group bits and write timers.
        if self.derived_actor(actor)?.behavior.is_some() {
            self.tick_actor_behavior(actor, microseconds)?;
        }
        //481A0D fresh148 occurs only after normal weapon return. Both final
        //Scientist/36+48=4026B0 expose the same embedded actor basis. Shared
        //TailAvoidance retains the actual installed234 throughout cache misses.
        if self.derived_actor(actor)?.target.is_some() {
            self.adjust_family_avoidance(
                actor,
                &mut controls,
                microseconds,
                &mut TailAvoidance { miss: terrain },
            )
            .map_err(TrackedTankTailPrefixError::Avoidance)?;
        }
        Ok(TrackedTankTailNextPhase::Motion { controls })
    }

    pub(crate) fn publish_tracked_tank_counters<E>(
        &mut self,
        actor: ObjectId,
        process: &ProcessActorMotionState,
    ) -> Result<(), TrackedTankTailPrefixError<E>> {
        //00481185..004811BF: signed velocity WORDs with forward basis
        //components+60/+64/+68, retained53-bit arithmetic in Z/Y then X order.
        let state = self.actor(actor)?;
        let [x, y, z] = state.velocity.map(|word| f64::from(word as i16));
        let coefficient = |index| f64::from(f32::from_bits(state.rotating.basis.words[index]));
        let forward = ftol((z * coefficient(9) + y * coefficient(8)) + x * coefficient(7));
        //004811C4: actual retained process input, after projection/FTOL.
        let multiplier = process.tracked_tank_counter_multiplier as i32;
        //Magic signed divide1B4E81B5/SAR5/sign repair is truncation /300.
        let linear = forward.wrapping_mul(multiplier) / 300;
        //004811E0: fresh signedDWORD98, then lowDWORD IMUL and arithmeticSAR15.
        let angular = (self.actor(actor)?.spin[1] as i32).wrapping_mul(multiplier) >> 15;
        let left = linear.wrapping_sub(angular) as u16;
        let right = linear.wrapping_add(angular) as u16;
        let state = self.tracked_tank_tail_state_mut::<E>(actor)?;
        let low = (state.word_270 as u16).wrapping_add(left);
        let high = ((state.word_270 >> 16) as u16).wrapping_add(right);
        //004811F3 then004811FA: two independent WORD adds, with no carry
        //propagation between270 and272. No host can observe an intermediate.
        state.word_270 = u32::from(low) | (u32::from(high) << 16);
        Ok(())
    }

    fn tracked_tank_tail_state_mut<E>(
        &mut self,
        actor: ObjectId,
    ) -> Result<&mut TrackedTankState, TrackedTankTailPrefixError<E>> {
        match &mut self.ground_unit_actor_mut(actor)?.class {
            GroundUnitClass::TrackedTank(state) => Ok(state),
            _ => Err(TrackedTankTailPrefixError::UnsupportedClass(actor)),
        }
    }
}

#[cfg(test)]
mod native_guards;
#[cfg(test)]
mod target_tests;
#[cfg(test)]
mod tests;
