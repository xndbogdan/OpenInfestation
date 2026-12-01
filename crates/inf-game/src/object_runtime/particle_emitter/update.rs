//!Complete 0042DF40 retained emitter, with current process camera and terrain
//!services. Period and actor storage are reread after real trail births.
use super::*;
use crate::{name_entry::name_entry_rng_next, object_runtime::RuntimeAllocationError};
use inf_formats::{FrontendExecutable, FrontendExecutableError};
use thiserror::Error;

/// One trail a particle emitter makes: its particle type and position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParticleEmitterTrail {
    pub particle_type: u32,
    pub position: [u16; 3],
}

/// What a particle emitter update needs from the game: reading the camera values and creating
/// particles.
pub trait ParticleEmitterUpdateHost {
    /// The error type these services fail with.
    type Error;
    ///00410F10 reads retained5469E8/EA/EC, not an acquired camera object's XYZ.
    fn cached_camera_position(
        &mut self,
        arena: &mut ObjectArena,
        object: ObjectId,
    ) -> Result<[u16; 3], Self::Error>;
    ///Live450A30 and the inline terrain/water maximum. Coordinates are the
    ///captured native stack values; this service may mutate shared owners.
    fn surface_height(
        &mut self,
        arena: &mut ObjectArena,
        object: ObjectId,
        xz: [u16; 2],
    ) -> Result<i16, Self::Error>;
    ///489D90 receives velocity[0,100,0], flags0800 and the captured type/XYZ.
    fn emit_trail(
        &mut self,
        arena: &mut ObjectArena,
        object: ObjectId,
        trail: ParticleEmitterTrail,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
}

/// The ways particle emitter update can fail.
#[derive(Debug, Error)]
pub enum ParticleEmitterUpdateError<E> {
    /// Particle emitter ... update previously stopped after reached writes.
    #[error("particle emitter {0:?} update previously stopped after reached writes")]
    PreviouslyStopped(ObjectId),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `RuntimeAllocationError`.
    #[error(transparent)]
    Allocation(#[from] RuntimeAllocationError),
    /// Passed up unchanged from `FrontendExecutableError`.
    #[error(transparent)]
    Executable(#[from] FrontendExecutableError),
    /// Particle emitter ... requires current retained +40 data.
    #[error("particle emitter {0:?} requires current retained +40 data")]
    MissingData(ObjectId),
    /// Particle emitter object service phase failed: error.
    #[error("particle emitter {object:?} service {phase} failed: {error}")]
    Host {
        object: ObjectId,
        phase: &'static str,
        error: E,
    },
    /// Particle emitter ... reached native IDIV with radius zero after its first RNG draw.
    #[error(
        "particle emitter {0:?} reached native IDIV with radius zero after its first RNG draw"
    )]
    ZeroRadius(ObjectId),
    /// Particle emitter ... reached a zero-period repeated emission after its completed prefix.
    #[error(
        "particle emitter {0:?} reached a zero-period repeated emission after its completed prefix"
    )]
    NonProgressingZeroPeriod(ObjectId),
    /// Particle emitter ... cannot sample a point inside its negative radius.
    #[error("particle emitter {0:?} cannot sample a point inside its negative radius")]
    NonProgressingNegativeRadius(ObjectId),
}

impl ObjectArena {
    fn particle_emitter_word<E>(
        &self,
        object: ObjectId,
        index: u32,
    ) -> Result<u16, ParticleEmitterUpdateError<E>> {
        let data = self
            .particle_emitter(object)?
            .data_40
            .as_ref()
            .ok_or(ParticleEmitterUpdateError::MissingData(object))?;
        Ok(data.allocation.word(data.allocation_offset + index * 2)?)
    }

    /// Runs one tick of a particle emitter.
    pub fn tick_particle_emitter<H: ParticleEmitterUpdateHost>(
        &mut self,
        object: ObjectId,
        microseconds: u32,
        executable: FrontendExecutable<'_>,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), ParticleEmitterUpdateError<H::Error>> {
        if self.particle_emitter(object)?.update_stopped {
            return Err(ParticleEmitterUpdateError::PreviouslyStopped(object));
        }
        self.particle_emitter_mut(object)?.update_stopped = true;
        let result = self.tick_particle_emitter_inner(object, microseconds, executable, host, rng);
        if result.is_ok() {
            self.particle_emitter_mut(object)?.update_stopped = false;
        }
        result
    }

    fn tick_particle_emitter_inner<H: ParticleEmitterUpdateHost>(
        &mut self,
        object: ObjectId,
        microseconds: u32,
        executable: FrontendExecutable<'_>,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), ParticleEmitterUpdateError<H::Error>> {
        self.particle_emitter(object)?;
        if self.object(object)?.base.flags & 0x0200_0000 == 0 {
            let point = self
                .object(object)?
                .base
                .position_words
                .ok_or(ObjectError::ActorPositionUnknown(object))?;
            let camera = host.cached_camera_position(self, object).map_err(|error| {
                ParticleEmitterUpdateError::Host {
                    object,
                    phase: "410F10 camera",
                    error,
                }
            })?;
            let distance = point.into_iter().zip(camera).fold(0u32, |sum, (a, b)| {
                let d = i32::from(a.wrapping_sub(b) as i16);
                sum.wrapping_add(d.wrapping_mul(d) as u32)
            });
            if distance >= self.particle_emitter(object)?.distance_squared_48 {
                let interval = self.particle_emitter_word(object, 3)? as i16 as i32 as u32;
                self.particle_emitter_mut(object)?.elapsed_44 = interval;
                return Ok(());
            }
        }
        let elapsed = self
            .particle_emitter(object)?
            .elapsed_44
            .wrapping_add(microseconds >> 10);
        self.particle_emitter_mut(object)?.elapsed_44 = elapsed;
        let interval = self.particle_emitter_word(object, 3)? as i16 as i32;
        if elapsed as i32 <= interval {
            return Ok(());
        }
        let radius = i32::from(self.particle_emitter_word(object, 0)? as i16);
        let radius_squared = radius.wrapping_mul(radius);
        let selector = i32::from(self.particle_emitter_word(object, 2)? as i16);
        let particle_type =
            executable.word(0x0053_1fb4u32.wrapping_add(selector.wrapping_mul(4) as u32))?;
        loop {
            let random = (name_entry_rng_next(rng) & 0xffff) as i32;
            let diameter = radius * 2;
            if diameter == 0 {
                return Err(ParticleEmitterUpdateError::ZeroRadius(object));
            }
            let dx = radius.wrapping_sub(random % diameter) as i16;
            let random = (name_entry_rng_next(rng) & 0xffff) as i32;
            let dz = radius.wrapping_sub(random % diameter) as i16;
            let squared = i32::from(dx)
                .wrapping_mul(i32::from(dx))
                .wrapping_add(i32::from(dz).wrapping_mul(i32::from(dz)));
            if squared < radius_squared {
                let interval = self.particle_emitter_word(object, 3)? as i16 as i32 as u32;
                let point = self
                    .object(object)?
                    .base
                    .position_words
                    .ok_or(ObjectError::ActorPositionUnknown(object))?;
                let xz = [
                    point[0].wrapping_add(dx as u16),
                    point[2].wrapping_add(dz as u16),
                ];
                self.particle_emitter_mut(object)?.elapsed_44 = self
                    .particle_emitter(object)?
                    .elapsed_44
                    .wrapping_sub(interval);
                let height = host.surface_height(self, object, xz).map_err(|error| {
                    ParticleEmitterUpdateError::Host {
                        object,
                        phase: "450A30 terrain/water",
                        error,
                    }
                })?;
                host.emit_trail(
                    self,
                    object,
                    ParticleEmitterTrail {
                        particle_type,
                        position: [xz[0], height as u16, xz[1]],
                    },
                    rng,
                )
                .map_err(|error| ParticleEmitterUpdateError::Host {
                    object,
                    phase: "489D90 trail",
                    error,
                })?;
            } else if (-10922..0).contains(&radius) {
                // In this range neither component can wrap and each squared
                // magnitude is >=radius². Native rejection cannot progress.
                return Err(ParticleEmitterUpdateError::NonProgressingNegativeRadius(
                    object,
                ));
            }
            let interval = self.particle_emitter_word(object, 3)? as i16 as i32;
            let elapsed = self.particle_emitter(object)?.elapsed_44 as i32;
            if elapsed < interval {
                return Ok(());
            }
            //Portable containment of a malformed zero interval after retaining
            //the completed native RNG/callback prefix; no success or retry.
            if interval == 0 {
                return Err(ParticleEmitterUpdateError::NonProgressingZeroPeriod(object));
            }
        }
    }
}

#[cfg(test)]
mod tests;
