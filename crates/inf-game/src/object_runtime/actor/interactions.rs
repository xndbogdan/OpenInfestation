//! The shared callbacks actors answer: the component query and the numeric and
//! void callbacks of the warpgate.
//!
//! Canonical actor +50/+54, Warpgate numeric +CC and void +9C callbacks.
//!
//! The actor-bearing APIs authenticate the actual represented class before
//! dispatch. Direct constant-body calls with stale pointers, arbitrary virtual
//! overrides and raw aliases are outside that custody. These owners do not add
//! the scientist/13 00468350 walk or production actor dispatch.

use thiserror::Error;

use super::{ActorExtension, ActorState, AiUnitClass, DerivedActorClass};
use crate::{
    frontend_camera::AnimationClockSource,
    object_runtime::{ObjectArena, ObjectError, ObjectId},
};

/// Which table a component query reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorComponentQueryMode {
    /// Every represented canonical +50 table selects the null 00401300 body.
    Self50,
    /// Warpgate selects 00404610 (self); other represented +54s are null.
    Interaction54,
}

/// A request to query an actor's component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorComponentQueryRequest {
    pub actor: ObjectId,
    pub mode: ActorComponentQueryMode,
}

/// 0048BE30's numeric +CC on the actual component returned by Warpgate +54.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorInteractionRelationRequest {
    pub component: ObjectId,
    pub source: Option<ObjectId>,
}

/// Actual +9C arguments, retained even though the admitted bodies ignore them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorInteractionNotificationRequest {
    pub candidate: ObjectId,
    pub source: Option<ObjectId>,
    pub distance_squared: u32,
}

/// Borrow the existing process clock. Its value is read only on the reached
/// AlienShip nonzero +242 arm, with no callback or independent scalar copy.
#[derive(Clone, Copy)]
pub struct ActorInteractionNotificationContext<'a> {
    pub animation_clock: Option<&'a dyn AnimationClockSource>,
}

impl std::fmt::Debug for ActorInteractionNotificationContext<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Debug inspection is not a native clock read.
        formatter
            .debug_struct("ActorInteractionNotificationContext")
            .field("animation_clock_available", &self.animation_clock.is_some())
            .finish()
    }
}

/// The ways actor interaction can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ActorInteractionError {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Interaction component ... answers +CC with a relation the port does not own.
    #[error("interaction component {0:?} answers +CC with a relation the port does not own")]
    NotWarpgate(ObjectId),
    /// Actor has no known interaction byte at +offset.
    #[error("actor {actor:?} has no known interaction byte at +{offset:03X}")]
    Uninitialized { actor: ObjectId, offset: u16 },
    /// 0043F86A requires the actual 005471C0 animation clock.
    #[error("0043F86A requires the actual 005471C0 animation clock")]
    MissingAnimationClock,
}

#[derive(Clone, Copy)]
enum CanonicalBinding {
    NullComponentNoOp,
    /// +54 = 00404610 and the RET8 +9C: the 0040D800 family's tables.
    Structure,
    /// The factory's 00521940 also answers +50 with itself.
    Factory,
    AlienShip,
}

/// The same concrete final-table custody selects all three callback policies.
fn canonical_binding(actor: &ActorState) -> CanonicalBinding {
    match &actor.extension {
        ActorExtension::Derived(state) => match &state.class {
            DerivedActorClass::AiUnit(family) => match &family.class {
                AiUnitClass::AlienShip(_) => CanonicalBinding::AlienShip,
                AiUnitClass::Base | AiUnitClass::ProbeUnit(_) | AiUnitClass::Pership(_) => {
                    CanonicalBinding::NullComponentNoOp
                }
            },
            DerivedActorClass::Base
            | DerivedActorClass::AcamVehicle(_)
            | DerivedActorClass::Turret(_)
            | DerivedActorClass::Objectives(_)
            | DerivedActorClass::Eye(_) => CanonicalBinding::NullComponentNoOp,
        },
        ActorExtension::Factory(_) => CanonicalBinding::Factory,
        ActorExtension::Warpgate(_)
        | ActorExtension::TerrainBridge(_)
        | ActorExtension::Siren(_)
        | ActorExtension::SeismicStabiliser(_)
        | ActorExtension::CourseTarget(_) => CanonicalBinding::Structure,
        ActorExtension::Shared
        | ActorExtension::EndingDirector(_)
        | ActorExtension::PursuitShip(_)
        | ActorExtension::AlienAttack(_)
        | ActorExtension::WorldCamera(_)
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
        | ActorExtension::BehaviorResource(_) => CanonicalBinding::NullComponentNoOp,
    }
}

impl ObjectArena {
    /// Canonical pure +50/+54 selection. 00401300 reads no payload;
    /// 00404610 returns the same authenticated actor, not a fabricated pointer.
    pub fn query_actor_component(
        &self,
        request: ActorComponentQueryRequest,
    ) -> Result<Option<ObjectId>, ObjectError> {
        let binding = canonical_binding(self.actor(request.actor)?);
        Ok(match (request.mode, binding) {
            (
                ActorComponentQueryMode::Interaction54,
                CanonicalBinding::Structure | CanonicalBinding::Factory,
            )
            | (ActorComponentQueryMode::Self50, CanonicalBinding::Factory) => Some(request.actor),
            (ActorComponentQueryMode::Self50, _)
            | (ActorComponentQueryMode::Interaction54, CanonicalBinding::NullComponentNoOp)
            | (ActorComponentQueryMode::Interaction54, CanonicalBinding::AlienShip) => None,
        })
    }

    /// Pure numeric 0048BE30. +18E precedes source admission, then the source
    /// classification precedes the component classification. Return the full
    /// DWORD 0/1 used by the caller as a divisor; this is not the damage +CC.
    pub fn query_actor_interaction_relation(
        &self,
        request: ActorInteractionRelationRequest,
    ) -> Result<u32, ActorInteractionError> {
        // The component's +CC with the source. The factory, the bridge and
        // the course target answer with 0040E090, their free staff.
        let state = match &self.actor(request.component)?.extension {
            ActorExtension::Warpgate(state) => state,
            ActorExtension::Factory(_)
            | ActorExtension::TerrainBridge(_)
            | ActorExtension::Siren(_)
            | ActorExtension::SeismicStabiliser(_)
            | ActorExtension::CourseTarget(_) => {
                return Ok(self.free_staff(request.component, request.source)?);
            }
            _ => return Err(ActorInteractionError::NotWarpgate(request.component)),
        };
        if state.byte_18e != 0 {
            return Ok(1);
        }
        let Some(source) = request.source else {
            return Ok(0);
        };
        // The port's Pelagia gate, while locked, answers a scientist of the
        // player's side ([`crate::pelagia`]).
        if state.pelagia && state.word_164 as i16 > 0 {
            return Ok(u32::from(self.actor(source)?.team != 0x12));
        }
        let source_class = self.actor(source)?.team;
        let component_class = self.actor(request.component)?.team;
        Ok(u32::from(source_class != component_class))
    }

    /// Canonical void +9C: 004026D0 is RET8 without a promised scalar result.
    /// AlienShip's 0043F860 alone mutates +244, using the actual 50Hz clock.
    /// Neither admitted body consumes source or distance_squared.
    pub fn notify_actor_interaction(
        &mut self,
        request: ActorInteractionNotificationRequest,
        context: ActorInteractionNotificationContext<'_>,
    ) -> Result<(), ActorInteractionError> {
        match canonical_binding(self.actor(request.candidate)?) {
            CanonicalBinding::NullComponentNoOp
            | CanonicalBinding::Structure
            | CanonicalBinding::Factory => Ok(()),
            CanonicalBinding::AlienShip => {
                let AiUnitClass::AlienShip(state) =
                    &mut self.ai_unit_actor_mut(request.candidate)?.class
                else {
                    unreachable!("authenticated canonical selector35")
                };
                let byte = state.bytes_240[2].ok_or(ActorInteractionError::Uninitialized {
                    actor: request.candidate,
                    offset: 0x242,
                })?;
                if byte == 0 {
                    return Ok(());
                }
                let clock = context
                    .animation_clock
                    .ok_or(ActorInteractionError::MissingAnimationClock)?;
                state.word_244 = clock.animation_value().wrapping_add(200);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod native_receipts;
#[cfg(test)]
mod tests;
