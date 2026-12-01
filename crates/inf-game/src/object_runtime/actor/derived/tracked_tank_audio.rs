//! The tracked tank's sound step (retail 481B10). It reads no time delta or
//! clock. The camera factory runs first and can change the live arena; the
//! shared sound helper is created lazily and only used at birth.
use super::{DerivedActorError, GroundUnitClass};
use crate::{
    object_runtime::{CameraFactoryInputs, ObjectArena, ObjectError, ObjectId, PlayerAttachError},
    process_sound::{
        ProcessSoundConstructionError, ProcessSoundRecordError, ProcessSoundRuntime,
        ProcessSoundVoiceTeardown,
    },
    ResidentRuntime,
};
use thiserror::Error;

/// Inputs for one tick of a tracked tank's persistent sound: its yaw and forward controls.
#[derive(Clone, Copy, Debug)]
pub struct TrackedTankPersistentAudioRequest {
    pub controls: [i32; 2],
}
///One mandatory actual478E00 service. A NULL result is genuine factory output,
///not missing service, processNULL, first-player or renderer-eye substitution.
pub trait ActorAudioCameraHost {
    /// The error type these services fail with.
    type Error;
    /// The camera object, if there is one.
    fn camera(&mut self, arena: &mut ObjectArena) -> Result<Option<ObjectId>, Self::Error>;
}
impl ActorAudioCameraHost for CameraFactoryInputs<'_> {
    type Error = PlayerAttachError;
    fn camera(&mut self, arena: &mut ObjectArena) -> Result<Option<ObjectId>, Self::Error> {
        arena.world_camera(self)
    }
}
/// The ways tracked tank persistent audio can fail.
#[derive(Debug, Error)]
pub enum TrackedTankPersistentAudioError<C> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Actual478E00 camera failed.
    #[error("actual478E00 camera failed")]
    Camera(C),
    /// Passed up unchanged from `ProcessSoundRecordError`.
    #[error(transparent)]
    Sound(#[from] ProcessSoundRecordError),
}
impl ObjectArena {
    /// Runs one tick of a tracked tank's persistent sound, starting, moving or stopping the voice
    /// as retail does.
    pub fn tick_tracked_tank_persistent_audio<
        C: ActorAudioCameraHost,
        V: ProcessSoundVoiceTeardown + ?Sized,
    >(
        &mut self,
        actor: ObjectId,
        request: TrackedTankPersistentAudioRequest,
        camera: &mut C,
        residency: &ResidentRuntime,
        sounds: &mut ProcessSoundRuntime,
        voices: &mut V,
    ) -> Result<(), TrackedTankPersistentAudioError<C::Error>> {
        self.tracked_tank_actor(actor)?; //actual class policy, no model/placement whitelist.
        let Some(listener) = camera
            .camera(self)
            .map_err(TrackedTankPersistentAudioError::Camera)?
        else {
            return Ok(());
        };
        //The port owns wholeXYZ custody; first-X failure is represented. Native
        //reads actorXY, cameraXY, actorZ, cameraZ. No callback lies inside it.
        let xyz = self
            .object(actor)?
            .base
            .position_words
            .ok_or(ObjectError::ActorPositionUnknown(actor))?;
        let listener_xyz = self
            .object(listener)?
            .base
            .position_words
            .ok_or(ObjectError::ActorPositionUnknown(listener))?;
        let delta: [i32; 3] =
            std::array::from_fn(
                |axis| i32::from(xyz[axis].wrapping_sub(listener_xyz[axis]) as i16),
            );
        let squared = delta
            .into_iter()
            .fold(0u32, |sum, d| sum.wrapping_add(d.wrapping_mul(d) as u32));
        if squared > 0x0384_0000 {
            if let Some(reference) = self.derived_actor(actor)?.engine_sound {
                sounds.delete_record(reference, voices)?;
                self.derived_actor_mut(actor)?.engine_sound = None; //normal-onlyNULL.
            }
            return Ok(());
        }
        //CDQ/XOR/SUB is wrapping absolute, and comparison is signed. MIN does
        //not saturate toMAX: its multiply wraps back to the native32768 target.
        let mut magnitude = request.controls[1].wrapping_abs();
        if magnitude > 1024 {
            magnitude = 1024;
        }
        let target = magnitude.wrapping_mul(8).wrapping_add(32768);
        let old = self.tracked_tank_actor(actor)?;
        let volume = smooth(old.word_280, target);
        let old_pitch = old.word_284; //481BBE read before481BC6 volume store.
        let GroundUnitClass::TrackedTank(state) = &mut self.ground_unit_actor_mut(actor)?.class
        else {
            unreachable!("class checked")
        };
        state.word_280 = volume;
        let pitch = smooth(old_pitch, target);
        state.word_284 = pitch;
        //Fresh168 after280/284 stores. Existing records never reread H9.
        if let Some(reference) = self.derived_actor(actor)?.engine_sound {
            match sounds.records_mut().update(
                reference,
                volume,
                pitch,
                Some(|| {
                    self.object(actor)?
                        .base
                        .position_words
                        .ok_or(ObjectError::ActorPositionUnknown(actor))
                }),
            ) {
                Ok(()) => {}
                Err(ProcessSoundConstructionError::Record(e)) => return Err(e.into()),
                Err(ProcessSoundConstructionError::Source(e)) => return Err(e.into()),
            }
        } else {
            let reference = match sounds.create_persistent(residency, 64, volume, pitch, 0, || {
                //47FFF0 current source read occurs AFTER allocation/list/resource8.
                self.object(actor)?
                    .base
                    .position_words
                    .ok_or(ObjectError::ActorPositionUnknown(actor))
            }) {
                Ok(reference) => reference,
                Err(ProcessSoundConstructionError::Record(e)) => return Err(e.into()),
                Err(ProcessSoundConstructionError::Source(e)) => return Err(e.into()),
            };
            self.derived_actor_mut(actor)?.engine_sound = Some(reference);
        }
        Ok(())
    }
}
fn smooth(old: u32, target: i32) -> u32 {
    old.wrapping_add((target.wrapping_sub(old as i32) >> 2) as u32)
}
#[cfg(test)]
mod tests;
