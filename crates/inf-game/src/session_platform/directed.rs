//! The director's orders ([`crate::director`]) about the level and what
//! stands in it.

use inf_formats::{native_basis::NativeBasisMath, FrontendExecutable};
use serde_json::{json, Value};

use super::{
    world_actor_factory::{
        placement_request, RequiredListenerEffects, WorldActorChildHost, WorldActorFactoryRequest,
        WorldFactoryInitialization, WorldFactoryPosition,
    },
    HarnessStage, PortPlatform, PortSession,
};
use crate::{
    director::{known_object, words, ObjectsOrder, Order, Spot, Stage},
    object_runtime::{ActorChildResource, ObjectId},
    render_resources::RenderResources,
    world_backend::WorldSession,
    world_scene::GameOwners,
};

const NO_LEVEL: &str = "no level plays";

impl<P: PortPlatform> Stage for PortSession<P> {
    fn loading(&self) -> bool {
        let start = self.harness_start.as_ref();
        let by_keys = start.and_then(|start| start.briefing_keys) == Some(true);
        let briefing = self.briefing.is_some();
        let starting = match self.harness_stage {
            HarnessStage::Pending | HarnessStage::Starting => true,
            // A briefing the start does not end by itself takes orders.
            HarnessStage::Loading => !(by_keys && briefing),
            HarnessStage::Idle | HarnessStage::Done => false,
        };
        let unseen = self
            .world
            .as_ref()
            .is_some_and(|world| world.last_draw.is_none());
        starting || unseen && !briefing
    }

    fn ground(&self, [x, z]: [f64; 2]) -> Result<f64, String> {
        let world = self.world.as_ref().ok_or(NO_LEVEL)?;
        let [x, _, z] = words([x, 0.0, z]);
        let ground = i32::from(world.terrain.height_at([x, z]));
        let water = crate::camera_clearance::water_surface(
            &world.terrain,
            [x, z],
            self.process.animation().value(),
            world.world_flags,
            &self.catalog.assets().sine_table().values,
        );
        Ok(f64::from(water.map_or(ground, |water| water.max(ground))))
    }

    fn camera(&self) -> Option<([f64; 3], [f64; 3])> {
        let world = self.world.as_ref()?;
        let camera = world.arena.camera_draw_request(world.native_camera?).ok()?;
        let [x, y, z] = camera.eye.map(f64::from);
        let eye = [x.rem_euclid(65536.0), y, z.rem_euclid(65536.0)];
        let ahead = |axis: usize| f64::from(f32::from_bits(camera.basis.words[7 + axis]));
        Some((
            eye,
            std::array::from_fn(|axis| eye[axis] + 1000.0 * ahead(axis)),
        ))
    }

    fn place_of(&self, object: ObjectId) -> Option<[u16; 3]> {
        self.world
            .as_ref()?
            .arena
            .object(object)
            .ok()?
            .base
            .position_words
    }

    fn direct(&mut self, order: Order, known: &mut Vec<ObjectId>) -> Result<Value, String> {
        let math = NativeBasisMath::new(self.catalog.assets().sine_table().values);
        let turn =
            |heading: Option<i16>| heading.map(|degrees| ((i32::from(degrees) << 16) / 360) as u16);
        match order {
            Order::Objects(wanted) => self.list_objects(&wanted, known),
            Order::Place {
                like,
                resource,
                at,
                heading,
            } => {
                let like = like.map(|number| known_object(known, number)).transpose()?;
                let made = self.make_object(like, resource, at, turn(heading), &math)?;
                Ok(json!({ "object": number(known, made) }))
            }
            Order::Move {
                object,
                at,
                heading,
            } => {
                let object = known_object(known, object)?;
                let world = self.world.as_mut().ok_or(NO_LEVEL)?;
                let at = spot(world, at, Some(object))?;
                world
                    .arena
                    .put_object(object, Some(at), turn(heading), &math)
                    .map_err(|error| error.to_string())?;
                Ok(json!({ "at": shown(at) }))
            }
            Order::Remove { object } => {
                let object = known_object(known, object)?;
                let world = self.world.as_mut().ok_or(NO_LEVEL)?;
                world
                    .arena
                    .dispose(object)
                    .map_err(|error| error.to_string())?;
                Ok(json!({}))
            }
            Order::World { start } => {
                start.validate().map_err(|error| error.to_string())?;
                self.set_harness_start(*start);
                Ok(json!({}))
            }
            order => Err(format!("{order:?} is not about the level")),
        }
    }
}

impl<P> PortSession<P> {
    /// The owners a level's draw writes.
    pub(super) fn drawn_owners(&mut self) -> Option<GameOwners<'_>> {
        let world = self.world.as_mut()?;
        Some(GameOwners {
            map: self.maps.jitter_mut(world.map).ok(),
            world,
            process: &mut self.object_draw_process,
            particles: &mut self.particles,
            light_grid: &mut self.light_grid,
            furniture: &mut self.furniture_draw,
            sounds: Some(&mut self.sounds),
            tables: Some(&mut self.actor_behavior_tables),
        })
    }
}

impl<P: PortPlatform> PortSession<P> {
    fn list_objects(
        &mut self,
        wanted: &ObjectsOrder,
        known: &mut Vec<ObjectId>,
    ) -> Result<Value, String> {
        let world = self.world.as_mut().ok_or(NO_LEVEL)?;
        let models = RenderResources::new(&self.residency);
        let name = wanted.name.as_deref().unwrap_or_default().to_lowercase();
        let mut standing = Vec::new();
        if wanted.scenery {
            let table =
                crate::world_furniture_effect::resident::resident_placement_table(&self.residency)
                    .map_err(|error| error.to_string())?;
            let mask = world.terrain.sampling().spacing.units() - 1;
            let everywhere = i16::MAX as u16;
            for hit in crate::terrain_furniture::furniture_near(
                world.terrain.buckets(),
                [0, 0],
                everywhere,
                mask,
            ) {
                let [x, z] = [hit.record.x << 7, hit.z];
                let slot = table
                    .slots
                    .get(usize::from(hit.record.resource_lookup.raw()));
                let model = slot.and_then(|slot| models.model_name(slot.resource_word));
                let at = [x, world.terrain.height_at([x, z]) as u16, z];
                standing.push((at, "Scenery".to_owned(), model, None));
            }
        } else {
            for object in world.arena.standing_objects() {
                let base = &world
                    .arena
                    .object(object)
                    .map_err(|error| error.to_string())?
                    .base;
                let Some(at) = base.position_words else {
                    continue;
                };
                let (kind, model) = world
                    .arena
                    .kind_and_model(object)
                    .map_err(|error| error.to_string())?;
                let model = model.and_then(|model| models.model_name(model));
                standing.push((at, kind, model, Some((object, base.resource_word))));
            }
        }
        let away = |at: [u16; 3]| {
            wanted.near.map_or(0.0, |[x, z]| {
                // The way round the world's edge may be the shorter.
                let side = |from: f64, to: u16| {
                    (f64::from(to) - from + 32768.0).rem_euclid(65536.0) - 32768.0
                };
                side(x, at[0]).hypot(side(z, at[2]))
            })
        };
        let named = |text: &str| text.to_lowercase().contains(&name);
        let mut found: Vec<_> = standing
            .into_iter()
            .filter(|(_, kind, model, _)| named(kind) || model.as_deref().is_some_and(named))
            .map(|(at, kind, model, object)| (away(at), at, kind, model, object))
            .filter(|(away, ..)| wanted.within.is_none_or(|within| *away <= within))
            .collect();
        found.sort_by(|one, other| one.0.total_cmp(&other.0));
        let objects: Vec<_> = found
            .into_iter()
            .map(|(away, at, kind, model, object)| {
                let mut one = json!({
                    "kind": kind, "model": model, "away": away.round(), "at": shown(at),
                });
                if let Some((object, resource)) = object {
                    one["object"] = json!(number(known, object));
                    one["resource"] = json!(resource);
                }
                one
            })
            .collect();
        let acam = world.arena.first_player_primary_actor().ok().flatten();
        Ok(json!({ "objects": objects, "acam": acam.map(|acam| number(known, acam)) }))
    }

    /// A new object: `like` another, with its placement's commands if it has
    /// one, or of a resource.
    fn make_object(
        &mut self,
        like: Option<ObjectId>,
        resource: Option<u16>,
        at: Spot,
        heading: Option<u16>,
        math: &NativeBasisMath,
    ) -> Result<ObjectId, String> {
        let executable = FrontendExecutable::parse(self.catalog.assets().executable_bytes())
            .map_err(|error| error.to_string())?;
        let camera_settings = self.platform.world_tick_inputs().camera_settings;
        let world = self.world.as_mut().ok_or(NO_LEVEL)?;
        let position = WorldFactoryPosition::Local(spot(world, at, like)?);
        let bare = |resource: u16, position| WorldActorFactoryRequest {
            resource: ActorChildResource::Full(u32::from(resource)),
            position,
            spawn_mode_1: false,
            network_handle: None,
            initialization: WorldFactoryInitialization::Bare,
        };
        let request = match (like, resource) {
            (Some(like), None) => {
                let base = &world
                    .arena
                    .object(like)
                    .map_err(|error| error.to_string())?
                    .base;
                // An object not placed (a child, a shot) has placement -1,
                // past every count.
                let index = u32::from(base.placement_word);
                match placement_request(&world.report.instances, &world.terrain, index, None)? {
                    Some(mut request) => {
                        request.position = position;
                        if let (
                            Some(heading),
                            WorldFactoryInitialization::Placement { rotation, .. },
                        ) = (heading, &mut request.initialization)
                        {
                            *rotation = [0, heading, 0];
                        }
                        request
                    }
                    None => bare(base.resource_word, position),
                }
            }
            (None, Some(resource)) => bare(resource, position),
            _ => return Err("place takes one of `like` and `resource`".into()),
        };
        let made = WorldActorChildHost {
            residency: &self.residency,
            executable,
            process: &self.factory_process,
            terrain: &world.terrain,
            world_flags: world.world_flags,
            clock: self.process.animation().value(),
            sine: &self.catalog.assets().sine_table().values,
            math,
            camera_settings: Some(camera_settings),
            world_start: Some(&mut world.world_start),
            listeners: &mut world.listeners,
            listener_effects: &mut RequiredListenerEffects,
        }
        .create_object(&mut world.arena, request, &mut world.rng)
        .map_err(|error| format!("{error:?}"))?
        .ok_or("the game refuses that resource")?;
        if heading.is_some() {
            // Not everything turns.
            let _ = world.arena.put_object(made, None, heading, math);
        }
        Ok(made)
    }
}

/// The number an answer gives an object: its place in `known`.
fn number(known: &mut Vec<ObjectId>, object: ObjectId) -> usize {
    known
        .iter()
        .position(|one| *one == object)
        .unwrap_or_else(|| {
            known.push(object);
            known.len() - 1
        })
}

/// A place as an answer gives it: only its height is signed.
fn shown([x, y, z]: [u16; 3]) -> [i32; 3] {
    [i32::from(x), i32::from(y as i16), i32::from(z)]
}

/// A spot's position WORDs, as high over the ground as `like` stands where
/// the spot does not say.
fn spot(world: &WorldSession, at: Spot, like: Option<ObjectId>) -> Result<[u16; 3], String> {
    let ground = |[x, z]: [u16; 2]| world.terrain.height_at([x, z]);
    Ok(match at {
        Spot::Exact(at) => words(at),
        Spot::Ground([x, z]) => {
            let [x, _, z] = words([x, 0.0, z]);
            let over = match like {
                Some(like) => {
                    let base = &world
                        .arena
                        .object(like)
                        .map_err(|error| error.to_string())?
                        .base;
                    let from = base.position_words.ok_or("that object is nowhere")?;
                    (from[1] as i16).wrapping_sub(ground([from[0], from[2]]))
                }
                None => 0,
            };
            [x, ground([x, z]).wrapping_add(over) as u16, z]
        }
    })
}
