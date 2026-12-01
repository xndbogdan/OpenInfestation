//! The Tracked Tank (class 36): its constructors and its table.
//!
//! The Tracked Tank (class 36): constructors 00481110/00482480/00481E80,
//! vtable 00527EE0.

use inf_formats::native_basis::NativeBasisMath;

use super::{
    super::behavior::select_actor_behavior, DerivedActorConstructionRequest, DerivedActorError,
    GroundUnitClass, GroundUnitInitializationRequest, RetainedActorAllocation,
};
use crate::{
    object_runtime::{ActorConstructionError, ObjectArena, ObjectId},
    ResidentRuntime,
};

/// Class 36 (constructor 00481110, table 00527EE0): a tracked tank (torq,
/// deamont2, tankbot and so on) with tread children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedTankState {
    pub word_268: u32,
    pub word_26c: u32,
    pub word_270: u32,
    pub payload_274: Option<RetainedActorAllocation>,
    pub words_278_27c: [Option<u16>; 3],
    pub word_27e: u16,
    pub word_280: u32,
    pub word_284: u32,
}

impl ObjectArena {
    /// Builds a tracked tank actor.
    pub fn allocate_tracked_tank_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_ground_unit_actor(request, rng)?;
        self.ground_unit_actor_mut(object)?.class =
            GroundUnitClass::TrackedTank(Box::new(TrackedTankState {
                word_268: 0,
                word_26c: 0,
                word_270: 0,
                payload_274: None,
                words_278_27c: [None; 3],
                word_27e: 0,
                word_280: 0,
                word_284: 0,
            }));
        Ok(object)
    }

    /// The tracked-tank state of this actor, or an error if it is not a tracked tank.
    pub fn tracked_tank_actor(
        &self,
        object: ObjectId,
    ) -> Result<&TrackedTankState, DerivedActorError> {
        match &self.ground_unit_actor(object)?.class {
            GroundUnitClass::TrackedTank(state) => Ok(state),
            _ => Err(DerivedActorError::NotTrackedTank(object)),
        }
    }

    /// Initialises a tracked tank after construction.
    pub fn initialize_tracked_tank_actor(
        &mut self,
        object: ObjectId,
        request: GroundUnitInitializationRequest<'_>,
        runtime: &ResidentRuntime,
        math: &NativeBasisMath,
    ) -> Result<(), DerivedActorError> {
        self.tracked_tank_actor(object)?;
        self.initialize_ground_unit_actor(object, request, runtime, math)?;
        let retained = RetainedActorAllocation::new(request.allocation, request.payload_offset)?;
        let GroundUnitClass::TrackedTank(state) = &mut self.ground_unit_actor_mut(object)?.class
        else {
            unreachable!("class checked")
        };
        state.payload_274 = Some(retained);
        Ok(())
    }

    /// Finishes a tracked tank's initialisation once its world is available.
    pub fn finish_tracked_tank_initialization(
        &mut self,
        object: ObjectId,
    ) -> Result<(), DerivedActorError> {
        self.tracked_tank_actor(object)?;
        let flags = self.object(object)?.base.flags;
        let selector = self.actor(object)?.team;
        if let Some(behavior) = &mut self.derived_actor_mut(object)?.behavior {
            select_actor_behavior(behavior, flags, selector);
        }
        self.finish_ground_unit_initialization(object)
    }
}
