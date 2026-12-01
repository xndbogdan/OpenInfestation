//! The walker's sound step, run after its motion at the end of the family update.
//!
//! The Walker's sound step: the tail (424BC5..424C32) of the family's update
//! at 00424830, run after the normal +118 motion. It continues with either the
//! Walker's own motion (00425400) or the family's (00424CF0).
//!
//! Its resource and status checks differ from the tracked tank's camera and
//! smoothing audio.
use super::DerivedActorError;
use crate::{
    object_runtime::{ObjectArena, ObjectError, ObjectId},
    process_sound::{ProcessSoundConstructionError, ProcessSoundRecordError, ProcessSoundRuntime},
    ResidentRuntime,
};
use thiserror::Error;
/// The ways walker persistent audio can fail.
#[derive(Debug, Error)]
pub enum WalkerPersistentAudioError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Passed up unchanged from `ProcessSoundRecordError`.
    #[error(transparent)]
    Sound(#[from] ProcessSoundRecordError),
}
impl ObjectArena {
    /// Runs one tick of a walker's persistent sound, starting, moving or stopping the voice as
    /// retail does.
    pub fn tick_walker_persistent_audio(
        &mut self,
        actor: ObjectId,
        residency: &ResidentRuntime,
        sounds: &mut ProcessSoundRuntime,
    ) -> Result<(), WalkerPersistentAudioError> {
        self.require_family_update_424830(actor)?;
        let resource = self.object(actor)?.base.resource_word;
        if !matches!(resource, 33 | 34 | 106) || (self.actor(actor)?.life_state as i32) <= 1 {
            return Ok(());
        }
        let captured = self.derived_actor(actor)?.engine_sound;
        self.derived_actor_mut(actor)?.engine_scale_a = Some(0xaaaa);
        self.derived_actor_mut(actor)?.engine_scale_b = Some(0xaaaa);
        let result = if let Some(reference) = captured {
            sounds.records_mut().update(
                reference,
                0xaaaa,
                0xaaaa,
                Some(|| {
                    self.object(actor)?
                        .base
                        .position_words
                        .ok_or(ObjectError::ActorPositionUnknown(actor))
                }),
            )
        } else {
            let result = sounds.create_persistent(residency, 20, 0xaaaa, 0xaaaa, 0, || {
                self.object(actor)?
                    .base
                    .position_words
                    .ok_or(ObjectError::ActorPositionUnknown(actor))
            });
            match result {
                Ok(reference) => {
                    self.derived_actor_mut(actor)?.engine_sound = Some(reference);
                    return Ok(());
                }
                Err(error) => Err(error),
            }
        };
        match result {
            Ok(()) => Ok(()),
            Err(ProcessSoundConstructionError::Record(error)) => Err(error.into()),
            Err(ProcessSoundConstructionError::Source(error)) => Err(error.into()),
        }
    }
}
#[cfg(test)]
mod tests;
