//! The cinematic movement helper (class 90).
//!
//! Class 90's owned cinematic helper, 00462660/00526B50.
//!
//! +24 = 00462BA0 is absent from the bulk decompile; the movement, arrival
//! writer and facing tail below follow the retail executable. Route targets
//! retain arena IDs rather than addresses into an unrelated placement array.

use inf_formats::native_basis::{normalize_words, orient_from_forward, NativeLengthPrecision};
use thiserror::Error;

use super::{ActorConstructionError, ActorConstructionRequest, ActorExtension};
use crate::object_runtime::{
    NativeHeapRef, NativeTargetError, ObjectArena, ObjectError, ObjectId,
    WeightedTargetConstructorNull,
};

mod motion;
#[cfg(test)]
mod tests;

/// State of a cinematic helper actor: its approach threshold, speed, arrival byte and mode byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CinematicHelperState {
    /// Signed radius/approach threshold consumed at 00462867/00462997.
    pub word_138: i32,
    /// Signed units per second consumed at 00462962.
    pub word_13c: i32,
    /// 00462BA0 writes 1 when stopped or when route advance returns false.
    pub byte_140: u8,
    pub byte_141: u8,
    pub byte_142: u8,
    /// Signed fractional position in thousandths of a raw position unit.
    pub remainders_144_14c: [i32; 3],
    pub route_150: Option<NativeHeapRef>,
    pub target_154: Option<NativeHeapRef>,
}

impl CinematicHelperState {
    fn new() -> Self {
        Self {
            word_138: 256,
            word_13c: 0,
            byte_140: 1,
            byte_141: 0,
            byte_142: 1,
            remainders_144_14c: [0; 3],
            route_150: None,
            target_154: None,
        }
    }
}

/// A 32-bit field of a cinematic helper that scripts may write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicHelperWord {
    /// The approach radius threshold (+138).
    Approach138,
    /// The speed (+13C).
    Speed13c,
}

/// A byte field of a cinematic helper that scripts may write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicHelperByte {
    /// The arrival byte (+140).
    Arrival140,
    /// The mode byte (+142).
    Mode142,
}

/// The actual zero/nonzero process DWORD 00538BC0 branch. The caller supplies
/// its owner; frame duration or coordinate scale cannot select this mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicHelperMotionMode {
    /// The helper moves in whole units per tick.
    WholeUnits,
    /// The helper moves in thousandths of a unit per tick.
    FractionalThousandths,
}

/// Inputs for one tick of a cinematic helper: elapsed microseconds and its motion mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CinematicHelperTickRequest {
    pub microseconds: u32,
    pub motion_mode: CinematicHelperMotionMode,
    /// Live settings +7C passed to the shared 00482690 target refresh.
    pub settings_7c: u32,
    /// Native process vector 0055F280, consumed by 00490370.
    pub up: [f32; 3],
}

/// The ways cinematic helper can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum CinematicHelperError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Selector-90 helper ... reached its target's unwritten focus +08.
    #[error("selector-90 helper {0:?} reached its target's unwritten focus +08")]
    TargetFocusUnknown(ObjectId),
    /// Selector-90 native signed division would fault.
    #[error("selector-90 native signed division would fault")]
    ArithmeticFault,
}

impl ObjectArena {
    /// Shared 0047A7A0 then the exact 00462660 scalar/owned-pointer writes.
    /// H13 admission belongs to construct_world_object, including resource 142
    /// used by 00462750; this method is allocation alone.
    pub fn allocate_cinematic_helper(
        &mut self,
        request: ActorConstructionRequest<'_>,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_actor(request)?;
        self.actor_mut(object)?.extension =
            ActorExtension::CinematicHelper(Box::new(CinematicHelperState::new()));
        Ok(object)
    }

    /// The `CinematicHelperState` of this object, or an error if the object is not of this kind.
    pub fn cinematic_helper(&self, object: ObjectId) -> Result<&CinematicHelperState, ObjectError> {
        match &self.actor(object)?.extension {
            ActorExtension::CinematicHelper(state) => Ok(state),
            _ => Err(ObjectError::NotCinematicHelper(object)),
        }
    }

    fn cinematic_helper_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut CinematicHelperState, ObjectError> {
        match &mut self.actor_mut(object)?.extension {
            ActorExtension::CinematicHelper(state) => Ok(state),
            _ => Err(ObjectError::NotCinematicHelper(object)),
        }
    }

    /// Sets one of a cinematic helper's 32-bit fields.
    pub fn write_cinematic_helper_word(
        &mut self,
        helper: ObjectId,
        field: CinematicHelperWord,
        value: i32,
    ) -> Result<(), ObjectError> {
        let state = self.cinematic_helper_mut(helper)?;
        match field {
            CinematicHelperWord::Approach138 => state.word_138 = value,
            CinematicHelperWord::Speed13c => state.word_13c = value,
        }
        Ok(())
    }

    /// Sets one of a cinematic helper's bytes.
    pub fn write_cinematic_helper_byte(
        &mut self,
        helper: ObjectId,
        field: CinematicHelperByte,
        value: u8,
    ) -> Result<(), ObjectError> {
        let state = self.cinematic_helper_mut(helper)?;
        match field {
            CinematicHelperByte::Arrival140 => state.byte_140 = value,
            CinematicHelperByte::Mode142 => state.byte_142 = value,
        }
        Ok(())
    }

    /// 00462CC0 releases the previous allocation before replacement. Its raw
    /// +150 ref survives until the new target/NULL store; a constructor error
    /// leaves that released ref and the new pending allocation. Common object
    /// pointers are accepted here; route-node motion remains a separate policy.
    /// This does not reset +140 or the fractional accumulators.
    pub fn replace_cinematic_helper_route(
        &mut self,
        helper: ObjectId,
        route: Option<ObjectId>,
        constructor_null: WeightedTargetConstructorNull<'_>,
    ) -> Result<(), NativeTargetError> {
        if let Some(old) = self.cinematic_helper(helper)?.route_150 {
            self.release_actor_service(old)?;
        }
        let target = if let Some(route) = route {
            // 00462CC0 accepts the common object pointer. Its constructor does
            // not require the separate route-node movement policy.
            self.object_position_target_resource(route, constructor_null)?
        } else {
            None
        };
        self.cinematic_helper_mut(helper)?.route_150 = target;
        Ok(())
    }

    /// 00462D40 only destroys/replaces the owned target. Its caller constructs
    /// a tracked 004825D0 target through follow_target with ResolveActor.
    pub fn replace_cinematic_helper_target(
        &mut self,
        helper: ObjectId,
        target: Option<NativeHeapRef>,
    ) -> Result<(), ObjectError> {
        if let Some(old) = self.cinematic_helper(helper)?.target_154 {
            self.release_actor_service(old)?;
        }
        self.cinematic_helper_mut(helper)?.target_154 = target;
        Ok(())
    }

    /// Retail +24 = 00462BA0. Route movement precedes target refresh/facing.
    /// Reached mutations survive an error at a later unsupported data read.
    pub fn tick_cinematic_helper(
        &mut self,
        helper: ObjectId,
        request: CinematicHelperTickRequest,
    ) -> Result<(), CinematicHelperError> {
        if self.cinematic_helper(helper)?.byte_140 != 0
            || !self.advance_cinematic_helper_route(
                helper,
                request.microseconds,
                request.motion_mode,
            )?
        {
            self.cinematic_helper_mut(helper)?.byte_140 = 1;
            self.actor_mut(helper)?.velocity = [0; 3];
        }
        if let Some(reference) = self.cinematic_helper(helper)?.target_154 {
            // 00462BEE: the target's +18, a follow target's refresh or the
            // fixed kinds' bare 4 (the ending director's bug looks at a node).
            let mut target = self.native_target(reference)?;
            let refreshed = self.refresh_native_target(&mut target, request.settings_7c);
            self.write_native_target(reference, target)?;
            refreshed?;
            let focus = target
                .raw_focus_08_words()
                .ok_or(CinematicHelperError::TargetFocusUnknown(helper))?;
            let position = self
                .object(helper)?
                .base
                .position_words
                .ok_or(ObjectError::ActorPositionUnknown(helper))?;
            // 00462C13..00462C83: signed WORD delta, retained Z²+Y²+X²,
            // then FSQRT spilled to f32. Route movement retains its divisor.
            let forward = normalize_words(
                motion::delta(focus, position),
                NativeLengthPrecision::Spilled,
            );
            orient_from_forward(
                &mut self.actor_mut(helper)?.rotating.basis,
                forward,
                request.up,
                false,
            );
        }
        Ok(())
    }

    fn route_position(&self, route: ObjectId) -> Result<[u16; 3], ObjectError> {
        self.route_node(route)?;
        self.object(route)?
            .base
            .position_words
            .ok_or(ObjectError::RoutePositionUnknown(route))
    }
}
