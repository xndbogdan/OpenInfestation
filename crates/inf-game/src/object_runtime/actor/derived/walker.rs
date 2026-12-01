//! The Walker (class 10) and the Nemian (class 21).
//!
//! A Walker is the legged creature of the Mydon and Nemian-base worlds. Retail
//! builds it with the constructors at 00425190/00425270/004252B0 and the final
//! vtable 00520CC8.
//!
//! A Nemian (class 21, constructor 00405590, 0x280 bytes) is a Walker with two
//! extra swings: it runs 00425190, then installs its own final vtable 0051F7A8
//! and four more DWORDs after the Walker's. Its table is the Walker's except
//! +00 (004055D0, the same teardown), +14 (the model values, 00405700) and +118
//! (the motion, 00405600: the Walker's 00425400 followed by the two swings).

use inf_formats::{native_basis::NativeBasisMath, InstanceCommandTarget, InstanceCommandView};

use super::{
    super::behavior::select_actor_behavior, DerivedActorConstructionRequest, DerivedActorError,
    GroundUnitClass, GroundUnitInitializationRequest, WalkerHelper,
};
use crate::{
    object_runtime::{
        ActorCommandContext, ActorCommandError, ActorConstructionError, ObjectArena, ObjectId,
    },
    ResidentRuntime,
};

/// Class 10 (constructor 00425190, table 00520CC8): the Walker, a legged
/// creature. A Nemian (class 21, constructor 00405590) is the same record
/// with its `swing` filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalkerState {
    /// 00425190 does not write +268; 00425290 copies the full payload DWORD.
    pub word_268: Option<u32>,
    pub helper_26c: Option<Box<WalkerHelper>>,
    /// Nemian's swings; None for walker.
    pub swing: Option<NemianSwing>,
}

/// Nemian's DWORDs +270..+27C (00405590): two swings, each turned back
/// at 0x1000 by a speed redrawn from the process RNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NemianSwing {
    /// +270, the model's selector 1; it starts at 0x2001.
    pub swing_270: i32,
    /// +274, the model's selector 2; it starts at 0x2001.
    pub swing_274: i32,
    /// +278, +274's speed; zero at first.
    pub speed_278: i32,
    /// +27C, +270's speed; zero at first.
    pub speed_27c: i32,
}

impl NemianSwing {
    const INITIAL: Self = Self {
        swing_270: 0x2001,
        swing_274: 0x2001,
        speed_278: 0,
        speed_27c: 0,
    };
}

/// 0040567A..00405681 and 004056E9..004056F0: IMUL with the delta, then the
/// high DWORD of the product shifted left once (bits 31..62).
fn swing_step(delta: u32, speed: i32) -> i32 {
    ((i64::from(delta as i32) * i64::from(speed)) >> 31) as i32
}

/// 00405700, Nemian's +14: the swings' low WORDs for selectors 1 and 2;
/// None defers every other selector to the derived 004260A0.
pub(crate) fn nemian_value(state: &WalkerState, selector: u32) -> Option<u16> {
    let swing = state.swing?;
    match selector {
        1 => Some(swing.swing_270 as u16),
        2 => Some(swing.swing_274 as u16),
        _ => None,
    }
}

impl ObjectArena {
    /// Builds a walker actor.
    pub fn allocate_walker_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_ground_unit_actor(request, rng)?;
        self.ground_unit_actor_mut(object)?.class =
            GroundUnitClass::Walker(Box::new(WalkerState {
                word_268: None,
                helper_26c: None,
                swing: None,
            }));
        Ok(object)
    }

    /// Case 0x15 (0046085A..0046087D): 0x280 bytes, then 00405590.
    pub fn allocate_nemian_actor(
        &mut self,
        request: DerivedActorConstructionRequest<'_>,
        rng: &mut u32,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_walker_actor(request, rng)?;
        if let GroundUnitClass::Walker(state) = &mut self.ground_unit_actor_mut(object)?.class {
            state.swing = Some(NemianSwing::INITIAL);
        }
        Ok(object)
    }

    /// 00405615..004056F2, the rest of Nemian's motion after selector
    /// 10's 00425400: in state 3, a swing past 0x1000 either way takes a
    /// new speed toward the other side (+270's from 0048F060 & 0xFFFC, then
    /// +274's & 0xFFF8), and each swing moves by its speed times the delta.
    pub fn tick_nemian_swing(
        &mut self,
        actor: ObjectId,
        delta: u32,
        rng: &mut u32,
    ) -> Result<(), DerivedActorError> {
        if self.actor(actor)?.life_state != 3 {
            return Ok(());
        }
        let state = self.walker_actor_mut(actor)?;
        let swing = state
            .swing
            .as_mut()
            .ok_or(DerivedActorError::NotNemian(actor))?;
        if swing.swing_270 > 0x1000 {
            let draw = crate::name_entry::name_entry_rng_next(rng) & 0xfffc;
            swing.speed_27c = 0xfe00_0000_u32.wrapping_sub(draw << 9) as i32;
        } else if swing.swing_270 < -0x1000 {
            let draw = crate::name_entry::name_entry_rng_next(rng) & 0xfffc;
            swing.speed_27c = ((draw + 0x1_0000) << 9) as i32;
        }
        swing.swing_270 = swing
            .swing_270
            .wrapping_add(swing_step(delta, swing.speed_27c));
        if swing.swing_274 > 0x1000 {
            let draw = crate::name_entry::name_entry_rng_next(rng) & 0xfff8;
            swing.speed_278 = 0xff00_0000_u32.wrapping_sub(draw << 8) as i32;
        } else if swing.swing_274 < -0x1000 {
            let draw = crate::name_entry::name_entry_rng_next(rng) & 0xfff8;
            swing.speed_278 = ((draw + 0x2_1000) << 8) as i32;
        }
        swing.swing_274 = swing
            .swing_274
            .wrapping_add(swing_step(delta, swing.speed_278));
        Ok(())
    }

    /// The walker state of this actor, or an error if it is not a walker.
    pub fn walker_actor(&self, object: ObjectId) -> Result<&WalkerState, DerivedActorError> {
        match &self.ground_unit_actor(object)?.class {
            GroundUnitClass::Walker(state) => Ok(state),
            _ => Err(DerivedActorError::NotWalker(object)),
        }
    }

    pub(in crate::object_runtime) fn walker_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut WalkerState, DerivedActorError> {
        match &mut self.ground_unit_actor_mut(object)?.class {
            GroundUnitClass::Walker(state) => Ok(state),
            _ => Err(DerivedActorError::NotWalker(object)),
        }
    }

    /// Initialises a walker after construction.
    pub fn initialize_walker_actor(
        &mut self,
        object: ObjectId,
        request: GroundUnitInitializationRequest<'_>,
        runtime: &ResidentRuntime,
        math: &NativeBasisMath,
    ) -> Result<(), DerivedActorError> {
        self.walker_actor(object)?;
        let payload = request
            .actor
            .payload
            .walker
            .as_ref()
            .ok_or(DerivedActorError::MissingWalkerPayload)?;
        self.initialize_ground_unit_actor(object, request, runtime, math)?;
        self.walker_actor_mut(object)?.word_268 = Some(payload.dword_74.value);
        Ok(())
    }

    /// 00425240: code 25 succeeds without reading the operand address.
    pub fn apply_walker_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        // Nemian keeps 00425240.
        if !matches!(command.target, InstanceCommandTarget::Constructor(10 | 21)) {
            return Err(ActorCommandError::WrongTarget);
        }
        self.walker_actor(object)?;
        match command.code.value {
            ..=24 => self.apply_ground_unit_command(object, command, context),
            25 => Ok(true),
            _ => Ok(false),
        }
    }

    /// 004252B0 acquires +26C before behavior selection and 004250C0.
    /// Native re-entry with a recognized selector loses the old pointer without
    /// deleting it. The factory calls this once; refuse that separate leak path
    /// instead of silently releasing or reusing an existing allocation.
    pub fn finish_walker_initialization(
        &mut self,
        object: ObjectId,
    ) -> Result<(), DerivedActorError> {
        let state = self.walker_actor_mut(object)?;
        let selector = state
            .word_268
            .ok_or(DerivedActorError::MissingWalkerPayload)?;
        if selector <= 4 && state.helper_26c.is_some() {
            return Err(DerivedActorError::WalkerHelperReplacementBoundary(object));
        }
        if let Some(mut helper) = WalkerHelper::for_selector(selector) {
            // 00446BC0 never writes the walker's stride phase +34, nor most
            // of its legs' bytes (fresh 0x74-byte blocks): their foot
            // targets +24..+28 are read by 00445CD0 before a swing writes them.
            if let super::WalkerHelperClass::Extended { phase_34 } = &mut helper.class {
                *phase_34 = self.actor_allocation.initial_extended_word();
                if let Some(zero) = self.actor_allocation.initial_extended_word() {
                    for child in helper.children_14.iter_mut().flatten() {
                        child.fill_unknown(zero as u8);
                    }
                }
            }
            self.walker_actor_mut(object)?.helper_26c = Some(helper);
        }
        let flags = self.object(object)?.base.flags;
        let selector = self.actor(object)?.team;
        if let Some(behavior) = &mut self.derived_actor_mut(object)?.behavior {
            select_actor_behavior(behavior, flags, selector);
        }
        self.finish_ground_unit_initialization(object)
    }
}

#[cfg(test)]
#[path = "nemian_tests.rs"]
mod nemian_tests;
