//! How a gun turret retires: the services it calls in order once its state and
//! health reach the end.
//!
//! class 11 (turret) virtual+AC 00402250. The actor's state1/health0 prefix belongs
//! to 0047D670; these ordered services retain their own live world custody.

use inf_formats::{FrontendExecutable, FrontendExecutableError};
use thiserror::Error;

use crate::{
    object_runtime::{
        ActorHandle, DerivedActorClass, DerivedActorError, ObjectArena, ObjectError, ObjectId,
    },
    process_particles::births::ParticleBurst,
    world_radius_effect::{RadiusEffectBlock, WorldRadiusEffectRequest},
};

/// Which radius block a retiring turret reads: the actor's own block at +1A0 or another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurretRadiusBlock {
    /// Original actor+1A0 block, including its constructor-unwritten byte3.
    Actor1A0,
    /// Original ten-byte table00531250, not a copied actor block.
    Executable531250,
}

/// Both calls retain the actor position allocation; callbacks can mutate it
/// while the terrain/furniture, actor and network consumers execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurretRadiusOrigin {
    pub actor: ObjectId,
    pub block: TurretRadiusBlock,
}

/// The ways turret radius can fail.
#[derive(Debug, Error)]
pub enum TurretRadiusError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Passed up unchanged from `FrontendExecutableError`.
    #[error(transparent)]
    Executable(#[from] FrontendExecutableError),
    /// Class 11 (turret) radius effect reads unwritten actor position value.
    #[error("class 11 (turret) radius effect reads unwritten actor position {0:?}")]
    MissingPosition(ObjectId),
}

impl TurretRadiusOrigin {
    /// Live source read shared by terrain/furniture, actor and network phases.
    /// The block's byte3 stays unknown until an actual writer supplies it.
    pub fn effect_block(
        self,
        arena: &ObjectArena,
        executable: FrontendExecutable<'_>,
    ) -> Result<RadiusEffectBlock, TurretRadiusError> {
        Ok(match self.block {
            TurretRadiusBlock::Actor1A0 => {
                let state = arena.turret_actor(self.actor)?;
                RadiusEffectBlock {
                    strength: state.word_1a0 as i16,
                    channel: state.byte_1a2,
                    byte_03: state.byte_1a3,
                    inner_radius: state.word_1a4,
                    outer_radius: state.word_1a6,
                    impulse: state.word_1a8,
                }
            }
            TurretRadiusBlock::Executable531250 => RadiusEffectBlock::from_authored_bytes(
                executable
                    .mapped(0x0053_1250, 10)?
                    .bytes
                    .try_into()
                    .expect("ten-byte effect"),
            ),
        })
    }

    /// The turret's position as three words.
    pub fn position_words(self, arena: &ObjectArena) -> Result<[u16; 3], TurretRadiusError> {
        arena
            .object(self.actor)?
            .base
            .position_words
            .ok_or(TurretRadiusError::MissingPosition(self.actor))
    }
}

/// What a retiring turret needs from the game.
pub trait TurretRetirementHost {
    /// The error type these services fail with.
    type Error;

    /// Complete 004887D0, including reached network delivery. Return count is
    /// ignored by 00402250. No successful empty default is provided.
    fn world_radius_effect(
        &mut self,
        arena: &mut ObjectArena,
        request: WorldRadiusEffectRequest<TurretRadiusOrigin>,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;

    /// Complete 0048A8B0 admission against actual process pool/RNG/audio. The
    /// stack record is a snapshot made after the first radius call returns.
    fn birth_burst(
        &mut self,
        arena: &mut ObjectArena,
        burst: ParticleBurst,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;

    /// Actual 0047E190 on current actor XYZ and mutable H12. Native argument2
    /// means three RNG-selected cell operations after its terrain-height gate.
    fn scatter_terrain(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        argument: i32,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;

    /// Actual 0048EAD0 on current mission custody; byte78 is freshly sign
    /// extended after scatter. The second argument is native force zero.
    fn placement_death(
        &mut self,
        arena: &mut ObjectArena,
        index: i8,
        force: i32,
    ) -> Result<(), Self::Error>;
}

/// The ways turret retirement can fail.
#[derive(Debug, Error)]
pub enum TurretRetirementError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Class 11 (turret) retirement reads unwritten actor position value.
    #[error("class 11 (turret) retirement reads unwritten actor position {0:?}")]
    MissingPosition(ObjectId),
    /// Required class 11 (turret) retirement service failed.
    #[error("required class 11 (turret) retirement service failed")]
    Host(E),
}

impl ObjectArena {
    ///00402250 preserves reached host/actor writes on error. It performs no
    /// lifecycle transition and does not skip a required service to succeed.
    pub fn retire_turret<H: TurretRetirementHost>(
        &mut self,
        actor: ObjectId,
        source: ActorHandle,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), TurretRetirementError<H::Error>> {
        self.turret_actor(actor)?;
        if self.object(actor)?.base.flags & 0x8000_0000 == 0 {
            host.world_radius_effect(
                self,
                WorldRadiusEffectRequest {
                    origin: TurretRadiusOrigin {
                        actor,
                        block: TurretRadiusBlock::Actor1A0,
                    },
                    damage_source: source,
                    replicate: true,
                },
                rng,
            )
            .map_err(TurretRetirementError::Host)?;
        }
        let position = self
            .object(actor)?
            .base
            .position_words
            .ok_or(TurretRetirementError::MissingPosition(actor))?;
        host.birth_burst(
            self,
            ParticleBurst {
                debris_count: 16,
                position,
                placement_radius: 20,
                central_type: 1,
                debris_types: [1, 1],
                speed: 8,
                flags: 0,
            },
            rng,
        )
        .map_err(TurretRetirementError::Host)?;
        //4022DB rereads flags after the burst; the two admission gates are
        //independent. Its EDI still identifies the live actor position.
        if self.object(actor)?.base.flags & 0x8000_0000 == 0 {
            host.world_radius_effect(
                self,
                WorldRadiusEffectRequest {
                    origin: TurretRadiusOrigin {
                        actor,
                        block: TurretRadiusBlock::Executable531250,
                    },
                    damage_source: source,
                    replicate: true,
                },
                rng,
            )
            .map_err(TurretRetirementError::Host)?;
        }
        let DerivedActorClass::Turret(state) = &mut self.derived_actor_mut(actor)?.class else {
            return Err(DerivedActorError::NotTurret(actor).into());
        };
        state.word_1b2 = 2000;
        host.scatter_terrain(self, actor, 2, rng)
            .map_err(TurretRetirementError::Host)?;
        let index = self.actor(actor)?.death_index as i8;
        host.placement_death(self, index, 0)
            .map_err(TurretRetirementError::Host)
    }
}

#[cfg(test)]
mod tests;
