//! Reached425F70 sound loan. No pool is installed on the arena or cloned.
use super::ObjectId;
use crate::process_sound::{
    ProcessSoundRecordError, ProcessSoundRef, ProcessSoundRuntime, ProcessSoundVoiceTeardown,
};

/// A request to destroy an object, with the sound runtime that tears its voices down.
pub struct ObjectDestructionRequest<'a> {
    pub object: ObjectId,
    pub sound: SoundTeardownService<'a>,
}
/// Whether the sound runtime is available to tear down the object's voices.
pub enum SoundTeardownService<'a> {
    /// The sound runtime is available.
    Available {
        sounds: &'a mut ProcessSoundRuntime,
        voices: &'a mut dyn ProcessSoundVoiceTeardown,
    },
    ///Explicit absence: inspected only at nonNULL168 after148/154/140.
    RequiredAtReach,
}
impl SoundTeardownService<'_> {
    pub(crate) fn reborrow(&mut self) -> SoundTeardownService<'_> {
        match self {
            Self::Available { sounds, voices } => SoundTeardownService::Available {
                sounds: &mut **sounds,
                voices: &mut **voices,
            },
            Self::RequiredAtReach => SoundTeardownService::RequiredAtReach,
        }
    }
    pub(crate) fn delete(
        &mut self,
        reference: ProcessSoundRef,
    ) -> Result<(), ProcessSoundRecordError> {
        match self {
            Self::Available { sounds, voices } => sounds.delete_record(reference, &mut **voices),
            Self::RequiredAtReach => Err(ProcessSoundRecordError::RequiredTeardown(reference)),
        }
    }
}
