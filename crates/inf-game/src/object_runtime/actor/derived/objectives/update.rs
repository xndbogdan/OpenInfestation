//! The objectives actor's update: counting its rows and spawning from them.
//!
//! Native 00480910 update, 00480510 row census, and the normal-return
//! suffix of 00480610. The live host owns H14/H12 and 00460310 placement
//! construction; row storage remains the original shared allocation.

use super::{add, ObjectivesError, RetainedSpawnList};
use crate::{
    name_entry::name_entry_rng_next,
    object_runtime::{
        ActorConstructionError, DerivedActorError, ObjectArena, ObjectError, ObjectId,
        ObjectivesRowId, RuntimePointer, TargetNullHandleSource,
    },
};
use thiserror::Error;

/// A row of the objectives spawn list, held with its allocation and offset.
#[derive(Clone, Debug)]
pub struct ObjectivesSpawnRow {
    retained: RetainedSpawnList,
    offset: u32,
}

impl ObjectivesSpawnRow {
    /// The reference stored in this spawn row.
    pub fn reference(&self) -> Result<u32, ObjectivesError> {
        Ok(self
            .retained
            .allocation()
            .runtime_allocation()
            .dword(self.offset)?)
    }

    fn word(&self, offset: u32) -> Result<u16, ObjectivesError> {
        Ok(self
            .retained
            .allocation()
            .runtime_allocation()
            .word(add(self.offset, offset)?)?)
    }

    fn flags(&self) -> Result<u8, ObjectivesError> {
        Ok(self
            .retained
            .allocation()
            .runtime_allocation()
            .byte(add(self.offset, 0x10)?)?)
    }
}

/// What happened when an objective tried to spawn something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectivesSpawnResult {
    /// The row has no placement.
    NoPlacement,
    /// The spawn was rejected.
    Rejected,
    /// The spawn created this actor.
    Created(ObjectId),
}

/// What the objectives update needs from the game: physics, spawns and the services it calls.
pub trait ObjectivesUpdateHost: TargetNullHandleSource {
    /// The error type these services fail with.
    type Error;
    /// Runs the delayed physics of the objectives actor.
    fn delayed_physics(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        microseconds: u32,
    ) -> Result<(), Self::Error>;
    /// Resolve H14/0 before reading row.reference(). Capture resource,
    /// suffix and XYZ before H12 height, then reread placement rotation.
    /// 00460310 receives placement FFFFFFFF, mode zero and current NULL.
    fn spawn_placement(
        &mut self,
        arena: &mut ObjectArena,
        row: &ObjectivesSpawnRow,
        rng: &mut u32,
    ) -> Result<ObjectivesSpawnResult, Self::Error>;
    /// Resolves a raw reference to an actor component.
    fn actor_component(
        &mut self,
        arena: &mut ObjectArena,
        raw: ObjectId,
    ) -> Result<Option<ObjectId>, Self::Error>;
    /// Initialises a freshly spawned actor.
    fn initialize_spawned(
        &mut self,
        arena: &mut ObjectArena,
        raw: ObjectId,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
    /// Actual virtual +48 returns a basis pointer. Retain its arena owner,
    /// not a snapshot: a later getter may mutate the same basis storage.
    fn source_basis(
        &mut self,
        arena: &mut ObjectArena,
        parent: ObjectId,
    ) -> Result<Option<ObjectId>, Self::Error>;
}

/// The ways objectives update can fail.
#[derive(Debug, Error)]
pub enum ObjectivesUpdateError<E> {
    /// Class 60 (objectives) ... update previously stopped after reached writes.
    #[error("class 60 (objectives) {0:?} update previously stopped after reached writes")]
    PreviouslyStopped(ObjectId),
    /// Passed up unchanged from `ActorConstructionError`.
    #[error(transparent)]
    Actor(#[from] ActorConstructionError),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Passed up unchanged from `ObjectivesError`.
    #[error(transparent)]
    Row(#[from] ObjectivesError),
    /// Class 60 (objectives) requires current process NULL at value.
    #[error("class 60 (objectives) requires current process NULL at {0:08X}")]
    MissingProcessNull(u32),
    /// Class 60 (objectives) requires actor field +offset at address.
    #[error("class 60 (objectives) requires actor {actor:?} field +{offset:X} at {address:08X}")]
    RequiredField {
        actor: ObjectId,
        offset: u16,
        address: u32,
    },
    /// Class 60 (objectives) row handle index is outside its owned allocation.
    #[error(
        "class 60 (objectives) row {row:?} handle index {index} is outside its owned allocation"
    )]
    HandleRange { row: ObjectivesRowId, index: usize },
    /// Class 60 (objectives) row pointer is NULL at value.
    #[error("class 60 (objectives) row pointer is NULL at {0:#X}")]
    MissingRow(u32),
    /// Class 60 (objectives) service failed (the underlying error is carried along).
    #[error("class 60 (objectives) service failed: {0}")]
    Service(E),
}

impl ObjectArena {
    fn objectives_row_mut(
        &mut self,
        row: ObjectivesRowId,
    ) -> Result<&mut super::ObjectivesRow, ObjectivesError> {
        self.objectives_row(row)?;
        Ok(self.objectives_rows.0[row.index]
            .as_mut()
            .expect("validated row"))
    }

    fn spawn_row<E>(
        &self,
        actor: ObjectId,
        index: u32,
    ) -> Result<(ObjectivesSpawnRow, ObjectivesRowId), ObjectivesUpdateError<E>> {
        let retained = self.objectives_actor(actor)?.retained_190.clone().ok_or(
            ObjectivesUpdateError::RequiredField {
                actor,
                offset: 0x190,
                address: 0x0048_09cd,
            },
        )?;
        let offset = retained.row_offset(index)?;
        let pointer = add(offset, 0x14)?;
        let Some(RuntimePointer::ObjectivesRow(row)) = retained
            .allocation()
            .runtime_allocation()
            .runtime_pointer(pointer)
            .map_err(ObjectivesError::from)?
        else {
            return Err(ObjectivesUpdateError::MissingRow(pointer));
        };
        self.objectives_row(row)?;
        Ok((ObjectivesSpawnRow { retained, offset }, row))
    }

    fn census_spawn_row<H: ObjectivesUpdateHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        row: ObjectivesRowId,
        source: &ObjectivesSpawnRow,
        delta: u32,
        host: &H,
    ) -> Result<u32, ObjectivesUpdateError<H::Error>> {
        if self.objectives_row(row)?.byte_00 != 0 {
            return Ok(self.objectives_row(row)?.word_10);
        }
        let mut live = 0_i32;
        let mut index = 0_usize;
        while (index as i32) < i32::from(source.word(6)? as i16) {
            let null = host
                .target_null_handle()
                .ok_or(ObjectivesUpdateError::MissingProcessNull(0x0048_0530))?;
            let handle = *self
                .objectives_row(row)?
                .handles_08
                .get(index)
                .ok_or(ObjectivesUpdateError::HandleRange { row, index })?;
            if handle != null {
                let resolved = self.resolve_actor_handle(handle)?;
                if resolved
                    .map(|target| self.actor(target).map(|a| a.life_state as i32 > 1))
                    .transpose()?
                    .unwrap_or(false)
                {
                    live = live.wrapping_add(1);
                } else {
                    let null = host
                        .target_null_handle()
                        .ok_or(ObjectivesUpdateError::MissingProcessNull(0x0048_055b))?;
                    self.objectives_row_mut(row)?.handles_08[index] = null;
                }
            }
            index += 1;
        }
        if source.flags()? & 1 != 0 {
            let state = self.objectives_actor_mut(actor)?;
            state.word_18a = state.word_18a.wrapping_add(live as u16);
        }
        let limit = i32::from(source.word(8)? as i16);
        if limit != 0 && self.objectives_row(row)?.word_0c as i32 >= limit {
            if live == 0 {
                self.objectives_row_mut(row)?.byte_00 = 1;
            }
            return Ok(self.objectives_row(row)?.word_10);
        }
        if source.flags()? & 1 != 0 {
            self.objectives_actor_mut(actor)?.byte_189 = 0;
        }
        self.objectives_actor_mut(actor)?.byte_188 = 0;
        if live < i32::from(source.word(4)? as i16) {
            self.objectives_row_mut(row)?.byte_01 = 1;
        }
        if live >= i32::from(source.word(6)? as i16) {
            self.objectives_row_mut(row)?.byte_01 = 0;
        }
        if self.objectives_row(row)?.byte_01 != 0 {
            let remaining = self.objectives_row(row)?.word_04;
            if remaining > delta {
                self.objectives_row_mut(row)?.word_04 = remaining.wrapping_sub(delta);
            } else {
                let row = self.objectives_row_mut(row)?;
                row.word_04 = 0;
                row.word_10 = row.word_10.wrapping_add(1);
            }
            let remaining = self.objectives_row(row)?.word_04;
            if remaining < self.objectives_actor(actor)?.word_18c {
                self.objectives_actor_mut(actor)?.word_18c = remaining;
            }
        }
        Ok(self.objectives_row(row)?.word_10)
    }

    /// 00480EA0: the kept +198 triple once BYTE +184 is set; else the
    /// negated radius along the source basis's Z row, truncated, added to
    /// the parent's position.
    fn objectives_spawn_position<H: ObjectivesUpdateHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        host: &mut H,
    ) -> Result<[u16; 3], ObjectivesUpdateError<H::Error>> {
        if self.objectives_actor(actor)?.byte_184 == 0 {
            let radius = self.object(actor)?.base.size as u16;
            let radius = f64::from(radius.wrapping_neg() as i16);
            let basis_owner = host
                .source_basis(self, actor)
                .map_err(ObjectivesUpdateError::Service)?
                .ok_or(ObjectivesUpdateError::RequiredField {
                    actor,
                    offset: 0x44,
                    address: 0x0048_0ecf,
                })?;
            let basis = self.actor(basis_owner)?.rotating.basis;
            let offset = [7, 8, 9].map(|i| {
                super::super::kinematics::ftol(radius * f64::from(f32::from_bits(basis.words[i])))
                    as u16
            });
            self.objectives_actor_mut(actor)?.position_198 = Some(offset);
            let position = self.object(actor)?.base.position_words.ok_or(
                ObjectivesUpdateError::RequiredField {
                    actor,
                    offset: 0x32,
                    address: 0x0048_0efd,
                },
            )?;
            self.objectives_actor_mut(actor)?.position_198 =
                Some(std::array::from_fn(|i| offset[i].wrapping_add(position[i])));
        }
        self.objectives_actor(actor)?
            .position_198
            .ok_or(ObjectivesUpdateError::RequiredField {
                actor,
                offset: 0x198,
                address: 0x0048_0762,
            })
    }

    fn execute_spawn_row<H: ObjectivesUpdateHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        row: ObjectivesRowId,
        source: &ObjectivesSpawnRow,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), ObjectivesUpdateError<H::Error>> {
        let raw = match host
            .spawn_placement(self, source, rng)
            .map_err(ObjectivesUpdateError::Service)?
        {
            ObjectivesSpawnResult::NoPlacement => {
                self.objectives_row_mut(row)?.byte_00 = 1;
                return Ok(());
            }
            ObjectivesSpawnResult::Rejected => return Ok(()),
            ObjectivesSpawnResult::Created(raw) => raw,
        };
        self.objectives_row_mut(row)?.word_10 = 0;
        let child = host
            .actor_component(self, raw)
            .map_err(ObjectivesUpdateError::Service)?;
        host.initialize_spawned(self, raw, rng)
            .map_err(ObjectivesUpdateError::Service)?;
        let Some(child) = child else {
            self.objectives_row_mut(row)?.byte_00 = 1;
            return Ok(());
        };
        self.objectives_row_mut(row)?.word_0c = self.objectives_row(row)?.word_0c.wrapping_add(1);
        let random = name_entry_rng_next(rng) & 0xffff;
        let upper = i32::from(source.word(0x0e)? as i16);
        let lower = i32::from(source.word(0x0c)? as i16);
        let interpolated = (random as i32).wrapping_mul(upper.wrapping_sub(lower)) >> 16;
        self.objectives_row_mut(row)?.word_04 = interpolated as u32;
        let lower = i32::from(source.word(0x0c)? as i16);
        self.objectives_row_mut(row)?.word_04 =
            lower.wrapping_add(interpolated).wrapping_mul(100_000) as u32;
        if source.flags()? & 4 == 0 {
            let basis_owner = host
                .source_basis(self, actor)
                .map_err(ObjectivesUpdateError::Service)?;
            let position = self.objectives_spawn_position(actor, host)?;
            self.owned_mut(child)?.state.base.position_words = Some(position);
            if let Some(owner) = basis_owner {
                let basis = self.actor(owner)?.rotating.basis;
                self.actor_mut(child)?.rotating.basis = basis;
            }
        }
        let capacity = i32::from(source.word(6)? as i16);
        if capacity > 0 {
            let null = host
                .target_null_handle()
                .ok_or(ObjectivesUpdateError::MissingProcessNull(0x0048_07be))?;
            for index in 0..capacity as usize {
                let handle = *self
                    .objectives_row(row)?
                    .handles_08
                    .get(index)
                    .ok_or(ObjectivesUpdateError::HandleRange { row, index })?;
                if handle == null {
                    let handle = self.actor(child)?.handle;
                    self.objectives_row_mut(row)?.handles_08[index] = handle;
                    break;
                }
            }
        }
        Ok(())
    }

    /// Runs one update of the objectives actor.
    pub fn run_objectives_update<H: ObjectivesUpdateHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        microseconds: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), ObjectivesUpdateError<H::Error>> {
        if self.objectives_actor(actor)?.update_stopped {
            return Err(ObjectivesUpdateError::PreviouslyStopped(actor));
        }
        self.objectives_actor_mut(actor)?.update_stopped = true;
        let result = self.run_objectives_update_inner(actor, microseconds, host, rng);
        if result.is_ok() {
            self.objectives_actor_mut(actor)?.update_stopped = false;
        }
        result
    }

    fn run_objectives_update_inner<H: ObjectivesUpdateHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        microseconds: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), ObjectivesUpdateError<H::Error>> {
        self.objectives_actor(actor)?;
        let delay = self.derived_actor(actor)?.delay;
        if delay != 0 {
            if delay > 0 {
                self.derived_actor_mut(actor)?.delay = if delay > microseconds as i32 {
                    delay.wrapping_sub(microseconds as i32)
                } else {
                    0
                };
                host.delayed_physics(self, actor, microseconds)
                    .map_err(ObjectivesUpdateError::Service)?;
            }
            return Ok(());
        }
        let state = self.objectives_actor(actor)?;
        if (state.word_1a4 as i32 <= 0 && state.byte_1a8 != 0) || state.retained_190.is_none() {
            return Ok(());
        }
        let state = self.objectives_actor_mut(actor)?;
        state.word_18a = 0;
        state.word_18c = u32::MAX;
        state.byte_188 = 1;
        state.byte_189 = 1;
        state.word_194 = state.word_194.saturating_sub(microseconds);
        let mut best = 0_i32;
        let mut selected = 0_u32;
        let mut index = 0_u32;
        loop {
            let count = self
                .objectives_actor(actor)?
                .retained_190
                .as_ref()
                .ok_or(ObjectivesUpdateError::RequiredField {
                    actor,
                    offset: 0x190,
                    address: 0x0048_09f1,
                })?
                .count()?;
            if index as i32 >= count {
                break;
            }
            let (source, row) = self.spawn_row(actor, index)?;
            let priority = self.census_spawn_row(actor, row, &source, microseconds, host)? as i32;
            if priority > best {
                best = priority;
                selected = index;
            }
            index = index.wrapping_add(1);
        }
        let state = self.objectives_actor_mut(actor)?;
        let mut target = 0_i32;
        if best == 0 && state.word_18c == u32::MAX {
            state.word_1a0 = 0;
        } else {
            state.word_1a0 = 1;
            let timer = state.word_194.max(state.word_18c);
            if timer < 1_500_000 {
                target = 0xffff - ((timer as i32) >> 6);
            }
        }
        let current = i32::from(state.word_19e);
        let product = (microseconds >> 5).wrapping_mul(0xffff);
        if target < current {
            let high = ((u64::from(product) * 0x65eb_ec79) >> 32) as u32;
            let decrement = ((product.wrapping_sub(high) >> 1).wrapping_add(high)) >> 14;
            state.word_19e = if (decrement as i32) < current {
                state.word_19e.wrapping_sub(decrement as u16)
            } else {
                0
            };
        } else if target > current {
            let increment = ((u64::from(product) * 0x165e_9f81) >> 32) as u32 >> 12;
            let next = increment.wrapping_add(current as u32);
            state.word_19e = if next as i32 > 0xffff {
                0xffff
            } else {
                next as u16
            };
        }
        if best != 0 && state.word_194 == 0 && state.word_19e == 0xffff {
            let (source, row) = self.spawn_row(actor, selected)?;
            self.execute_spawn_row(actor, row, &source, host, rng)?;
            let retained = self.objectives_actor(actor)?.retained_190.as_ref().ok_or(
                ObjectivesUpdateError::RequiredField {
                    actor,
                    offset: 0x190,
                    address: 0x0048_0afd,
                },
            )?;
            let delay = retained
                .allocation()
                .runtime_allocation()
                .word(add(retained.allocation_offset, 2)?)
                .map_err(ObjectivesError::from)? as i16;
            self.objectives_actor_mut(actor)?.word_194 =
                (i32::from(delay).wrapping_mul(100_000)) as u32;
        }
        Ok(())
    }
}

#[cfg(test)]
mod native_receipts;
