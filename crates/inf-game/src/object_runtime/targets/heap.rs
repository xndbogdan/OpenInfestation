//! Retained native actor-service allocations. The portable reservation policy
//! owns real fallible backing; it does not reproduce511708 new-handler cadence,
//! Windows heap address/reuse history or unknown payload bytes.
use super::{NativeTarget, NativeTargetClass};
use crate::object_runtime::ObjectId;
use std::mem::MaybeUninit;
use thiserror::Error;

/// A reference to one entry of the actor service heap, tied to its arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NativeHeapRef {
    arena: u64,
    serial: u64,
}

/// The eight DWORDs of a 0048D0D0 allocation. Float bits remain exact across
/// queue custody and the later 0048CDB0 direction adjustment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeWeaponFireNode {
    pub direction_bits: [u32; 3],
    pub compensation: i32,
    pub group: u32,
    pub selection: u32,
    pub speed_scale: u32,
    pub next: Option<NativeHeapRef>,
}

/// What kind of thing an actor service allocation holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorServiceResourceKind {
    /// A target of the given class.
    Target(NativeTargetClass),
    ///427640: vtable520F2C and the actual actor pointer, eight bytes.
    FamilyRadiusScoreInput,
    /// A weapon fire node.
    WeaponFireNode,
}
impl ActorServiceResourceKind {
    /// How many bytes an allocation of this kind takes.
    pub fn allocation_bytes(self) -> usize {
        match self {
            Self::Target(class) => class.allocation_bytes() as usize,
            Self::FamilyRadiusScoreInput => 8,
            Self::WeaponFireNode => 32,
        }
    }
}
/// A request to allocate one actor service resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorServiceAllocationRequest {
    pub kind: ActorServiceResourceKind,
}
/// How the actor service heap allocates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorServiceAllocationPolicy {
    /// A portable heap that can fail, standing in for retail's actor heap.
    PortableFallibleActorHeapApproximation,
}
/// What an actor service entry holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorServiceResourceState {
    /// Allocated but not yet built.
    Pending,
    /// A built target.
    Target(NativeTarget),
    /// An actor's input to the family radius score.
    FamilyRadiusScoreInput { actor: ObjectId },
    /// A weapon fire node.
    WeaponFireNode(NativeWeaponFireNode),
    /// Released.
    Released,
}
/// The ways actor service heap can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ActorServiceHeapError {
    /// Actor-service allocation belongs to another arena (the underlying error is carried along).
    #[error("actor-service allocation belongs to another arena: {0:?}")]
    Foreign(NativeHeapRef),
    /// Actor-service allocation identity is absent (the underlying error is carried along).
    #[error("actor-service allocation identity is absent: {0:?}")]
    Unknown(NativeHeapRef),
    /// Actor-service allocation was released (the underlying error is carried along).
    #[error("actor-service allocation was released: {0:?}")]
    Released(NativeHeapRef),
    /// Actor-service allocation constructor is incomplete (the underlying error is carried along).
    #[error("actor-service allocation constructor is incomplete: {0:?}")]
    Pending(NativeHeapRef),
    /// Actor-service allocation has another resource kind (the underlying error is carried along).
    #[error("actor-service allocation has another resource kind: {0:?}")]
    Kind(NativeHeapRef),
    /// Actor-service allocation was already constructed (the underlying error is carried along).
    #[error("actor-service allocation was already constructed: {0:?}")]
    Constructed(NativeHeapRef),
    /// Actor-service identity counter exhausted.
    #[error("actor-service identity counter exhausted")]
    IdentityExhausted,
    /// Supplied actor-service allocation failure value.
    #[cfg(test)]
    #[error("supplied actor-service allocation failure {0}")]
    FixtureFailure(u32),
}
#[derive(Clone, Debug)]
struct Entry {
    kind: ActorServiceResourceKind,
    state: ActorServiceResourceState,
    ///Kept until explicit release. Never read or used as a zero initializer.
    backing: Option<Vec<MaybeUninit<u8>>>,
}
/// The heap of resources actors allocate while they run, such as targets and weapon fire nodes.
#[derive(Clone, Debug)]
pub struct ActorServiceHeap {
    arena: u64,
    policy: ActorServiceAllocationPolicy,
    entries: Vec<Entry>,
    #[cfg(test)]
    script: std::collections::VecDeque<FixtureActorServiceAllocation>,
    #[cfg(test)]
    attempts: Vec<ActorServiceResourceKind>,
    #[cfg(test)]
    release_failure: Option<u32>,
    #[cfg(test)]
    releases: Vec<NativeHeapRef>,
}
/// What a scripted test allocation should do.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureActorServiceAllocation {
    /// Allocate normally.
    Allocate,
    /// Return null.
    Null,
    /// Fail with this code.
    Error(u32),
}
impl ActorServiceHeap {
    pub(crate) fn new(arena: u64, policy: ActorServiceAllocationPolicy) -> Self {
        Self {
            arena,
            policy,
            entries: Vec::new(),
            #[cfg(test)]
            script: Default::default(),
            #[cfg(test)]
            attempts: Vec::new(),
            #[cfg(test)]
            release_failure: None,
            #[cfg(test)]
            releases: Vec::new(),
        }
    }
    /// Allocates one actor service resource.
    pub fn allocate(
        &mut self,
        request: ActorServiceAllocationRequest,
    ) -> Result<Option<NativeHeapRef>, ActorServiceHeapError> {
        #[cfg(test)]
        {
            self.attempts.push(request.kind);
            match self.script.pop_front() {
                Some(FixtureActorServiceAllocation::Null) => return Ok(None),
                Some(FixtureActorServiceAllocation::Error(code)) => {
                    return Err(ActorServiceHeapError::FixtureFailure(code))
                }
                Some(FixtureActorServiceAllocation::Allocate) | None => {}
            }
        }
        match self.policy {
            ActorServiceAllocationPolicy::PortableFallibleActorHeapApproximation => {}
        }
        let serial = u64::try_from(self.entries.len())
            .ok()
            .and_then(|index| index.checked_add(1))
            .ok_or(ActorServiceHeapError::IdentityExhausted)?;
        //Metadata is secured before any payload reservation can be lost.
        if self.entries.try_reserve(1).is_err() {
            return Ok(None);
        }
        let mut backing = Vec::<MaybeUninit<u8>>::new();
        let bytes = request.kind.allocation_bytes();
        if backing.try_reserve_exact(bytes).is_err() {
            return Ok(None);
        }
        backing.resize_with(bytes, MaybeUninit::uninit);
        self.entries.push(Entry {
            kind: request.kind,
            state: ActorServiceResourceState::Pending,
            backing: Some(backing),
        });
        Ok(Some(NativeHeapRef {
            arena: self.arena,
            serial,
        }))
    }
    fn entry(&self, reference: NativeHeapRef) -> Result<&Entry, ActorServiceHeapError> {
        if reference.arena != self.arena {
            return Err(ActorServiceHeapError::Foreign(reference));
        }
        let index = reference
            .serial
            .checked_sub(1)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or(ActorServiceHeapError::Unknown(reference))?;
        self.entries
            .get(index)
            .ok_or(ActorServiceHeapError::Unknown(reference))
    }
    fn entry_mut(&mut self, reference: NativeHeapRef) -> Result<&mut Entry, ActorServiceHeapError> {
        self.entry(reference)?;
        Ok(&mut self.entries[(reference.serial - 1) as usize])
    }
    /// The state of one entry.
    pub fn state(
        &self,
        reference: NativeHeapRef,
    ) -> Result<ActorServiceResourceState, ActorServiceHeapError> {
        Ok(self.entry(reference)?.state)
    }
    /// How many bytes were requested for one entry.
    pub fn requested_bytes(
        &self,
        reference: NativeHeapRef,
    ) -> Result<usize, ActorServiceHeapError> {
        Ok(self.entry(reference)?.kind.allocation_bytes())
    }
    /// How many bytes the entry holds now.
    pub fn retained_bytes(&self, reference: NativeHeapRef) -> Result<usize, ActorServiceHeapError> {
        Ok(self.entry(reference)?.backing.as_ref().map_or(0, Vec::len))
    }
    /// Builds a target in an allocated entry.
    pub fn construct_target(
        &mut self,
        reference: NativeHeapRef,
        data: NativeTarget,
    ) -> Result<(), ActorServiceHeapError> {
        let entry = self.entry_mut(reference)?;
        if entry.state == ActorServiceResourceState::Released {
            return Err(ActorServiceHeapError::Released(reference));
        }
        if entry.kind != ActorServiceResourceKind::Target(data.class()) {
            return Err(ActorServiceHeapError::Kind(reference));
        }
        if entry.state != ActorServiceResourceState::Pending {
            return Err(ActorServiceHeapError::Constructed(reference));
        }
        entry.state = ActorServiceResourceState::Target(data);
        Ok(())
    }
    /// The target held in an entry.
    pub fn target(&self, reference: NativeHeapRef) -> Result<NativeTarget, ActorServiceHeapError> {
        match self.entry(reference)?.state {
            ActorServiceResourceState::Target(data) => Ok(data),
            ActorServiceResourceState::Pending => Err(ActorServiceHeapError::Pending(reference)),
            ActorServiceResourceState::Released => Err(ActorServiceHeapError::Released(reference)),
            _ => Err(ActorServiceHeapError::Kind(reference)),
        }
    }
    /// Writes a target into an entry.
    pub fn write_target(
        &mut self,
        reference: NativeHeapRef,
        data: NativeTarget,
    ) -> Result<(), ActorServiceHeapError> {
        if self.target(reference)?.class() != data.class() {
            return Err(ActorServiceHeapError::Kind(reference));
        }
        self.entry_mut(reference)?.state = ActorServiceResourceState::Target(data);
        Ok(())
    }
    /// Builds a radius score input in an entry.
    pub fn construct_radius_score_input(
        &mut self,
        reference: NativeHeapRef,
        actor: ObjectId,
    ) -> Result<(), ActorServiceHeapError> {
        let entry = self.entry_mut(reference)?;
        if entry.state == ActorServiceResourceState::Released {
            return Err(ActorServiceHeapError::Released(reference));
        }
        if entry.kind != ActorServiceResourceKind::FamilyRadiusScoreInput {
            return Err(ActorServiceHeapError::Kind(reference));
        }
        if entry.state != ActorServiceResourceState::Pending {
            return Err(ActorServiceHeapError::Constructed(reference));
        }
        entry.state = ActorServiceResourceState::FamilyRadiusScoreInput { actor };
        Ok(())
    }
    /// The actor a radius score input stands for.
    pub fn radius_score_actor(
        &self,
        reference: NativeHeapRef,
    ) -> Result<ObjectId, ActorServiceHeapError> {
        match self.entry(reference)?.state {
            ActorServiceResourceState::FamilyRadiusScoreInput { actor } => Ok(actor),
            ActorServiceResourceState::Pending => Err(ActorServiceHeapError::Pending(reference)),
            ActorServiceResourceState::Released => Err(ActorServiceHeapError::Released(reference)),
            _ => Err(ActorServiceHeapError::Kind(reference)),
        }
    }
    /// Builds a weapon fire node in an entry.
    pub fn construct_weapon_fire_node(
        &mut self,
        reference: NativeHeapRef,
        node: NativeWeaponFireNode,
    ) -> Result<(), ActorServiceHeapError> {
        let entry = self.entry_mut(reference)?;
        if entry.state == ActorServiceResourceState::Released {
            return Err(ActorServiceHeapError::Released(reference));
        }
        if entry.kind != ActorServiceResourceKind::WeaponFireNode {
            return Err(ActorServiceHeapError::Kind(reference));
        }
        if entry.state != ActorServiceResourceState::Pending {
            return Err(ActorServiceHeapError::Constructed(reference));
        }
        entry.state = ActorServiceResourceState::WeaponFireNode(node);
        Ok(())
    }

    /// The weapon fire node held in an entry.
    pub fn weapon_fire_node(
        &self,
        reference: NativeHeapRef,
    ) -> Result<NativeWeaponFireNode, ActorServiceHeapError> {
        match self.entry(reference)?.state {
            ActorServiceResourceState::WeaponFireNode(node) => Ok(node),
            ActorServiceResourceState::Pending => Err(ActorServiceHeapError::Pending(reference)),
            ActorServiceResourceState::Released => Err(ActorServiceHeapError::Released(reference)),
            _ => Err(ActorServiceHeapError::Kind(reference)),
        }
    }

    /// Writes a weapon fire node into an entry.
    pub fn write_weapon_fire_node(
        &mut self,
        reference: NativeHeapRef,
        node: NativeWeaponFireNode,
    ) -> Result<(), ActorServiceHeapError> {
        self.weapon_fire_node(reference)?;
        self.entry_mut(reference)?.state = ActorServiceResourceState::WeaponFireNode(node);
        Ok(())
    }

    ///Explicit5116F4/target+00 release; pointer fields are a caller operation.
    pub fn release(&mut self, reference: NativeHeapRef) -> Result<(), ActorServiceHeapError> {
        if self.entry(reference)?.state == ActorServiceResourceState::Released {
            return Err(ActorServiceHeapError::Released(reference));
        }
        #[cfg(test)]
        {
            self.releases.push(reference);
            if let Some(code) = self.release_failure.take() {
                return Err(ActorServiceHeapError::FixtureFailure(code));
            }
        }
        let entry = self.entry_mut(reference)?;
        entry.backing = None;
        entry.state = ActorServiceResourceState::Released;
        Ok(())
    }
    /// Scripts what the next allocations will do (for tests).
    #[cfg(test)]
    pub fn script(&mut self, script: impl IntoIterator<Item = FixtureActorServiceAllocation>) {
        self.script = script.into_iter().collect();
    }
    /// The allocation attempts made so far.
    #[cfg(test)]
    pub fn attempts(&self) -> &[ActorServiceResourceKind] {
        &self.attempts
    }
    /// References to all entries (for tests).
    #[cfg(test)]
    pub fn fixture_references(&self) -> Vec<NativeHeapRef> {
        (0..self.entries.len())
            .map(|index| NativeHeapRef {
                arena: self.arena,
                serial: index as u64 + 1,
            })
            .collect()
    }
    /// Makes the next release fail with this code (for tests).
    #[cfg(test)]
    pub fn fixture_fail_next_release(&mut self, code: u32) {
        self.release_failure = Some(code);
    }
    /// The releases attempted so far (for tests).
    #[cfg(test)]
    pub fn fixture_release_attempts(&self) -> &[NativeHeapRef] {
        &self.releases
    }
}
#[cfg(test)]
mod tests;
