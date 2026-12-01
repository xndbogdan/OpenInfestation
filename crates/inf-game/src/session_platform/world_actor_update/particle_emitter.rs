//! The particle emitter actor, which keeps producing particles.
//!
//! Services for the particle emitter's (class 86) update `0042DF40`: the process
//! camera, the terrain (H12), the flags (H14) and the particle owners.
use crate::{
    object_runtime::{
        ActorContactHeaderHost, CameraGlobalState, ObjectArena, ObjectId, ParticleEmitterTrail,
        ParticleEmitterUpdateHost,
    },
    process_particles::{
        births::{ParticleBirthInputs, ParticleBirthRequest},
        factories::ParticleFactoryProcessState,
        ProcessParticleRuntime,
    },
    terrain_runtime::{TerrainRuntime, TerrainWaterSurfaceRequest},
    world_actor_contact::WorldActorContactHeaderHost,
    world_actor_terrain::WorldTerrainSource,
    ResidentRuntime,
};
use inf_formats::FrontendExecutable;

pub(crate) struct WorldParticleEmitterHost<'a, 'exe> {
    pub residency: &'a ResidentRuntime,
    pub terrain: &'a TerrainRuntime,
    pub terrain_source: &'a WorldTerrainSource,
    pub camera: &'a CameraGlobalState,
    pub particles: &'a mut ProcessParticleRuntime,
    pub process: &'a ParticleFactoryProcessState,
    pub executable: FrontendExecutable<'exe>,
    pub sine: &'a [u16; 4096],
    pub phase: u32,
}
impl ParticleEmitterUpdateHost for WorldParticleEmitterHost<'_, '_> {
    type Error = String;
    fn cached_camera_position(
        &mut self,
        _: &mut ObjectArena,
        _: ObjectId,
    ) -> Result<[u16; 3], String> {
        self.camera.cached_position.ok_or_else(|| {
            "particle emitter requires retained process camera XYZ at 005469E8".into()
        })
    }
    fn surface_height(
        &mut self,
        arena: &mut ObjectArena,
        object: ObjectId,
        xz: [u16; 2],
    ) -> Result<i16, String> {
        let current = self
            .residency
            .resource(12, 0)
            .ok_or("particle emitter requires current H12/0")?;
        if !self.terrain_source.is_current(&current) {
            return Err("particle emitter H12 allocation differs from prepared terrain".into());
        }
        let height = self.terrain.height_at(xz);
        // The actual H14 acquisition occurs after height, including dry worlds.
        let mut header = WorldActorContactHeaderHost {
            residency: self.residency,
        };
        let flags = u32::from(
            *header
                .header(arena, object)
                .map_err(|e| e.to_string())?
                .get(4)
                .ok_or("particle emitter H14 flags unavailable")?,
        );
        let water = self.terrain.water_surface_height(
            TerrainWaterSurfaceRequest {
                xz,
                wave_clock: 0,
                world_flags: flags,
                terrain_height: height,
            },
            self.sine,
        );
        Ok(height.max(water))
    }
    fn emit_trail(
        &mut self,
        _: &mut ObjectArena,
        _: ObjectId,
        trail: ParticleEmitterTrail,
        rng: &mut u32,
    ) -> Result<(), String> {
        self.particles
            .birth_trail(
                ParticleBirthRequest {
                    particle_type: trail.particle_type,
                    position: trail.position,
                    velocity: Some([0, 100, 0]),
                    flags: 0x800,
                    inputs: ParticleBirthInputs {
                        network_active: self.process.network_flag != 0,
                        phase: Some(self.phase),
                        process: self.process,
                    },
                },
                self.executable,
                rng,
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
