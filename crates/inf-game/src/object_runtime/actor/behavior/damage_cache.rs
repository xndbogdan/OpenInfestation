//! 0048D820's shared damage cache. Row address selection is captured before
//! candidate admission and survives synchronous creation/query/deletion calls.
//! The enclosing 00429CB0 gate composes this owner; lower factories and
//! complete actor update attachment remain separate services.

use thiserror::Error;

use super::ActorBehaviorTable;
use crate::object_runtime::{ActorDamagePacket, ActorHandle, ObjectArena, ObjectError, ObjectId};
use crate::process_particles::factories::ParticleFactoryProcessState;
use crate::world_furniture_effect::{resisted_effect_damage, DamageResistance};

mod initialization;
mod packets;
mod particle_adapter;
pub(super) mod storage;
pub use particle_adapter::{
    BehaviorActorResourceRequest, BehaviorComponentPacketSourceRequest, BehaviorParticleAdapter,
    BehaviorParticleAdapterError, BehaviorParticleCreationSources, BehaviorParticleEffectRequest,
    BehaviorParticleServiceContext, BehaviorParticleServices,
};
pub use storage::{BehaviorCacheStorageError, ProcessActorBehaviorTables};

/// Live process operands shared with particle factories. The cache owns no
/// duplicate 0054E894 scalar, and no callback requires a final synchronization.
pub struct BehaviorPredicateContext<'a> {
    pub tables: &'a mut ProcessActorBehaviorTables,
    pub process: &'a mut ParticleFactoryProcessState,
    pub rng: &'a mut u32,
}

/// Which behaviour-table row an actor's weapon test reads: a row at a shared address, or a copy
/// stored inside the actor itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorRowSelection {
    /// A row at a fixed address shared by every actor.
    SharedAddress {
        address: u32,
    },
    /// Native +26C is inline storage; its owner and byte offset identify it,
    /// independently of the Rust Box used to retain the copied DWORDs.
    VehicleCopy {
        owner: ObjectId,
        byte_offset: i32,
    },
}

impl BehaviorRowSelection {
    /// Picks the row for a table, the row index and the owning actor; indexed rows are 44 bytes
    /// apart.
    pub fn from_table(table: ActorBehaviorTable, index: u8, owner: ObjectId) -> Self {
        let offset = i32::from(index as i8).wrapping_mul(44);
        if table == ActorBehaviorTable::AcamVehicleCopy {
            Self::VehicleCopy {
                owner,
                byte_offset: offset,
            }
        } else {
            Self::SharedAddress {
                address: (table as u32).wrapping_add(offset as u32),
            }
        }
    }
}

/// A request to test a candidate target against a behaviour row: the row and the optional candidate
/// actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviorPredicateRequest {
    pub selection: BehaviorRowSelection,
    /// A nonnull candidate is not dereferenced until the ready-cache tail.
    pub candidate: Option<ObjectId>,
}

/// Which of the two damage packets a behaviour reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorPacketSlot {
    /// The first packet.
    First,
    /// The second packet.
    Second,
}

impl BehaviorPacketSlot {
    fn offset(self) -> u32 {
        match self {
            Self::First => 0x24,
            Self::Second => 0x28,
        }
    }
}

/// What the behaviour code asks to create: a particle through its factory, or an actor from a
/// resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorCreationRequest {
    /// Create a particle through the retail particle-factory callback.
    ParticleFactory {
        callback: u32,
        context_word: u32,
        null_handle: ActorHandle,
        scratch_bytes: [Option<u8>; 8],
    },
    /// Create an actor from a resource number.
    ActorResource {
        resource: i16,
        null_handle: ActorHandle,
        scratch_bytes: [Option<u8>; 8],
    },
}

/// Something a behaviour created for the duration of the test: a particle or an actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorTemporary<P> {
    /// A temporary particle.
    Particle(P),
    /// A temporary actor.
    Actor(ObjectId),
}

/// Which component a behaviour query reads: the actor's +18 link, or one of its +6C / +68
/// components.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorComponentQuery<C> {
    /// The actor's +18 link.
    Actor18(ObjectId),
    /// The +6C component.
    Component6c(C),
    /// The +68 component.
    Component68(C),
}

/// Where a packet to copy comes from: a particle's packet pointer, or one field of a component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorPacketSourceRequest<P, C> {
    /// A packet read through a particle pointer, choosing the first or second packet.
    ParticlePointer {
        particle: P,
        slot: BehaviorPacketSlot,
    },
    /// The component's channel field (+148).
    Channel148(C),
    /// The component's strength field (+146).
    Strength146(C),
    /// The component's complete packet (+13E).
    Complete13e(C),
}

/// Available source data can carry unknown bytes. Copying them preserves
/// custody; it does not consume their numeric interpretation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorPacketCopy {
    /// All four packet bytes.
    Full([Option<u8>; 4]),
    /// One packet byte.
    Byte(Option<u8>),
    /// Two packet bytes (one word).
    Word([Option<u8>; 2]),
}

impl From<ActorDamagePacket> for BehaviorPacketCopy {
    fn from(packet: ActorDamagePacket) -> Self {
        let [low, high] = packet.strength.to_le_bytes();
        Self::Full([Some(low), Some(high), Some(packet.channel), packet.byte_03])
    }
}

/// What the damage-cache behaviour code needs from the game: the particle and component handles it
/// keeps, and the services to create temporaries and read components.
pub trait BehaviorPredicateHost {
    /// The error type these services fail with.
    type Error;
    /// Real allocation/component identities retained by the lower owner.
    type Particle: Copy;
    /// The game's handle for a behaviour component.
    type Component: Copy;

    /// Original factory or 00460310 arguments. Scratch is uninitialized;
    /// lower services must not silently replace its unknown bytes with zero.
    /// None is actual allocation null; unavailable services return an error.
    fn create(
        &mut self,
        arena: &mut ObjectArena,
        context: &mut BehaviorPredicateContext<'_>,
        request: BehaviorCreationRequest,
    ) -> Result<Option<BehaviorTemporary<Self::Particle>>, Self::Error>;
    /// Looks up one of the actor's components.
    fn query_component(
        &mut self,
        arena: &mut ObjectArena,
        context: &mut BehaviorPredicateContext<'_>,
        request: BehaviorComponentQuery<Self::Component>,
    ) -> Result<Option<Self::Component>, Self::Error>;
    /// Pure reached pointer/data reads. The second particle source is read
    /// after the first copy. None denotes its actual null source pointer;
    /// absent source storage instead fails. Unknown copied bytes are retained.
    fn packet_source(
        &mut self,
        arena: &ObjectArena,
        context: &BehaviorPredicateContext<'_>,
        request: BehaviorPacketSourceRequest<Self::Particle, Self::Component>,
    ) -> Result<Option<BehaviorPacketCopy>, Self::Error>;
    /// Required deleting virtual +00(1), including mutable effects. Errors do
    /// not trigger an invented cleanup or release the token automatically.
    fn delete_particle(
        &mut self,
        arena: &mut ObjectArena,
        context: &mut BehaviorPredicateContext<'_>,
        particle: Self::Particle,
        flags: u32,
    ) -> Result<(), Self::Error>;
}

/// The ways behavior predicate can fail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BehaviorPredicateError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `BehaviorCacheStorageError`.
    #[error(transparent)]
    Storage(#[from] BehaviorCacheStorageError),
    /// Actor ... has no current behavior allocation.
    #[error("actor {0:?} has no current behavior allocation")]
    MissingBehavior(ObjectId),
    /// Required process null 0054E894 is unavailable at address.
    #[error("required process null 0054E894 is unavailable at {address:08X}")]
    MissingProcessNull { address: u32 },
    /// Required behavior service failed at address: error.
    #[error("required behavior service failed at {address:08X}: {error}")]
    Host { address: u32, error: E },
    /// Behavior service returned a different temporary class at address.
    #[error("behavior service returned a different temporary class at {address:08X}")]
    TemporaryClass { address: u32 },
    /// Behavior source does not match its reached packet-copy phase at address.
    #[error("behavior source does not match its reached packet-copy phase at {address:08X}")]
    PacketSource { address: u32 },
    /// Candidate actor channel lies outside its retained +A4 table.
    #[error("candidate {actor:?} channel {channel} lies outside its retained +A4 table")]
    UnsupportedChannel { actor: ObjectId, channel: u8 },
}

impl ObjectArena {
    /// Reads which behaviour row this actor uses, from its behaviour table setting.
    pub fn actor_behavior_row_selection(
        &self,
        owner: ObjectId,
    ) -> Result<BehaviorRowSelection, BehaviorPredicateError<std::convert::Infallible>> {
        let behavior = self
            .actor_behavior_storage(owner)?
            .as_ref()
            .ok_or(BehaviorPredicateError::MissingBehavior(owner))?;
        Ok(BehaviorRowSelection::from_table(
            behavior.table_14,
            behavior.byte_10,
            owner,
        ))
    }

    /// Tests whether a candidate actor passes a behaviour row's damage conditions, creating and
    /// releasing the temporaries retail creates.
    pub fn test_behavior_damage_candidate<H: BehaviorPredicateHost>(
        &mut self,
        request: BehaviorPredicateRequest,
        context: &mut BehaviorPredicateContext<'_>,
        host: &mut H,
    ) -> Result<bool, BehaviorPredicateError<H::Error>> {
        let row = request.selection;
        let Some(candidate) = request.candidate else {
            return Ok(false);
        };
        if storage::read_row_byte(self, context.tables, row, 0x22)? == 0 {
            initialization::CacheInitialization {
                arena: self,
                context,
                host,
                row,
            }
            .initialize()?;
        }
        if storage::read_row_byte(self, context.tables, row, 0x22)? == 0 {
            return Ok(true);
        }
        for slot in [BehaviorPacketSlot::First, BehaviorPacketSlot::Second] {
            // Actual candidate+A4 precedes packet channel/strength reads.
            let responses = self.actor(candidate)?.damage_responses();
            let channel = storage::read_row_byte(self, context.tables, row, slot.offset() + 2)?;
            let strength = storage::read_row_word(self, context.tables, row, slot.offset())? as i16;
            let &(threshold, multiplier) = responses.get(usize::from(channel)).ok_or(
                BehaviorPredicateError::UnsupportedChannel {
                    actor: candidate,
                    channel,
                },
            )?;
            if resisted_effect_damage(
                strength,
                DamageResistance {
                    threshold,
                    multiplier,
                },
                0,
            ) != 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod native_receipts;
#[cfg(test)]
mod tests;
