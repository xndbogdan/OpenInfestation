//! The alien ship's (class 35) update after its `+D8` step, over the retained
//! world owners. The ship's own code does the terrain sampling and the
//! sparse-cell geometry; this adapter lends the current terrain (H12) and finds
//! the H11 and H8 resources only when they are reached.

use crate::{
    object_runtime::{
        ActorTerrainHost, ActorWeaponFireContext, AlienShipClearanceHost, AlienShipMotionError,
        AlienShipMotionRequest, AlienShipPersistentAudioError, AlienShipTailError,
        AlienShipTailRequest, CameraFactoryInputs, ObjectArena, ObjectId, PlayerAttachError,
    },
    process_sound::{ProcessSoundRuntime, ProcessSoundVoiceTeardown},
    terrain_runtime::{TerrainRuntime, TerrainSpacing},
    world_actor_terrain::{WorldActorTerrainError, WorldTerrainSource},
    world_furniture_effect::{
        resident::{resident_furniture_model_radius, ResidentFurnitureResourceError},
        ProcessFurnitureQueryState,
    },
    ResidentRuntime,
};
use inf_formats::{FrontendExecutable, TerrainResourceLookup};
use thiserror::Error;

/// Why checking the alien ship's clearance failed.
#[derive(Debug, Error)]
pub enum WorldAlienShipClearanceError {
    /// A terrain query failed.
    #[error(transparent)]
    Terrain(#[from] WorldActorTerrainError),
    /// Passes up a failure from `ResidentFurnitureResourceError`.
    #[error(transparent)]
    Furniture(#[from] ResidentFurnitureResourceError),
}

pub(crate) struct WorldAlienShipClearanceHost<'a> {
    pub residency: &'a ResidentRuntime,
    pub source: &'a WorldTerrainSource,
    pub terrain: &'a TerrainRuntime,
    pub furniture: &'a ProcessFurnitureQueryState,
}

impl ActorTerrainHost for WorldAlienShipClearanceHost<'_> {
    type Error = WorldAlienShipClearanceError;

    fn terrain(
        &mut self,
        _: &mut ObjectArena,
        _: ObjectId,
    ) -> Result<&TerrainRuntime, Self::Error> {
        let current = self
            .residency
            .resource(12, 0)
            .ok_or(WorldActorTerrainError::RequiredTerrain)?;
        if !self.source.is_current(&current) {
            return Err(WorldActorTerrainError::PreparedTerrainReplaced.into());
        }
        Ok(self.terrain)
    }
}

impl AlienShipClearanceHost for WorldAlienShipClearanceHost<'_> {
    fn furniture_model_radius(
        &mut self,
        _: &mut ObjectArena,
        _: ObjectId,
        placement: u8,
    ) -> Result<Option<u16>, Self::Error> {
        resident_furniture_model_radius(self.residency, TerrainResourceLookup::from_raw(placement))
            .map_err(Into::into)
    }
    fn spacing(&mut self) -> TerrainSpacing {
        self.terrain.sampling().spacing
    }
    fn fraction_mask(&mut self) -> TerrainSpacing {
        self.terrain.sampling().spacing
    }
    fn height_shift(&mut self) -> u32 {
        self.terrain.sampling().height_scale.shift()
    }
    fn fallback_placement(&self) -> u8 {
        self.furniture.fallback_payload().resource_lookup.raw()
    }
}

pub(crate) struct WorldAlienShipTailContext<'a, 'exe, 'camera> {
    pub microseconds: u32,
    pub settings_7c: u32,
    pub executable: FrontendExecutable<'exe>,
    pub sine: &'a [u16; 4096],
    pub clearance: WorldAlienShipClearanceHost<'a>,
    pub firing: ActorWeaponFireContext<'a>,
    pub camera: &'a mut CameraFactoryInputs<'camera>,
    pub sounds: &'a mut ProcessSoundRuntime,
    pub voices: &'a mut dyn ProcessSoundVoiceTeardown,
}

/// Why the alien ship's tail update failed.
#[derive(Debug, Error)]
pub enum WorldAlienShipTailError {
    /// The failure "tail".
    #[error("alien_ship target/clearance/firing prefix failed: {0}")]
    Tail(AlienShipTailError<WorldAlienShipClearanceError>),
    /// Passes up a failure from `AlienShipMotionError`.
    #[error(transparent)]
    Motion(#[from] AlienShipMotionError),
    /// The failure "audio".
    #[error("alien_ship persistent audio suffix failed: {0}")]
    Audio(AlienShipPersistentAudioError<PlayerAttachError>),
}

pub(crate) fn tick_world_alien_ship_tail(
    arena: &mut ObjectArena,
    actor: ObjectId,
    mut context: WorldAlienShipTailContext<'_, '_, '_>,
) -> Result<(), WorldAlienShipTailError> {
    let mut controls = arena
        .tick_alien_ship_tail(
            actor,
            AlienShipTailRequest {
                microseconds: context.microseconds,
                settings_7c: context.settings_7c,
                firing: context.firing,
                clearance: &mut context.clearance,
            },
        )
        .map_err(WorldAlienShipTailError::Tail)?;
    arena.tick_alien_ship_motion(
        actor,
        AlienShipMotionRequest {
            microseconds: context.microseconds,
            controls: &mut controls,
            executable: context.executable,
            sine_quarter: context.sine,
        },
    )?;
    arena
        .tick_alien_ship_persistent_audio(
            actor,
            context.camera,
            context.clearance.residency,
            context.sounds,
            context.voices,
        )
        .map_err(WorldAlienShipTailError::Audio)
}
