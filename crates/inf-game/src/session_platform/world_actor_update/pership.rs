//! The pership craft and its engine ribbons.
//!
//! The pership's (class 34) update after its `+D8` step (`00434210`): the controls
//! (`0043429C..004349D3`), the motion (`+118`, `00434C10`) and then the engine
//! audio. The controls share the alien ship's clearance adapter over the
//! retained world.

use super::alien_ship::{WorldAlienShipClearanceError, WorldAlienShipClearanceHost};
use crate::{
    object_runtime::{
        construct_engine_trail_ribbon, ActorConstructionError, ActorHandle, ActorWeaponFireContext,
        CameraFactoryInputs, EngineTrailError, EngineTrailFactoryError, EngineTrailFactoryRequest,
        EngineTrailHost, ObjectArena, ObjectError, ObjectId, PershipControlsError,
        PershipControlsRequest, PershipMotionError, PershipMotionHost, PershipMotionRequest,
        PershipPersistentAudioError, PlayerAttachError,
    },
    process_sound::{ProcessSoundRuntime, ProcessSoundVoiceTeardown},
};
use inf_formats::FrontendExecutable;
use thiserror::Error;

/// The engine_trail ribbon 005286D8 behind Pership motion: 00486600
/// creates it into +25C, then 004869B0 drives it every frame. The world
/// pass's own +24 004866A0 uses the same services.
pub(crate) struct WorldRibbonHost<'a> {
    pub factory: EngineTrailFactoryRequest<'a>,
    pub executable: FrontendExecutable<'a>,
}

/// Why a ribbon service call failed.
#[derive(Debug, Error)]
pub enum WorldRibbonServiceError {
    /// Passes up a failure from `EngineTrailFactoryError`.
    #[error(transparent)]
    Factory(#[from] EngineTrailFactoryError),
    /// Passes up a failure from `ActorConstructionError`.
    #[error(transparent)]
    Handle(#[from] ActorConstructionError),
}

/// Why the pership ribbon failed.
#[derive(Debug, Error)]
pub enum WorldPershipRibbonError {
    /// Passes up a failure from `EngineTrailFactoryError`.
    #[error(transparent)]
    Create(#[from] EngineTrailFactoryError),
    /// Passes up a failure from `EngineTrailError`.
    #[error(transparent)]
    Ribbon(#[from] EngineTrailError<WorldRibbonServiceError>),
    /// The failure "ship position".
    #[error("pership ship {0:?} has no +32 position for 004869B0")]
    ShipPosition(ObjectId),
    /// An object arena operation failed.
    #[error(transparent)]
    Object(#[from] ObjectError),
}

impl EngineTrailHost for WorldRibbonHost<'_> {
    type Error = WorldRibbonServiceError;

    fn split_ribbon(&mut self, arena: &mut ObjectArena) -> Result<Option<ObjectId>, Self::Error> {
        let source = self
            .factory
            .process
            .process_null_handle
            .ok_or(EngineTrailFactoryError::MissingProcessNull)?;
        Ok(construct_engine_trail_ribbon(arena, &self.factory, source)?)
    }

    fn owner_resolves(
        &mut self,
        arena: &mut ObjectArena,
        owner: ActorHandle,
    ) -> Result<bool, Self::Error> {
        Ok(arena.resolve_actor_handle(owner)?.is_some())
    }
}

impl PershipMotionHost for WorldRibbonHost<'_> {
    type Error = WorldPershipRibbonError;

    fn create_trail(
        &mut self,
        arena: &mut ObjectArena,
        source: ActorHandle,
    ) -> Result<Option<ObjectId>, Self::Error> {
        Ok(construct_engine_trail_ribbon(arena, &self.factory, source)?)
    }

    /// 00434EBC passes the ship's live +32.
    fn update_trail(
        &mut self,
        arena: &mut ObjectArena,
        trail: ObjectId,
        microseconds: u32,
        position_owner: ObjectId,
    ) -> Result<(), Self::Error> {
        let point = arena
            .object(position_owner)?
            .base
            .position_words
            .ok_or(WorldPershipRibbonError::ShipPosition(position_owner))?;
        let executable = self.executable;
        arena.update_engine_trail_from_ship(trail, microseconds, point, executable, self)?;
        Ok(())
    }
}

pub(crate) struct WorldPershipTailContext<'a, 'exe, 'camera> {
    pub microseconds: u32,
    pub settings_7c: u32,
    pub executable: FrontendExecutable<'exe>,
    pub sine: &'a [u16; 4096],
    pub inverse_sine: &'a [i16; 1024],
    pub clearance: WorldAlienShipClearanceHost<'a>,
    pub firing: ActorWeaponFireContext<'a>,
    pub camera: &'a mut CameraFactoryInputs<'camera>,
    pub sounds: &'a mut ProcessSoundRuntime,
    pub voices: &'a mut dyn ProcessSoundVoiceTeardown,
    pub ribbon: EngineTrailFactoryRequest<'a>,
}

/// Why the pership tail update failed.
#[derive(Debug, Error)]
pub enum WorldPershipTailError {
    /// The failure "controls".
    #[error("pership target/clearance/firing controls failed: {0}")]
    Controls(PershipControlsError<WorldAlienShipClearanceError>),
    /// The failure "motion".
    #[error("pership motion failed: {0}")]
    Motion(PershipMotionError<WorldPershipRibbonError>),
    /// The failure "audio".
    #[error("pership engine audio suffix failed: {0}")]
    Audio(PershipPersistentAudioError<PlayerAttachError>),
}

pub(crate) fn tick_world_pership_tail(
    arena: &mut ObjectArena,
    actor: ObjectId,
    mut context: WorldPershipTailContext<'_, '_, '_>,
) -> Result<(), WorldPershipTailError> {
    let mut controls = arena
        .tick_pership_controls(
            actor,
            PershipControlsRequest {
                microseconds: context.microseconds,
                settings_7c: context.settings_7c,
                firing: context.firing,
                clearance: &mut context.clearance,
            },
        )
        .map_err(WorldPershipTailError::Controls)?;
    let mut ribbon = WorldRibbonHost {
        factory: context.ribbon,
        executable: context.executable,
    };
    arena
        .tick_pership_motion(
            actor,
            PershipMotionRequest {
                microseconds: context.microseconds,
                controls: &mut controls,
                executable: context.executable,
                sine_quarter: context.sine,
                inverse_sine: context.inverse_sine,
            },
            &mut ribbon,
        )
        .map_err(WorldPershipTailError::Motion)?;
    arena
        .tick_pership_persistent_audio(
            actor,
            context.camera,
            context.clearance.residency,
            context.sounds,
            context.voices,
        )
        .map_err(WorldPershipTailError::Audio)
}
