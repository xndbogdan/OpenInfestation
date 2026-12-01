//! The last part of the walker's update, run after its normal behaviour step; it
//! serves the walker and the vehicle unit.
//!
//! The tail (4248DD..424BBF) of the family's update at 00424830, entered only
//! after the normal +D8 step. It serves the Walker and the family's own class
//! (the vehicle unit).
//!
//! The shared family prefix has already run the +17A step and the weapon tick,
//! so this tail repeats neither. Geometry, target and error writes are kept in
//! retail order.
use super::kinematics::{divide, ActorMotionError};
use super::scientist_tail::TailAvoidance;
use super::{
    DerivedActorError, FamilyAvoidanceError, FamilyObstacleScanError, FamilyTerrainProbeMissHost,
    ScientistTailProbeError,
};
use crate::object_runtime::{NativeHeapRef, ObjectArena, ObjectError, ObjectId};
use inf_formats::native_basis::isqrt_48efc0;
use thiserror::Error;

/// Inputs for the tail prefix of a walker's tick: elapsed microseconds, the settings word and the
/// host.
pub struct WalkerTailPrefixRequest<'a, H> {
    pub microseconds: u32,
    pub settings_7c: u32,
    pub terrain: &'a mut H,
    pub firing: crate::object_runtime::ActorWeaponFireContext<'a>,
}
/// What a walker's tail prefix hands on to next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkerTailNextPhase {
    /// Run the motion step with the controls.
    Motion { controls: [i32; 2] },
}
/// The ways walker tail prefix can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum WalkerTailPrefixError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Passed up unchanged from `ActorMotionError`.
    #[error(transparent)]
    Division(#[from] ActorMotionError),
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
    /// Actor requires behavior entry index; current entries.
    #[error("actor {actor:?} requires behavior entry {index}; current {entries}")]
    BehaviorEntry {
        actor: ObjectId,
        index: i8,
        entries: usize,
    },
    /// Passed up unchanged from `crate::object_runtime::ActorWeaponFireError`.
    #[error(transparent)]
    Firing(#[from] crate::object_runtime::ActorWeaponFireError),
    /// Native class10 avoidance failed (the underlying error is carried along).
    #[error("native class10 avoidance failed: {0}")]
    Avoidance(FamilyAvoidanceError<FamilyObstacleScanError<ScientistTailProbeError<E>>>),
}
impl ObjectArena {
    /// Runs the tail prefix of a walker's tick.
    pub fn tick_walker_tail_prefix<H: FamilyTerrainProbeMissHost>(
        &mut self,
        actor: ObjectId,
        mut request: WalkerTailPrefixRequest<'_, H>,
    ) -> Result<WalkerTailNextPhase, WalkerTailPrefixError<H::Error>> {
        self.require_family_update_424830(actor)?;
        let mut controls = [0; 2];
        if let Some(captured) = self.derived_actor(actor)?.target {
            let mut target = self.native_target(captured)?;
            let refreshed = self.refresh_native_target(&mut target, request.settings_7c);
            self.write_native_target(captured, target)?;
            let status = refreshed?;
            //4248F1 reads fresh154 before4248F7 publishes150.
            let secondary = self.derived_actor(actor)?.secondary_target;
            self.derived_actor_mut(actor)?.target_status = Some(status);
            let (local, distance, forward) = if let Some(captured) = secondary {
                let mut target = self.native_target(captured)?;
                let refreshed = self.refresh_native_target(&mut target, request.settings_7c);
                self.write_native_target(captured, target)?;
                refreshed?;
                let fresh = self.derived_actor(actor)?.secondary_target.ok_or(
                    WalkerTailPrefixError::RequiredField {
                        actor,
                        offset: 0x154,
                        address: 0x42490a,
                    },
                )?;
                let (world, distance) = self.walker_geometry::<H::Error>(actor, fresh, 0x424923)?;
                self.derived_actor_mut(actor)?.secondary_distance = Some(distance);
                let local = self.actor(actor)?.rotating.basis.inverse_words(world);
                let forward = i32::from(local[2]) / 2;
                let timer = self.derived_actor(actor)?.secondary_far.ok_or(
                    WalkerTailPrefixError::RequiredField {
                        actor,
                        offset: 0x15c,
                        address: 0x4249a2,
                    },
                )?;
                if (timer as i32) > request.microseconds as i32
                    && (self.derived_actor(actor)?.secondary_distance.unwrap() as i32)
                        > i32::from(self.object(actor)?.base.size)
                {
                    self.ground_unit_actor_mut(actor)?.byte_260 = 1;
                    self.derived_actor_mut(actor)?.secondary_far =
                        Some(timer.wrapping_sub(request.microseconds));
                } else {
                    if let Some(fresh) = self.derived_actor(actor)?.secondary_target {
                        self.release_actor_service(fresh)?;
                    }
                    self.derived_actor_mut(actor)?.secondary_target = None;
                }
                (local, distance, forward)
            } else {
                let fresh = self.derived_actor(actor)?.target.ok_or(
                    WalkerTailPrefixError::RequiredField {
                        actor,
                        offset: 0x148,
                        address: 0x4249eb,
                    },
                )?;
                let (world, distance) = self.walker_geometry::<H::Error>(actor, fresh, 0x424a04)?;
                self.derived_actor_mut(actor)?.target_distance = Some(distance);
                let local = self.actor(actor)?.rotating.basis.inverse_words(world);
                let spacing = self.ai_unit_actor(actor)?.words_204_208[1].ok_or(
                    WalkerTailPrefixError::RequiredField {
                        actor,
                        offset: 0x208,
                        address: 0x424a79,
                    },
                )? as i32;
                let forward = if spacing < 0 {
                    let mut value = divide(
                        spacing.wrapping_mul(i32::from(local[2])),
                        distance as i32,
                        0x424a8e,
                    )?
                    .wrapping_neg();
                    if local[2] < 0 {
                        value = value.wrapping_neg();
                    }
                    value
                } else {
                    i32::from(local[2]).wrapping_sub(spacing) / 2
                };
                self.walker_fire_gate::<H::Error>(
                    actor,
                    distance,
                    world,
                    local,
                    request.microseconds,
                    &mut request.firing,
                )?;
                (local, distance, forward)
            };
            let turn = if distance == 0 {
                0
            } else {
                let value = divide(
                    i32::from(local[0]).wrapping_shl(14),
                    distance as i32,
                    0x424b63,
                )?;
                if local[2] >= 0 {
                    value
                } else if value > 0 {
                    0x8000_i32.wrapping_sub(value)
                } else {
                    (-0x8000_i32).wrapping_sub(value)
                }
            };
            controls = [turn, forward];
        }
        //424B96 fresh260 precedes fresh148. NULL target bypasses avoidance,
        //not physics/contact or the installed child callback.
        if self.ground_unit_actor(actor)?.byte_260 != 0
            && self.derived_actor(actor)?.target.is_some()
        {
            self.adjust_family_avoidance(
                actor,
                &mut controls,
                request.microseconds,
                &mut TailAvoidance {
                    miss: request.terrain,
                },
            )
            .map_err(WalkerTailPrefixError::Avoidance)?;
        }
        Ok(WalkerTailNextPhase::Motion { controls })
    }
    fn walker_geometry<E>(
        &self,
        actor: ObjectId,
        reference: NativeHeapRef,
        address: u32,
    ) -> Result<([i16; 3], u32), WalkerTailPrefixError<E>> {
        let focus = self
            .native_target(reference)?
            .raw_focus_08_words()
            .ok_or(WalkerTailPrefixError::RequiredTargetFocus { reference, address })?;
        let position = self.object(actor)?.base.position_words.ok_or(
            WalkerTailPrefixError::RequiredField {
                actor,
                offset: 0x32,
                address,
            },
        )?;
        let world = std::array::from_fn(|axis| focus[axis].wrapping_sub(position[axis]) as i16);
        let squared = world.iter().fold(0_u32, |sum, &v| {
            sum.wrapping_add(i32::from(v).wrapping_mul(i32::from(v)) as u32)
        });
        let distance = if squared & 0x8000_0000 != 0 {
            isqrt_48efc0((squared >> 2) as i32).wrapping_shl(1)
        } else {
            isqrt_48efc0(squared as i32)
        };
        Ok((world, distance))
    }
    fn walker_fire_gate<E>(
        &mut self,
        actor: ObjectId,
        distance: u32,
        world: [i16; 3],
        local: [i16; 3],
        microseconds: u32,
        firing: &mut crate::object_runtime::ActorWeaponFireContext<'_>,
    ) -> Result<(), WalkerTailPrefixError<E>> {
        if let Some(request) =
            self.walker_fire_request::<E>(actor, distance, world, local, microseconds)?
        {
            self.fire_actor_weapon(actor, request, firing)?;
        }
        Ok(())
    }
    /// `00424AAF..00424B4A`, the shot at the current target +148, shared by
    /// the vehicle unit, Walker and Nemian. None without the +140 behavior, from +164
    /// away (signed), with +22C clear, a refreshed +150 other than 3, the
    /// selected entry still cooling (+14), empty (+0) or at its pressure
    /// limit (+1C, unsigned 6,000,000), or the target outside the cone ahead
    /// (local z > 0, |x| < 2z, |y| < z + 50). `0048D5A0` while the WORD +17A
    /// counts down, else `0048D340`, which publishes its lead.
    fn walker_fire_request<E>(
        &self,
        actor: ObjectId,
        distance: u32,
        world: [i16; 3],
        local: [i16; 3],
        microseconds: u32,
    ) -> Result<Option<crate::object_runtime::ActorWeaponFireRequest>, WalkerTailPrefixError<E>>
    {
        let Some(behavior) = self.derived_actor(actor)?.behavior.as_ref() else {
            return Ok(None);
        };
        if distance as i32 >= self.derived_actor(actor)?.radius
            || self.ai_unit_actor(actor)?.target_is_actor == 0
            || self.derived_actor(actor)?.target_status != Some(3)
        {
            return Ok(None);
        }
        let index = behavior.byte_10 as i8;
        let entry = behavior.entries_18.get(index as usize).ok_or(
            WalkerTailPrefixError::BehaviorEntry {
                actor,
                index,
                entries: behavior.entries_18.len(),
            },
        )?;
        if entry[5] != 0
            || entry[0] == 0
            || entry[7] >= 6_000_000
            || local[2] <= 0
            || i32::from(local[0]).wrapping_abs() >= i32::from(local[2]).wrapping_mul(2)
            || i32::from(local[1]).wrapping_abs() >= i32::from(local[2]).wrapping_add(50)
        {
            return Ok(None);
        }
        use crate::object_runtime::{ActorWeaponFireMode, ActorWeaponFireRequest};
        let mode = if self.derived_actor(actor)?.word_17a == 0 {
            ActorWeaponFireMode::Predictive { publish_lead: true }
        } else {
            ActorWeaponFireMode::Scattered
        };
        Ok(Some(ActorWeaponFireRequest {
            target: self.derived_actor(actor)?.target,
            distance,
            world,
            microseconds,
            mode,
        }))
    }
}
#[cfg(test)]
mod native_guards;
#[cfg(test)]
pub(super) mod tests;
