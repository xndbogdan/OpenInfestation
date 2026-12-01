//! Actual class 35 (alien ship) route/attack descriptor virtuals. The process-wide lazy
//! altitude threshold is distinct from per-actor +190/+194 and the uninitialized
//! common descriptor timer +19C. No callback here supplies that timer's backing.

use inf_formats::native_basis::isqrt_48efc0;
use thiserror::Error;

use crate::{
    name_entry::name_entry_rng_next,
    object_runtime::{
        ActorConstructionError, ActorTerrainHost, DerivedActorError, LiveGrantContext,
        LiveGrantError, NativeHeapRef, NativeTarget, NativeTargetError, ObjectArena, ObjectError,
        ObjectId, WeightedTargetConstructorNull,
    },
};

mod attack_update;
mod evade;
mod landing;
mod rescue;

/// DAT00547638/DAT0054762C are zero-initialized process storage. 0043F590
/// sets flag bit0 before the first threshold write; subsequent actors reuse it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlienShipRouteProcessState {
    pub flags_547638: u8,
    pub threshold_54762c: i32,
}

/// One call into an alien ship's behaviour: entering or updating the object, attack, evade,
/// landing, rescue or go-to-space behaviours, or setting its route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlienShipDescriptorRequest {
    /// Enter or leave the object-handling behaviour.
    ChangeObject {
        entering: bool,
    },
    /// Update the object-handling behaviour for the elapsed microseconds.
    UpdateObject {
        microseconds: u32,
    },
    /// Give the ship a route to follow.
    SetRoute {
        route: ObjectId,
    },
    /// Enter or leave the attack behaviour.
    ChangeAttack {
        entering: bool,
    },
    /// Update the attack behaviour for the elapsed microseconds.
    UpdateAttack {
        microseconds: u32,
    },
    /// Update the evade behaviour for the elapsed microseconds.
    UpdateEvade {
        microseconds: u32,
    },
    /// Landing (descriptor 7): entry 0043FCA0 and update 0043FCC0.
    ChangeLanding {
        entering: bool,
    },
    /// Update the landing behaviour for the elapsed microseconds.
    UpdateLanding {
        microseconds: u32,
    },
    /// Rescue (descriptor 10): entry 0043FD80 and update 0043FDA0.
    ChangeRescue {
        entering: bool,
    },
    /// Update the rescue behaviour for the elapsed microseconds.
    UpdateRescue {
        microseconds: u32,
    },
    /// Go to space (descriptor 11): entry 0043FE00 and update 0043FE20.
    ChangeSpace {
        entering: bool,
    },
    /// Update the go-to-space behaviour for the elapsed microseconds.
    UpdateSpace {
        microseconds: u32,
    },
}

/// What an alien-ship behaviour call borrows: the shared random number state and the route process
/// state.
#[derive(Debug)]
pub struct AlienShipDescriptorContext<'a> {
    pub rng: &'a mut u32,
    pub process: &'a mut AlienShipRouteProcessState,
    pub constructor_null: WeightedTargetConstructorNull<'a>,
    pub settings_7c: u32,
    /// The grants Go to space's first departure gives every player
    /// (`004750C0`), with their notices.
    pub live_grants: LiveGrantContext<'a>,
}

/// The ways alien ship descriptor can fail.
#[derive(Debug, Error)]
pub enum AlienShipDescriptorError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Class(#[from] DerivedActorError),
    /// Passed up unchanged from `NativeTargetError`.
    #[error(transparent)]
    Target(#[from] NativeTargetError),
    /// Passed up unchanged from `crate::object_runtime::ActorMotionError`.
    #[error(transparent)]
    Motion(#[from] crate::object_runtime::ActorMotionError),
    /// Passed up unchanged from `ActorConstructionError`.
    #[error(transparent)]
    Registry(#[from] ActorConstructionError),
    /// Passed up unchanged from `LiveGrantError`.
    #[error(transparent)]
    Grant(#[from] LiveGrantError),
    /// Class 35 (alien ship) actor requires field +offset at address.
    #[error("class 35 (alien ship) {actor:?} requires field +{offset:X} at {address:08X}")]
    RequiredField {
        actor: ObjectId,
        offset: u16,
        address: u32,
    },
    /// Target reference requires raw focus +08 at address.
    #[error("target {reference:?} requires raw focus +08 at {address:08X}")]
    RequiredFocus {
        reference: NativeHeapRef,
        address: u32,
    },
    /// Class 35 (alien ship) route terrain acquisition failed (the underlying error is carried along).
    #[error("class 35 (alien ship) route terrain acquisition failed: {0}")]
    Terrain(E),
}

impl ObjectArena {
    /// Runs one alien-ship behaviour call against the ship, using the terrain host for ground
    /// sampling.
    pub fn run_alien_ship_descriptor<H: ActorTerrainHost>(
        &mut self,
        actor: ObjectId,
        request: AlienShipDescriptorRequest,
        context: &mut AlienShipDescriptorContext<'_>,
        terrain: &mut H,
    ) -> Result<(), AlienShipDescriptorError<H::Error>> {
        //43F700's zero entering byte bypasses even the receiver. 43D620's
        //zero byte instead clears264, so it must not use this early return.
        if request == (AlienShipDescriptorRequest::ChangeObject { entering: false }) {
            return Ok(());
        }
        // 0043DB90 is also class 34 (pership)'s +124 and reads only the family's fields.
        if !matches!(request, AlienShipDescriptorRequest::UpdateEvade { .. }) {
            self.alien_ship_actor(actor)?;
        }
        match request {
            AlienShipDescriptorRequest::ChangeObject { .. } => {
                self.ai_unit_actor_mut(actor)?.status = 0x0053_11f0;
                let Some(reference) = self.ai_unit_actor(actor)?.target_slots[5] else {
                    return Ok(());
                };
                let Some(route) = self.native_target(reference)?.object_referent() else {
                    return Ok(());
                };
                let reference = self.ai_unit_actor(actor)?.target_slots[5].ok_or(required(
                    actor,
                    0x1fc,
                    0x0043_f732,
                ))?;
                let clone = self.clone_native_target(reference, context.constructor_null)?;
                self.derived_actor_mut(actor)?.target = clone;
                self.alien_ship_set_route(actor, route, terrain)?;
                self.alien_ship_actor_mut(actor)?.word_230 = 0;
                Ok(())
            }
            AlienShipDescriptorRequest::SetRoute { route } => {
                self.alien_ship_set_route(actor, route, terrain)
            }
            AlienShipDescriptorRequest::UpdateObject { microseconds } => {
                self.alien_ship_update_route(actor, microseconds, context.process, terrain)
            }
            AlienShipDescriptorRequest::ChangeAttack { entering } => {
                self.alien_ship_change_attack(actor, entering, context)
            }
            AlienShipDescriptorRequest::UpdateAttack { microseconds } => {
                self.alien_ship_update_attack(actor, microseconds, context)
            }
            AlienShipDescriptorRequest::UpdateEvade { microseconds } => {
                self.alien_ship_update_evade(actor, microseconds, context)
            }
            AlienShipDescriptorRequest::ChangeLanding { entering } => {
                self.alien_ship_change_landing(actor, entering, context)
            }
            AlienShipDescriptorRequest::UpdateLanding { microseconds } => {
                self.alien_ship_update_landing(actor, microseconds, context, terrain)
            }
            AlienShipDescriptorRequest::ChangeRescue { entering } => {
                self.alien_ship_change_rescue(actor, entering, context, terrain)
            }
            AlienShipDescriptorRequest::UpdateRescue { microseconds } => {
                self.alien_ship_update_rescue(actor, microseconds)
            }
            AlienShipDescriptorRequest::ChangeSpace { entering } => {
                self.alien_ship_change_space(actor, entering, context)
            }
            AlienShipDescriptorRequest::UpdateSpace { microseconds } => {
                self.alien_ship_update_space(actor, microseconds)
            }
        }
    }

    ///0043F4A0 captures route XZ before acquiring H12, then reads its fresh Y.
    ///The reached target replacement commits its identity even on a XYZ error.
    fn alien_ship_set_route<H: ActorTerrainHost>(
        &mut self,
        actor: ObjectId,
        route: ObjectId,
        terrain: &mut H,
    ) -> Result<(), AlienShipDescriptorError<H::Error>> {
        let point = self.alien_ship_position(route)?;
        let height = terrain
            .terrain(self, actor)
            .map_err(AlienShipDescriptorError::Terrain)?
            .height_at([point[0], point[2]]);
        let y = self.alien_ship_position(route)?[1] as i16;
        self.alien_ship_actor_mut(actor)?.word_234 = (i32::from(y) - i32::from(height)) as u32;
        if (self.alien_ship_actor(actor)?.word_234 as i32) < 100 {
            self.alien_ship_actor_mut(actor)?.word_234 = 100;
        }
        if (self.alien_ship_actor(actor)?.word_234 as i32) > 2000 {
            self.alien_ship_actor_mut(actor)?.word_234 = 2000;
        }
        let height = self.alien_ship_actor(actor)?.word_234.wrapping_shl(14);
        self.ai_unit_actor_mut(actor)?.descriptor_words[2] = Some(height);
        self.ai_unit_actor_mut(actor)?.descriptor_words[3] = Some(height);
        let point = self.alien_ship_position(route)?;
        let actor_point = self.alien_ship_position(actor)?;
        self.derived_actor_mut(actor)?.target_distance = Some(word_distance(point, actor_point));
        let reference = self.alien_ship_current(actor, 0x0043_f572)?;
        let mut target = self.object_position_target_data(reference)?;
        let result = self.replace_object_position_target(&mut target, route);
        self.write_native_target(reference, NativeTarget::ObjectPosition(target))?;
        result?;
        Ok(())
    }

    fn alien_ship_update_route<H: ActorTerrainHost>(
        &mut self,
        actor: ObjectId,
        delta: u32,
        process: &mut AlienShipRouteProcessState,
        terrain: &mut H,
    ) -> Result<(), AlienShipDescriptorError<H::Error>> {
        //148 is captured before208=0; a NULL dereference retains that store.
        let captured = self.derived_actor(actor)?.target;
        self.ai_unit_actor_mut(actor)?.words_204_208[1] = Some(0);
        let captured = captured.ok_or(required(actor, 0x148, 0x0043_f5a0))?;
        let source = self.native_target(captured)?.object_referent();
        self.alien_ship_actor_mut(actor)?.byte_238 = 1;
        let Some(source) = source else {
            self.ai_unit_actor_mut(actor)?.change_flags |= 4;
            return Ok(());
        };
        let distance = self.alien_ship_distance(actor)? as i32;
        if distance < i32::from(self.object(actor)?.base.size >> 1) + 256 {
            let Some(next) = self.route_next(source)? else {
                self.ai_unit_actor_mut(actor)?.change_flags |= 4;
                return Ok(());
            };
            return self.alien_ship_set_route(actor, next, terrain);
        }
        if self.route_node(source)?.distance_squared != 0 {
            if let Some(next) = self.route_next(source)? {
                //43F60C tests the source segment again, not a new distance.
                if self.route_node(source)?.distance_squared == 0 {
                    return self.alien_ship_set_route(actor, next, terrain);
                }
            }
        }
        let horizontal =
            self.alien_ship_actor(actor)?
                .word_260
                .ok_or(required(actor, 0x260, 0x0043_f617))? as i32;
        if horizontal < 150 {
            if process.flags_547638 & 1 == 0 {
                process.flags_547638 |= 1;
                process.threshold_54762c =
                    (self.alien_ship_distance(actor)? as i32 / 2).wrapping_neg();
            }
            let vy = i32::from(self.actor(actor)?.velocity[1] as i16);
            let height = self.alien_ship_family_word(actor, 3, 0x194, 0x0043_f65b)?;
            if vy > process.threshold_54762c {
                if (height as i32) <= delta as i32 {
                    self.alien_ship_actor_mut(actor)?.byte_238 = 0;
                    self.alien_ship_actor_mut(actor)?.word_234 = ((height as i32) >> 14) as u32;
                    return Ok(());
                }
                if vy > self.alien_ship_distance(actor)? as i32 {
                    self.ai_unit_actor_mut(actor)?.descriptor_words[3] =
                        Some(height.wrapping_sub(delta));
                    self.alien_ship_actor_mut(actor)?.word_234 =
                        ((height.wrapping_sub(delta) as i32) >> 14) as u32;
                    let fresh = self.alien_ship_family_word(actor, 3, 0x194, 0x0043_f69c)?;
                    self.alien_ship_actor_mut(actor)?.word_234 = ((fresh as i32) >> 14) as u32;
                    return Ok(());
                }
            }
            self.ai_unit_actor_mut(actor)?.descriptor_words[3] = Some(height.wrapping_add(delta));
        } else if horizontal > 200 {
            let initial = self.alien_ship_family_word(actor, 2, 0x190, 0x0043_f6bc)?;
            self.ai_unit_actor_mut(actor)?.descriptor_words[3] = Some(initial);
        }
        let height = self.alien_ship_family_word(actor, 3, 0x194, 0x0043_f6d2)?;
        self.alien_ship_actor_mut(actor)?.word_234 = ((height as i32) >> 14) as u32;
        Ok(())
    }

    fn alien_ship_change_attack<E>(
        &mut self,
        actor: ObjectId,
        entering: bool,
        context: &mut AlienShipDescriptorContext<'_>,
    ) -> Result<(), AlienShipDescriptorError<E>> {
        if !entering {
            self.alien_ship_actor_mut(actor)?.word_264 = 0;
            return Ok(());
        }
        self.ai_unit_actor_mut(actor)?.status = 0x0053_1244;
        let draw = u32::from(name_entry_rng_next(context.rng) as u16) >> 8;
        self.ai_unit_actor_mut(actor)?.words_204_208[1] = Some(draw + 500);
        self.alien_ship_actor_mut(actor)?.word_260 = Some(draw + 501);
        let draw = u32::from(name_entry_rng_next(context.rng) as u16) >> 10;
        self.alien_ship_actor_mut(actor)?.word_230 = draw + 75;
        if self.ai_unit_actor(actor)?.target_slots[4].is_none()
            && self.ai_unit_actor(actor)?.target_slots[0].is_none()
        {
            self.ai_unit_actor_mut(actor)?.change_flags |= 1;
            return Ok(());
        }
        self.alien_ship_reset_timer(actor, 2_000_000, context.rng)?;
        let selected = self.alien_ship_weighted(actor, 0, 4, 0x0043_d6f0)?;
        let clone = self.clone_native_target(selected, context.constructor_null)?;
        self.derived_actor_mut(actor)?.target = clone;
        let clone = clone.ok_or(required(actor, 0x148, 0x0043_d701))?;
        if self
            .resolve_target_actor(&self.native_target(clone)?)?
            .is_some()
        {
            self.ai_unit_actor_mut(actor)?.target_is_actor = 1;
        }
        Ok(())
    }

    fn alien_ship_reset_timer<E>(
        &mut self,
        actor: ObjectId,
        initial: u32,
        rng: &mut u32,
    ) -> Result<(), AlienShipDescriptorError<E>> {
        self.ai_unit_actor_mut(actor)?.descriptor_words[1] = Some(initial);
        let draw = u32::from(name_entry_rng_next(rng) as u16) << 4;
        let timer = self.alien_ship_family_word(actor, 1, 0x18c, 0x0043_d39b)?;
        self.ai_unit_actor_mut(actor)?.descriptor_words[1] = Some(timer.wrapping_add(draw));
        Ok(())
    }

    fn alien_ship_weighted<E>(
        &self,
        actor: ObjectId,
        first: usize,
        preferred: usize,
        address: u32,
    ) -> Result<NativeHeapRef, AlienShipDescriptorError<E>> {
        let family = self.ai_unit_actor(actor)?;
        let left = family.target_slots[first];
        let right = family.target_slots[preferred];
        match (left, right) {
            (Some(_), Some(right))
                if family.target_scores[preferred] > family.target_scores[first] =>
            {
                Ok(right)
            }
            (Some(left), _) => Ok(left),
            (None, Some(right)) => Ok(right),
            (None, None) => Err(required(actor, 0x1d4 + first as u16 * 8, address)),
        }
    }
    fn alien_ship_family_word<E>(
        &self,
        actor: ObjectId,
        index: usize,
        offset: u16,
        address: u32,
    ) -> Result<u32, AlienShipDescriptorError<E>> {
        self.ai_unit_actor(actor)?.descriptor_words[index].ok_or(required(actor, offset, address))
    }
    fn alien_ship_distance<E>(&self, actor: ObjectId) -> Result<u32, AlienShipDescriptorError<E>> {
        self.derived_actor(actor)?
            .target_distance
            .ok_or(required(actor, 0x14c, 0x0043_f5c5))
    }
    fn alien_ship_current<E>(
        &self,
        actor: ObjectId,
        address: u32,
    ) -> Result<NativeHeapRef, AlienShipDescriptorError<E>> {
        self.derived_actor(actor)?
            .target
            .ok_or(required(actor, 0x148, address))
    }
    fn alien_ship_position<E>(
        &self,
        actor: ObjectId,
    ) -> Result<[u16; 3], AlienShipDescriptorError<E>> {
        self.object(actor)?
            .base
            .position_words
            .ok_or(required(actor, 0x32, 0x0043_f4a9))
    }
    fn alien_ship_focus<E>(
        &self,
        reference: NativeHeapRef,
        address: u32,
    ) -> Result<[u16; 3], AlienShipDescriptorError<E>> {
        self.native_target(reference)?
            .raw_focus_08_words()
            .ok_or(AlienShipDescriptorError::RequiredFocus { reference, address })
    }
}

fn required<E>(actor: ObjectId, offset: u16, address: u32) -> AlienShipDescriptorError<E> {
    AlienShipDescriptorError::RequiredField {
        actor,
        offset,
        address,
    }
}
fn squared_word(word: i16) -> u32 {
    i32::from(word).wrapping_mul(i32::from(word)) as u32
}
fn integer_distance(squared: u32) -> u32 {
    if squared & 0x8000_0000 != 0 {
        isqrt_48efc0((squared >> 2) as i32).wrapping_shl(1)
    } else {
        isqrt_48efc0(squared as i32)
    }
}
fn word_distance(a: [u16; 3], b: [u16; 3]) -> u32 {
    integer_distance(a.into_iter().zip(b).fold(0u32, |s, (a, b)| {
        s.wrapping_add(squared_word(a.wrapping_sub(b) as i16))
    }))
}

#[cfg(test)]
mod tests;
