//! The dying effect (class 66): the temporary model and effect owner of an
//! actor that is dying.
//!
//! DyingEffect: the shared dying actor's temporary model/effect owner.
//! Constructor405170, update4051C0, cleanup4053C0, draw4054C0, offset405490.
use super::{ActorConstructionError, ActorConstructionRequest, ActorExtension};
use crate::object_runtime::{mark_flag_change, ObjectArena, ObjectError, ObjectId};
use thiserror::Error;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DyingEffectState {
    pub saved_flags_138: Option<u32>,
    pub elapsed_13c: u32,
    pub idle_140: u32,
    pub previous_position_144: [Option<u16>; 3],
    ///Replaceable per-allocation failure containment; never native fields.
    pub update_stopped: bool,
    pub draw_stopped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DyingEffectParticle {
    Smoke(u32),
    Flash(u32),
}

pub trait DyingEffectHost {
    type Error;
    fn refresh_model(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
    ) -> Result<(), Self::Error>;
    fn ground_height(&mut self, arena: &mut ObjectArena, xz: [u16; 2]) -> Result<u16, Self::Error>;
    ///The position is an actor-relative pointer, reread at the actual birth.
    fn particle(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        kind: DyingEffectParticle,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
}

#[derive(Debug, Error)]
pub enum DyingEffectError<E> {
    #[error(transparent)]
    Construction(#[from] ActorConstructionError),
    #[error("dying effect {0:?} update stopped after an earlier failure")]
    PreviouslyStopped(ObjectId),
    #[error(transparent)]
    Object(#[from] ObjectError),
    #[error("dying effect {actor:?} requires constructor-unwritten field+{offset:X}")]
    Unwritten { actor: ObjectId, offset: u16 },
    #[error("dying effect service at {address:08X} failed: {error}")]
    Service { address: u32, error: E },
}

impl ObjectArena {
    ///4054C0 restores referent XYZ and flag0 only after the actual+2C
    ///callback returns. Failed prefixes and cyclic owners remain stopped.
    pub(crate) fn draw_dying_effect_with<E>(
        &mut self,
        actor: ObjectId,
        mut draw: impl FnMut(&mut Self, ObjectId) -> Result<(), E>,
    ) -> Result<(), DyingEffectError<E>> {
        if self.dying_effect_state(actor)?.draw_stopped {
            return Err(DyingEffectError::PreviouslyStopped(actor));
        }
        self.dying_effect_state_mut(actor)?.draw_stopped = true;
        let handle = self.actor(actor)?.owner_handle;
        let Some(owner) = self.resolve_actor_handle(handle)? else {
            self.dispose(actor)?;
            self.dying_effect_state_mut(actor)?.draw_stopped = false;
            return Ok(());
        };
        let saved = self.dying_effect_position(owner)?;
        let temporary = self.dying_effect_position(actor)?;
        self.owned_mut(owner)?.state.base.position_words = Some(temporary);
        self.set_flag0(owner, true)?;
        draw(self, owner).map_err(|error| DyingEffectError::Service {
            address: 0x40550e,
            error,
        })?;
        self.set_flag0(owner, false)?;
        self.owned_mut(owner)?.state.base.position_words = Some(saved);
        self.dying_effect_state_mut(actor)?.draw_stopped = false;
        Ok(())
    }
    pub fn allocate_dying_effect(
        &mut self,
        request: ActorConstructionRequest<'_>,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_actor(request)?;
        let previous_position_144 = self.actor_allocation.initial_dying_effect_position();
        self.actor_mut(object)?.extension =
            ActorExtension::DyingEffect(Box::new(DyingEffectState {
                saved_flags_138: None,
                elapsed_13c: 0,
                idle_140: 0,
                previous_position_144,
                update_stopped: false,
                draw_stopped: false,
            }));
        Ok(object)
    }
    pub fn dying_effect_state(&self, actor: ObjectId) -> Result<&DyingEffectState, ObjectError> {
        match &self.actor(actor)?.extension {
            ActorExtension::DyingEffect(state) => Ok(state),
            _ => Err(ObjectError::NotDyingEffect(actor)),
        }
    }
    pub(crate) fn dying_effect_state_mut(
        &mut self,
        actor: ObjectId,
    ) -> Result<&mut DyingEffectState, ObjectError> {
        match &mut self.actor_mut(actor)?.extension {
            ActorExtension::DyingEffect(state) => Ok(state),
            _ => Err(ObjectError::NotDyingEffect(actor)),
        }
    }
    pub fn tick_dying_effect<H: DyingEffectHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        microseconds: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), DyingEffectError<H::Error>> {
        if self.dying_effect_state(actor)?.update_stopped {
            return Err(DyingEffectError::PreviouslyStopped(actor));
        }
        let result = self.tick_dying_effect_inner(actor, microseconds, host, rng);
        if result.is_err() {
            self.dying_effect_state_mut(actor)?.update_stopped = true;
        }
        result
    }
    fn tick_dying_effect_inner<H: DyingEffectHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        microseconds: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), DyingEffectError<H::Error>> {
        self.dying_effect_state(actor)?;
        let source = self.actor(actor)?.owner_handle;
        let Some(owner) = self.resolve_actor_handle(source)? else {
            self.dispose(actor)?;
            return Ok(());
        };
        if self.dying_effect_state(actor)?.elapsed_13c == 0 {
            let model = self.actor(owner)?.rotating.visual.model_word;
            self.owned_mut(actor)?.state.base.dirty_word |= 0x100;
            self.actor_mut(actor)?.rotating.visual.model_word = model;
            host.refresh_model(self, actor)
                .map_err(|error| DyingEffectError::Service {
                    address: 0x4051ff,
                    error,
                })?;
            self.dying_effect_state_mut(actor)?.saved_flags_138 =
                Some(self.object(owner)?.base.flags);
            self.set_flag0(owner, false)?;
            self.set_flag1(owner, false)?;
            let base = &mut self.owned_mut(owner)?.state.base;
            mark_flag_change(base, base.flags & 0xffff_fedb);
            let captured = self
                .dying_effect_state(actor)?
                .saved_flags_138
                .expect("written above");
            let base = &mut self.owned_mut(actor)?.state.base;
            mark_flag_change(base, (base.flags & !0x100) | (captured & 0x100));
            mark_flag_change(base, base.flags & !0x20);
            self.dying_effect_state_mut(actor)?.elapsed_13c = 1;
            return Ok(());
        }
        let elapsed = self
            .dying_effect_state(actor)?
            .elapsed_13c
            .wrapping_add(microseconds);
        self.dying_effect_state_mut(actor)?.elapsed_13c = elapsed;
        if self.object(actor)?.base.flags & 0x100 == 0 {
            let xyz = self.dying_effect_position(actor)?;
            let height = host
                .ground_height(self, [xyz[0], xyz[2]])
                .map_err(|error| DyingEffectError::Service {
                    address: 0x4052c6,
                    error,
                })?;
            let mut xyz = self.dying_effect_position(actor)?;
            if (xyz[1] as i16) < (height as i16) {
                xyz[1] = height;
                self.owned_mut(actor)?.state.base.position_words = Some(xyz);
                if (self.actor(actor)?.velocity[1] as i16) < 0 {
                    self.actor_mut(actor)?.velocity[1] = 0;
                }
            }
        }
        let xyz = self.dying_effect_position(actor)?;
        self.owned_mut(owner)?.state.base.position_words = Some(xyz);
        let mut moved = false;
        for (axis, current) in xyz.into_iter().enumerate() {
            let previous = self.dying_effect_state(actor)?.previous_position_144[axis].ok_or(
                DyingEffectError::Unwritten {
                    actor,
                    offset: 0x144 + axis as u16 * 2,
                },
            )?;
            if previous != current {
                moved = true;
                break;
            }
        }
        if moved {
            self.dying_effect_state_mut(actor)?.previous_position_144 = xyz.map(Some);
        }
        host.particle(
            self,
            actor,
            DyingEffectParticle::Smoke(u32::from(moved)),
            rng,
        )
        .map_err(|error| DyingEffectError::Service {
            address: if moved { 0x405353 } else { 0x40532e },
            error,
        })?;
        if moved {
            host.particle(self, actor, DyingEffectParticle::Flash(2), rng)
                .map_err(|error| DyingEffectError::Service {
                    address: 0x405361,
                    error,
                })?;
        }
        if self.dying_effect_state(actor)?.elapsed_13c < 6_000_000 && moved {
            self.dying_effect_state_mut(actor)?.idle_140 = 0;
        } else if self.dying_effect_state(actor)?.idle_140 < 500_000 {
            let idle = self
                .dying_effect_state(actor)?
                .idle_140
                .wrapping_add(microseconds);
            self.dying_effect_state_mut(actor)?.idle_140 = idle;
        } else {
            self.dispose(actor)?;
        }
        Ok(())
    }
    pub fn cleanup_dying_effect(
        &mut self,
        actor: ObjectId,
    ) -> Result<(), DyingEffectError<std::convert::Infallible>> {
        self.dying_effect_state(actor)?;
        let source = self.actor(actor)?.owner_handle;
        let Some(owner) = self.resolve_actor_handle(source)? else {
            return Ok(());
        };
        let flags =
            self.dying_effect_state(actor)?
                .saved_flags_138
                .ok_or(DyingEffectError::Unwritten {
                    actor,
                    offset: 0x138,
                })?
                & !3;
        self.dying_effect_state_mut(actor)?.saved_flags_138 = Some(flags);
        let base = &mut self.owned_mut(owner)?.state.base;
        mark_flag_change(base, base.flags | flags | 0x400000);
        self.set_flag0(owner, true)?;
        self.set_flag1(owner, true)?;
        Ok(())
    }
    pub fn offset_dying_effect(
        &mut self,
        actor: ObjectId,
        selector: u32,
        displacement: Option<[u16; 3]>,
    ) -> Result<bool, ObjectError> {
        self.dying_effect_state(actor)?;
        if selector == 5 {
            if let Some(displacement) = displacement {
                let xyz = self.dying_effect_position(actor)?;
                self.owned_mut(actor)?.state.base.position_words = Some(std::array::from_fn(|i| {
                    xyz[i].wrapping_add(displacement[i])
                }));
            }
        }
        Ok(false)
    }
    pub(crate) fn dying_effect_position(&self, actor: ObjectId) -> Result<[u16; 3], ObjectError> {
        self.object(actor)?
            .base
            .position_words
            .ok_or(ObjectError::ActorPositionUnknown(actor))
    }
}
