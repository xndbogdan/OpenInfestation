//! The probe-owning base (retail 00429E20), a sibling of the scalar 004293D0
//! family. 00429E70 frees the probe buffer and its header before the common
//! family cleanup.

use super::{
    ai_unit::AiUnitClass, ground_unit::GroundUnitState, scientist::ScientistState,
    terrain_probe::TerrainProbeAllocation, DerivedActorConstructionRequest,
};
use crate::object_runtime::{ActorConstructionError, ObjectArena, ObjectError, ObjectId};

/// What sits on top of the 00429E20 probe-owning base: a ground unit or a
/// Scientist (class 12, constructor 00467070).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeUnitClass {
    /// A plain probe unit.
    Base,
    /// A ground unit.
    GroundUnit(Box<GroundUnitState>),
    /// A scientist.
    Scientist(Box<ScientistState>),
}

/// What the 00429E20 probe-owning base adds: the terrain probe buffer that
/// the ground units and the Scientist share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeUnitState {
    pub class: ProbeUnitClass,
    /// 00429D60 consumes the low WORD. 00429E20 leaves it unwritten;
    /// above-water decay does not establish a fresh value.
    pub word_230: Option<u16>,
    pub probe_234: Option<Box<TerrainProbeAllocation>>,
    pub word_238: u16,
    pub word_23a: Option<u16>,
}

impl ObjectArena {
    /// Builds a probe unit actor.
    pub fn allocate_probe_unit_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_ai_unit_actor(request, rng)?;
        let word_230 = self.actor_allocation.initial_word();
        self.ai_unit_actor_mut(object)?.class = AiUnitClass::ProbeUnit(Box::new(ProbeUnitState {
            class: ProbeUnitClass::Base,
            word_230,
            probe_234: None,
            word_238: 0,
            word_23a: None,
        }));
        Ok(object)
    }

    /// The `ProbeUnitState` of this object, or an error if the object is not of this kind.
    pub fn probe_unit_actor(&self, object: ObjectId) -> Result<&ProbeUnitState, ObjectError> {
        match &self.ai_unit_actor(object)?.class {
            AiUnitClass::ProbeUnit(state) => Ok(state),
            _ => Err(ObjectError::NotProbeUnit(object)),
        }
    }

    pub(in crate::object_runtime) fn probe_unit_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut ProbeUnitState, ObjectError> {
        match &mut self.ai_unit_actor_mut(object)?.class {
            AiUnitClass::ProbeUnit(state) => Ok(state),
            _ => Err(ObjectError::NotProbeUnit(object)),
        }
    }
}
