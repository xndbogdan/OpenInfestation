//! class 35 (alien ship) +120/+11C dying and +E0/+DC dormant callbacks. These do not
//! share the staged family10/36 dying program. Stack trail/burst positions
//! are captured here; radius and terrain services consume the live actor.
use crate::{
    name_entry::name_entry_rng_next,
    object_runtime::{
        ActorHandle, ActorServiceAllocationRequest, ActorServiceResourceKind,
        ActorStateChangeRequest, DerivedActorError, FixedPositionTarget, NativeTarget,
        NativeTargetClass, NativeTargetError, ObjectArena, ObjectError, ObjectId,
        TargetNullHandleSource,
    },
    process_particles::births::ParticleBurst,
};
use thiserror::Error;

#[cfg(test)]
mod tests;

/// One call into an alien ship's dying or dormant lifecycle: change of state or an update tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlienShipLifecycleRequest {
    /// Enter or leave the dying state.
    DyingChange { entering: bool },
    /// Update the dying state.
    DyingUpdate,
    /// Enter or leave the dormant state.
    DormantChange { entering: bool },
    /// Update the dormant state.
    DormantUpdate,
}
/// An effect the lifecycle asks the game to produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlienShipLifecycleEffect {
    /// A burst of particles.
    Burst(ParticleBurst),
    /// A radius effect read from a data block.
    Radius {
        block_address: u32,
        source: ActorHandle,
    },
    /// A trail effect of a given kind.
    Trail {
        kind: u32,
        position: [u16; 3],
        velocity: [u16; 3],
    },
    /// A scatter of effects over the terrain.
    TerrainScatter,
    /// A request to change the actor's state.
    ChangeState(ActorStateChangeRequest),
}
/// What the lifecycle needs from the game: particle load, effect creation and the other services
/// the lifecycle calls.
pub trait AlienShipLifecycleHost: TargetNullHandleSource {
    /// The error type these services fail with.
    type Error;
    /// The particle load factor that scales how many particles are made.
    fn particle_load_factor(&mut self) -> Result<u32, Self::Error>;
    /// Produces a lifecycle effect for the ship.
    fn effect(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        effect: AlienShipLifecycleEffect,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
}
/// The ways alien ship lifecycle can fail.
#[derive(Debug, Error)]
pub enum AlienShipLifecycleError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Class(#[from] DerivedActorError),
    /// Passed up unchanged from `NativeTargetError`.
    #[error(transparent)]
    Target(#[from] NativeTargetError),
    /// Class 35 (alien ship) actor requires field +offset at address.
    #[error("class 35 (alien ship) {actor:?} requires field +{offset:X} at {address:08X}")]
    RequiredField {
        actor: ObjectId,
        offset: u16,
        address: u32,
    },
    /// Class 35 (alien ship) requires current process NULL at address.
    #[error("class 35 (alien ship) requires current process NULL at {address:08X}")]
    MissingProcessNull { address: u32 },
    /// Class 35 (alien ship) native zero-divisor trap at address.
    #[error("class 35 (alien ship) native zero-divisor trap at {address:08X}")]
    Division { address: u32 },
    /// Class 35 (alien ship) lifecycle service at address failed: error.
    #[error("class 35 (alien ship) lifecycle service at {address:08X} failed: {error}")]
    Service { address: u32, error: E },
}
impl ObjectArena {
    /// Runs one lifecycle call (dying or dormant, change or update) for an alien ship and returns
    /// the effects it produced.
    pub fn run_alien_ship_lifecycle<H: AlienShipLifecycleHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        request: AlienShipLifecycleRequest,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), AlienShipLifecycleError<H::Error>> {
        // 43DEB0 tests its entry byte before touching the receiver. Dormant
        // 43E120 has no such gate: false entry still runs burst and radius.
        if request == (AlienShipLifecycleRequest::DyingChange { entering: false }) {
            return Ok(());
        }
        self.alien_ship_actor(actor)?;
        match request {
            AlienShipLifecycleRequest::DyingChange { .. } => {
                self.ai_unit_actor_mut(actor)?.status = 0x530d3c;
                let target = if let Some(reference) = self
                    .allocate_actor_service(ActorServiceAllocationRequest {
                        kind: ActorServiceResourceKind::Target(NativeTargetClass::FixedPosition),
                    })
                    .map_err(NativeTargetError::from)?
                {
                    // Native source capture follows allocation and precedes XYZ.
                    let source = host
                        .target_null_handle()
                        .ok_or(AlienShipLifecycleError::MissingProcessNull { address: 0x43ded8 })?;
                    let position = self.alien_ship_lifecycle_position(actor)?;
                    self.construct_native_target(
                        reference,
                        NativeTarget::FixedPosition(FixedPositionTarget::from_point(
                            source,
                            Some(position),
                        )),
                    )?;
                    Some(reference)
                } else {
                    None
                };
                self.derived_actor_mut(actor)?.target = target;
                self.alien_ship_actor_mut(actor)?.byte_238 = 0;
                self.alien_ship_actor_mut(actor)?.word_230 = 0;
                for axis in 0..3 {
                    let add = name_entry_rng_next(rng) as u16 & 255;
                    let value = self.actor(actor)?.velocity[axis].wrapping_add(add);
                    self.actor_mut(actor)?.velocity[axis] = value;
                }
                for axis in 0..3 {
                    let add = name_entry_rng_next(rng) & 255;
                    let value = self.actor(actor)?.spin[axis].wrapping_add(add);
                    self.actor_mut(actor)?.spin[axis] = value;
                }
                Ok(())
            }
            // 0043DFA0, the +11C dying update.
            AlienShipLifecycleRequest::DyingUpdate => {
                let elapsed = self.ai_unit_actor(actor)?.descriptor_words[0].ok_or(
                    AlienShipLifecycleError::RequiredField {
                        actor,
                        offset: 0x188,
                        address: 0x43dfa6,
                    },
                )?;
                if elapsed as i32 > 15_000_000 {
                    let source = host
                        .target_null_handle()
                        .ok_or(AlienShipLifecycleError::MissingProcessNull { address: 0x43dfb2 })?;
                    return self.alien_ship_lifecycle_effect(
                        actor,
                        AlienShipLifecycleEffect::ChangeState(ActorStateChangeRequest {
                            target_state: 0,
                            argument: 0,
                            source,
                        }),
                        0x43dfbc,
                        host,
                        rng,
                    );
                }
                let position = self.alien_ship_lifecycle_position(actor)?;
                let reference = self.derived_actor(actor)?.target.ok_or(
                    AlienShipLifecycleError::RequiredField {
                        actor,
                        offset: 0x148,
                        address: 0x43dfcc,
                    },
                )?;
                let mut target = self.native_target(reference)?;
                if target.kind_word() == 8 {
                    target.set_focus_08_words([position[0], 0xec78, position[2]]);
                    self.write_native_target(reference, target)?;
                }
                let mut position = self.alien_ship_lifecycle_position(actor)?;
                if name_entry_rng_next(rng) & 3 == 0 {
                    self.actor_mut(actor)?.word_c8 = 0x7a11;
                    self.actor_mut(actor)?.word_ca = Some(0x37);
                }
                let size = self.object(actor)?.base.size;
                let kind = if size > 200 { 10 } else { 9 };
                let draw = name_entry_rng_next(rng) as u16;
                if size == 0 {
                    return Err(AlienShipLifecycleError::Division { address: 0x43e058 });
                }
                position[0] = position[0].wrapping_add((draw % size).wrapping_sub(size >> 1));
                let size = self.object(actor)?.base.size;
                let draw = name_entry_rng_next(rng) as u16;
                if size == 0 {
                    return Err(AlienShipLifecycleError::Division { address: 0x43e07b });
                }
                position[2] = position[2].wrapping_add((draw % size).wrapping_sub(size >> 1));
                let mut velocity = self.actor(actor)?.velocity;
                velocity[0] = velocity[0]
                    .wrapping_add((name_entry_rng_next(rng) as u16 & 127).wrapping_sub(64));
                velocity[1] = velocity[1].wrapping_add(name_entry_rng_next(rng) as u16 & 127);
                velocity[2] = velocity[2]
                    .wrapping_add((name_entry_rng_next(rng) as u16 & 127).wrapping_sub(64));
                self.alien_ship_lifecycle_effect(
                    actor,
                    AlienShipLifecycleEffect::Trail {
                        kind,
                        position,
                        velocity,
                    },
                    0x43e104,
                    host,
                    rng,
                )?;
                self.alien_ship_lifecycle_effect(
                    actor,
                    AlienShipLifecycleEffect::TerrainScatter,
                    0x43e10d,
                    host,
                    rng,
                )
            }
            AlienShipLifecycleRequest::DormantChange { entering } => {
                let burst = ParticleBurst {
                    debris_count: 16,
                    position: self.alien_ship_lifecycle_position(actor)?,
                    placement_radius: 20,
                    central_type: 2,
                    debris_types: [1, 1],
                    speed: 8,
                    flags: 0,
                };
                self.alien_ship_lifecycle_effect(
                    actor,
                    AlienShipLifecycleEffect::Burst(burst),
                    0x43e17f,
                    host,
                    rng,
                )?;
                if self.object(actor)?.base.flags & 0x8000_0000 == 0 {
                    let source = self.actor(actor)?.handle;
                    self.alien_ship_lifecycle_effect(
                        actor,
                        AlienShipLifecycleEffect::Radius {
                            block_address: 0x531250,
                            source,
                        },
                        0x43e1a2,
                        host,
                        rng,
                    )?;
                }
                // Complete shared 428630 suffix, with no flags or list writes.
                if entering {
                    self.ai_unit_actor_mut(actor)?.status = 0x530d44;
                }
                Ok(())
            }
            AlienShipLifecycleRequest::DormantUpdate => {
                let position = self.alien_ship_lifecycle_position(actor)?;
                let velocity = [0, name_entry_rng_next(rng) as u16 & 63, 0];
                let load = host.particle_load_factor().map_err(|error| {
                    AlienShipLifecycleError::Service {
                        address: 0x43e1f3,
                        error,
                    }
                })?;
                let divisor = (0xc000u32.wrapping_sub(load) as i32) / 2048;
                if divisor >= 2 && (name_entry_rng_next(rng) as u16 as i32) % divisor != 0 {
                    return Ok(());
                }
                self.alien_ship_lifecycle_effect(
                    actor,
                    AlienShipLifecycleEffect::Trail {
                        kind: 6,
                        position,
                        velocity,
                    },
                    0x43e240,
                    host,
                    rng,
                )
            }
        }
    }
    fn alien_ship_lifecycle_position<E>(
        &self,
        actor: ObjectId,
    ) -> Result<[u16; 3], AlienShipLifecycleError<E>> {
        self.object(actor)?
            .base
            .position_words
            .ok_or(ObjectError::ActorPositionUnknown(actor).into())
    }
    fn alien_ship_lifecycle_effect<H: AlienShipLifecycleHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        effect: AlienShipLifecycleEffect,
        address: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), AlienShipLifecycleError<H::Error>> {
        host.effect(self, actor, effect, rng)
            .map_err(|error| AlienShipLifecycleError::Service { address, error })
    }
}
