//! Shared actor allocation and lifetime, 0047A7A0/0047AA60.
//!
//! The position consumed by construction precedes placement initialization
//! and must be supplied as explicit allocation state. Concrete extensions
//! preserve their own constructor writes and later callback boundaries.

use thiserror::Error;

mod allocation;
mod angular_response;
mod attachment;
pub use attachment::{ActorAttachmentError, ActorAttachmentHost};
mod behavior;
pub use behavior::{
    ActorWeaponFireContext, ActorWeaponFireError, ActorWeaponFireMode, ActorWeaponFireRequest,
};
pub use behavior::{
    DetonatorPulseHost, WeaponEmissionError, WeaponEmissionLimit, WeaponEmissionRequest,
    WeaponFiringContext, WeaponFiringDrainError, WeaponFiringDrainSummary, WeaponFiringEmitter,
    WeaponFiringRuntime,
};
mod capture;
mod child;
pub use child::{
    ActorChildError, ActorChildFactoryCall, ActorChildHost, ActorChildRequest, ActorChildResource,
};
mod collision_geometry;
mod commands;
pub(crate) mod common_update;
mod damage;
mod damage_family;
mod damage_reaction;
mod derived;
mod structure;
pub use derived::{
    FamilyDyingAudio, FamilyDyingEffect, FamilyDyingError, FamilyDyingHost, FamilyDyingRequest,
    FamilyDyingSpawnRequest,
};
pub use derived::{FamilyIntentError, FamilyPlayerWeaponError};
pub use derived::{FamilyPairReactionError, FamilyPairReactionRequest, FamilyRescueAccept};
pub use derived::{
    ObjectivesSpawnResult, ObjectivesSpawnRow, ObjectivesUpdateError, ObjectivesUpdateHost,
};
pub use derived::{ScientistDyingError, ScientistDyingHost, ScientistDyingRequest};
pub use structure::{FamilyDeathError, FamilyDeathHost, FamilyLinkChange};
mod behavior_resource;
pub(crate) use behavior_resource::BEHAVIOR_RESOURCE_SELECTORS;
pub use behavior_resource::{
    laser_draw, BehaviorResourceClass, BehaviorResourceState, CannonShotError, CannonShotHost,
    GrenadeError, GrenadeHost, GrenadeLight, ImplantTakeHost, LaserBeam, LaserDrawError,
    MissileError, MissileHost, MissileLifecycleHost, MissileLight, MissileSteerHost, OrdnanceState,
    OrdnanceTail, ShotState, CANNON_SHOT_LIFE_MICROS, LASER_MODE, LASER_NEGATIVE_TEXTURE_SLOT,
    LASER_TEXTURE_SLOT, LASER_WIDTH_RESIDUE_APPROXIMATION,
};
pub use behavior_resource::{
    BombLifecycleHost, BombMessage, BOMB_DROPPED_HINT, BOMB_SELECTOR, BOMB_TAKEN_HINT,
};
mod grant_notification;
mod message;
pub use message::{ActorMessageError, ActorMessageReply, ActorMessageWalk};
mod factory;
mod initialization;
mod interactions;
mod intro;
mod retaliation;
mod warpgate;
mod world_camera;
pub(crate) use factory::{factory_light_is_idle, factory_value};
pub use factory::{
    FactoryError, FactoryHost, FactoryStaffHost, FactoryState, StaffReleaseHost, UnitBroadcast,
    UnitBroadcastCode, UnitBroadcastOutcome,
};
mod terrain_bridge;
pub use terrain_bridge::{
    BridgeTerrain, TerrainBridgeError, TerrainBridgeHost, TerrainBridgeState, BRIDGE_SOUND,
};
mod course_target;
pub use course_target::{
    CourseTargetAfterLoad, CourseTargetCountdown, CourseTargetDeathHost, CourseTargetError,
    CourseTargetHost, CourseTargetLinkDelivery, CourseTargetMissionWrite, CourseTargetState,
    CourseTargetUpdateHost, FUSE_SOUND,
};
mod pickup_spawner;
pub use pickup_spawner::{PickupSpawnerError, PickupSpawnerState};
mod siren;
pub use siren::{SirenError, SirenHost, SirenState, SIREN_SOUND};
mod mining_rig;
pub(crate) use derived::nemian_value;
pub(crate) use ecm_unit::wave_colour;
pub use ecm_unit::{EcmUnitState, ECM_FLAG, ECM_GLOW_PHASE_APPROXIMATION};
pub(crate) use mining_rig::mining_rig_value;
pub use mining_rig::{MiningRigError, MiningRigHost, MiningRigState, MINING_RIG_MINE_CALL};
pub(crate) use prison_unit::prison_unit_value;
pub use prison_unit::{PrisonHost, PrisonUnitError, PrisonUnitState, PRISON_RADIUS};
pub use remote_beamer::{RemoteBeamerState, BEAMER_RANGE};
mod helniazine_zone;
pub use helniazine_zone::{
    helniazine_zone_point_height, HelniazineZoneError, HelniazineZoneHost, HelniazineZoneState,
    HELNIAZINE_ZONE_PARTICLE,
};
mod ending_director;
pub use ending_director::{
    EndingDirectorError, EndingDirectorHost, EndingDirectorState,
    COMPLETION_BONUS as ENDING_COMPLETION_BONUS,
};
mod capture_node;
pub use capture_node::{CaptureNodeCounts, CaptureNodeState};
mod alien_brain;
pub use alien_brain::{
    AlienBrainError, AlienBrainHost, AlienBrainState, AlienBrainWords, BRAIN_INVULNERABILITY,
};
mod alien_attack;
pub use alien_attack::{
    AlienAttackError, AlienAttackHost, AlienAttackState, ALIEN_ATTACK_BLAST, ALIEN_ATTACK_BLOCKS,
    ALIEN_ATTACK_DURATIONS, ALIEN_ATTACK_LEAVING_BLAST,
};
mod pursuit_ship;
pub use pursuit_ship::{
    PursuitShipDeathHost, PursuitShipError, PursuitShipHost, PursuitShipState,
    PursuitShipUpdateRequest, PURSUIT_SHIP_BLAST, PURSUIT_SHIP_EXPLOSION, PURSUIT_SHIP_VISUAL,
};
mod boulders;
pub use boulders::{
    BoulderParticle, BouldersContactError, BouldersContactHost, BouldersError, BouldersState,
    BurstingBoulderHost,
};
mod powerball_ball;
pub use powerball_ball::{
    encode_ball, read_ball_sync, BallError, BallHost, BallState, BallSync, GOAL_WON,
    SOUND_DOUBLE_GOAL, SOUND_GOAL, SOUND_KICK_OFF,
};
mod force_field;
pub use force_field::{
    force_field_normal, ForceFieldBits, ForceFieldError, ForceFieldHost, ForceFieldState,
    FORCE_FIELD_BOUNCE_CODE, FORCE_FIELD_FADE, FORCE_FIELD_LIGHT_RGB, FORCE_FIELD_NOT_SECURED_HINT,
    FORCE_FIELD_NOT_SECURED_TEXT, FORCE_FIELD_SECURED_TEXT,
};
mod force_field_draw;
pub use force_field_draw::{
    force_field_dome, force_field_shell, DomeFace, DomePoint, DomeQuad,
    ForceFieldDome, ForceFieldDrawError, FORCE_FIELD_BAND_SPRITE, FORCE_FIELD_BOTTOM_SPRITE, FORCE_FIELD_DECAL_SPRITE,
    FORCE_FIELD_LIGHT_GREY, FORCE_FIELD_MODE,
};
mod falling_rock;
pub use falling_rock::{
    FallingRockDeathHost, FallingRockError, FallingRockHost, FallingRockState, ROCK_BLASTS,
    ROCK_DRAW_FADE, ROCK_GLOW, ROCK_RETIRE_MESSAGE, ROCK_VISUALS,
};
mod banner;
mod ecm_unit;
mod powerball;
mod prison_unit;
mod remote_beamer;
pub use banner::{BannerError, BannerHost, BannerRequest, BannerState};
pub use powerball::{
    PowerballDeathHost, PowerballError, POWERBALL_PARTNER_RESOURCE, POWERBALL_RETIRE_MESSAGE,
};
mod seismic_stabiliser;
pub use seismic_stabiliser::{
    SeismicStabiliserDeathHost, SeismicStabiliserError, SeismicStabiliserState,
    SeismicStabiliserUpdateHost,
};
mod barrier;
pub use barrier::{
    barrier_beam_width, barrier_beams, barrier_draw, BarrierBolt, BarrierDrawError, BarrierError,
    BarrierFit, BarrierGeometry, BarrierHost, BarrierMessage, BarrierProjected, BarrierQuad,
    BarrierState, BarrierUnwrittenFog, BARRIER_AGE_RESIDUE_APPROXIMATION, BARRIER_BEAM_WIDTH,
    BARRIER_MODE_0052F628, BARRIER_TRACE_RESOURCE,
};
mod dying_effect;
pub use dying_effect::{DyingEffectError, DyingEffectHost, DyingEffectParticle, DyingEffectState};
mod attract_demo_actor;
mod cinematic_helper;
mod intro_stage;
mod state_change;
mod terrain;
pub(in crate::object_runtime) use allocation::{ActorAllocationDwordCarry, ActorAllocationService};
pub use allocation::{ActorAllocationPolicy, ActorAllocationPolicyError};
pub use angular_response::ActorAngularResponseRequest;
pub use attract_demo_actor::{
    AttractDemoActorState, AttractDemoActorTickRequest, AttractDemoActorUpdateError,
};
pub use behavior::{
    ActorBehaviorGroup, ActorBehaviorPositionError, ActorBehaviorPositionRequest,
    ActorBehaviorState, ActorBehaviorTable, ActorBehaviorTickError, BehaviorActorResourceRequest,
    BehaviorCacheStorageError, BehaviorComponentPacketSourceRequest, BehaviorComponentQuery,
    BehaviorCreationRequest, BehaviorPacketCopy, BehaviorPacketSlot, BehaviorPacketSourceRequest,
    BehaviorParticleAdapter, BehaviorParticleAdapterError, BehaviorParticleCreationSources,
    BehaviorParticleEffectRequest, BehaviorParticleServiceContext, BehaviorParticleServices,
    BehaviorPredicateContext, BehaviorPredicateError, BehaviorPredicateHost,
    BehaviorPredicateRequest, BehaviorRowSelection, BehaviorTemporary, FamilyCandidateGateError,
    FamilyCandidateGateRequest, ProcessActorBehaviorTables,
};
pub use capture::{
    ActorCaptureContext, ActorCaptureError, ActorCaptureHost, ActorCapturePlayerCommand,
    ActorCaptureRequest, ActorCaptureSavedFlags,
};
pub use cinematic_helper::{
    CinematicHelperByte, CinematicHelperError, CinematicHelperMotionMode, CinematicHelperState,
    CinematicHelperTickRequest, CinematicHelperWord,
};
pub use collision_geometry::{
    apply_contact_geometry, terrain_sphere_contact, CollisionContact, ContactAxisNormals,
    ContactGeometryRequest, ContactSphere, TerrainSphereError, TerrainSphereGrid,
};
pub use commands::{ActorCommandContext, ActorCommandError};
pub use damage::{
    ActorDamageCallback, ActorDamageError, ActorDamageHost, ActorDamageOperation,
    ActorDamagePacket, ActorDamageRequest, ActorTimedDamageError, ActorTimedDamageHost,
    ActorTimedDamageRequest,
};
pub use damage_family::{
    ActorFamilyDamageError, ActorFamilyDamageHost, ActorFamilyDamageOperation,
    ActorFamilyTargetError, ActorFamilyTargetRequest,
};
pub use damage_reaction::{
    ActorDamageReactionEffect, ActorDamageReactionError, ActorDamageReactionHost,
};
pub(crate) use derived::native_trunc_low32;
pub use derived::FamilyActorListSelectionError;
pub(in crate::object_runtime) use derived::ObjectivesRows;
pub use derived::{
    segment_probe_43a380, walker_custom_425870, SegmentProbe, WalkerCustomInputs,
    WalkerCustomServices, WalkerLegError, WalkerLegGround, WheelGround,
};
pub use derived::{
    terrain_furniture_grant, AcamVehicleState, ActorAngularAxis, ActorAngularMotionRequest,
    ActorAngularMotionTable, ActorForwardMotionRequest, ActorForwardMotionTable,
    ActorLateralMotionRequest, ActorLateralMotionTable, ActorMessage, ActorMotionError,
    ActorMotionTables, ActorPhysicsRequest, ActorWaterDamage, ActorWaterPlane, AiUnitClass,
    AiUnitState, AlienShipClearanceHost, AlienShipDescriptorContext, AlienShipDescriptorError,
    AlienShipDescriptorRequest, AlienShipInitializationRequest, AlienShipLifecycleEffect,
    AlienShipLifecycleError, AlienShipLifecycleHost, AlienShipLifecycleRequest,
    AlienShipMotionControls, AlienShipMotionError, AlienShipMotionRequest,
    AlienShipPersistentAudioError, AlienShipPickupError, AlienShipRouteProcessState,
    AlienShipState, AlienShipTailError, AlienShipTailRequest, DerivedActorClass,
    DerivedActorConstructionRequest, DerivedActorError, DerivedActorState, EyeState,
    FamilyAttackError, FamilyAttackHost, FamilyAvoidanceError, FamilyAvoidanceHost,
    FamilyBehaviorDescriptor, FamilyBehaviorDispatchRequest, FamilyBehaviorError,
    FamilyBehaviorHost, FamilyBehaviorProfile, FamilyCollisionGuardError, FamilyCollisionGuardHost,
    FamilyCollisionGuardRequest, FamilyDescriptorScoreError, FamilyDescriptorScoreKind,
    FamilyDescriptorScoreRequest, FamilyDescriptorScoreRng, FamilyGrantGridError,
    FamilyGrantGridHost, FamilyGrantGridPointRequest, FamilyHandleEntry, FamilyObstacleProbeHost,
    FamilyObstacleScanError, FamilyPeriodicProbeRequest, FamilyPeriodicRecord,
    FamilyRadiusScoreInput, FamilyTargetProducerError, FamilyTargetProducerHost,
    FamilyTargetProducerMode, FamilyTargetProducerRequest, FamilyTargetSlot,
    FamilyTerrainGrantRequest, FamilyTerrainProbeError, FamilyTerrainProbeMissError,
    FamilyTerrainProbeMissHost, FamilyUpdateClass, FamilyUpdateEffect, FamilyUpdateError,
    FamilyUpdateHost, FamilyUpdateProgress, FamilyUpdateRequest, GroundUnitClass,
    GroundUnitInitializationRequest, GroundUnitState, LinkedEyeMessage, LinkedEyeState,
    NativeFamilyUpdateError, NativeFamilyUpdateHost, ObjectivesError, ObjectivesRow,
    ObjectivesState, PershipAttackContext, PershipAttackError, PershipControlsError,
    PershipControlsRequest, PershipDyingEffect, PershipDyingError, PershipDyingHost,
    PershipDyingRequest, PershipInitializationRequest, PershipMotionControls, PershipMotionError,
    PershipMotionHost, PershipMotionRequest, PershipPersistentAudioError, PershipState,
    ProbeUnitClass, ProbeUnitState, RetainedActorAllocation, RetainedAlienShipData,
    RetainedPershipData, RetainedSpawnList, ScientistDescriptorChangeError,
    ScientistDescriptorChangeKind, ScientistDescriptorChangeRequest, ScientistGrantContext,
    ScientistGrantDifferenceError, ScientistGrantDifferenceRequest, ScientistGrantGridRequest,
    ScientistInitializationRequest, ScientistMotionError, ScientistMotionRequest,
    ScientistPointUpdateError, ScientistPointUpdateRequest, ScientistPreferredUpdateError,
    ScientistPreferredUpdateRequest, ScientistState, ScientistTailError, ScientistTailProbeError,
    ScientistTailRequest, ScientistTerrainHost, SpawnerMemberState, TerrainProbeAllocation,
    TerrainProbeCache, TerrainProbeError, TrackedTankState, TurretRadiusBlock, TurretRadiusError,
    TurretRadiusOrigin, TurretRetirementError, TurretRetirementHost, TurretScanHost, TurretState,
    TurretTickRequest, TurretUpdateError, TurretUpdateHost, UnitHelper482ff0, VehicleCarryContext,
    VehicleCarryEffect, VehicleCarryError, VehicleCarryHost, VehicleDamageError, VehicleDamageHost,
    VehicleDeathError, VehicleDriveError, VehicleDriveHost, VehicleDriveRequest, VehicleDriveState,
    VehicleDropHost, VehicleDyingHost, VehicleDyingRequest, VehicleGround, VehicleHandleArray,
    VehicleMessageEffect, VehicleMessageError, VehicleNetwork, VehiclePositionStep,
    VehicleUpdateHost, VehicleUpdateReport, VehicleUpdateRequest, VehicleUpdateState,
    VehicleWreckPending, WakeParticle, WalkerHelper, WalkerHelperChild, WalkerHelperChildClass,
    WalkerHelperClass, WalkerState, CAPTURED_STATUS_TEXT, VEHICLE_COLLISION_PITCH,
    VEHICLE_COLLISION_SOUND, VEHICLE_HIT_FLASH_RADIUS,
};
pub use derived::{
    ActorAudioCameraHost, ActorContactEnvironment, ActorContactError, ActorContactHeaderHost,
    ActorContactOutput, ActorContactRequest, ActorContactStackPolicy, TrackedTankMotionError,
    TrackedTankMotionNextPhase, TrackedTankMotionRequest, TrackedTankPersistentAudioError,
    TrackedTankPersistentAudioRequest,
};
pub use derived::{
    EyeDeathError, EyeDeathHost, EyeShot, EyeTickRequest, EyeUpdateError, EyeUpdateHost,
    EYE_DEATH_CHILD, EYE_STALK_MODEL,
};
pub use derived::{
    FamilyAttackUpdateError, FamilyAttackUpdateHost, FamilyAttackUpdateRequest,
    FamilyAttackUpdateServices, FamilyDormantError, FamilyDormantRequest, FamilyEvadeEntryKind,
    FamilyEvadeEntryRequest, FamilyFollowPlayerError, FamilyHelperHistoryError,
    FamilyHelperHistoryInputs, FamilyHelperHistoryRecord, FamilyHelperQueryRequest,
    FamilyHelperRecordRequest, FamilyHerdingError, FamilyObjectTargetChangeError,
    FamilyObjectTargetChangeRequest, FamilyObjectTargetUpdateError, FamilyPointTargetChangeError,
    FamilyPointTargetChangeKind, FamilyPointTargetChangeRequest, FamilyRoamUpdateError,
    FamilyRoamUpdateRequest, FamilyTimedDescriptorError, FamilyTimedDescriptorKind,
    FamilyTimedDescriptorRequest,
};
pub use derived::{
    FamilySelectionCandidate, FamilySelectionError, FamilySelectionHost, FamilySelectionRequest,
    FamilySelectionServices, FamilyTargetScanError, FamilyTargetScanOutputs,
    FamilyTargetScanRequest, FamilyTargetSelection, FamilyTargetTable, FamilyTargetTableError,
};
pub use derived::{GroundUnitMotionError, GroundUnitMotionRequest};
pub use derived::{
    ProcessActorMotionState, TrackedTankChildServiceError, TrackedTankTailNextPhase,
    TrackedTankTailPrefixError, TrackedTankTailPrefixRequest,
};
pub use derived::{
    WalkerHelperTickError, WalkerHelperTickRequest, WalkerMotionError, WalkerMotionNextPhase,
    WalkerMotionRequest, WalkerPersistentAudioError, WalkerTailNextPhase, WalkerTailPrefixError,
    WalkerTailPrefixRequest,
};
pub use grant_notification::{
    ActorGrantDifferenceDelivery, ActorGrantDifferenceNotificationError,
    ActorGrantDifferenceNotificationRequest, ActorVehicleCleanupNotificationError,
    ActorVehicleCleanupNotificationRequest,
};
pub use initialization::{ActorDamageTable, ActorInitializationRequest};
pub use interactions::{
    ActorComponentQueryMode, ActorComponentQueryRequest, ActorInteractionError,
    ActorInteractionNotificationContext, ActorInteractionNotificationRequest,
    ActorInteractionRelationRequest,
};
pub use intro::{
    ArenaIntroError, ArenaIntroHost, ArenaIntroInputs, ArenaIntroRequest, ArenaIntroServices,
    ArenaIntroTickError, IntroAdmissionError, IntroAdmissionInputs, IntroCallbackHost,
    NativeIntroServices, NativeIntroServicesError,
};
pub use intro_stage::{
    InstanceCommandAllocation, InstanceCommandAllocationError, IntroStageIntroError,
    IntroStageIntroScript, IntroStageState, RetainedInstanceCommand,
};
pub use retaliation::ActorRetaliationError;
pub use state_change::{
    ActorStateChangeEffect, ActorStateChangeError, ActorStateChangeHost, ActorStateChangeQuery,
    ActorStateChangeRequest,
};
pub use structure::StructureState;
pub use terrain::ActorTerrainHost;
pub use warpgate::{
    GateEntry, GateExit, GateRecord, WarpgateError, WarpgatePassError, WarpgatePassHost,
    WarpgateState, WarpgateTickRequest, WarpgateUpdateError, WarpgateUpdateHost, WarpgateView,
};
pub use world_camera::{
    CameraDerivedComponent, CameraDerivedTargetMode, CameraDerivedTargetRequest, CameraDrawRequest,
    CameraGlobalState, CameraHeightRequest, CameraParameterBlock, CameraParameterState, CameraPose,
    CameraPoseError, CameraPoseHost, CameraPoseTickRequest, CameraSettings, CameraSlewError,
    CameraSlewRequest, HeldCameraError, HeldCameraHost, NativeCameraHost, NativeCameraInputs,
    NativeCameraServices, WorldCameraState,
};

use super::{
    classify_actor_terrain, mark_flag_change, ActorHandle, ActorHandleError, ActorHandles,
    ActorTerrainError, ActorTerrainInputs, ObjectArena, ObjectClass, ObjectClassKind, ObjectError,
    ObjectId, RotatingVisual,
};

/// Sizing of the actor handle registry: how many owners it has and its initial capacity.
#[derive(Clone, Copy, Debug)]
pub struct ActorRegistryConfig {
    pub owner_count: usize,
    pub initial_capacity: usize,
    /// Snapshot used by the registry's own null-resolution policy. Actor +88
    /// construction independently reads its explicit constructor NULL source.
    pub null_handle: ActorHandle,
}

/// Current process NULL0054E894 consumed by0047A885. The registry snapshot is
/// a named legacy approximation for callers without a live process owner.
#[derive(Clone, Copy, Debug)]
pub enum ActorConstructorNull<'a> {
    /// The constructor null comes from the live process.
    Process(&'a crate::process_particles::factories::ParticleFactoryProcessState),
    /// The constructor null is approximated from a registry snapshot.
    RegistrySnapshotApproximation,
}

/// Everything needed to construct an actor: the registry, the handle values and the world data.
#[derive(Clone, Copy, Debug)]
pub struct ActorConstructionRequest<'a> {
    /// Contents of allocation +32/+34/+36 before the constructor. None
    /// remains unknown and is valid only when the native path never reads it.
    pub allocation_position: Option<[u16; 3]>,
    /// Current process byte 0055F2F4; no owner is selected implicitly.
    pub owner: u8,
    pub constructor_null: ActorConstructorNull<'a>,
    pub terrain: ActorTerrainInputs<'a>,
}

/// The ways actor construction can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ActorConstructionError {
    /// Passed up unchanged from `inf_formats::GrantClosureError`.
    #[error(transparent)]
    Grant(#[from] inf_formats::GrantClosureError),
    /// This arena has no configured actor registry.
    #[error("this arena has no configured actor registry")]
    MissingRegistry,
    /// Actor construction requires current process NULL0054E894.
    #[error("actor construction requires current process NULL0054E894")]
    MissingProcessNull,
    /// Passed up unchanged from `ActorHandleError`.
    #[error(transparent)]
    Handles(#[from] ActorHandleError),
    /// Passed up unchanged from `ActorTerrainError`.
    #[error(transparent)]
    Terrain(#[from] ActorTerrainError),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Constructor ... is not one of the behavior registry's resource classes.
    #[error("constructor {0} is not one of the behavior registry's resource classes")]
    BehaviorResourceSelector(u16),
}

/// The record every actor shares, filled in by the shared actor constructor
/// (0047A7A0): team, health, velocity, spin, capture and flash state. A field
/// the constructor leaves unwritten and that a later payload consumes stays
/// `None`; native holes with no portable value are omitted. The arena only
/// hands out read access, so nothing can change this record and bypass the
/// handle and list bookkeeping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorState {
    pub extension: ActorExtension,
    pub rotating: RotatingVisual,
    pub word_6c: u32,
    /// The bits of +6C that retail sets from stack residue: a Force Field's
    /// creation listener (00477350) tests an actor that 0048D820 built over
    /// eight unwritten stack bytes. A reader that reaches one stops.
    pub unknown_6c: u32,
    /// +70 (retail): handle published by a capture.
    /// The constructor (0047A7A0) leaves it unwritten. A capture publishes the
    /// source handle; a release publishes the process's actual NULL only when
    /// that path is reached.
    pub capture_source: Option<ActorHandle>,
    /// +74 (retail): `size >> 3`, stored by post-initialisation.
    pub size_eighth: u16,
    pub word_76: Option<u16>,
    /// +78 (retail): retirement serial; `0xFF` initially.
    pub death_index: u8,
    /// +7A (retail): the grant this actor gives (values above 174 are zeroed).
    pub grant_id: u16,
    /// +7C (retail): first byte of the retaliation pair set by the nearby scan.
    pub retaliation_7c: u8,
    /// +7D (retail): second byte of the retaliation pair set by the nearby scan.
    pub retaliation_7d: u8,
    /// +80 (retail): signed clock for the retaliation cooldown.
    pub cooldown_until: u32,
    /// +84 (retail): the actor's own handle. `ObjectArena::destroy` releases
    /// the registration.
    pub handle: ActorHandle,
    /// +88 (retail): the owner, initialised to the explicit null handle.
    pub owner_handle: ActorHandle,
    /// +8C (retail): mass (`+8C >> 6` in the force maths).
    pub mass: u16,
    /// +8E..+92 (retail): velocity, three signed WORDs; `0047B510` adds
    /// impulses into it.
    pub velocity: [u16; 3],
    /// +94..+9C (retail): spin (angular velocity), three DWORDs; `0047B470`
    /// adds into it.
    pub spin: [u32; 3],
    pub health: u16,
    pub maximum_health: Option<u16>,
    /// +A4 (retail): the shared, read-only damage response table.
    pub damage_table: ActorDamageTable,
    // +A8/+AC/+B0 are represented by the arena's ordered actor IDs.
    /// +B4 (retail): team or classification (0..18); indexes the per-team
    /// task table and the statistics.
    pub team: u32,
    /// +B8 (retail): flash colour stored by `0047DEA0`.
    /// +B8, +BC and +C0 are unwritten by the constructor (0047A7A0).
    /// 0047DEA0 stores the caller's colour, near and far values, and 0047DFA0
    /// reads them back in that order.
    pub flash_color: Option<u32>,
    /// +BC (retail): flash near distance stored by `0047DEA0`.
    pub flash_near: Option<i32>,
    /// +C0 (retail): flash far distance stored by `0047DEA0`.
    pub flash_far: Option<i32>,
    /// +C4 (retail): lifecycle state (3 = alive, the constructor default).
    /// A signed state read by 0047D670, independent of the team (+B4) and of
    /// the actor's class. Construction starts at state 3 (alive).
    pub life_state: u32,
    pub word_c8: u16,
    /// +CA is unwritten by the constructor (0047A7A0); 004283E0 publishes the
    /// hit colour, 55.
    pub word_ca: Option<u16>,
    pub word_cc: u16,
    pub word_ce: u16,
    /// +D0 (retail): stored by the mode command `00427670`.
    pub mode_byte: u8,
    /// +D4 (retail): flags saved when the actor is captured.
    /// The constructor (0047A7A0) leaves it unwritten; 0047D821 saves the
    /// flags from before the capture here. It is not the derived actor's
    /// target storage at +1D4.
    pub flags_before_capture: Option<u32>,
    pub word_d8: u32,
    pub word_dc: u32,
    pub word_e0: u32,
    pub word_e4: u32,
}

impl ActorState {
    fn new(handle: ActorHandle, null_handle: ActorHandle) -> Self {
        Self {
            extension: ActorExtension::Shared,
            rotating: RotatingVisual::new(),
            word_6c: 0,
            unknown_6c: 0,
            capture_source: None,
            size_eighth: 0,
            word_76: None,
            death_index: 0xff,
            grant_id: 0,
            retaliation_7c: 0,
            retaliation_7d: 0,
            cooldown_until: 0,
            handle,
            owner_handle: null_handle,
            mass: 1,
            velocity: [0; 3],
            spin: [0; 3],
            health: 1000,
            maximum_health: None,
            damage_table: ActorDamageTable::ConstructorDefault,
            team: 0,
            flash_color: None,
            flash_near: None,
            flash_far: None,
            life_state: 3,
            word_c8: 0,
            word_ca: None,
            word_cc: 0,
            word_ce: 0,
            mode_byte: 0,
            flags_before_capture: None,
            word_d8: 100_000,
            word_dc: 0,
            word_e0: 0,
            word_e4: 4,
        }
    }

    /// Current table selected at native +A4. Each
    /// entry is (threshold, Q8 multiplier), indexed by damage channel 0..9.
    /// Values are read from the retained payload, never resolved again by slot.
    pub fn damage_responses(&self) -> [(u16, u16); 10] {
        self.damage_table.responses()
    }
}

/// The final native class, independent of the shared actor prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActorExtension {
    /// An actor that carries only its shared fields.
    Shared,
    /// An actor of a derived kind (an AI unit, turret, eye and the like).
    Derived(Box<DerivedActorState>),
    /// Class 15 (constructor 0042E250, table 00521940): the factory and its shop screens.
    Factory(Box<FactoryState>),
    /// Class 16 (constructor 0040F590, table 005204D0): the world camera.
    WorldCamera(Box<WorldCameraState>),
    /// Class 30 (constructor 0048B170): the Warpgate.
    Warpgate(Box<WarpgateState>),
    /// Class 37 (constructor 004099A0, table 0051FF54): the terrain bridge.
    TerrainBridge(Box<TerrainBridgeState>),
    /// Class 39 (constructor 0043B6D0, table 00522398): the destructible course target.
    CourseTarget(Box<CourseTargetState>),
    /// Class 53 (table 00526648): the pickup spawner.
    PickupSpawner(Box<PickupSpawnerState>),
    /// Class 52 (constructor 004110E0, table 00526714): the portable mining rig.
    /// The portable mining rig: 00526714 over the shared table.
    MiningRig(Box<MiningRigState>),
    /// Class 73 (table 005262CC): the ECM Unit.
    /// The ECM Unit: 005262CC over the shared table.
    EcmUnit(Box<EcmUnitState>),
    /// Class 55 (constructor 00473D10, table 005274C4): the Remote Beamer.
    /// The Remote Beamer: 005274C4 over the shared table.
    RemoteBeamer(Box<RemoteBeamerState>),
    /// Class 17 (constructor 0046E120, table 005272A0): the Prison Unit.
    /// The Prison Unit: 005272A0 over the shared table, with its one-slot
    /// hold at +144.
    PrisonUnit(Box<PrisonUnitState>),
    /// Class 56 (table 00526530): the receiver, sibling of the Remote Beamer.
    /// The Remote Beamer's receiver: 00526530 over the shared table, with
    /// no fields of its own.
    Receiver,
    /// Class 74 (table 00521764): Helniazine's zone.
    /// Helniazine's zone: 00521764 over the shared table.
    HelniazineZone(Box<HelniazineZoneState>),
    /// Class 61 (constructor 004128C0, table 00520700): the Pursuit Ship.
    /// The Pursuit Ship: 00520700 over the shared table.
    PursuitShip(Box<PursuitShipState>),
    /// Class 62 (constructor 00463F60, table 00526DC8): the Alien Brain's attack.
    /// The Alien Brain's attack: 00526DC8 over the shared table.
    AlienAttack(Box<AlienAttackState>),
    /// Class 84 (constructor 0043C070, table 00522488): the Alien Brain's capture node.
    /// The Alien Brain's capture node: 00522488 over the shared table.
    CaptureNode(CaptureNodeState),
    /// Class 78 (constructor 00406640, table 0051FA9C): the Alien Brain's ending director.
    /// The Alien Brain's ending director: 0051FA9C over the shared table,
    /// with the creation listener 0051FA98 at +138.
    EndingDirector(Box<EndingDirectorState>),
    /// Class 47 (constructor 0047FA40, table 00527CD4): the Siren.
    /// The Siren: 00527CD4 over the 0040D800 family.
    Siren(Box<SirenState>),
    /// Class 44 (constructor 00453E70, table 00525648): the falling rock.
    /// The falling rock: 00525648 over the shared table.
    FallingRock(Box<FallingRockState>),
    /// Class 57 (table 00526464): the Powerball.
    /// The Powerball: 00526464 over the shared table, with no fields of
    /// its own.
    Powerball,
    /// Class 40 (constructor 0045B4A0, table 005260A0): Capture the Banner's banner.
    /// Capture the Banner's banner: 005260A0 over the shared table.
    Banner(Box<BannerState>),
    /// Class 41 (table 005267E0): Capture the Banner's base.
    /// Capture the Banner's base: 005267E0 over the shared table, with no
    /// fields of its own.
    BannerBase,
    /// Class 59 (constructor 00405780, table 0051F900): the Boulders.
    /// The Boulders: 0051F900 over the shared table.
    Boulders(Box<BouldersState>),
    /// Class 18 (constructor 00476750, table 005279E0): the Force Field dome.
    /// The Force Field: 005279E0 over the shared table, with the creation
    /// listener 005279DC at +138.
    ForceField(Box<ForceFieldState>),
    /// Class 69 (table 005205D8): the barrier.
    /// The barrier: 005205D8 over the shared table.
    Barrier(Box<BarrierState>),
    /// Class 49 (constructor 00476380, table 00527908): the Seismic Stabiliser.
    /// The Seismic Stabiliser: 00527908 over the 0040D800 family.
    SeismicStabiliser(Box<SeismicStabiliserState>),
    /// Class 66 (constructor 00405170): the temporary model and effect owner of a dying actor.
    DyingEffect(Box<DyingEffectState>),
    /// Selectors 25..28, 31, 32, 38 and 68, built only by 0048D820.
    BehaviorResource(Box<BehaviorResourceState>),
    /// Class 88 (constructor 00443890, table 00524AC0): the intro-sequence stage actor.
    IntroStage(Box<IntroStageState>),
    /// Class 90 (constructor 00462660, table 00526B50): the cinematic movement helper.
    CinematicHelper(Box<CinematicHelperState>),
    /// Class 93 (constructor 00440010, table 005228F0): the demo actor of the attract cycle.
    AttractDemoActor(Box<AttractDemoActorState>),
}

impl ObjectArena {
    /// Create a manager with explicit actor-registration inputs. This owns
    /// the registry for the whole arena lifetime; it cannot be reconfigured
    /// underneath live actors. Standalone ActorHandles retains native reset
    /// operations for the separately owned manager teardown policy.
    pub fn with_actor_registry(config: ActorRegistryConfig) -> Result<Self, ActorHandleError> {
        let registry = ActorHandles::new(
            config.owner_count,
            config.initial_capacity,
            config.null_handle,
        )?;
        let mut arena = Self::new();
        arena.actor_handles = Some(registry);
        Ok(arena)
    }

    /// Native actor +A8 nodes, ordered from the embedded head at G+48.
    /// Constructors append through G+58, the same list's tail-predecessor link.
    pub fn actor_list(&self) -> &[ObjectId] {
        &self.actors
    }

    /// The actor handle registry, if one is installed.
    pub fn actor_handles(&self) -> Option<&ActorHandles> {
        self.actor_handles.as_ref()
    }

    /// The `ActorState` of this object, or an error if the object is not of this kind.
    pub fn actor(&self, object: ObjectId) -> Result<&ActorState, ObjectError> {
        match &self.object(object)?.class {
            ObjectClass::Actor(actor) => Ok(actor),
            _ => Err(ObjectError::NotActor(object)),
        }
    }

    /// Actor virtual +58 only: 00404610 returns the derived actor itself;
    /// 00401300 returns null for shared/16/30/53/88/90/93. These pure callbacks
    /// consume neither +CC nor +22C, lifecycle, position or behavior state.
    pub fn actor_derived_component(
        &self,
        actor: ObjectId,
    ) -> Result<Option<ObjectId>, ObjectError> {
        Ok(match &self.actor(actor)?.extension {
            ActorExtension::Derived(state) => match &state.class {
                DerivedActorClass::Base
                | DerivedActorClass::AiUnit(_)
                | DerivedActorClass::AcamVehicle(_)
                | DerivedActorClass::Turret(_)
                | DerivedActorClass::Objectives(_)
                | DerivedActorClass::Eye(_) => Some(actor),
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
            | ActorExtension::DyingEffect(_)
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
            | ActorExtension::BehaviorResource(_) => None,
        })
    }

    /// Whether virtual +64 answers: only a vehicle's does (00404610, self).
    pub fn actor_is_vehicle(&self, actor: ObjectId) -> Result<bool, ObjectError> {
        Ok(self.actor_vehicle_component(actor)?.is_some())
    }

    /// Pure canonical virtual +64: AcamVehicle's 00520860 table uses
    /// 00404610 (self); every other admitted actor uses 00401300 (NULL).
    /// The returned actual payload borrow consumes no vehicle fields, B4,
    /// behavior, registry or process state. Nonactor tables and arbitrary
    /// virtual overrides are outside this class-only policy.
    pub(super) fn actor_vehicle_component(
        &self,
        actor: ObjectId,
    ) -> Result<Option<&AcamVehicleState>, ObjectError> {
        Ok(match &self.actor(actor)?.extension {
            ActorExtension::Derived(state) => match &state.class {
                DerivedActorClass::AcamVehicle(vehicle) => Some(vehicle),
                DerivedActorClass::Base
                | DerivedActorClass::AiUnit(_)
                | DerivedActorClass::Turret(_)
                | DerivedActorClass::Objectives(_)
                | DerivedActorClass::Eye(_) => None,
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
            | ActorExtension::DyingEffect(_)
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
            | ActorExtension::BehaviorResource(_) => None,
        })
    }

    /// Pure canonical virtual +7C: derived tables use 004027A0's actual
    /// +140 presence; shared/16/30/53/88/90/93 use the null 00401300 body. This
    /// owner preserves full-DWORD presence, without inventing pointer bits
    /// or consuming +CC/+22C. Arbitrary virtual overrides are not admitted.
    pub(in crate::object_runtime) fn actor_behavior_presence_7c(
        &self,
        actor: ObjectId,
    ) -> Result<bool, ObjectError> {
        Ok(match &self.actor(actor)?.extension {
            ActorExtension::Derived(state) => match &state.class {
                DerivedActorClass::Base
                | DerivedActorClass::AiUnit(_)
                | DerivedActorClass::AcamVehicle(_)
                | DerivedActorClass::Turret(_)
                | DerivedActorClass::Objectives(_)
                | DerivedActorClass::Eye(_) => state.behavior.is_some(),
            },
            // 00413130 returns the Pursuit Ship's +138.
            ActorExtension::PursuitShip(ship) => ship.behavior_138.is_some(),
            ActorExtension::Shared
            | ActorExtension::EndingDirector(_)
            | ActorExtension::WorldCamera(_)
            | ActorExtension::Warpgate(_)
            | ActorExtension::Factory(_)
            | ActorExtension::TerrainBridge(_)
            | ActorExtension::Siren(_)
            | ActorExtension::SeismicStabiliser(_)
            | ActorExtension::CourseTarget(_)
            | ActorExtension::IntroStage(_)
            | ActorExtension::DyingEffect(_)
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
            | ActorExtension::AlienAttack(_)
            | ActorExtension::AttractDemoActor(_)
            | ActorExtension::BehaviorResource(_) => false,
        })
    }

    /// Shared 004404D0: copy six packed XYZ bytes only. The original body
    /// also serves cinematic_helper intro helpers; no basis, velocity, dirty, target
    /// or membership reset belongs to this phase. WORD bit patterns are raw.
    pub fn copy_actor_position(
        &mut self,
        actor: ObjectId,
        position: [u16; 3],
    ) -> Result<(), ObjectError> {
        self.actor(actor)?;
        self.owned_mut(actor)?.state.base.position_words = Some(position);
        Ok(())
    }

    pub(super) fn actor_mut(&mut self, object: ObjectId) -> Result<&mut ActorState, ObjectError> {
        match &mut self.owned_mut(object)?.state.class {
            ObjectClass::Actor(actor) => Ok(actor),
            _ => Err(ObjectError::NotActor(object)),
        }
    }

    /// 0047A7A0's completed shared construction. Host evidence errors are
    /// preflighted before publication; this does not reproduce a native fault
    /// on unknown memory or a missing H14 pointer. On handle failure the host
    /// retires its new nodes, retaining any registry growth already performed.
    pub fn allocate_actor(
        &mut self,
        request: ActorConstructionRequest<'_>,
    ) -> Result<ObjectId, ActorConstructionError> {
        self.actor_handles
            .as_ref()
            .ok_or(ActorConstructionError::MissingRegistry)?;
        // Input availability is a portable preflight, like terrain custody.
        // Do not sample the available value until its actual +88 publication.
        if matches!(request.constructor_null, ActorConstructorNull::Process(process)
            if process.process_null_handle.is_none())
        {
            return Err(ActorConstructionError::MissingProcessNull);
        }
        let classification = classify_actor_terrain(request.allocation_position, request.terrain)?;
        // A reached allocation locks the retained policy even if later handle
        // publication fails and this new object is retired.
        self.actor_allocation.begin();
        let object = self.allocate(ObjectClassKind::RotatingVisualBase);
        self.actors.push(object);
        let handle = match self
            .actor_handles
            .as_mut()
            .unwrap()
            .allocate(request.owner, object)
        {
            Ok(handle) => handle,
            Err(error) => {
                self.actors.pop();
                self.destroy(crate::object_runtime::ObjectDestructionRequest {
                    object: object,
                    sound: crate::object_runtime::SoundTeardownService::RequiredAtReach,
                })
                .expect("new rotating visual allocation");
                return Err(error.into());
            }
        };
        //0047A885 follows handle publication and precedes flags/classification.
        let null_handle = match request.constructor_null {
            ActorConstructorNull::Process(process) => process
                .process_null_handle
                .expect("constructor input availability checked before publication"),
            ActorConstructorNull::RegistrySnapshotApproximation => {
                self.actor_handles.as_ref().unwrap().null_handle()
            }
        };
        let state = &mut self.owned_mut(object)?.state;
        state.base.position_words = request.allocation_position;
        state.class = ObjectClass::Actor(Box::new(ActorState::new(handle, null_handle)));
        let flags = state.base.flags | 0x124;
        mark_flag_change(&mut state.base, flags);
        state.base.flags |= classification.flags_to_or();
        Ok(object)
    }

    /// Resolve through the native cache/slot policy, then authenticate arena
    /// lifetime and class. The packed generation is separate from ObjectId.
    pub fn resolve_actor_handle(
        &mut self,
        handle: ActorHandle,
    ) -> Result<Option<ObjectId>, ActorConstructionError> {
        let object = self
            .actor_handles
            .as_mut()
            .ok_or(ActorConstructionError::MissingRegistry)?
            .resolve(handle);
        if let Some(object) = object {
            self.actor(object)?;
        }
        Ok(object)
    }

    /// Factory mode 1: 004600D0 passes the actor's +84 word to 004625D0,
    /// which marks both that word and the matching registry entry.
    pub(in crate::object_runtime) fn mark_actor_handle_mode1(
        &mut self,
        object: ObjectId,
    ) -> Result<(), ObjectError> {
        let mut handle = self.actor(object)?.handle;
        self.actor_handles
            .as_mut()
            .ok_or(ObjectError::MissingActorRegistry)?
            .mark_mode1(&mut handle);
        self.actor_mut(object)?.handle = handle;
        Ok(())
    }

    /// Factory mode 2: 004600D0's 0047E2B0 releases the actor's handle and
    /// binds the supplied one.
    pub(in crate::object_runtime) fn reassign_actor_handle(
        &mut self,
        object: ObjectId,
        handle: ActorHandle,
    ) -> Result<(), ActorConstructionError> {
        let mut current = self.actor(object)?.handle;
        let result = self
            .actor_handles
            .as_mut()
            .ok_or(ActorConstructionError::MissingRegistry)?
            .reassign(object, &mut current, handle);
        self.actor_mut(object)?.handle = current;
        Ok(result?)
    }

    /// 00462510: the object in the handle's slot, whatever its generation.
    pub fn actor_handle_slot_object(&self, handle: ActorHandle) -> Option<ObjectId> {
        self.actor_handles.as_ref()?.slot_object(handle)
    }

    /// 00462560: an empty slot forgets the handle's generation.
    pub fn forget_actor_handle_slot(&mut self, handle: ActorHandle) -> bool {
        self.actor_handles
            .as_mut()
            .is_some_and(|handles| handles.forget_slot(handle))
    }

    /// 00462480 for factory mode 2: whether the handle's slot is free for it.
    pub fn actor_handle_mode2_admissible(
        &mut self,
        handle: ActorHandle,
    ) -> Result<bool, ActorConstructionError> {
        Ok(self
            .actor_handles
            .as_mut()
            .ok_or(ActorConstructionError::MissingRegistry)?
            .mode2_admissible(handle)?)
    }

    /// 0047F770 scans the actor list from G+48, including disposed actors
    /// until destruction removes their +A8 node. References are signed
    /// one-based DWORDs compared against the sign-extended placement WORD.
    pub fn find_actor_by_placement(&self, reference: i32) -> Option<ObjectId> {
        if reference < 0 {
            return None;
        }
        let wanted = reference - 1;
        self.actors.iter().copied().find(|object| {
            i32::from(
                self.object(*object)
                    .expect("live actor node")
                    .base
                    .placement_word as i16,
            ) == wanted
        })
    }

    /// 0047F7B0 returns the first matching actor's +84, or the explicit
    /// global null handle. This lookup does not touch the handle cache.
    pub fn actor_handle_by_placement(
        &self,
        reference: i32,
    ) -> Result<ActorHandle, ActorConstructionError> {
        let null_handle = self
            .actor_handles
            .as_ref()
            .ok_or(ActorConstructionError::MissingRegistry)?
            .null_handle();
        match self.find_actor_by_placement(reference) {
            Some(object) => Ok(self.actor(object)?.handle),
            None => Ok(null_handle),
        }
    }
}

#[cfg(test)]
mod initialization_native_tests;
#[cfg(test)]
mod initialization_tests;
#[cfg(test)]
pub(super) mod native_tests;
#[cfg(test)]
mod placement_native_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) mod vehicle_component_tests;
