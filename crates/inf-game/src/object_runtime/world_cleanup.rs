//! Complete 00478CD0 world-manager drain, retaining the actual player FIFO.
//!
//! The supplied mission belongs to both manager+70 and current global game in
//! this stable canonical domain. Each selected embedded node is reread after
//! its authentic +30, then the current head is selected again after destruction.
//! Raw NULL/replaced node payloads, owner rebinding and arbitrary virtual
//! overrides are outside the typed domain. Errors retain inhibit1, all earlier
//! callbacks/deletions and class-destructor prefixes; this is not resumable,
//! but for `DestructionExitPending`: a destructor exit that needs world
//! services pauses the walk after its object's +30, and `cleanup_world`
//! resumes it at that object's destructor.
//! The retained-player child composes the actual post-effects 0048E890 suffix
//! without owning its earlier map/effects or later deleting-caller phases.

use thiserror::Error;

use super::{
    ActorExtension, ActorVehicleCleanupNotificationError, ActorVehicleCleanupNotificationRequest,
    AiUnitClass, DerivedActorClass, DerivedActorError, GrantOwner, GroundUnitClass,
    LiveGrantContext, LiveGrantError, LiveGrantOperation, LiveGrantRequest, ObjectArena,
    ObjectClass, ObjectError, ObjectId, ObjectList, ObjectNode, ObjectNodeKind,
    PlayerActorLookupContext, PlayerAttachError, PlayerId, PlayerMessageError, ProbeUnitClass,
};
use crate::world_mission::{PlacementDeathRequest, WorldMission, WorldMissionError};

/// Actual current owners; missing process/grant data fails only when reached.
/// Keep this same immutable source loan through all callbacks. No player,
/// registry, input, source table or allocation owner is replaced by this pass.
pub struct WorldCleanupRequest<'a, 'g> {
    pub mission: &'a mut WorldMission,
    pub grants: &'a LiveGrantContext<'g>,
    pub sound: super::SoundTeardownService<'a>,
    /// The bindings a Force Field's destructor 004768D0 removes.
    pub listeners: &'a mut super::CreationListeners,
    /// The world's terrain and furniture loans a furniture marker's +30
    /// (00435360) removes from. None stops at a marker.
    pub furniture: Option<crate::world_furniture_effect::MarkerFurniture<'a>>,
}

/// The ways world cleanup can fail.
#[derive(Debug, Error)]
pub enum WorldCleanupError {
    /// Passed up unchanged from `super::DyingEffectError<std::convert::Infallible>`.
    #[error(transparent)]
    DyingEffect(#[from] super::DyingEffectError<std::convert::Infallible>),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Passed up unchanged from `ActorVehicleCleanupNotificationError`.
    #[error(transparent)]
    Vehicle(#[from] ActorVehicleCleanupNotificationError),
    /// Passed up unchanged from `LiveGrantError`.
    #[error(transparent)]
    Grant(#[from] LiveGrantError),
    /// Passed up unchanged from `WorldMissionError`.
    #[error(transparent)]
    Mission(#[from] WorldMissionError),
    /// Passed up unchanged from `super::FurnitureMarkerCleanupError`.
    #[error(transparent)]
    FurnitureMarker(#[from] super::FurnitureMarkerCleanupError),
    /// Furniture marker ...'s cleanup 00435360 needs the world's terrain and furniture loans.
    #[error(
        "furniture marker {0:?}'s cleanup 00435360 needs the world's terrain and furniture loans"
    )]
    FurnitureMarkerFurniture(ObjectId),
    /// Passed up unchanged from `PlayerAttachError`.
    #[error(transparent)]
    Player(#[from] PlayerAttachError),
    /// Passed up unchanged from `PlayerMessageError`.
    #[error(transparent)]
    Message(#[from] PlayerMessageError),
    /// Player ... retirement requires the second 0046AE60 controlled actor.
    #[error("player {0:?} retirement requires the second 0046AE60 controlled actor")]
    RequiredSecondControlledActor(PlayerId),
    /// Actor ... cleanup requires current full network DWORD0055F448.
    #[error("actor {0:?} cleanup requires current full network DWORD0055F448")]
    MissingProcess(ObjectId),
    /// Alien_ship actor cleanup byte+offset is unknown.
    #[error("alien_ship {actor:?} cleanup byte+{offset:03X} is unknown")]
    UnknownAlienShipByte { actor: ObjectId, offset: u16 },
    /// Cleanup's selected node for object, kind, is unavailable.
    #[error("cleanup's selected node for {object:?}, kind {kind:?}, is unavailable")]
    SelectedNodeUnavailable {
        object: ObjectId,
        kind: Option<ObjectNodeKind>,
    },
    /// Alien_ship cleanup's captured player node ... was removed.
    #[error("alien_ship cleanup's captured player node {0:?} was removed")]
    RemovedPlayerNode(PlayerId),
    /// 0043D0F0's Dormant exit 0043E120 bursts and radiates even on false,
    /// with world services the arena does not hold. The walk paused after
    /// the ship's +30; the caller runs the exit, then resumes.
    #[error("alien_ship {0:?}'s destructor exit 0043E120 needs the world's burst and radius")]
    DestructionExitPending(ObjectId),
    /// The cleanup walk paused at paused but resumed at head.
    #[error("the cleanup walk paused at {paused:?} but resumed at {head:?}")]
    ResumedElsewhere { paused: ObjectId, head: ObjectId },
    /// Alien_ship actor's destructor exit 0043E120 stopped: reason.
    #[error("alien_ship {actor:?}'s destructor exit 0043E120 stopped: {reason}")]
    DestructionExit { actor: ObjectId, reason: String },
}

#[derive(Clone, Copy)]
enum SelectedNode {
    Actor(ObjectId),
    Common(ObjectNode),
}

#[derive(Clone, Copy)]
enum Callback {
    DyingEffect,
    NoOp,
    Common,
    Vehicle,
    AlienShip,
    FurnitureMarker,
}

impl ObjectArena {
    /// Actor FIFO -> flag1 pair -> flag0 pair -> disposal -> parked. Every
    /// class callback precedes its deleting destructor, including stopped
    /// lower destructors. Player FIFO G+60 and its components remain live.
    pub fn cleanup_world(
        &mut self,
        mut request: WorldCleanupRequest<'_, '_>,
    ) -> Result<(), WorldCleanupError> {
        request.mission.inhibit_byte_08 = 1; // 00478CD7, before any head read.
        while let Some(&actor) = self.actor_list().first() {
            self.cleanup_selected_node(SelectedNode::Actor(actor), &mut request)?;
        }
        // Actual header custody at the reached phase. Canonical callbacks do
        // not replace/swap these headers; only their current nodes change.
        let headers = [
            ObjectList::Flag1Primary,
            ObjectList::Flag1Secondary,
            ObjectList::Flag0Primary,
            ObjectList::Flag0Secondary,
            ObjectList::Disposal,
            ObjectList::Parking,
        ]
        .map(|role| self.list_owners[role as usize]);
        for physical in headers {
            while let Some(&node) = self.lists[physical].first() {
                self.cleanup_selected_node(SelectedNode::Common(node), &mut request)?;
            }
        }
        request.mission.inhibit_byte_08 = 0; // 00478DDF/DEC, normal exits only.
        Ok(())
    }

    fn cleanup_selected_node(
        &mut self,
        node: SelectedNode,
        request: &mut WorldCleanupRequest<'_, '_>,
    ) -> Result<(), WorldCleanupError> {
        let object = match node {
            SelectedNode::Actor(object) => object,
            SelectedNode::Common(node) => node.object,
        };
        match self.cleanup_exit_pending.take() {
            // Resumed: this object's +30 ran before the pause.
            Some(paused) if paused == object => {}
            Some(paused) => {
                return Err(WorldCleanupError::ResumedElsewhere {
                    paused,
                    head: object,
                })
            }
            None => self.cleanup_object_callback(
                object,
                request.mission,
                request.grants,
                request.furniture.as_mut(),
            )?,
        }
        // Read the captured node's actual current entry, not the fresh head or
        // a snapshot of the next node. Canonical payloads are immutable IDs;
        // missing/replaced raw storage is a typed boundary, not NULL success.
        let object = self.cleanup_selected_payload(node)?;
        if self.alien_ship_exit_needs_world_effects(object) {
            self.cleanup_exit_pending = Some(object);
            return Err(WorldCleanupError::DestructionExitPending(object));
        }
        if self.force_field(object).is_ok() || self.ending_director(object).is_ok() {
            request.listeners.unregister_owner(object);
        }
        self.destroy(crate::object_runtime::ObjectDestructionRequest {
            object,
            sound: request.sound.reborrow(),
        })?;
        Ok(())
    }

    fn cleanup_selected_payload(&self, node: SelectedNode) -> Result<ObjectId, WorldCleanupError> {
        let (object, kind) = match node {
            SelectedNode::Actor(object) => (object, None),
            SelectedNode::Common(node) => (node.object, Some(node.kind)),
        };
        let owned = self.owned(object)?;
        let payload = match node {
            SelectedNode::Actor(object) => {
                self.actor_list().iter().find(|&&id| id == object).copied()
            }
            SelectedNode::Common(node) => self.lists[owned.memberships[node.kind as usize]]
                .iter()
                .find(|&&current| current == node)
                .map(|current| current.object),
        };
        payload.ok_or(WorldCleanupError::SelectedNodeUnavailable { object, kind })
    }

    pub(super) fn cleanup_object_callback(
        &mut self,
        object: ObjectId,
        mission: &mut WorldMission,
        grants: &LiveGrantContext<'_>,
        furniture: Option<&mut crate::world_furniture_effect::MarkerFurniture<'_>>,
    ) -> Result<(), WorldCleanupError> {
        self.ensure_disposal_active(object)?;
        match callback(&self.object(object)?.class) {
            Callback::DyingEffect => return self.cleanup_dying_effect(object).map_err(Into::into),
            Callback::NoOp => return Ok(()),
            // 00435360 never reaches the common 0047EC50.
            Callback::FurnitureMarker => {
                let furniture =
                    furniture.ok_or(WorldCleanupError::FurnitureMarkerFurniture(object))?;
                self.cleanup_furniture_marker(object, furniture, mission)?;
                return Ok(());
            }
            Callback::Vehicle => {
                // 00415BA9 -> 0047DD20(0,10,0), before common47EC50.
                self.notify_actor_vehicle_cleanup(
                    ActorVehicleCleanupNotificationRequest { source: object },
                    PlayerActorLookupContext {
                        process: grants.process,
                    },
                )?;
            }
            Callback::AlienShip => self.cleanup_alien_ship_grants(object, grants)?,
            Callback::Common => {}
        }
        let network = grants
            .process
            .ok_or(WorldCleanupError::MissingProcess(object))?
            .network_flag;
        if network != 0 && self.object(object)?.base.flags & 0x8000_0000 == 0 {
            let state = self.actor(object)?.life_state;
            let event = match state {
                0 => Some(6_u32),
                1 => Some(5),
                2 => None,
                3 => Some(4),
                4 => Some(3),
                _ => None, // Original unsigned DWORD gate >4.
            };
            // 0047EC50: the others hear of a local actor's end by its state.
            if let Some(event) = event {
                let handle = self.actor(object)?.handle;
                self.queue_network_send(
                    event,
                    crate::network::protocol::GameSend::Dword(handle.raw()),
                );
            }
        }
        let index = i32::from(self.actor(object)?.death_index as i8);
        let inhibit = mission.inhibit_byte_08;
        mission.record_placement_death(PlacementDeathRequest {
            index,
            inhibit_byte_08: inhibit,
            force: 0,
        })?; // 0047ECCA, including -1's early return and live inhibit read.
        Ok(())
    }

    /// `0043D160`, selector 35's cleanup before the shared tail `0047EC50`:
    /// each player takes grant +7A while `0 < +242 <= +243`.
    fn cleanup_alien_ship_grants(
        &mut self,
        actor: ObjectId,
        context: &LiveGrantContext<'_>,
    ) -> Result<(), WorldCleanupError> {
        let first = self.alien_ship_actor(actor)?.bytes_240[2].ok_or(
            WorldCleanupError::UnknownAlienShipByte {
                actor,
                offset: 0x242,
            },
        )?;
        if first == 0 {
            return Ok(()); // 0043D16C bypasses +243, +7A and player FIFO.
        }
        let second = self.alien_ship_actor(actor)?.bytes_240[3].ok_or(
            WorldCleanupError::UnknownAlienShipByte {
                actor,
                offset: 0x243,
            },
        )?;
        if first > second || self.actor(actor)?.grant_id == 0 {
            return Ok(());
        }
        let mut index = 0;
        while let Some(player) = self.world_players().get(index).map(|player| player.id) {
            // 0043D18E rereads current WORD+7A for each actual player.
            let id = u32::from(self.actor(actor)?.grant_id);
            self.mutate_live_grants(
                LiveGrantRequest {
                    target: GrantOwner::Player9c(player),
                    operation: LiveGrantOperation::SetRaw { id },
                },
                context,
            )?;
            index = self
                .world_players()
                .iter()
                .position(|current| current.id == player)
                .ok_or(WorldCleanupError::RemovedPlayerNode(player))?
                + 1;
        }
        Ok(())
    }
}

/// All represented final classes, including dying_effect's and the furniture
/// marker's (class 75) distinct +30 bodies. Mutable B4 or resource/header
/// words do not bind +30.
fn callback(class: &ObjectClass) -> Callback {
    match class {
        ObjectClass::Base
        | ObjectClass::SlowPlayerSpawner(_)
        | ObjectClass::BannerLauncher(_)
        | ObjectClass::ParticleEmitter(_)
        | ObjectClass::EngineTrail(_)
        | ObjectClass::MapAnnotation(_)
        | ObjectClass::Visual(_)
        | ObjectClass::FadingVisual(_)
        | ObjectClass::WaterSplash(_)
        | ObjectClass::HintTrigger(_)
        | ObjectClass::AltitudeCeiling(_)
        | ObjectClass::TimedSpawner(_)
        | ObjectClass::WakeTrigger(_)
        | ObjectClass::CourseGate(_)
        | ObjectClass::TimedPickup(_)
        | ObjectClass::RotatingVisual(_)
        | ObjectClass::SpawnMarker(_)
        | ObjectClass::ArenaTerritory(_)
        | ObjectClass::Race(_)
        | ObjectClass::SavePad(_)
        | ObjectClass::SinkingGround(_)
        | ObjectClass::Flamethrower(_)
        | ObjectClass::TerrainLight { .. }
        | ObjectClass::RotatingTerrainLight { .. }
        | ObjectClass::RouteNode { .. } => Callback::NoOp,
        ObjectClass::FurnitureMarker(_) => Callback::FurnitureMarker,
        ObjectClass::Actor(actor) => match &actor.extension {
            ActorExtension::DyingEffect(_) => Callback::DyingEffect,
            ActorExtension::Derived(derived) => match &derived.class {
                DerivedActorClass::AcamVehicle(_) => Callback::Vehicle,
                DerivedActorClass::AiUnit(family) => match &family.class {
                    AiUnitClass::AlienShip(_) => Callback::AlienShip,
                    AiUnitClass::ProbeUnit(probe) => match &probe.class {
                        ProbeUnitClass::GroundUnit(family) => match &family.class {
                            GroundUnitClass::Base
                            | GroundUnitClass::Walker(_)
                            | GroundUnitClass::TrackedTank(_) => Callback::Common,
                        },
                        ProbeUnitClass::Base | ProbeUnitClass::Scientist(_) => Callback::Common,
                    },
                    AiUnitClass::Base | AiUnitClass::Pership(_) => Callback::Common,
                },
                DerivedActorClass::Base
                | DerivedActorClass::Turret(_)
                | DerivedActorClass::Objectives(_)
                | DerivedActorClass::Eye(_) => Callback::Common,
            },
            ActorExtension::Shared
            | ActorExtension::EndingDirector(_)
            | ActorExtension::PursuitShip(_)
            | ActorExtension::AlienAttack(_)
            | ActorExtension::WorldCamera(_)
            | ActorExtension::Warpgate(_)
            | ActorExtension::Factory(_)
            | ActorExtension::TerrainBridge(_)
            | ActorExtension::Siren(_)
            | ActorExtension::SeismicStabiliser(_)
            | ActorExtension::CourseTarget(_)
            | ActorExtension::IntroStage(_)
            | ActorExtension::CinematicHelper(_)
            | ActorExtension::PickupSpawner(_)
            | ActorExtension::MiningRig(_)
            | ActorExtension::EcmUnit(_)
            | ActorExtension::RemoteBeamer(_)
            | ActorExtension::PrisonUnit(_)
            | ActorExtension::Receiver
            | ActorExtension::HelniazineZone(_)
            | ActorExtension::CaptureNode(_)
            | ActorExtension::Powerball
            | ActorExtension::Banner(_)
            | ActorExtension::BannerBase
            | ActorExtension::FallingRock(_)
            | ActorExtension::Boulders(_)
            | ActorExtension::ForceField(_)
            | ActorExtension::Barrier(_)
            | ActorExtension::AttractDemoActor(_)
            | ActorExtension::BehaviorResource(_) => Callback::Common,
        },
    }
}

#[cfg(test)]
mod tests;

mod retained_player;
