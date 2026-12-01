//! Concrete selector-
//! 1/2/6/7/9/10/11/12/14/15/16/18/19/21/22/30/33/34/35/36/37/39/47/51/52/53/54/
//! 57/58/59/60/61/62/66/77/79/80/81/86/87/88/89/90/93 construction in world
//! mode 0.
//!
//! These profiles preserve their admission guards, actor postinitialization
//! and creation-listener notification. Construction does not
//! run later lighting, drawing, update or loader virtual-+20 passes.

use std::sync::Arc;

use inf_formats::{
    decode_instance_command, parse_constructor_asset_bank, AssetRelocation, ByteSpan,
    ConstructorAssetError, ConstructorPayloadView, InstanceAssetError, InstanceCommandPayload,
    InstanceCommandRequest, InstanceCommandTarget, PlacementInstanceAssets, GRANT_MASK_WORDS,
};
use thiserror::Error;

use super::{
    ActorCommandContext, ActorCommandError, BaseContext, DerivedActorConstructionRequest,
    DerivedActorError, ObjectArena, ObjectClass, ObjectClassKind, ObjectError, ObjectId,
    ObjectivesError, RuntimeAllocation, RuntimeAllocationError, ScientistGrantContext,
    TerrainLight,
};
use crate::ResidentRuntime;

#[path = "actor_factory.rs"]
pub(in crate::object_runtime) mod actor_factory;
#[path = "command_reads.rs"]
mod command_reads;
use super::{
    ActorConstructionError, CreationListenerError, InstanceCommandAllocation,
    InstanceCommandAllocationError,
};
pub(super) use actor_factory::ActorPayloadCache;
pub use actor_factory::{ActorFactoryInputs, DerivedActorFactoryInputs, VehicleFactoryInputs};

/// H14 command ownership. Each command is decoded only when the native walk
/// reaches it; rejected commands do not read any later payloads.
#[derive(Clone, Copy, Debug)]
pub struct ObjectInstanceCommands<'a> {
    pub placement: &'a PlacementInstanceAssets,
    pub source: &'a [u8],
    pub main_payload: ByteSpan,
    pub relocations: &'a [AssetRelocation],
}

/// Inputs consumed by the implemented profiles in the world loader's mode 0.
/// H13 header +2 supplies each visual's initial model; the full resource DWORD
/// survives signed-low-WORD lookup. Actors require their additional dependencies.
pub struct ObjectConstructionRequest<'a> {
    pub resource_argument: u32,
    pub context: BaseContext,
    pub suffix: Option<ObjectInstanceCommands<'a>>,
    /// Shared H14 image for retained commands. Each reached command sees prior
    /// writes; the suffix must borrow this owner's original evidence bytes.
    pub command_allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    /// 0055F448: nonactors clear dirtiness through 0047E320; admitted actors run
    /// 0047E2E0 using the separately supplied 0055F3A0 input.
    pub network_active: bool,
    /// Required for actor selectors; nonactor profiles never consume it.
    pub actor: Option<ActorFactoryInputs<'a>>,
}

/// Position pointer custody at virtual+C. Existing callers supply value
/// context;47AAF0 instead lends the parent's live+32 through allocation.
#[derive(Clone, Copy)]
pub(crate) enum ConstructionPositionSource {
    Context,
    ActorPosition(ObjectId),
    /// 0048D820 points +0C at eight unwritten stack bytes; 00479D40 copies
    /// the first six to +32..+36, so the position becomes unknown.
    Unwritten,
}

#[derive(Clone, Copy)]
pub(crate) enum ConstructionFailurePolicy {
    Cleanup,
    RetainOnError,
}

impl ConstructionPositionSource {
    fn apply(
        self,
        arena: &mut ObjectArena,
        object: ObjectId,
        context: &mut BaseContext,
    ) -> Result<(), ObjectError> {
        match self {
            Self::Context => {}
            Self::ActorPosition(parent) => {
                context.position_words = Some(
                    arena
                        .object(parent)?
                        .base
                        .position_words
                        .ok_or(ObjectError::ActorPositionUnknown(parent))?,
                );
            }
            Self::Unwritten => {
                context.position_words = None;
                arena.forget_position_words(object)?;
            }
        }
        Ok(())
    }
}

/// What happened when an object was constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectConstructionOutcome {
    /// The object was constructed and has this handle.
    Constructed(ObjectId),
    /// 004602D0 deletes the already-published object at the first false
    /// virtual +04 result. No live handle remains for this attempt.
    Rejected {
        command_index: u32,
        code: i32,
    },
}

/// The ways object construction can fail.
#[derive(Debug, Error)]
pub enum ObjectConstructionError {
    /// Boxed: the trigger's command errors reach player and construction errors.
    #[error(transparent)]
    HintTrigger(Box<super::HintTriggerError>),
    /// Passed up unchanged from `Box<super::AltitudeCeilingError<std::convert::Infallible>>`.
    #[error(transparent)]
    AltitudeCeiling(Box<super::AltitudeCeilingError<std::convert::Infallible>>),
    /// H13 argument resource_argument has constructor selector, not the ribbon's 67.
    #[error(
        "H13 argument {resource_argument} has constructor selector {selector}, not the ribbon's 67"
    )]
    FixedClassResource {
        resource_argument: u32,
        selector: u16,
    },
    /// H13 argument resource_argument selects class selector, which only its own factory
    /// constructs.
    #[error("H13 argument {resource_argument} selects class {selector}, which only its own factory constructs")]
    FixedClassFactory {
        resource_argument: u32,
        selector: u16,
    },
    /// Dynamic construction retained object after reached failure: source.
    #[error("dynamic construction retained object {object:?} after reached failure: {source}")]
    Retained {
        object: ObjectId,
        source: Box<ObjectConstructionError>,
    },
    /// H13 argument resource_argument has negative signed slot signed_slot.
    #[error("H13 argument {resource_argument:#010x} has negative signed slot {signed_slot}")]
    NegativeResourceArgument {
        resource_argument: u32,
        signed_slot: i16,
    },
    /// H13 argument resource_argument is outside its capacity-slot table.
    #[error("H13 argument {resource_argument:#010x} is outside its {capacity}-slot table")]
    ResourceOutOfRange {
        resource_argument: u32,
        capacity: usize,
    },
    /// H13 argument resource_argument is not resident; constructor lazy loading is not implemented.
    #[error("H13 argument {resource_argument:#010x} is not resident; constructor lazy loading is not implemented")]
    NotResident { resource_argument: u32 },
    /// H13 argument resource_argument does not resolve to its registered constructor record.
    #[error("H13 argument {resource_argument:#010x} does not resolve to its registered constructor record")]
    Registration { resource_argument: u32 },
    /// H13 argument resource_argument selects unsupported constructor selector; only selectors 1,
    /// 2, 6, 7, 9, 10, 11, 12, 14, 15, 16, 17, 18, 19, 21, 22, 30, 33, 34, 35, 36, 37, 39, 42, 47,
    /// 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 64, 69, 73, 74, 75, 77, 78, 79, 80,
    /// 81, 82, 84, 85, 86, 87, 88, 89, 90 and 93 are implemented.
    #[error("H13 argument {resource_argument:#010x} selects unsupported constructor {selector}; only selectors 1, 2, 6, 7, 9, 10, 11, 12, 14, 15, 16, 17, 18, 19, 21, 22, 30, 33, 34, 35, 36, 37, 39, 42, 47, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 64, 69, 73, 74, 75, 77, 78, 79, 80, 81, 82, 84, 85, 86, 87, 88, 89, 90 and 93 are implemented")]
    UnsupportedSelector {
        resource_argument: u32,
        selector: u16,
    },
    /// Instance suffix declares count commands but only available are available.
    #[error("instance suffix declares {count} commands but only {available} are available")]
    MissingCommands { count: i32, available: usize },
    /// Cleanup of failed construction left object published: source.
    #[error("cleanup of failed construction left object {object:?} published: {source}")]
    Cleanup {
        object: ObjectId,
        source: ObjectError,
    },
    /// Constructor selector requires explicit actor construction inputs.
    #[error("constructor {selector} requires explicit actor construction inputs")]
    MissingActorInputs { selector: u16 },
    /// Constructor selector requires explicit derived actor world parameters and process RNG.
    #[error(
        "constructor {selector} requires explicit derived actor world parameters and process RNG"
    )]
    MissingDerivedActorInputs { selector: u16 },
    /// Constructor selector requires the current world-start state.
    #[error("constructor {selector} requires the current world-start state")]
    MissingWorldStart { selector: u16 },
    /// Constructor selector's initializer reads the ground (00450A30) without H12.
    #[error("constructor {selector}'s initializer reads the ground (00450A30) without H12")]
    MissingTerrain { selector: u16 },
    /// The selector-2 vehicle guard requires the 00530158 descriptor table.
    #[error("the selector-2 vehicle guard requires the 00530158 descriptor table")]
    MissingVehicleTable,
    /// The selector-2 vehicle in a network game requires the session's settings.
    #[error("the selector-2 vehicle in a network game requires the session's settings")]
    MissingVehicleNetworkSettings,
    /// The selector-16 camera requires the live First Person/Camera Style settings.
    #[error("the selector-16 camera requires the live First Person/Camera Style settings")]
    MissingCameraSettings,
    /// The selector-43 spawner's network +40 004542E0 needs the 0055F3A0 actor inputs.
    #[error("the selector-43 spawner's network +40 004542E0 needs the 0055F3A0 actor inputs")]
    TimedSpawnerNetworkBoundary,
    /// The selector-16 camera's 0040F7D0 commands are not ported.
    #[error("the selector-16 camera's 0040F7D0 commands are not ported")]
    WorldCameraBoundary,
    /// Constructor selector requires the executable grant dependency table.
    #[error("constructor {selector} requires the executable grant dependency table")]
    MissingGrantTable { selector: u16 },
    /// Scientist command 23 requires an owned H14 allocation.
    #[error("scientist command 23 requires an owned H14 allocation")]
    MissingScientistCommandOwner,
    /// Alien ship command 23 requires an owned H14 allocation.
    #[error("alien ship command 23 requires an owned H14 allocation")]
    MissingAlienShipCommandOwner,
    /// Pership command 23 requires an owned H14 allocation.
    #[error("pership command 23 requires an owned H14 allocation")]
    MissingPershipCommandOwner,
    /// Selector command 24 requires an owned H14 allocation.
    #[error("selector {selector} command 24 requires an owned H14 allocation")]
    MissingGroundUnitCommandOwner { selector: u16 },
    /// Passed up unchanged from `super::WarpgateError`.
    #[error(transparent)]
    Warpgate(#[from] super::WarpgateError),
    /// Passed up unchanged from `super::BarrierError<std::convert::Infallible>`.
    #[error(transparent)]
    Barrier(super::BarrierError<std::convert::Infallible>),
    /// The ball's network start (00403CF0).
    #[error(transparent)]
    Ball(#[from] Box<super::BallError<std::convert::Infallible>>),
    /// Passed up unchanged from `super::SeismicStabiliserError<std::convert::Infallible>`.
    #[error(transparent)]
    SeismicStabiliser(super::SeismicStabiliserError<std::convert::Infallible>),
    /// Passed up unchanged from `ConstructorAssetError`.
    #[error(transparent)]
    Constructor(#[from] ConstructorAssetError),
    /// Passed up unchanged from `InstanceAssetError`.
    #[error(transparent)]
    Instance(#[from] InstanceAssetError),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `ActorCommandError`.
    #[error(transparent)]
    ActorCommand(#[from] ActorCommandError),
    /// Passed up unchanged from `ActorConstructionError`.
    #[error(transparent)]
    ActorConstruction(#[from] ActorConstructionError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    DerivedActor(#[from] DerivedActorError),
    /// Passed up unchanged from `CreationListenerError`.
    #[error(transparent)]
    CreationListener(#[from] CreationListenerError),
    /// Passed up unchanged from `InstanceCommandAllocationError`.
    #[error(transparent)]
    InstanceAllocation(#[from] InstanceCommandAllocationError),
    /// Passed up unchanged from `RuntimeAllocationError`.
    #[error(transparent)]
    RuntimeAllocation(#[from] RuntimeAllocationError),
}

enum ConstructionPlan {
    Base {
        flags: u32,
    },
    /// 005286D8's 00479DB0: base context, then payload flags.
    EngineTrail {
        flags: u32,
    },
    MapAnnotation {
        flags: u32,
    },
    TerrainLight {
        model_word: u16,
        flags: u32,
        light: TerrainLight,
    },
    /// Selector 54: 00464A20 runs +08 = 0047A610, then 004649E0.
    RotatingTerrainLight {
        model_word: u16,
        flags: u32,
        light: TerrainLight,
    },
    RouteNode {
        model_word: u16,
        flags: u32,
    },
    TimedPickup {
        model_word: u16,
        flags: u32,
    },
    /// World pickup (class 14): 0046D840 with the same 0047A050/00479DB0 initializers.
    PlacedPickup {
        model_word: u16,
        flags: u32,
    },
    /// Class 58: 004753E0; 00479DB0 runs +08 = 0047A610, then flags.
    SavePad {
        model_word: u16,
        flags: u32,
    },
    /// The sinking patch: the rotating context, then 0043C3A0 keeps the
    /// payload and 00479D70 applies its flags.
    SinkingGround {
        model_word: u16,
        flags: u32,
        table: super::SinkingGroundTable,
    },
    /// Class 45: 0045BF00, then 0045BFA0's 0047A610 and 0045BFC0.
    SpawnMarker {
        model_word: u16,
        payload: inf_formats::SpawnMarkerConstructorPayload,
    },
    /// Class 46: 00475610, then 004756F0's 0047A610 and 00475710.
    ArenaTerritory {
        model_word: u16,
        payload: inf_formats::ArenaTerritoryConstructorPayload,
    },
    /// Selector 70: 0046E770, then 0046E860's 0047A610 and 0046E830, which
    /// reads no flags.
    Race {
        model_word: u16,
        payload: Box<inf_formats::PointTableConstructorPayload>,
    },
    /// Selectors 71 and 72: 0046F7F0 or 0046F9E0, then 0046F870's or
    /// 0046FB00's 0047A610 and 0046F890 or 0046FB20.
    RaceMarker {
        selector: u16,
        model_word: u16,
        payload: inf_formats::FlagsWordsConstructorPayload,
    },
    /// Selector 92: 00403EC0, then 00403EF0's 0047A610 and 00403F10.
    Goal {
        model_word: u16,
        payload: inf_formats::GoalConstructorPayload,
    },
    /// Class 76: 00431ED0, then 00479DB0 as class 58.
    Flamethrower {
        model_word: u16,
        flags: u32,
    },
    /// 00479DB0 runs +08 = 0047A050, then payload flags.
    HintTrigger {
        model_word: u16,
        flags: u32,
    },
    /// The altitude ceiling, built as class 50 is.
    AltitudeCeiling {
        model_word: u16,
        flags: u32,
    },
    /// The timed spawner, built as class 50 is.
    TimedSpawner {
        model_word: u16,
        flags: u32,
    },
    WakeTrigger {
        model_word: u16,
        flags: u32,
    },
    CourseGate {
        model_word: u16,
        flags: u32,
    },
    FadingVisual {
        model_word: u16,
        flags: u32,
    },
    WaterSplash {
        model_word: u16,
        flags: u32,
    },
    ParticleEmitter {
        flags: u32,
        allocation: Arc<RuntimeAllocation>,
        data_offset: u32,
    },
    /// Class 75: the base object's 00479D40/00479DB0 and payload flags.
    FurnitureMarker {
        flags: u32,
    },
    /// Class 81, the same, then its +1C 00409360.
    /// Class 94, the missile launcher: the same base object.
    BannerLauncher {
        flags: u32,
    },
    SlowPlayerSpawner {
        flags: u32,
    },
    Actor(actor_factory::ActorInitializationPlan),
    /// Class 16: 00479DB0 runs +08 = 0047A610, then only payload flags.
    Camera {
        model_word: u16,
        flags: u32,
    },
}

impl ConstructionPlan {
    fn selector(&self) -> u16 {
        match self {
            Self::Base { .. } => 1,
            Self::EngineTrail { .. } => 67,
            Self::MapAnnotation { .. } => 87,
            Self::TerrainLight { .. } => 19,
            Self::RotatingTerrainLight { .. } => 54,
            Self::RouteNode { .. } => 51,
            Self::TimedPickup { .. } => 89,
            Self::PlacedPickup { .. } => 14,
            Self::SavePad { .. } => 58,
            Self::SinkingGround { .. } => 83,
            Self::SpawnMarker { .. } => 45,
            Self::ArenaTerritory { .. } => 46,
            Self::Race { .. } => 70,
            Self::RaceMarker { selector, .. } => *selector,
            Self::Goal { .. } => 92,
            Self::Flamethrower { .. } => 76,
            Self::FadingVisual { .. } => 22,
            Self::WaterSplash { .. } => 65,
            Self::HintTrigger { .. } => 50,
            Self::AltitudeCeiling { .. } => 48,
            Self::TimedSpawner { .. } => 43,
            Self::WakeTrigger { .. } => 42,
            Self::CourseGate { .. } => 64,
            Self::ParticleEmitter { .. } => 86,
            Self::FurnitureMarker { .. } => 75,
            Self::SlowPlayerSpawner { .. } => 81,
            Self::BannerLauncher { .. } => 94,
            Self::Actor(plan) => plan.selector,
            Self::Camera { .. } => 16,
        }
    }

    fn class(&self) -> ObjectClassKind {
        match self {
            Self::Base { .. } => ObjectClassKind::Base,
            Self::EngineTrail { .. } => unreachable!("rejected before allocation"),
            Self::MapAnnotation { .. } => ObjectClassKind::MapAnnotation,
            Self::TerrainLight { .. } => ObjectClassKind::TerrainLight,
            Self::RotatingTerrainLight { .. } => ObjectClassKind::RotatingTerrainLight,
            Self::RouteNode { .. } => ObjectClassKind::RouteNode,
            Self::TimedPickup { .. } => ObjectClassKind::TimedPickup,
            Self::PlacedPickup { .. } => ObjectClassKind::PlacedPickup,
            Self::SavePad { .. } => ObjectClassKind::SavePad,
            Self::SinkingGround { .. } => ObjectClassKind::SinkingGround,
            Self::SpawnMarker { .. } => ObjectClassKind::SpawnMarker,
            Self::ArenaTerritory { .. } => ObjectClassKind::ArenaTerritory,
            Self::Race { .. } => ObjectClassKind::Race,
            Self::RaceMarker { selector: 71, .. } => ObjectClassKind::WrongWayZone,
            Self::RaceMarker { .. } => ObjectClassKind::RaceGate,
            Self::Goal { .. } => ObjectClassKind::PowerballGoal,
            Self::Flamethrower { .. } => ObjectClassKind::Flamethrower,
            Self::FadingVisual { .. } => ObjectClassKind::FadingVisual,
            Self::WaterSplash { .. } => ObjectClassKind::WaterSplash,
            Self::HintTrigger { .. } => ObjectClassKind::HintTrigger,
            Self::AltitudeCeiling { .. } => ObjectClassKind::AltitudeCeiling,
            Self::TimedSpawner { .. } => ObjectClassKind::TimedSpawner,
            Self::WakeTrigger { .. } => ObjectClassKind::WakeTrigger,
            Self::CourseGate { .. } => ObjectClassKind::CourseGate,
            Self::ParticleEmitter { .. } => ObjectClassKind::ParticleEmitter,
            Self::FurnitureMarker { .. } => ObjectClassKind::FurnitureMarker,
            Self::SlowPlayerSpawner { .. } => ObjectClassKind::SlowPlayerSpawner,
            Self::BannerLauncher { .. } => ObjectClassKind::BannerLauncher,
            Self::Actor(_) | Self::Camera { .. } => {
                unreachable!("actor construction requires explicit inputs")
            }
        }
    }
}

/// Resolve current H13 custody, allocate/publish the exact class, then execute
/// initialization and ordered command completion. Unsupported classes fail
/// before allocation. Failure after publication attempts real class destruction.
/// If that cleanup reaches an unsupported retained-data boundary, `Cleanup`
/// identifies the still-published object and preserves its partial state.
pub fn construct_world_object(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    request: ObjectConstructionRequest<'_>,
) -> Result<ObjectConstructionOutcome, ObjectConstructionError> {
    construct_planned(
        arena,
        runtime,
        request,
        ConstructionTarget::AuthoredClass,
        ConstructionPositionSource::Context,
        ConstructionFailurePolicy::Cleanup,
    )
}

/// The child factories' construction (0047AAF0, an actor's +4C, among
/// them). Besides the authored classes it builds the cannon's shot.
pub(crate) fn construct_world_object_from_source(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    request: ObjectConstructionRequest<'_>,
    position_source: ConstructionPositionSource,
    failure_policy: ConstructionFailurePolicy,
) -> Result<ObjectConstructionOutcome, ObjectConstructionError> {
    construct_planned(
        arena,
        runtime,
        request,
        ConstructionTarget::ActorChild,
        position_source,
        failure_policy,
    )
}

/// 00460310 from 0048D8D3: the behavior registry's resource with a null
/// command list, an unwritten position, placement -1, no rotation and
/// factory mode 0. Only this path admits the registry's resource classes.
pub(crate) fn construct_behavior_resource(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    request: ObjectConstructionRequest<'_>,
    failure_policy: ConstructionFailurePolicy,
) -> Result<ObjectConstructionOutcome, ObjectConstructionError> {
    construct_planned(
        arena,
        runtime,
        request,
        ConstructionTarget::BehaviorResource,
        ConstructionPositionSource::Unwritten,
        failure_policy,
    )
}

fn construct_planned(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    mut request: ObjectConstructionRequest<'_>,
    target: ConstructionTarget,
    position_source: ConstructionPositionSource,
    failure_policy: ConstructionFailurePolicy,
) -> Result<ObjectConstructionOutcome, ObjectConstructionError> {
    if crate::event_log::enabled() {
        // 00460310's entry; 0047AAF0's child factories call it too.
        let position = match position_source {
            ConstructionPositionSource::Context => request.context.position_words,
            ConstructionPositionSource::ActorPosition(parent) => arena
                .object(parent)
                .ok()
                .and_then(|o| o.base.position_words),
            ConstructionPositionSource::Unwritten => None,
        };
        let unwritten = matches!(position_source, ConstructionPositionSource::Unwritten);
        crate::event_log::spawn(
            request.resource_argument,
            position,
            unwritten,
            request.context.placement_index,
        );
    }
    let plan = construction_plan(arena, runtime, request.resource_argument, target)?;
    // 00479C60 publishes all three nodes before virtual +0C initialization.
    let object = if let ConstructionPlan::Actor(plan) = &plan {
        let selector = plan.selector;
        let inputs = request
            .actor
            .as_mut()
            .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
        if selector == 6 {
            //004604F5 allocates138 and calls47A7A0 only. The actual shared
            //class must not enter425E60 or consume its mask/RNG phase.
            arena.allocate_actor(inputs.allocation)?
        } else if selector == 66 {
            arena.allocate_dying_effect(inputs.allocation)?
        } else if selector == 88 {
            arena.allocate_intro_stage(inputs.allocation)?
        } else if selector == 90 {
            arena.allocate_cinematic_helper(inputs.allocation)?
        } else if selector == 93 {
            arena.allocate_attract_demo_actor(inputs.allocation)?
        } else if selector == 53 {
            arena.allocate_pickup_spawner(inputs.allocation)?
        } else if selector == 52 {
            arena.allocate_mining_rig(inputs.allocation)?
        } else if selector == 73 {
            arena.allocate_ecm_unit(inputs.allocation)?
        } else if selector == 17 {
            arena.allocate_prison_unit(inputs.allocation, super::actor::PRISON_RADIUS)?
        } else if selector == 55 {
            arena.allocate_remote_beamer(inputs.allocation, super::actor::BEAMER_RANGE)?
        } else if selector == 56 {
            arena.allocate_receiver(inputs.allocation)?
        } else if selector == 74 {
            arena.allocate_helniazine_zone(inputs.allocation)?
        } else if selector == 61 {
            // 004128C0 draws its keep distance +144 from the process RNG.
            let derived = inputs
                .derived
                .as_mut()
                .ok_or(ObjectConstructionError::MissingDerivedActorInputs { selector })?;
            arena.allocate_pursuit_ship(inputs.allocation, derived.rng)?
        } else if selector == 62 {
            arena.allocate_alien_attack(inputs.allocation)?
        } else if selector == 84 {
            arena.allocate_capture_node(inputs.allocation)?
        } else if selector == 85 {
            arena.allocate_alien_brain(inputs.allocation)?
        } else if selector == 57 {
            arena.allocate_powerball(inputs.allocation)?
        } else if selector == 40 {
            arena.allocate_banner(inputs.allocation)?
        } else if selector == 41 {
            arena.allocate_banner_base(inputs.allocation)?
        } else if selector == 44 {
            arena.allocate_falling_rock(inputs.allocation)?
        } else if selector == 59 {
            arena.allocate_boulders(inputs.allocation)?
        } else if selector == 82 {
            arena.allocate_bursting_boulder(inputs.allocation)?
        } else if selector == 91 {
            arena.allocate_powerball_ball(inputs.allocation)?
        } else if selector == 18 {
            arena.allocate_force_field(inputs.allocation, &mut *inputs.listeners)?
        } else if selector == 78 {
            arena.allocate_ending_director(inputs.allocation, &mut *inputs.listeners)?
        } else if selector == 69 {
            arena.allocate_barrier(inputs.allocation)?
        } else if selector == 49 {
            arena.allocate_seismic_stabiliser(inputs.allocation)?
        } else if selector == 47 {
            arena.allocate_siren(inputs.allocation)?
        } else if super::BEHAVIOR_RESOURCE_SELECTORS.contains(&selector)
            || selector == super::BOMB_SELECTOR
        {
            arena.allocate_behavior_resource(inputs.allocation, selector)?
        } else if selector == 15 {
            arena.allocate_factory(inputs.allocation)?
        } else if selector == 37 {
            arena.allocate_terrain_bridge(inputs.allocation)?
        } else if selector == 39 {
            arena.allocate_course_target(inputs.allocation)?
        } else if selector == 30 {
            if inputs.world_start.is_none() {
                return Err(ObjectConstructionError::MissingWorldStart { selector });
            }
            arena.allocate_warpgate_actor(inputs.allocation)?
        } else {
            // Scientist reads grants during allocation and terrain during
            // postinitialization. Missing host owners fail before publication.
            if selector == 12 {
                if inputs.grant_table.is_none() {
                    return Err(ObjectConstructionError::MissingGrantTable { selector });
                }
                if inputs.terrain.is_none() {
                    return Err(DerivedActorError::MissingScientistTerrain.into());
                }
            }
            let derived = inputs
                .derived
                .as_mut()
                .ok_or(ObjectConstructionError::MissingDerivedActorInputs { selector })?;
            let allocation = DerivedActorConstructionRequest {
                actor: inputs.allocation,
                world_mask_limits: derived.world_mask_limits,
            };
            match selector {
                2 => {
                    let network = if request.network_active {
                        let settings = inputs
                            .vehicle_table
                            .and_then(|vehicle| vehicle.network_settings)
                            .ok_or(ObjectConstructionError::MissingVehicleNetworkSettings)?;
                        Some(settings)
                    } else {
                        None
                    };
                    let object = arena.allocate_acam_vehicle_actor(allocation, derived.rng)?;
                    if let Some(settings) = network {
                        arena.set_acam_vehicle_network_form(object, settings)?;
                    }
                    object
                }
                // Case 9: 0x268 bytes and 004236D0 alone, the family's
                // own class (vtable 00520B84).
                9 => arena.allocate_ground_unit_actor(allocation, derived.rng)?,
                10 => arena.allocate_walker_actor(allocation, derived.rng)?,
                21 => arena.allocate_nemian_actor(allocation, derived.rng)?,
                11 => arena.allocate_turret_actor(allocation, derived.rng)?,
                12 => arena.allocate_scientist_actor(
                    allocation,
                    derived.rng,
                    ScientistGrantContext {
                        table: inputs
                            .grant_table
                            .expect("preflight requires the grant table"),
                        first_player_grants: inputs.first_player_grants,
                    },
                )?,
                34 => arena.allocate_pership_actor(allocation, derived.rng)?,
                35 => arena.allocate_alien_ship_actor(allocation, derived.rng)?,
                36 => arena.allocate_tracked_tank_actor(allocation, derived.rng)?,
                60 => arena.allocate_objectives_actor(allocation, derived.rng)?,
                77 => arena.allocate_eye_actor(allocation, derived.rng)?,
                79 => arena.allocate_linked_eye_actor(allocation, derived.rng)?,
                80 => arena.allocate_spawner_member_actor(allocation, derived.rng)?,
                _ => arena.allocate_derived_actor(allocation, derived.rng)?,
            }
        }
    } else if let ConstructionPlan::Camera { .. } = &plan {
        if request.suffix.is_some() {
            return Err(ObjectConstructionError::WorldCameraBoundary);
        }
        let inputs = request
            .actor
            .as_mut()
            .ok_or(ObjectConstructionError::MissingActorInputs { selector: 16 })?;
        let settings = inputs
            .camera_settings
            .ok_or(ObjectConstructionError::MissingCameraSettings)?;
        arena.allocate_world_camera(inputs.allocation, settings)?
    } else if let ConstructionPlan::EngineTrail { .. } = &plan {
        // 00486600 constructs the ribbon itself; no placement selects it.
        return Err(ObjectConstructionError::FixedClassFactory {
            resource_argument: request.resource_argument,
            selector: 67,
        });
    } else {
        arena.allocate(plan.class())
    };
    let result = initialize_object(arena, runtime, object, plan, &mut request, position_source);
    if matches!(failure_policy, ConstructionFailurePolicy::RetainOnError) {
        if let Err(source) = result {
            arena.stop_object_construction(object)?;
            return Err(ObjectConstructionError::Retained {
                object,
                source: Box::new(source),
            });
        }
    }
    if !matches!(result, Ok(ObjectConstructionOutcome::Constructed(_))) {
        if let Some(inputs) = request.actor.as_mut() {
            inputs.listeners.unregister_owner(object);
        }
        if arena.object(object).is_ok() {
            arena
                .destroy(crate::object_runtime::ObjectDestructionRequest {
                    object: object,
                    sound: crate::object_runtime::SoundTeardownService::RequiredAtReach,
                })
                .map_err(|source| ObjectConstructionError::Cleanup { object, source })?;
        }
    }
    result
}

/// 004600F0 mode 0 for a ribbon 00486600 already constructed: 00460120 with
/// a NULL position and placement -1. The H13 entry, class 67's own,
/// reaches 00479DB0 (context, then payload flags) and its commands the base
/// handler 00479E70. The caller owns a rejected ribbon's deletion.
pub(super) fn admit_constructed_engine_trail(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    object: ObjectId,
    resource_argument: u32,
    network_active: bool,
) -> Result<ObjectConstructionOutcome, ObjectConstructionError> {
    let plan = construction_plan(
        arena,
        runtime,
        resource_argument,
        ConstructionTarget::AuthoredClass,
    )?;
    let ConstructionPlan::EngineTrail { .. } = plan else {
        return Err(ObjectConstructionError::FixedClassResource {
            resource_argument,
            selector: plan.selector(),
        });
    };
    let mut request = ObjectConstructionRequest {
        resource_argument,
        context: BaseContext {
            position_words: None,
            placement_index: u32::MAX,
        },
        suffix: None,
        command_allocation: None,
        network_active,
        actor: None,
    };
    initialize_object(
        arena,
        runtime,
        object,
        plan,
        &mut request,
        ConstructionPositionSource::Context,
    )
}

fn initialize_object(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    object: ObjectId,
    plan: ConstructionPlan,
    request: &mut ObjectConstructionRequest<'_>,
    position_source: ConstructionPositionSource,
) -> Result<ObjectConstructionOutcome, ObjectConstructionError> {
    let selector = plan.selector();
    match plan {
        ConstructionPlan::Actor(plan) => {
            return actor_factory::initialize_actor(
                arena,
                runtime,
                object,
                &plan,
                request,
                position_source,
            );
        }
        ConstructionPlan::Camera { model_word, flags } => {
            if request
                .actor
                .as_ref()
                .is_some_and(|inputs| inputs.spawn_mode_1)
            {
                arena.mark_actor_handle_mode1(object)?;
            }
            if let Some(handle) = request
                .actor
                .as_ref()
                .and_then(|inputs| inputs.network_handle)
            {
                arena.reassign_actor_handle(object, handle)?;
            }
            position_source.apply(arena, object, &mut request.context)?;
            return actor_factory::initialize_camera(
                arena, runtime, object, model_word, flags, request,
            );
        }
        ConstructionPlan::Base { flags }
        | ConstructionPlan::EngineTrail { flags }
        | ConstructionPlan::MapAnnotation { flags }
        | ConstructionPlan::FurnitureMarker { flags }
        | ConstructionPlan::SlowPlayerSpawner { flags }
        | ConstructionPlan::BannerLauncher { flags } => {
            position_source.apply(arena, object, &mut request.context)?;
            arena.initialize_context(object, request.context)?;
            arena.apply_payload_flags(object, flags)?;
        }
        ConstructionPlan::ParticleEmitter {
            flags,
            allocation,
            data_offset,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            arena.initialize_context(object, request.context)?;
            arena.apply_payload_flags(object, flags)?;
            arena.set_particle_emitter_data(object, &allocation, data_offset)?;
        }
        ConstructionPlan::TerrainLight {
            model_word,
            flags,
            light,
        } => {
            // 00448200 runs virtual +08 before 004481C0. Payload flags can
            // overwrite the flag-0x4 clear performed by visual initialization.
            position_source.apply(arena, object, &mut request.context)?;
            arena.initialize_visual_context(
                object,
                request.context,
                Some(u32::from(model_word)),
                runtime,
            )?;
            arena.initialize_terrain_light_payload(object, flags, light)?;
        }
        ConstructionPlan::RotatingTerrainLight {
            model_word,
            flags,
            light,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.initialize_terrain_light_payload(object, flags, light)?;
        }
        ConstructionPlan::TimedPickup { model_word, flags }
        | ConstructionPlan::PlacedPickup { model_word, flags }
        | ConstructionPlan::FadingVisual { model_word, flags }
        | ConstructionPlan::WaterSplash { model_word, flags }
        | ConstructionPlan::HintTrigger { model_word, flags }
        | ConstructionPlan::AltitudeCeiling { model_word, flags }
        | ConstructionPlan::TimedSpawner { model_word, flags }
        | ConstructionPlan::WakeTrigger { model_word, flags } => {
            position_source.apply(arena, object, &mut request.context)?;
            arena.initialize_visual_context(
                object,
                request.context,
                Some(u32::from(model_word)),
                runtime,
            )?;
            arena.apply_payload_flags(object, flags)?;
        }
        ConstructionPlan::SavePad { model_word, flags }
        | ConstructionPlan::CourseGate { model_word, flags }
        | ConstructionPlan::Flamethrower { model_word, flags } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.apply_payload_flags(object, flags)?;
        }
        ConstructionPlan::SpawnMarker {
            model_word,
            ref payload,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.apply_payload_flags(object, payload.flags.value)?;
            arena.initialize_spawn_marker_payload(object, payload)?;
        }
        ConstructionPlan::ArenaTerritory {
            model_word,
            ref payload,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.apply_payload_flags(object, payload.flags.value)?;
            arena.initialize_arena_territory_payload(object, payload)?;
        }
        ConstructionPlan::Race {
            model_word,
            ref payload,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.initialize_race_payload(object, payload)?;
        }
        ConstructionPlan::RaceMarker {
            model_word,
            ref payload,
            ..
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.apply_payload_flags(object, payload.flags.value)?;
            arena.initialize_race_marker_payload(object, payload)?;
        }
        ConstructionPlan::Goal {
            model_word,
            ref payload,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.apply_payload_flags(object, payload.flags.value)?;
            arena.initialize_goal_payload(object, payload)?;
        }
        ConstructionPlan::SinkingGround {
            model_word,
            flags,
            table,
        } => {
            position_source.apply(arena, object, &mut request.context)?;
            let inputs = request
                .actor
                .as_ref()
                .ok_or(ObjectConstructionError::MissingActorInputs { selector })?;
            arena.initialize_rotating_visual_context(
                object,
                super::RotatingVisualContext {
                    base: request.context,
                    model_argument: Some(u32::from(model_word)),
                    rotation_words: inputs.rotation_words,
                },
                runtime,
                inputs.math,
            )?;
            arena.set_sinking_ground_table(object, table)?;
            arena.apply_payload_flags(object, flags)?;
        }
        ConstructionPlan::RouteNode { model_word, flags } => {
            // 00479DB0 invokes final-vtable context 00404C30 first.
            position_source.apply(arena, object, &mut request.context)?;
            arena.initialize_route_context(
                object,
                request.context,
                Some(u32::from(model_word)),
                runtime,
            )?;
            arena.apply_payload_flags(object, flags)?;
        }
    }
    if let Some(rejected) = run_commands(
        arena,
        runtime,
        object,
        if selector == 89 || selector == 14 {
            CommandPolicy::TimedPickup {
                selector,
                network_active: request.network_active,
                allocation: request.command_allocation,
            }
        } else if let Some(allocation) = request.command_allocation {
            CommandPolicy::OwnedConstructor {
                selector,
                allocation,
            }
        } else {
            CommandPolicy::Constructor(selector)
        },
        request.resource_argument,
        request.suffix,
    )? {
        return Ok(ObjectConstructionOutcome::Rejected {
            command_index: rejected.index,
            code: rejected.code,
        });
    }
    // DroppedPickup +1C = 0046E0C0 activates updates; the world pickup's 0046D7D0
    // takes the world pickup serial. The other nonactor profiles have RET
    // leaves. 004602D0 then clears both dirty bytes.
    if selector == 89 {
        arena.set_flag1(object, true)?;
    } else if selector == 14 {
        let host = request
            .actor
            .as_ref()
            .is_some_and(|inputs| inputs.network_world_active);
        arena.activate_placed_pickup(object, request.network_active, host)?;
    } else if selector == 75 {
        // 00435310 takes the world serial and tests its completion bit.
        arena.finish_furniture_marker(object)?;
    } else if selector == 81 {
        arena.finish_slow_player_spawner(object)?;
    }
    arena.clear_dirty(object)?;
    if request.network_active {
        // 00525730's +40 is its own 004542E0: clear the dirty word, then a
        // placed spawner on a machine without 0055F3A0 queues its disposal.
        if selector == 43 {
            let gate = request
                .actor
                .as_ref()
                .map(|inputs| inputs.network_world_active)
                .ok_or(ObjectConstructionError::TimedSpawnerNetworkBoundary)?;
            arena.clear_dirty(object)?;
            if arena.object(object)?.base.placement_word != u16::MAX && !gate {
                arena.owned_mut(object)?.state.base.dirty_word = 0x8000;
                arena.dispose(object)?;
            }
        } else {
            arena.clear_dirty(object)?; // Exact +40 = 0047E320.
        }
    }
    // These actor queries return null, so no creation listener is visited.
    arena.mark_initialized(object)?;
    Ok(ObjectConstructionOutcome::Constructed(object))
}

impl From<super::HintTriggerError> for ObjectConstructionError {
    fn from(error: super::HintTriggerError) -> Self {
        Self::HintTrigger(Box::new(error))
    }
}

impl From<super::AltitudeCeilingError<std::convert::Infallible>> for ObjectConstructionError {
    fn from(error: super::AltitudeCeilingError<std::convert::Infallible>) -> Self {
        Self::AltitudeCeiling(Box::new(error))
    }
}

/// The first false command in 00479E10, before enclosing failure cleanup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectCommandRejection {
    pub index: u32,
    pub code: i32,
}

#[derive(Clone, Copy)]
pub(super) enum CommandPolicy<'a> {
    TimedPickup {
        /// 14 or 89; both bind 0046D780.
        selector: u16,
        network_active: bool,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    Constructor(u16),
    OwnedConstructor {
        selector: u16,
        allocation: &'a Arc<InstanceCommandAllocation>,
    },
    SharedActor {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The pickup spawner's 00454A30 over the shared 0047ADA0; +38 is the
    /// shared 00401370.
    PickupSpawner {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The mining rig's 00454880 over the shared 0047ADA0; +38 is the
    /// shared 00401370.
    MiningRig {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The Bomb's 00458C40 over the shared 0047ADA0; +38 is the shared
    /// 00401370.
    Bomb {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The zone's 0042D6F0 over the shared 0047ADA0; +38 is the shared
    /// 00401370.
    HelniazineZone {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The capture node's 0043C2A0 over the shared 0047ADA0; +38 is the
    /// shared 00401370.
    CaptureNode {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The Boulders' 00405D10 over the shared 0047ADA0; +38 is the shared
    /// 00401370.
    Boulders {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The Force Field's 00478860 over the shared 0047ADA0; +38 is the
    /// shared 00401370.
    ForceField {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The barrier's 00411100 over the shared 0047ADA0; +38 is the shared
    /// 00401370.
    Barrier {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    IntroStage {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    /// The ending director's 00406800 over the shared 0047ADA0: command
    /// 16 keeps its operand's address, as class 88's does.
    EndingDirector {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
    },
    DerivedActor {
        selector: u16,
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
        terrain: Option<&'a crate::terrain_runtime::TerrainRuntime>,
        /// Selector 2's guard copies these executable descriptors.
        vehicle_table: Option<VehicleFactoryInputs<'a>>,
    },
    Warpgate {
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
        terrain: Option<&'a crate::terrain_runtime::TerrainRuntime>,
    },
    /// Selectors 15 (0042F100), 37 (0040A1D0) and 39 (0043B7D0) over
    /// 0040D9C0. Like class 30, +38 is the shared 00401370 with no
    /// derived guard. Class 15's grant commands read the grant table.
    Structure {
        selector: u16,
        first_player_grants: Option<&'a [u32; GRANT_MASK_WORDS]>,
        grant_table: Option<&'a inf_formats::GrantTable>,
        allocation: Option<&'a Arc<InstanceCommandAllocation>>,
        terrain: Option<&'a crate::terrain_runtime::TerrainRuntime>,
    },
}

/// 00479E10 stores the low WORD before the class-specific guard, then
/// reads each reached command. Missing later entries cannot preempt rejection.
pub(super) fn run_commands(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    object: ObjectId,
    policy: CommandPolicy<'_>,
    resource_argument: u32,
    suffix: Option<ObjectInstanceCommands<'_>>,
) -> Result<Option<ObjectCommandRejection>, ObjectConstructionError> {
    arena.owned_mut(object)?.state.base.resource_word = resource_argument as u16;
    // Every family-428650 table (selectors 9, 10, 12, 21, 34, 35 and 36)
    // binds +38 to 004270E0, which copies the home position +222.
    if matches!(
        policy,
        CommandPolicy::DerivedActor {
            selector: 9 | 10 | 12 | 21 | 34 | 35 | 36,
            ..
        }
    ) {
        arena.admit_ai_unit_actor(object)?;
    } else if let CommandPolicy::DerivedActor {
        selector: 2,
        vehicle_table,
        ..
    } = policy
    {
        // Selector 2's +38 is 0041A620, not the shared 00426C80.
        let vehicle = vehicle_table.ok_or(ObjectConstructionError::MissingVehicleTable)?;
        let mode = vehicle.network_settings.map(|settings| settings[0x10 / 4]);
        arena.admit_acam_vehicle_actor(object, vehicle.table, mode)?;
    } else if let CommandPolicy::DerivedActor { .. } = policy {
        arena.admit_derived_actor(object)?;
    }
    let Some(suffix) = suffix else {
        return Ok(None);
    };
    let allocation = match policy {
        CommandPolicy::OwnedConstructor { allocation, .. } => Some(allocation),
        CommandPolicy::SharedActor { allocation, .. }
        | CommandPolicy::PickupSpawner { allocation, .. }
        | CommandPolicy::MiningRig { allocation, .. }
        | CommandPolicy::Bomb { allocation, .. }
        | CommandPolicy::HelniazineZone { allocation, .. }
        | CommandPolicy::CaptureNode { allocation, .. }
        | CommandPolicy::Boulders { allocation, .. }
        | CommandPolicy::ForceField { allocation, .. }
        | CommandPolicy::Barrier { allocation, .. }
        | CommandPolicy::IntroStage { allocation, .. }
        | CommandPolicy::EndingDirector { allocation, .. }
        | CommandPolicy::Warpgate { allocation, .. }
        | CommandPolicy::Structure { allocation, .. }
        | CommandPolicy::TimedPickup { allocation, .. }
        | CommandPolicy::DerivedActor { allocation, .. } => allocation,
        _ => None,
    };
    if let Some(allocation) = allocation {
        allocation.validate_commands(suffix)?;
    }
    let mut next_index = 0_u32;
    loop {
        // Native rereads the signed count after every accepted command. The
        // unowned path retains its explicit caller-supplied immutable suffix.
        let count = if let Some(allocation) = allocation {
            allocation
                .runtime_allocation()
                .dword(suffix.placement.suffix_offset)? as i32
        } else {
            suffix.placement.count.value
        };
        if next_index >= count.max(0) as u32 {
            break;
        }
        let index = next_index;
        next_index += 1;
        let command_offset = if let Some(allocation) = allocation {
            let field = suffix
                .placement
                .suffix_offset
                .checked_add(4)
                .and_then(|offset| offset.checked_add(index.checked_mul(4)?))
                .ok_or(InstanceAssetError::IntegerOverflow(
                    "instance command pointer",
                ))?;
            if !allocation
                .relocations()
                .iter()
                .any(|entry| entry.field_offset == field)
            {
                return Err(InstanceAssetError::MissingCommandRelocation(field).into());
            }
            allocation.runtime_allocation().dword(field)?
        } else {
            suffix
                .placement
                .commands
                .get(index as usize)
                .ok_or(ObjectConstructionError::MissingCommands {
                    count,
                    available: suffix.placement.commands.len(),
                })?
                .allocation_offset
        };
        // Decode afresh after every prior handler. A retained-data write may
        // overlap a later command, including its code or signed operand.
        let current_source = if let Some(allocation) = allocation {
            allocation.validate_commands(suffix)?;
            allocation
                .runtime_allocation()
                .validate_scalar_read(command_offset, 4)?;
            Some(allocation.runtime_allocation().source_snapshot())
        } else {
            None
        };
        let view = decode_instance_command(InstanceCommandRequest {
            read_scope: inf_formats::InstanceCommandReadScope::Dispatch,
            source: current_source.as_deref().unwrap_or(suffix.source),
            main_payload: suffix.main_payload,
            relocations: suffix.relocations,
            command_offset,
            target: match policy {
                CommandPolicy::Constructor(selector)
                | CommandPolicy::OwnedConstructor { selector, .. } => {
                    InstanceCommandTarget::Constructor(selector)
                }
                CommandPolicy::SharedActor { .. } => InstanceCommandTarget::SharedActor,
                CommandPolicy::PickupSpawner { .. } => InstanceCommandTarget::Constructor(53),
                CommandPolicy::MiningRig { .. } => InstanceCommandTarget::Constructor(52),
                CommandPolicy::Bomb { .. } => InstanceCommandTarget::Constructor(29),
                CommandPolicy::HelniazineZone { .. } => InstanceCommandTarget::Constructor(74),
                CommandPolicy::CaptureNode { .. } => InstanceCommandTarget::Constructor(84),
                CommandPolicy::Boulders { .. } => InstanceCommandTarget::Constructor(59),
                CommandPolicy::ForceField { .. } => InstanceCommandTarget::Constructor(18),
                CommandPolicy::Barrier { .. } => InstanceCommandTarget::Constructor(69),
                CommandPolicy::TimedPickup { selector, .. } => {
                    InstanceCommandTarget::Constructor(selector)
                }
                CommandPolicy::IntroStage { .. } => InstanceCommandTarget::Constructor(88),
                CommandPolicy::EndingDirector { .. } => InstanceCommandTarget::Constructor(78),
                CommandPolicy::Warpgate { .. } => InstanceCommandTarget::Constructor(30),
                CommandPolicy::Structure { selector, .. } => {
                    InstanceCommandTarget::Constructor(selector)
                }
                CommandPolicy::DerivedActor { selector, .. } => {
                    InstanceCommandTarget::Constructor(selector)
                }
            },
        })?;
        if let Some(allocation) = allocation {
            command_reads::validate(
                arena,
                object,
                policy,
                allocation.runtime_allocation(),
                suffix.main_payload,
                &view,
            )?;
        }
        if let CommandPolicy::IntroStage {
            first_player_grants,
            allocation,
        } = policy
        {
            if view.code.value == 16 {
                if let Some(allocation) = allocation {
                    allocation.validate_commands(suffix)?;
                }
            }
            if !arena.apply_intro_stage_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
                allocation,
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index: index as u32,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::EndingDirector {
            first_player_grants,
            allocation,
        } = policy
        {
            if view.code.value == 16 {
                if let Some(allocation) = allocation {
                    allocation.validate_commands(suffix)?;
                }
            }
            if !arena.apply_ending_director_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
                allocation,
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index: index as u32,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::DerivedActor {
            first_player_grants,
            selector,
            allocation,
            terrain,
            ..
        } = policy
        {
            let context = ActorCommandContext {
                runtime,
                first_player_grants,
                terrain,
            };
            let accepted = if view.target == InstanceCommandTarget::Constructor(11) {
                arena.apply_turret_command(object, &view, context)?
            } else if selector == 60 && view.code.value == 19 {
                let allocation = allocation.ok_or(ActorCommandError::Objectives(
                    ObjectivesError::MissingCommandOwner,
                ))?;
                let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } =
                    view.payload
                else {
                    return Err(ActorCommandError::Payload(view.code.value).into());
                };
                arena
                    .set_objectives_spawn_list(object, allocation, allocation_offset)
                    .map_err(ActorCommandError::from)?;
                true
            } else if matches!(selector, 9 | 10 | 21 | 36) && view.code.value == 24 {
                let allocation = allocation
                    .ok_or(ObjectConstructionError::MissingGroundUnitCommandOwner { selector })?;
                let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } =
                    view.payload
                else {
                    return Err(ActorCommandError::Payload(view.code.value).into());
                };
                arena.set_ground_unit_retained(
                    object,
                    allocation.runtime_allocation(),
                    allocation_offset,
                )?;
                true
            } else if selector == 12 && view.code.value == 23 {
                let allocation =
                    allocation.ok_or(ObjectConstructionError::MissingScientistCommandOwner)?;
                let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } =
                    view.payload
                else {
                    return Err(ActorCommandError::Payload(view.code.value).into());
                };
                arena.set_scientist_retained(
                    object,
                    allocation.runtime_allocation(),
                    allocation_offset,
                )?;
                true
            } else if selector == 34 && view.code.value == 23 {
                let allocation =
                    allocation.ok_or(ObjectConstructionError::MissingPershipCommandOwner)?;
                let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } =
                    view.payload
                else {
                    return Err(ActorCommandError::Payload(view.code.value).into());
                };
                arena.set_pership_retained(
                    object,
                    allocation.runtime_allocation(),
                    allocation_offset,
                )?;
                true
            } else if selector == 35 && view.code.value == 23 {
                let allocation =
                    allocation.ok_or(ObjectConstructionError::MissingAlienShipCommandOwner)?;
                let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } =
                    view.payload
                else {
                    return Err(ActorCommandError::Payload(view.code.value).into());
                };
                arena.set_alien_ship_retained(
                    object,
                    allocation.runtime_allocation(),
                    allocation_offset,
                )?;
                true
            } else if matches!(selector, 10 | 21) {
                arena.apply_walker_command(object, &view, context)?
            } else if selector == 12 {
                arena.apply_scientist_command(object, &view, context)?
            } else if matches!(selector, 9 | 36) {
                arena.apply_ground_unit_command(object, &view, context)?
            } else if selector == 34 {
                arena.apply_pership_command(object, &view, context)?
            } else if selector == 35 {
                arena.apply_alien_ship_command(object, &view, context)?
            } else if selector == 79 {
                arena.apply_linked_eye_command(object, &view, context)?
            } else {
                arena.apply_derived_actor_command(object, &view, context)?
            };
            if !accepted {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::Warpgate {
            first_player_grants,
            terrain,
            ..
        } = policy
        {
            if !arena.apply_warpgate_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::Structure {
            selector,
            first_player_grants,
            grant_table,
            allocation,
            terrain,
        } = policy
        {
            let context = ActorCommandContext {
                runtime,
                first_player_grants,
                terrain,
            };
            let accepted = if selector == 15 {
                arena.apply_factory_command(object, &view, context, grant_table)?
            } else if selector == 37 {
                arena.apply_terrain_bridge_command(object, &view, context)?
            } else if selector == 49 {
                arena.apply_seismic_stabiliser_command(object, &view, context)?
            } else if selector == 47 {
                arena.apply_siren_command(object, &view, context)?
            } else {
                arena.apply_course_target_command(object, &view, context, allocation)?
            };
            if !accepted {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::PickupSpawner {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_pickup_spawner_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::CaptureNode {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_capture_node_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::HelniazineZone {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_helniazine_zone_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::Bomb {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_bomb_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::MiningRig {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_mining_rig_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::Boulders {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_boulders_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::ForceField {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_force_field_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::Barrier {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_barrier_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if let CommandPolicy::SharedActor {
            first_player_grants,
            ..
        } = policy
        {
            if !arena.apply_actor_command(
                object,
                &view,
                ActorCommandContext {
                    runtime,
                    first_player_grants,
                    terrain: None,
                },
            )? {
                return Ok(Some(ObjectCommandRejection {
                    index: index as u32,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(87) {
            if !arena.apply_map_annotation_command(object, &view)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        // 00445900 code 2 keeps the operand address at +40.
        if view.target == InstanceCommandTarget::Constructor(94) && view.code.value == 2 {
            let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } = view.payload
            else {
                unreachable!("selector 94 code 2 decodes as a retained pointer")
            };
            let allocation = allocation.ok_or(InstanceCommandAllocationError::MissingOwner)?;
            arena.set_banner_launcher_zones(
                object,
                crate::object_runtime::RetainedInstanceCommand::new(
                    Arc::clone(allocation),
                    allocation_offset,
                ),
            )?;
            continue;
        }
        // 004407E0 code 3 keeps the operand address at +74.
        if view.target == InstanceCommandTarget::Constructor(64) && view.code.value == 3 {
            let InstanceCommandPayload::RetainedPayloadPointer { allocation_offset } = view.payload
            else {
                unreachable!("selector 64 code 3 decodes as a retained pointer")
            };
            let allocation = allocation.ok_or(InstanceCommandAllocationError::MissingOwner)?;
            arena.set_course_gate_link(object, allocation, allocation_offset)?;
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(42) && matches!(view.code.value, 3..=6)
        {
            if !arena.apply_wake_trigger_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(81) && view.code.value > 1 {
            if !arena.apply_slow_player_spawner_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(43) && matches!(view.code.value, 3..=7)
        {
            if !arena.apply_timed_spawner_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(45) && matches!(view.code.value, 3..=5)
        {
            if !arena.apply_spawn_marker_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(46) && matches!(view.code.value, 3..=4)
        {
            if !arena.apply_arena_territory_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if matches!(
            (view.target, view.code.value),
            (InstanceCommandTarget::Constructor(71), 3..=4)
                | (InstanceCommandTarget::Constructor(72), 3..=6)
                | (InstanceCommandTarget::Constructor(92), 3)
        ) {
            if !arena.apply_race_command(object, view.code.value, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(48) && matches!(view.code.value, 3..=6)
        {
            if !arena.apply_altitude_ceiling_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        if view.target == InstanceCommandTarget::Constructor(50) && matches!(view.code.value, 3..=6)
        {
            if !arena.apply_hint_trigger_command(object, &view.payload)? {
                return Ok(Some(ObjectCommandRejection {
                    index,
                    code: view.code.value,
                }));
            }
            continue;
        }
        match view.payload {
            InstanceCommandPayload::NoPayloadRead => {}
            InstanceCommandPayload::PickupKind(value) => {
                let CommandPolicy::TimedPickup { network_active, .. } = policy else {
                    unreachable!("pickup command on non-pickup constructor");
                };
                if !arena.select_pickup_kind(object, value.value, network_active, runtime)? {
                    return Ok(Some(ObjectCommandRejection {
                        index,
                        code: view.code.value,
                    }));
                }
            }
            InstanceCommandPayload::PickupValue(value) => {
                arena.timed_pickup_mut(object)?.value_46 = value.value;
            }
            InstanceCommandPayload::ParticleEmitterData {
                allocation_offset, ..
            } => {
                let allocation = allocation
                    .ok_or(InstanceCommandAllocationError::MissingParticleEmitterOwner)?;
                arena.set_particle_emitter_data(
                    object,
                    allocation.runtime_allocation(),
                    allocation_offset,
                )?;
            }
            InstanceCommandPayload::ModelSlot(model) => {
                arena.set_visual_model(object, model.raw.value, runtime)?;
            }
            InstanceCommandPayload::TerrainLightChannel { channel, value } => {
                terrain_light_mut(arena, object)?.channels[usize::from(channel)] = value.value;
            }
            InstanceCommandPayload::TerrainLightDrawGate(value) => {
                terrain_light_mut(arena, object)?.draw_gate = value.value;
            }
            InstanceCommandPayload::TerrainLightRadius(value) => {
                terrain_light_mut(arena, object)?.radius = value.value;
            }
            InstanceCommandPayload::RouteNodePlacementReference(value) => {
                arena.route_mut(object)?.predecessor_word = value.value.wrapping_sub(1);
            }
            InstanceCommandPayload::RouteNodeMode(value) if value.value <= 1 => {
                if value.value == 0 {
                    arena.route_mut(object)?.flags |= 1;
                }
            }
            InstanceCommandPayload::RouteNodeFlagOr { mask } => {
                arena.route_mut(object)?.flags |= mask;
            }
            _ => {
                return Ok(Some(ObjectCommandRejection {
                    index: index as u32,
                    code: view.code.value,
                }));
            }
        }
    }
    Ok(None)
}

fn terrain_light_mut(
    arena: &mut ObjectArena,
    object: ObjectId,
) -> Result<&mut TerrainLight, ObjectError> {
    match &mut arena.owned_mut(object)?.state.class {
        ObjectClass::TerrainLight { light, .. }
        | ObjectClass::RotatingTerrainLight { light, .. } => light
            .as_mut()
            .ok_or(ObjectError::UninitializedTerrainLight(object)),
        _ => Err(ObjectError::NotTerrainLight(object)),
    }
}

/// Generic 004603B0 selects the authored class. Direct 004400D0 has already
/// published constructor93 before 00460120 reads the same resource shape.
/// Decoded nonactor payload layouts remain outside that direct typed domain.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConstructionTarget {
    AuthoredClass,
    PublishedAttractDemoActor,
    /// 0048D820's 00460310: the only path for the registry's resource classes.
    BehaviorResource,
    /// A child factory: the authored classes, and selector 32, the cannon's
    /// shot, whose update, draw and +98 are ported (cannon_shot).
    ActorChild,
}

/// Shared retained H13 custody for dynamic factory dependency selection.
/// This does not allocate an object or read its context position pointer.
/// It answers for the classes the child factories build.
pub(crate) fn resident_constructor_selector(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    resource_argument: u32,
) -> Result<u16, ObjectConstructionError> {
    Ok(construction_plan(
        arena,
        runtime,
        resource_argument,
        ConstructionTarget::ActorChild,
    )?
    .selector())
}

pub(super) fn attract_demo_actor_initialization_plan(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
) -> Result<actor_factory::ActorInitializationPlan, ObjectConstructionError> {
    const RESOURCE_ARGUMENT: u32 = 0x34;
    match construction_plan(
        arena,
        runtime,
        RESOURCE_ARGUMENT,
        ConstructionTarget::PublishedAttractDemoActor,
    )? {
        ConstructionPlan::Actor(plan) => Ok(plan),
        _ => Err(ObjectConstructionError::Registration {
            resource_argument: RESOURCE_ARGUMENT,
        }),
    }
}

fn construction_plan(
    arena: &mut ObjectArena,
    runtime: &ResidentRuntime,
    resource_argument: u32,
    target: ConstructionTarget,
) -> Result<ConstructionPlan, ObjectConstructionError> {
    let signed_slot = resource_argument as u16 as i16;
    let slot = u16::try_from(signed_slot).map_err(|_| {
        ObjectConstructionError::NegativeResourceArgument {
            resource_argument,
            signed_slot,
        }
    })?;
    let capacity = runtime.resource_capacity(13).unwrap_or(0);
    // Native compares inclusively against the raw allocated count and can
    // admit a one-past slot. The portable table rejects that invalid address.
    if usize::from(slot) >= capacity {
        return Err(ObjectConstructionError::ResourceOutOfRange {
            resource_argument,
            capacity,
        });
    }
    let resource = runtime
        .resource(13, slot)
        .ok_or(ObjectConstructionError::NotResident { resource_argument })?;
    let registration = || ObjectConstructionError::Registration { resource_argument };
    let region = resource
        .overlay
        .layout()
        .regions
        .get(resource.registration.region_index)
        .filter(|region| region.handler.get() == 13)
        .ok_or_else(registration)?;
    let original_bank = parse_constructor_asset_bank(resource.overlay.bytes(), region)?;
    let allocation = arena.constructor_allocations.retain(
        resource.overlay,
        resource.registration.region_index,
        &original_bank,
    )?;
    let current_source = allocation.source_snapshot();
    let bank = parse_constructor_asset_bank(&current_source, region)?;
    let local = usize::from(resource.registration.local_index);
    let (prefix, asset) = bank
        .prefixes
        .entries
        .get(local)
        .zip(bank.assets.get(local))
        .filter(|(prefix, asset)| prefix.local_index == asset.local_index)
        .ok_or_else(registration)?;
    // No admitted initializer changes residency. Actor payload sharing is keyed
    // by actual source allocation identity, never by a reusable resource slot.
    let selector = match target {
        ConstructionTarget::AuthoredClass
        | ConstructionTarget::BehaviorResource
        | ConstructionTarget::ActorChild => prefix.constructor_selector,
        // 004400D0 calls 00440010 directly; header +0 never selects its class.
        ConstructionTarget::PublishedAttractDemoActor => 93,
    };
    let behavior_resource = target == ConstructionTarget::BehaviorResource;
    let actor_child = target == ConstructionTarget::ActorChild;
    match (selector, &asset.payload) {
        (1, ConstructorPayloadView::Flags(flags)) => {
            Ok(ConstructionPlan::Base { flags: flags.value })
        }
        (67, ConstructorPayloadView::Flags(flags)) => {
            Ok(ConstructionPlan::EngineTrail { flags: flags.value })
        }
        (87, ConstructorPayloadView::Flags(flags)) => {
            Ok(ConstructionPlan::MapAnnotation { flags: flags.value })
        }
        (75, ConstructorPayloadView::Flags(flags)) => {
            Ok(ConstructionPlan::FurnitureMarker { flags: flags.value })
        }
        (94, ConstructorPayloadView::Flags(flags)) => {
            Ok(ConstructionPlan::BannerLauncher { flags: flags.value })
        }
        (81, ConstructorPayloadView::Flags(flags)) => {
            Ok(ConstructionPlan::SlowPlayerSpawner { flags: flags.value })
        }
        (19, ConstructorPayloadView::TerrainLight(payload)) => Ok(ConstructionPlan::TerrainLight {
            model_word: prefix.argument_word,
            flags: payload.flags.value,
            light: TerrainLight {
                channels: payload.channels.value,
                draw_gate: payload.draw_gate.value,
                radius: payload.radius.value,
            },
        }),
        (54, ConstructorPayloadView::TerrainLight(payload)) => {
            Ok(ConstructionPlan::RotatingTerrainLight {
                model_word: prefix.argument_word,
                flags: payload.flags.value,
                light: TerrainLight {
                    channels: payload.channels.value,
                    draw_gate: payload.draw_gate.value,
                    radius: payload.radius.value,
                },
            })
        }
        (16, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::Camera {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (51, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::RouteNode {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (89, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::TimedPickup {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (14, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::PlacedPickup {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (45, ConstructorPayloadView::SpawnMarker(payload)) => Ok(ConstructionPlan::SpawnMarker {
            model_word: prefix.argument_word,
            payload: payload.clone(),
        }),
        (46, ConstructorPayloadView::ArenaTerritory(payload)) => {
            Ok(ConstructionPlan::ArenaTerritory {
                model_word: prefix.argument_word,
                payload: payload.clone(),
            })
        }
        (70, ConstructorPayloadView::PointTable16(payload)) => Ok(ConstructionPlan::Race {
            model_word: prefix.argument_word,
            payload: payload.clone(),
        }),
        (selector @ (71 | 72), ConstructorPayloadView::FlagsWords(payload)) => {
            Ok(ConstructionPlan::RaceMarker {
                selector,
                model_word: prefix.argument_word,
                payload: payload.clone(),
            })
        }
        (92, ConstructorPayloadView::Goal(payload)) => Ok(ConstructionPlan::Goal {
            model_word: prefix.argument_word,
            payload: payload.clone(),
        }),
        (83, ConstructorPayloadView::SinkingGround(payload)) => {
            Ok(ConstructionPlan::SinkingGround {
                model_word: prefix.argument_word,
                flags: payload.flags.value,
                table: super::SinkingGroundTable {
                    extent: payload.extent.map(|field| field.value),
                    depth: payload.depth.value,
                    travel: payload.travel.value,
                    risen: payload.risen.value,
                    sunk: payload.sunk.value,
                },
            })
        }
        (58, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::SavePad {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (64, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::CourseGate {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (42, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::WakeTrigger {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (50, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::HintTrigger {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (48, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::AltitudeCeiling {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (43, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::TimedSpawner {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (22, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::FadingVisual {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (65, ConstructorPayloadView::Flags(flags)) => Ok(ConstructionPlan::WaterSplash {
            model_word: prefix.argument_word,
            flags: flags.value,
        }),
        (76, ConstructorPayloadView::Flags(flags)) if behavior_resource => {
            Ok(ConstructionPlan::Flamethrower {
                model_word: prefix.argument_word,
                flags: flags.value,
            })
        }
        (
            selector @ (25 | 26 | 27 | 28 | 29 | 31 | 32 | 38 | 68),
            ConstructorPayloadView::SharedActor(payload),
        ) if (behavior_resource && selector != 29)
            || (actor_child && matches!(selector, 25 | 26 | 27 | 28 | 29 | 31 | 32 | 38 | 68))
            // 004603B0's case 0x26 (00460CA9) builds a placed mine as it
            // builds the resource factory's: Kankutan places seven. Its case
            // 0x1D (00460AA5) builds the Bomb, which Altair Prime and
            // Helniazine place and the factories sell.
            || (matches!(selector, 29 | 38) && target == ConstructionTarget::AuthoredClass) =>
        {
            Ok(ConstructionPlan::Actor(
                actor_factory::ActorInitializationPlan {
                    selector,
                    model_word: prefix.argument_word,
                    payload: arena.actor_payloads.retain(
                        resource.overlay,
                        resource.registration.region_index,
                        payload,
                    ),
                    allocation,
                    payload_offset: prefix.payload_offset,
                },
            ))
        }
        (86, ConstructorPayloadView::ParticleEmitter(payload)) => {
            Ok(ConstructionPlan::ParticleEmitter {
                flags: payload.flags.value,
                allocation,
                data_offset: payload.retained_offset,
            })
        }
        (
            selector @ (2 | 6 | 7 | 9 | 10 | 11 | 12 | 15 | 17 | 18 | 21 | 30 | 33 | 34 | 35 | 36
            | 37 | 39 | 40 | 41 | 44 | 47 | 49 | 52 | 53 | 55 | 56 | 57 | 59 | 60 | 61
            | 62 | 66 | 69 | 73 | 74 | 77 | 78 | 79 | 80 | 82 | 84 | 85 | 88 | 90 | 91
            | 93),
            ConstructorPayloadView::SharedActor(payload),
        ) => Ok(ConstructionPlan::Actor(
            actor_factory::ActorInitializationPlan {
                selector,
                model_word: prefix.argument_word,
                payload: arena.actor_payloads.retain(
                    resource.overlay,
                    resource.registration.region_index,
                    payload,
                ),
                allocation,
                payload_offset: prefix.payload_offset,
            },
        )),
        (
            1 | 2 | 6 | 7 | 9 | 10 | 11 | 12 | 14 | 15 | 16 | 17 | 18 | 19 | 21 | 22 | 30 | 33 | 34
            | 35 | 36 | 37 | 39 | 44 | 47 | 49 | 51 | 52 | 53 | 54 | 55 | 56 | 57 | 58 | 59 | 60
            | 61 | 62 | 66 | 69 | 73 | 74 | 75 | 77 | 78 | 79 | 80 | 81 | 82 | 84 | 85 | 86 | 87
            | 88 | 89 | 90 | 91 | 92 | 93,
            _,
        ) => Err(registration()),
        (selector, _) => Err(ObjectConstructionError::UnsupportedSelector {
            resource_argument,
            selector,
        }),
    }
}

#[cfg(test)]
#[path = "construction_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "light_native_tests.rs"]
mod light_native_tests;

#[cfg(test)]
#[path = "route_construction_tests.rs"]
mod route_construction_tests;

#[cfg(test)]
#[path = "actor_factory_tests.rs"]
mod actor_factory_tests;

#[cfg(test)]
#[path = "plain_actor_factory_tests.rs"]
mod plain_actor_factory_tests;

#[cfg(test)]
#[path = "objectives_factory_tests.rs"]
mod objectives_factory_tests;

#[cfg(test)]
#[path = "warpgate_alien_ship_factory_tests.rs"]
mod warpgate_alien_ship_factory_tests;

#[cfg(test)]
#[path = "pership_factory_tests.rs"]
mod pership_factory_tests;

#[cfg(test)]
#[path = "tracked_tank_factory_tests.rs"]
mod tracked_tank_factory_tests;

#[cfg(test)]
#[path = "walker_factory_tests.rs"]
mod walker_factory_tests;

#[cfg(test)]
#[path = "map_annotation/factory_tests.rs"]
mod map_annotation_factory_tests;
