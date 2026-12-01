//! The objectives actor, which tracks what the mission asks of the player.
//!
//! The objectives owner (class 60) in the live world: the placement factory
//! (`00480610`) and the update service.
use super::super::world_actor_factory::{
    WorldActorChildHost, WorldActorFactoryRequest, WorldFactoryInitialization, WorldFactoryPosition,
};
use crate::{
    object_runtime::{
        ActorChildHost, ActorChildResource, ActorHandle, ActorPhysicsRequest,
        ObjectAfterLoadInputs, ObjectArena, ObjectId, ObjectivesSpawnResult, ObjectivesSpawnRow,
        ObjectivesUpdateHost, TargetNullHandleSource,
    },
    world_actor_terrain::WorldTerrainSource,
    world_loader::WorldInstanceAllocation,
};

pub(crate) struct WorldObjectivesHost<'a, 'exe> {
    pub factory: WorldActorChildHost<'a, 'exe>,
    pub terrain_source: &'a WorldTerrainSource,
    pub instances: &'a WorldInstanceAllocation,
    pub mission: &'a crate::world_mission::WorldMission,
}

impl TargetNullHandleSource for WorldObjectivesHost<'_, '_> {
    fn target_null_handle(&self) -> Option<ActorHandle> {
        self.factory.process.process_null_handle
    }
}

impl ObjectivesUpdateHost for WorldObjectivesHost<'_, '_> {
    type Error = String;

    fn delayed_physics(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        microseconds: u32,
    ) -> Result<(), String> {
        arena
            .tick_actor_physics(
                actor,
                ActorPhysicsRequest {
                    microseconds,
                    mask: 0x1f,
                    sine_quarter: self.factory.sine,
                },
            )
            .map_err(|error| error.to_string())
    }

    fn spawn_placement(
        &mut self,
        arena: &mut ObjectArena,
        row: &ObjectivesSpawnRow,
        rng: &mut u32,
    ) -> Result<ObjectivesSpawnResult, String> {
        // H14 acquisition precedes even the zero-reference terminal branch.
        let source = self
            .factory
            .residency
            .resource(14, 0)
            .ok_or("objectives requires current H14/0")?;
        if !self.instances.is_current(&source) {
            return Err("objectives H14 allocation differs from the live command owner".into());
        }
        let reference = row.reference().map_err(|error| error.to_string())?;
        if reference == 0 {
            return Ok(ObjectivesSpawnResult::NoPlacement);
        }
        let allocation = self.instances.allocation.runtime_allocation();
        let placement = self.instances.placement_offset(reference)?;
        let at = |offset: u32| {
            placement
                .checked_add(offset)
                .ok_or("objectives placement offset overflow")
        };
        let resource = allocation
            .dword(placement)
            .map_err(|error| error.to_string())?;
        let suffix_offset = at(0x10)?;
        let mut position = [0; 3];
        for (index, word) in position.iter_mut().enumerate() {
            *word = allocation
                .word(at(4 + index as u32 * 2)?)
                .map_err(|error| error.to_string())?;
        }
        let terrain = self
            .factory
            .residency
            .resource(12, 0)
            .ok_or("objectives requires current H12/0")?;
        if !self.terrain_source.is_current(&terrain) {
            return Err("objectives H12 allocation differs from prepared terrain".into());
        }
        position[1] = position[1]
            .wrapping_add(self.factory.terrain.height_at([position[0], position[2]]) as u16);
        // Native rereads the placement pointer for each orientation word after
        // the height callback, rather than reusing the captured XYZ record.
        let mut rotation = [0; 3];
        for (index, offset) in [0x0e, 0x0a, 0x0c].into_iter().enumerate() {
            let placement = self.instances.placement_offset(reference)?;
            let field = placement
                .checked_add(offset)
                .ok_or("objectives orientation offset overflow")?;
            rotation[index] = allocation.word(field).map_err(|error| error.to_string())?;
        }
        self.factory
            .create_object(
                arena,
                WorldActorFactoryRequest {
                    resource: ActorChildResource::Full(resource),
                    position: WorldFactoryPosition::Local(position),
                    spawn_mode_1: false,
                    network_handle: None,
                    initialization: WorldFactoryInitialization::Placement {
                        placement: u32::MAX,
                        rotation,
                        suffix_offset,
                        instances: self.instances,
                    },
                },
                rng,
            )
            .map(|object| match object {
                Some(object) => ObjectivesSpawnResult::Created(object),
                None => ObjectivesSpawnResult::Rejected,
            })
            .map_err(|error| error.to_string())
    }

    fn actor_component(
        &mut self,
        arena: &mut ObjectArena,
        raw: ObjectId,
    ) -> Result<Option<ObjectId>, String> {
        self.factory
            .resolve_child_actor(arena, raw)
            .map_err(|error| error.to_string())
    }

    fn initialize_spawned(
        &mut self,
        arena: &mut ObjectArena,
        raw: ObjectId,
        _rng: &mut u32,
    ) -> Result<(), String> {
        // 00480610 calls the new actor's +20 whatever its class; these five
        // read the world's completion words.
        let completion = if arena.warpgate_actor(raw).is_ok()
            || arena.terrain_bridge(raw).is_ok()
            || arena.factory(raw).is_ok()
            || arena.siren(raw).is_ok()
            || arena.seismic_stabiliser(raw).is_ok()
        {
            Some(
                self.mission
                    .current_world_completion()
                    .map_err(|error| error.to_string())?,
            )
        } else {
            None
        };
        arena
            .initialize_after_load(
                raw,
                ObjectAfterLoadInputs {
                    world_completion: completion.as_ref(),
                },
            )
            .map_err(|error| error.to_string())
    }

    fn source_basis(
        &mut self,
        arena: &mut ObjectArena,
        parent: ObjectId,
    ) -> Result<Option<ObjectId>, String> {
        // Objectives's exact final +48=004026B0 returns its own +44.
        arena
            .objectives_actor(parent)
            .map_err(|error| error.to_string())?;
        Ok(Some(parent))
    }
}
