//! The derived actors: the family built on the shared actor, such as AI units,
//! turrets, Eyes and the objectives actor. Its constructor draws one random
//! number after publication.
//!
//! Actor family 00425E60/00426C10/00426030, final base vtable 00520E58.
//! Its constructor consumes one process RNG draw after shared actor publication.

use inf_formats::{
    native_basis::NativeBasisMath, InstanceCommandPayload, InstanceCommandTarget,
    InstanceCommandView,
};
use thiserror::Error;

use super::allocation::ActorAllocationDwordCarry;
use super::behavior::{build_actor_behavior, ActorBehaviorState};
use super::{
    ActorCommandContext, ActorCommandError, ActorConstructionError, ActorConstructionRequest,
    ActorExtension, ActorInitializationRequest,
};
use crate::object_runtime::{ObjectArena, ObjectError, ObjectId};
use crate::{name_entry::name_entry_rng_next, ResidentRuntime};

mod attack;
mod avoidance;
mod behavior_dispatch;
mod collision_guard;
mod contact;
pub use contact::{
    ActorContactEnvironment, ActorContactError, ActorContactHeaderHost, ActorContactOutput,
    ActorContactRequest, ActorContactStackPolicy,
};
mod tracked_tank_audio;
pub use tracked_tank_audio::{
    ActorAudioCameraHost, TrackedTankPersistentAudioError, TrackedTankPersistentAudioRequest,
};
mod tracked_tank_motion;
pub use tracked_tank_motion::{
    TrackedTankMotionError, TrackedTankMotionNextPhase, TrackedTankMotionRequest,
};
mod descriptor_attack_update;
mod descriptor_dormant;
mod descriptor_escort;
mod descriptor_follow_player;
pub use descriptor_follow_player::FamilyFollowPlayerError;
mod descriptor_herding;
pub use descriptor_herding::FamilyHerdingError;
mod descriptor_motion;
pub use descriptor_dormant::{FamilyDormantError, FamilyDormantRequest};
mod descriptor_object_target;
mod descriptor_points;
mod descriptor_reselection;
mod descriptor_roam;
pub use descriptor_reselection::{
    FamilyEvadeEntryKind, FamilyEvadeEntryRequest, FamilyTimedDescriptorError,
    FamilyTimedDescriptorKind, FamilyTimedDescriptorRequest,
};
mod family_dying;
mod ground_unit;
pub use family_dying::{
    FamilyDyingAudio, FamilyDyingEffect, FamilyDyingError, FamilyDyingHost, FamilyDyingRequest,
    FamilyDyingSpawnRequest,
};
mod ai_unit;
mod family_actor_list_selection;
mod family_helper_history;
mod family_pair;
mod probe_unit;
pub use family_pair::{FamilyPairReactionError, FamilyPairReactionRequest, FamilyRescueAccept};
mod family_selection;
mod family_targets;
mod family_update_services;
pub(in crate::object_runtime::actor) mod kinematics;
pub(crate) use kinematics::ftol as native_trunc_low32;
pub(in crate::object_runtime::actor) use kinematics::{
    transform_local_dwords, transform_world_dwords,
};
mod physics;
mod player_drive;
pub use player_drive::{FamilyIntentError, FamilyPlayerWeaponError};
mod probe_miss;
mod walker;
mod walker_tail;
pub use walker_tail::{WalkerTailNextPhase, WalkerTailPrefixError, WalkerTailPrefixRequest};
mod walker_motion;
pub use walker_motion::{WalkerMotionError, WalkerMotionNextPhase, WalkerMotionRequest};
mod walker_audio;
pub use walker_audio::WalkerPersistentAudioError;
pub(crate) use walker_helper::unit_48f080;
pub use walker_helper::{
    segment_probe_43a380, walker_custom_425870, SegmentProbe, WalkerCustomInputs,
    WalkerCustomServices, WalkerHelperTickError, WalkerHelperTickRequest, WalkerLegError,
    WalkerLegGround, WheelGround,
};
mod scientist;
mod scientist_descriptor_changes;
mod scientist_point_update;
mod scientist_preferred_update;
mod turret;
mod walker_helper;
pub use scientist_point_update::{ScientistPointUpdateError, ScientistPointUpdateRequest};
pub use scientist_preferred_update::{
    ScientistPreferredUpdateError, ScientistPreferredUpdateRequest,
};
mod scientist_motion;
mod scientist_tail;
pub use scientist_descriptor_changes::{
    ScientistDescriptorChangeError, ScientistDescriptorChangeKind, ScientistDescriptorChangeRequest,
};
mod acam_vehicle;
mod alien_ship;
mod pership;
mod tracked_tank;
mod tracked_tank_child;
mod tracked_tank_tail_prefix;
pub use tracked_tank_tail_prefix::{
    ProcessActorMotionState, TrackedTankChildServiceError, TrackedTankTailNextPhase,
    TrackedTankTailPrefixError, TrackedTankTailPrefixRequest,
};
mod objectives;
pub use objectives::{
    ObjectivesSpawnResult, ObjectivesSpawnRow, ObjectivesUpdateError, ObjectivesUpdateHost,
};
mod eye;
mod target_producers;
mod terrain_probe;
mod update_prefix;
pub use acam_vehicle::{
    AcamVehicleState, ActorMessage, VehicleCarryContext, VehicleCarryEffect, VehicleCarryError,
    VehicleCarryHost, VehicleDamageError, VehicleDamageHost, VehicleDeathError, VehicleDriveError,
    VehicleDriveHost, VehicleDriveRequest, VehicleDriveState, VehicleDropHost, VehicleDyingHost,
    VehicleDyingRequest, VehicleGround, VehicleHandleArray, VehicleMessageEffect,
    VehicleMessageError, VehicleNetwork, VehiclePositionStep, VehicleUpdateHost,
    VehicleUpdateReport, VehicleUpdateRequest, VehicleUpdateState, VehicleWreckPending,
    WakeParticle, CAPTURED_STATUS_TEXT, VEHICLE_COLLISION_PITCH, VEHICLE_COLLISION_SOUND,
    VEHICLE_HIT_FLASH_RADIUS,
};
pub use ai_unit::{AiUnitClass, AiUnitState, FamilyHandleEntry, UnitHelper482ff0};
pub use alien_ship::{
    AlienShipClearanceHost, AlienShipDescriptorContext, AlienShipDescriptorError,
    AlienShipDescriptorRequest, AlienShipInitializationRequest, AlienShipLifecycleEffect,
    AlienShipLifecycleError, AlienShipLifecycleHost, AlienShipLifecycleRequest,
    AlienShipMotionControls, AlienShipMotionError, AlienShipMotionRequest,
    AlienShipPersistentAudioError, AlienShipPickupError, AlienShipRouteProcessState,
    AlienShipState, AlienShipTailError, AlienShipTailRequest, RetainedAlienShipData,
};
pub use attack::{FamilyAttackError, FamilyAttackHost};
pub use avoidance::{
    FamilyAvoidanceError, FamilyAvoidanceHost, FamilyObstacleProbeHost, FamilyObstacleScanError,
};
pub use behavior_dispatch::{
    FamilyBehaviorDescriptor, FamilyBehaviorDispatchRequest, FamilyBehaviorError,
    FamilyBehaviorHost, FamilyBehaviorProfile, FamilyPeriodicProbeRequest, FamilyPeriodicRecord,
};
pub use collision_guard::{
    FamilyCollisionGuardError, FamilyCollisionGuardHost, FamilyCollisionGuardRequest,
};
pub use descriptor_attack_update::{
    FamilyAttackUpdateError, FamilyAttackUpdateHost, FamilyAttackUpdateRequest,
};
pub use descriptor_motion::{
    FamilyDescriptorScoreError, FamilyDescriptorScoreKind, FamilyDescriptorScoreRequest,
    FamilyDescriptorScoreRng,
};
pub use descriptor_object_target::{
    FamilyObjectTargetChangeError, FamilyObjectTargetChangeRequest, FamilyObjectTargetUpdateError,
};
pub use descriptor_points::{
    FamilyPointTargetChangeError, FamilyPointTargetChangeKind, FamilyPointTargetChangeRequest,
};
pub use descriptor_roam::{FamilyRoamUpdateError, FamilyRoamUpdateRequest};
pub use eye::{
    EyeDeathError, EyeDeathHost, EyeShot, EyeState, EyeTickRequest, EyeUpdateError, EyeUpdateHost,
    LinkedEyeMessage, LinkedEyeState, SpawnerMemberState, EYE_DEATH_CHILD, EYE_STALK_MODEL,
};
pub use family_actor_list_selection::FamilyActorListSelectionError;
pub use family_helper_history::{
    FamilyAttackUpdateServices, FamilyHelperHistoryError, FamilyHelperHistoryInputs,
    FamilyHelperHistoryRecord, FamilyHelperQueryRequest, FamilyHelperRecordRequest,
};
pub use family_selection::{
    FamilySelectionCandidate, FamilySelectionError, FamilySelectionHost, FamilySelectionRequest,
    FamilySelectionServices, FamilyTargetScanError, FamilyTargetScanOutputs,
    FamilyTargetScanRequest, FamilyTargetSelection, FamilyTargetTable, FamilyTargetTableError,
};
pub use family_targets::FamilyTargetSlot;
pub use family_update_services::{NativeFamilyUpdateError, NativeFamilyUpdateHost};
pub use ground_unit::{
    GroundUnitClass, GroundUnitInitializationRequest, GroundUnitMotionError,
    GroundUnitMotionRequest, GroundUnitState, RetainedActorAllocation,
};
pub use kinematics::{
    ActorAngularAxis, ActorAngularMotionRequest, ActorAngularMotionTable,
    ActorForwardMotionRequest, ActorForwardMotionTable, ActorLateralMotionRequest,
    ActorLateralMotionTable, ActorMotionError, ActorMotionTables,
};
pub(in crate::object_runtime) use objectives::ObjectivesRows;
pub use objectives::{ObjectivesError, ObjectivesRow, ObjectivesState, RetainedSpawnList};
pub use pership::{
    PershipAttackContext, PershipAttackError, PershipControlsError, PershipControlsRequest,
    PershipDyingEffect, PershipDyingError, PershipDyingHost, PershipDyingRequest,
    PershipMotionControls, PershipMotionError, PershipMotionHost, PershipMotionRequest,
    PershipPersistentAudioError,
};
pub use pership::{PershipInitializationRequest, PershipState, RetainedPershipData};
pub use physics::ActorPhysicsRequest;
pub use probe_miss::{FamilyTerrainProbeMissError, FamilyTerrainProbeMissHost};
pub use probe_unit::{ProbeUnitClass, ProbeUnitState};
pub use scientist::{
    ScientistDyingError, ScientistDyingHost, ScientistDyingRequest, ScientistGrantContext,
    ScientistGrantDifferenceError, ScientistGrantDifferenceRequest, ScientistGrantOwner,
    ScientistInitializationRequest, ScientistState,
};
pub use scientist_motion::{ScientistMotionError, ScientistMotionRequest, ScientistTerrainHost};
pub use scientist_tail::{ScientistTailError, ScientistTailProbeError, ScientistTailRequest};
pub use target_producers::{
    terrain_furniture_grant, FamilyGrantGridError, FamilyGrantGridHost,
    FamilyGrantGridPointRequest, FamilyRadiusScoreInput, FamilyTargetProducerError,
    FamilyTargetProducerHost, FamilyTargetProducerMode, FamilyTargetProducerRequest,
    FamilyTerrainGrantRequest, ScientistGrantGridRequest,
};
pub use terrain_probe::{
    FamilyTerrainProbeError, TerrainProbeAllocation, TerrainProbeCache, TerrainProbeError,
};
pub use tracked_tank::TrackedTankState;
pub use turret::{
    TurretRadiusBlock, TurretRadiusError, TurretRadiusOrigin, TurretRetirementError,
    TurretRetirementHost, TurretScanHost, TurretState, TurretTickRequest, TurretUpdateError,
    TurretUpdateHost,
};
pub use update_prefix::{
    ActorWaterDamage, ActorWaterPlane, FamilyUpdateClass, FamilyUpdateEffect, FamilyUpdateError,
    FamilyUpdateHost, FamilyUpdateProgress, FamilyUpdateRequest,
};
pub(crate) use walker::nemian_value;
pub use walker::WalkerState;
pub use walker_helper::{
    WalkerHelper, WalkerHelperChild, WalkerHelperChildClass, WalkerHelperClass,
};

/// Everything needed to build a derived actor: the base actor request and the values read from the
/// world.
#[derive(Clone, Copy, Debug)]
pub struct DerivedActorConstructionRequest<'a> {
    pub actor: ActorConstructionRequest<'a>,
    /// Signed H14/0 bytes +0E/+0F returned by 0048E120. Missing world data
    /// cannot be represented as a fabricated default range.
    pub world_mask_limits: [i8; 2],
}

/// The part of an actor that the derived-actor constructor (00425E60) adds
/// after the shared record: health ratio, behavior, targets, engagement
/// radius and sounds. The targets (+148, +154) and the behavior (+140) own
/// real resources. The engine sound (+168) is a process-qualified record
/// token. Fields the constructor leaves unwritten stay unknown (`None`) in
/// strict arenas: the allocation backing supplies a fresh target distance
/// (+14C) only, and the target status and secondary fields (+150, +158,
/// +15C) stay unknown until a real writer runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedActorState {
    pub class: DerivedActorClass,
    /// +138 (retail): health ratio * 100, published by `00426270`; vehicles use it differently.
    /// The constructor (00425E60) leaves it unwritten; 00426270 publishes the
    /// ratio (times 100, shifted right by 12).
    pub health_percent: Option<u32>,
    pub byte_13c: u8,
    pub byte_13d: Option<u8>,
    /// +140 (retail): the actor's behavior state.
    pub behavior: Option<ActorBehaviorState>,
    /// +144 (retail): signed delay between steps (physics mask `1F`); synced over the network.
    pub delay: i32,
    /// +148 (retail): primary target.
    pub target: Option<crate::object_runtime::NativeHeapRef>,
    /// +14C (retail): distance to the target, compared with `+164`.
    /// The constructor (00425E60) skips it. The fresh allocation backing is
    /// separate from later target geometry publications and never reseeds an
    /// existing actor.
    pub target_distance: Option<u32>,
    /// +150 (retail): target status count (3 or more means retarget).
    pub target_status: Option<u32>,
    /// +154 (retail): secondary target.
    pub secondary_target: Option<crate::object_runtime::NativeHeapRef>,
    /// +158 (retail): distance to the secondary target.
    /// The constructor (00425E60) leaves the secondary-target values unwritten.
    pub secondary_distance: Option<u32>,
    /// +15C (retail): set when the secondary target is beyond half the radius.
    pub secondary_far: Option<u32>,
    pub byte_160: u8,
    /// +164 (retail): engagement radius (2500 for the trucks).
    pub radius: i32,
    /// +168 (retail): looping engine sound.
    /// The constructor (00425E60) sets it to NULL; teardown follows the
    /// behavior (+140).
    pub engine_sound: Option<crate::process_sound::ProcessSoundRef>,
    /// +16C (retail): engine scale (zeroed without contact).
    /// The constructor (00425E60) leaves +16C and +170 unwritten; the walker's
    /// audio (424BF7, 424BFD) publishes both.
    pub engine_scale_a: Option<u32>,
    /// +170 (retail): engine scale (zeroed without contact).
    pub engine_scale_b: Option<u32>,
    pub word_174: Option<u32>,
    pub word_178: u16,
    pub word_17a: u16,
    /// +17C..+182 (retail): sound ids (`+182` is the death sound).
    pub sound_ids: Option<[u16; 4]>,
}

impl DerivedActorState {
    /// True when the target at +148 holds a native pointer.
    pub fn target_148_native_pointer_present(&self) -> bool {
        self.target.is_some()
    }
}

/// The concrete class above the common 00425E60 prefix. Classes 7 and 33
/// share `Base`; classes 11, 60 and 77 keep their own final-class state and
/// callbacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DerivedActorClass {
    /// A plain derived actor.
    Base,
    /// An AI unit (ground unit, scientist, alien ship or pership).
    AiUnit(Box<AiUnitState>),
    /// Class 11 (constructor 004014F0, table 0051F080): the gun turret.
    Turret(Box<TurretState>),
    /// Class 2 (constructor 004156E0, table 00520860): the player's ACAM vehicle.
    AcamVehicle(Box<AcamVehicleState>),
    /// Class 60 (constructor 00480800, table 00527DE8): the world's objective owner.
    Objectives(Box<ObjectivesState>),
    /// Class 77 (constructor 00407410, table 0051FBB0): an eye on a stalk, the base of class 79.
    Eye(Box<EyeState>),
}

/// The ways derived actor can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DerivedActorError {
    /// Derived actor ... is not the selector-2 vehicle.
    #[error("derived actor {0:?} is not the selector-2 vehicle")]
    NotAcamVehicle(ObjectId),
    /// Selector-2 admission requires the payload's maximum health for value.
    #[error("selector-2 admission requires the payload's maximum health for {0:?}")]
    MissingAcamVehicleHealth(ObjectId),
    /// Vehicle ... has no admitted +26C descriptor copy.
    #[error("vehicle {0:?} has no admitted +26C descriptor copy")]
    MissingAcamVehicleTable(ObjectId),
    /// Vehicle behavior owner ... has fewer than the 16 records 0046B110 writes.
    #[error("vehicle behavior owner {0:?} has fewer than the 16 records 0046B110 writes")]
    ShortVehicleBehavior(ObjectId),
    /// Derived actor ... is not scientist.
    #[error("derived actor {0:?} is not scientist")]
    NotScientist(ObjectId),
    /// Scientist payload lacks the 00468330 retained input.
    #[error("scientist payload lacks the 00468330 retained input")]
    MissingScientistPayload,
    /// Scientist postinitialization requires a resident terrain surface.
    #[error("scientist postinitialization requires a resident terrain surface")]
    MissingScientistTerrain,
    /// Passed up unchanged from `inf_formats::GrantClosureError`.
    #[error(transparent)]
    Grant(#[from] inf_formats::GrantClosureError),
    /// Derived actor ... is not walker.
    #[error("derived actor {0:?} is not walker")]
    NotWalker(ObjectId),
    /// Actor ... is not nemian.
    #[error("actor {0:?} is not nemian")]
    NotNemian(ObjectId),
    /// Derived actor ...'s +24 is not the family's 00424830.
    #[error("derived actor {0:?}'s +24 is not the family's 00424830")]
    NotFamilyUpdate424830(ObjectId),
    /// Walker payload lacks the 00425290 extension.
    #[error("walker payload lacks the 00425290 extension")]
    MissingWalkerPayload,
    /// Actor ... requires the unsupported walker helper replacement path.
    #[error("actor {0:?} requires the unsupported walker helper replacement path")]
    WalkerHelperReplacementBoundary(ObjectId),
    /// Derived actor ... is not tracked_tank.
    #[error("derived actor {0:?} is not tracked_tank")]
    NotTrackedTank(ObjectId),
    /// Actor payload lacks the 00423850 family extension.
    #[error("actor payload lacks the 00423850 family extension")]
    MissingGroundUnitPayload,
    /// Actor ... requires unimplemented family behavior-exit callbacks.
    #[error("actor {0:?} requires unimplemented family behavior-exit callbacks")]
    FamilyBehaviorBoundary(ObjectId),
    /// Derived actor ... is not pership.
    #[error("derived actor {0:?} is not pership")]
    NotPership(ObjectId),
    /// Selector-34 payload lacks the 00433C00 retained input.
    #[error("selector-34 payload lacks the 00433C00 retained input")]
    MissingPershipPayload,
    /// Selector-34 terrain floor requires a resident terrain surface.
    #[error("selector-34 terrain floor requires a resident terrain surface")]
    MissingPershipTerrain,
    /// Derived actor ... is not alien ship.
    #[error("derived actor {0:?} is not alien ship")]
    NotAlienShip(ObjectId),
    /// Selector-35 payload lacks the 0043D1C0 extension.
    #[error("selector-35 payload lacks the 0043D1C0 extension")]
    MissingAlienShipPayload,
    /// Actor ... requires an initialized position.
    #[error("actor {0:?} requires an initialized position")]
    MissingPosition(ObjectId),
    /// Passed up unchanged from `crate::object_runtime::RuntimeAllocationError`.
    #[error(transparent)]
    Allocation(#[from] crate::object_runtime::RuntimeAllocationError),
    /// Derived actor ... is not turret.
    #[error("derived actor {0:?} is not turret")]
    NotTurret(ObjectId),
    /// Derived actor ... is not eye.
    #[error("derived actor {0:?} is not eye")]
    NotEye(ObjectId),
    /// Derived actor ... is not linked eye.
    #[error("derived actor {0:?} is not linked eye")]
    NotLinkedEye(ObjectId),
    /// Derived actor ... is not spawner member.
    #[error("derived actor {0:?} is not spawner member")]
    NotSpawnerMember(ObjectId),
    /// Passed up unchanged from `ActorConstructionError`.
    #[error(transparent)]
    Handles(#[from] ActorConstructionError),
    /// Derived actor payload lacks the 00426C10 extension.
    #[error("derived actor payload lacks the 00426C10 extension")]
    MissingPayload,
    /// Derived actor ... has no initialized guard byte at +13D.
    #[error("derived actor {0:?} has no initialized guard byte at +13D")]
    MissingGuardMode(ObjectId),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
}

impl ObjectArena {
    /// The `DerivedActorState` of this object, or an error if the object is not of this kind.
    pub fn derived_actor(&self, object: ObjectId) -> Result<&DerivedActorState, ObjectError> {
        match &self.actor(object)?.extension {
            ActorExtension::Derived(state) => Ok(state),
            _ => Err(ObjectError::NotDerivedActor(object)),
        }
    }

    // Captured source+10 mutates retained +140 through the same arena owner.
    // Keep this loan inside object_runtime; scene callers cannot bypass it.
    pub(in crate::object_runtime) fn derived_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut DerivedActorState, ObjectError> {
        match &mut self.actor_mut(object)?.extension {
            ActorExtension::Derived(state) => Ok(state),
            _ => Err(ObjectError::NotDerivedActor(object)),
        }
    }

    /// 00425E60. Host preflight failures occur before publication/RNG. A
    /// successful constructor consumes exactly one draw even for equal limits
    /// or a nonpositive computed count; no private actor RNG is introduced.
    pub fn allocate_derived_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_actor(request.actor)?;
        let random = name_entry_rng_next(rng) as u16;
        let [low, high] = request.world_mask_limits.map(i32::from);
        let count = i32::from(((i32::from(random) * (high - low)) >> 15) as i16) + low;
        // Native loops with x86 masked shifts and ORs their low WORDs. Once
        // the first sixteen iterations have run, later iterations add nothing.
        let mask = if count <= 0 {
            0
        } else if count >= 16 {
            u16::MAX
        } else {
            (1_u16 << count) - 1
        };
        let target_distance = self
            .actor_allocation
            .initial_dword(ActorAllocationDwordCarry::Derived14c);
        let target_status = self
            .actor_allocation
            .initial_dword(ActorAllocationDwordCarry::Derived150);
        let actor = self.actor_mut(object)?;
        actor.team = 1;
        actor.extension = ActorExtension::Derived(Box::new(DerivedActorState {
            class: DerivedActorClass::Base,
            health_percent: None,
            byte_13c: 0,
            byte_13d: None,
            behavior: None,
            delay: 0,
            target: None,

            target_distance,
            target_status,
            secondary_target: None,
            secondary_distance: None,
            secondary_far: None,
            byte_160: 0,
            radius: 2500,
            engine_sound: None,
            engine_scale_a: None,
            engine_scale_b: None,
            word_174: None,
            word_178: mask,
            word_17a: 0,
            sound_ids: None,
        }));
        self.owned_mut(object)?.state.base.dirty_word |= 2;
        Ok(object)
    }

    /// 00426BF0: final virtual context initializer first, then 00426C10's
    /// shared actor payload followed by its own extension. Missing typed data
    /// is a portable preflight error, not a native partial-read result.
    pub fn initialize_derived_actor(
        &mut self,
        object: ObjectId,
        request: ActorInitializationRequest<'_>,
        runtime: &ResidentRuntime,
        math: &NativeBasisMath,
    ) -> Result<(), DerivedActorError> {
        self.derived_actor(object)?;
        let payload = request
            .payload
            .derived
            .as_ref()
            .ok_or(DerivedActorError::MissingPayload)?;
        self.initialize_actor(object, request, runtime, math)?;
        let state = self.derived_actor_mut(object)?;
        state.byte_13d =
            Some(payload.byte_44.value | if payload.word_48.value != 0 { 0x80 } else { 0 });
        state.radius = i32::from(payload.signed_word_4a.value);
        state.word_174 = Some(payload.word_4c.value);
        state.sound_ids = Some(payload.sound_bindings.map(|value| value.raw.value));
        Ok(())
    }

    /// 00426C80 runs before any suffix command. Values outside low-seven-bit
    /// range 1..13 accept without replacing previous +140 custody.
    pub fn admit_derived_actor(&mut self, object: ObjectId) -> Result<bool, DerivedActorError> {
        let mode = self
            .derived_actor(object)?
            .byte_13d
            .ok_or(DerivedActorError::MissingGuardMode(object))?;
        let base = &self.object(object)?.base;
        if let Some(behavior) = build_actor_behavior(mode, base.flags, self.actor(object)?.team) {
            self.teardown_actor_behavior(
                object,
                &mut crate::object_runtime::SoundTeardownService::RequiredAtReach,
            )?;
            self.derived_actor_mut(object)?.behavior = Some(behavior);
        }
        Ok(true)
    }

    /// 00426030. A derived target records the actual wrapper; shared commands
    /// still execute the existing 0047ADA0 owner and preserve lazy operands.
    pub fn apply_derived_actor_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        self.derived_actor(object)?;
        if !matches!(
            command.target,
            InstanceCommandTarget::DerivedActor
                | InstanceCommandTarget::AiUnit
                | InstanceCommandTarget::GroundUnit
                | InstanceCommandTarget::Constructor(
                    6 | 7 | 9 | 10 | 11 | 12 | 21 | 33 | 34 | 35 | 36 | 60 | 77 | 79 | 80
                )
        ) {
            return Err(ActorCommandError::WrongTarget);
        }
        if command.code.value <= 15 {
            return self.apply_actor_command(object, command, context);
        }
        match (command.code.value, &command.payload) {
            (16, InstanceCommandPayload::NoPayloadRead) => {}
            (17, InstanceCommandPayload::ActorWord164(value)) => {
                self.derived_actor_mut(object)?.radius = i32::from(value.value);
            }
            (18, InstanceCommandPayload::ActorNegatedDword144(value)) => {
                let value = (value.value as i32).wrapping_neg();
                self.derived_actor_mut(object)?.delay = value;
                if value != 0 {
                    self.owned_mut(object)?.state.base.flags |= 0x0420_0000;
                }
            }
            (16..=18, _) => return Err(ActorCommandError::Payload(command.code.value)),
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod native_tests;
#[cfg(test)]
mod tests;
