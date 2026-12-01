//! The attract-mode step of the world update, which plays the demo missions.
//!
//! The attract phase of the world update (`004875A0`, `00487982..00487B2E`):
//! the demo actor (class 93), its relation to the camera, and the 30 s world
//! timer that ends the world and moves to the next of the eleven demo worlds
//! (ATTRACT_DEMO_RUNTIME.md).

use super::{
    world_actor_factory::{WorldCameraFactoryContext, WorldCameraInputs},
    PortPlatform, PortSession,
};
use crate::{
    attract_cycle::{tick_attract_cycle, AttractCycleRequest, AttractCycleServices},
    object_runtime::{ActorHandle, AttractDemoFactoryRequest},
    scheduler::SchedulerTick,
    session::SessionState,
    world_actor_terrain::WorldActorTerrainHost,
};

/// Game `+5DC` is never written by the game constructor (`00487BE0`): the
/// first cycle reads heap residue, which resolves to no live actor. Retail's
/// lab heap holds `0F0F0F0F` there; any handle that names no actor behaves the
/// same, so this labeled approximation (FreshHeapAttractHandleApproximation)
/// supplies one rather than a successful default.
pub(super) const FRESH_HEAP_HANDLE: ActorHandle = ActorHandle::from_raw(0x0F0F_0F0F);

impl<P: PortPlatform> PortSession<P> {
    /// Runs after the network branch and before the music service, as
    /// `00487982` does. A reached error stops the demo's cycle for this run
    /// and leaves the loaded world playing.
    pub(super) fn tick_attract(&mut self, tick: SchedulerTick, state: &mut SessionState) {
        if !self.attract || self.attract_stop.is_some() {
            return;
        }
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let camera_inputs = self.platform.world_tick_inputs();
        let sine = &self.catalog.assets().sine_table().values;
        let mut preparation = WorldCameraFactoryContext::new(WorldCameraInputs {
            residency: &self.residency,
            sine_quarter: sine,
            settings: camera_inputs.camera_settings,
            process: Some(&self.factory_process),
            animation_clock: self.process.animation().value(),
        });
        let factory = preparation.factory(&world.terrain, world.world_flags, &mut world.listeners);
        let mut terrain = WorldActorTerrainHost {
            residency: &self.residency,
            source: &world.terrain_source,
            prepared: &world.terrain,
        };
        let cycle = &mut self.player_cycle;
        cycle.publication.attract_demo_handle.get_or_insert(FRESH_HEAP_HANDLE);
        let result = tick_attract_cycle(
            &mut world.arena,
            AttractCycleRequest {
                state: cycle,
                attract: self.attract,
                captured_camera: world.native_camera,
                tick,
                selections: self.catalog.assets().attract_selections(),
                factory: AttractDemoFactoryRequest {
                    allocation: factory.allocation,
                    process: &self.factory_process,
                    local_owner: factory.local_owner,
                    runtime: factory.runtime,
                    math: factory.math,
                    listeners: factory.listeners,
                    listener_effects: factory.listener_effects,
                    network_world_active: self.factory_process.network_flag != 0,
                },
                settings: camera_inputs.camera_settings,
                mission: &mut world.mission,
                session: state,
            },
            AttractCycleServices {
                terrain: &mut terrain,
                completion: &mut self.sounds,
            },
        );
        if let Err(error) = result {
            eprintln!("Attract demo stopped after reached writes: {error}");
            self.attract_stop = Some(error.to_string());
        }
    }
}
