//! Shared 00424280/00424590 dying state, with the actual walker and
//! tracked tank virtual wrappers. Lower services retain the live actor and RNG.

mod audio;
mod entry;
mod stage;
mod update;

#[cfg(test)]
mod native_receipts;
#[cfg(test)]
mod vehicle_unit_tests;

use crate::{
    object_runtime::{
        ActorHandle, ActorStateChangeRequest, DerivedActorError, ObjectArena, ObjectError,
        ObjectId, TargetNullHandleSource,
    },
    process_particles::births::ParticleBurst,
};
use inf_formats::native_basis::NativeBasis;
use thiserror::Error;

/// One call into a family actor's dying behaviour: a change of state, an update tick or a stage
/// change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyDyingRequest {
    /// Enter or leave the dying behaviour.
    Change { entering: u32 },
    /// Update the dying behaviour for the elapsed microseconds.
    Update { microseconds: u32 },
    /// Enter or leave the current dying stage.
    Stage { entering: u32 },
}

/// A sound request made while a family actor dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyDyingAudio {
    /// Play a one-shot sound with the given volume and pitch.
    OneShot { sound: i32, volume: u32, pitch: u32 },
    /// Create a persistent sound with the given volume and pitch.
    CreatePersistent { sound: u32, volume: u32, pitch: u32 },
    /// Change the volume and pitch of the persistent sound.
    UpdatePersistent { volume: u32, pitch: u32 },
    /// Stop the persistent sound.
    StopPersistent,
}

/// Each case denotes a real reached service. Actor-relative positions and
/// sound ownership are read by that service; stack burst/pickup values are
/// captured here at their original producer instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyDyingEffect {
    /// Refresh the model.
    RefreshModel,
    /// A burst of particles.
    Burst(ParticleBurst),
    /// A radius effect read from a data block.
    Radius {
        block_address: u32,
        source: ActorHandle,
    },
    /// A camera effect of the given strength.
    CameraEffect {
        strength: u32,
        argument: u32,
    },
    /// A sound request.
    Audio(FamilyDyingAudio),
    /// The status visual, advanced by the elapsed microseconds.
    StatusVisual {
        microseconds: u32,
    },
    /// A request to change the actor's state.
    ChangeState(ActorStateChangeRequest),
    /// Drop a pickup at the given position.
    Pickup {
        position: [u16; 3],
        kind: u32,
        value: u16,
    },
    /// Attach a spawned actor to this one.
    AttachSpawnedActor {
        child: ObjectId,
    },
    /// The child left by a tracked tank.
    TrackedTankChild,
    /// A child spawned for a dying stage, from a resource.
    StageChild {
        resource: u32,
        position: [u16; 3],
    },
    /// A trail effect of the given kind.
    Trail {
        kind: u32,
        velocity: [u16; 3],
        flags: u32,
    },
}

/// A request to spawn an actor while dying: the resource and the position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyDyingSpawnRequest {
    pub resource: u32,
    pub position: [u16; 3],
    pub source: ActorHandle,
}

/// What the dying behaviour needs from the game: effects, sound and spawns.
pub trait FamilyDyingHost: TargetNullHandleSource {
    /// The error type these services fail with.
    type Error;

    /// The actual +244 timer table and the mutable process scalar globals.
    fn read_dword(&mut self, address: u32) -> Result<u32, Self::Error>;
    /// Actual virtual +138. Production dispatches FamilyDyingRequest::Stage
    /// on the same host; this boundary permits native callback mutations.
    fn stage_change(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        entering: u32,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
    /// Produces a dying effect for the actor.
    fn effect(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
        effect: FamilyDyingEffect,
        rng: &mut u32,
    ) -> Result<(), Self::Error>;
    /// True when this sound is loaded.
    fn sound_present(&mut self, sound: i16) -> Result<bool, Self::Error>;
    /// Actual 0046B030 player lookup, only reached by the spawn-count branch.
    fn player_position(&mut self, arena: &mut ObjectArena)
        -> Result<Option<[u16; 3]>, Self::Error>;
    /// 00460310 with NULL command/rotation, placement -1 and mode zero.
    fn create_death_object(
        &mut self,
        arena: &mut ObjectArena,
        request: FamilyDyingSpawnRequest,
        rng: &mut u32,
    ) -> Result<Option<ObjectId>, Self::Error>;
    /// Resolves a spawned actor reference to a live actor.
    fn resolve_spawned_actor(
        &mut self,
        arena: &mut ObjectArena,
        object: ObjectId,
    ) -> Result<Option<ObjectId>, Self::Error>;
    /// Actual +48; its returned basis is copied by the pickup producer.
    fn actor_basis(
        &mut self,
        arena: &mut ObjectArena,
        actor: ObjectId,
    ) -> Result<NativeBasis, Self::Error>;
    /// 00491D10 on a stack float vector with the indicated startup axis.
    fn rotate_pickup_vector(
        &mut self,
        vector: &mut [u32; 3],
        axis_address: u32,
        angle: u32,
    ) -> Result<(), Self::Error>;
}

/// The ways family dying can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FamilyDyingError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Dying actor requires +offset at address.
    #[error("dying actor {actor:?} requires +{offset:X} at {address:08X}")]
    RequiredField {
        actor: ObjectId,
        offset: u16,
        address: u32,
    },
    /// Dying actor spawn requires current process NULL at00424508/23.
    #[error("dying actor spawn requires current process NULL at00424508/23")]
    MissingProcessNull,
    /// Dying service at address failed: error.
    #[error("dying service at {address:08X} failed: {error}")]
    Service { address: u32, error: E },
    /// Dying arithmetic division trap at address.
    #[error("dying arithmetic division trap at {address:08X}")]
    Division { address: u32 },
}

fn service<E>(address: u32, error: E) -> FamilyDyingError<E> {
    FamilyDyingError::Service { address, error }
}

impl ObjectArena {
    /// Runs one call (change, update or stage) of a family actor's dying behaviour and returns the
    /// effects it produced.
    pub fn run_family_dying<H: FamilyDyingHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        request: FamilyDyingRequest,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), FamilyDyingError<H::Error>> {
        match request {
            FamilyDyingRequest::Change { entering } => {
                self.family_dying_entry(actor, entering, host, rng)
            }
            FamilyDyingRequest::Update { microseconds } => {
                self.family_dying_update(actor, microseconds, host, rng)
            }
            FamilyDyingRequest::Stage { entering } => {
                self.family_dying_stage(actor, entering, host, rng)
            }
        }
    }

    fn dying_position<E>(
        &self,
        actor: ObjectId,
        address: u32,
    ) -> Result<[u16; 3], FamilyDyingError<E>> {
        self.object(actor)?
            .base
            .position_words
            .ok_or(FamilyDyingError::RequiredField {
                actor,
                offset: 0x32,
                address,
            })
    }

    fn dying_effect<H: FamilyDyingHost + ?Sized>(
        &mut self,
        actor: ObjectId,
        effect: FamilyDyingEffect,
        address: u32,
        host: &mut H,
        rng: &mut u32,
    ) -> Result<(), FamilyDyingError<H::Error>> {
        host.effect(self, actor, effect, rng)
            .map_err(|error| service(address, error))
    }
}

fn burst(
    position: [u16; 3],
    debris_count: u16,
    central_type: u32,
    debris_types: [u32; 2],
) -> ParticleBurst {
    ParticleBurst {
        debris_count,
        position,
        placement_radius: 20,
        central_type,
        debris_types,
        speed: 8,
        flags: 0,
    }
}
