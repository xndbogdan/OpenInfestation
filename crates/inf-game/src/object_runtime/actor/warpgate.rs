//! The Warpgate (class 30): the gate that ends the world or links to another
//! warpgate.
//!
//! Class 30, 0048B170 over 0040D800 over the shared actor.
//! This family does not use 00425E60 or its RNG/behavior allocation. Its
//! constructor, payload, commands and postinitialization retain their separate
//! ownership; update 0048B3F0 and its +154 sound record live in `update`.

use inf_formats::{
    grant_is_owned, native_basis::NativeBasisMath, GrantClosureError, InstanceCommandPayload,
    InstanceCommandTarget, InstanceCommandView,
};
use thiserror::Error;

use super::{
    structure::{FamilyLinkChange, StructureState},
    ActorCommandContext, ActorCommandError, ActorConstructionError, ActorConstructionRequest,
    ActorExtension, ActorInitializationRequest,
};
use crate::{
    object_runtime::{ActorHandle, ObjectArena, ObjectError, ObjectId},
    world_start::{WorldStartContext, WorldStartError},
    ResidentRuntime,
};

/// `0048C640`: the model a gate's death shows.
const GATE_DEATH_MODEL: u16 = 0x11e;

/// State of a warpgate: its structure part and its own fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarpgateState {
    pub intermediate: StructureState,
    pub word_15c: u32,
    pub word_160: u32,
    pub word_164: u16,
    pub byte_166: u8,
    pub byte_167: u8,
    pub word_168: u32,
    pub position_16c: Option<[u16; 3]>,
    pub word_174: u32,
    pub word_178: u32,
    pub word_17c: u16,
    pub word_180: u32,
    pub handle_184: ActorHandle,
    pub word_188: Option<u32>,
    pub word_18c: u16,
    pub byte_18e: u8,
    pub byte_18f: u8,
    pub byte_190: u8,
    pub byte_191: u8,
    pub byte_192: u8,
    /// Port state, no retail field: the Command Centre's dead gate 81 with
    /// Pelagia on ([`crate::pelagia`]), which a scientist answers while its
    /// lock holds and whose pass takes the Teleport's load.
    pub pelagia: bool,
}

/// What Pelagia's gate counts its lock down by, as a hoop's link sends it.
const PELAGIA_WAKE: u32 = 1;
/// The hint a lock's end retires (retail's silent command 9, `0048C470`):
/// "Drop a scientist next to the warpgate so that it can be activated for
/// your craft".
const PELAGIA_GATE_HINT: u32 = 9;

/// The ways warpgate can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum WarpgateError {
    /// Object ... is not a selector-30 actor.
    #[error("object {0:?} is not a selector-30 actor")]
    NotWarpgate(ObjectId),
    /// Selector-30 operation reached invalid object value.
    #[error("selector-30 operation reached invalid object {0:?}")]
    InvalidObject(ObjectId),
    /// Selector-30 payload lacks the 0040D950/0048B3C0 extension.
    #[error("selector-30 payload lacks the 0040D950/0048B3C0 extension")]
    MissingPayload,
    /// Selector-30 postinitialization requires initialized position for value.
    #[error("selector-30 postinitialization requires initialized position for {0:?}")]
    MissingPosition(ObjectId),
    /// Selector-30 after-load requires the postinitialization selector at +188 for value.
    #[error("selector-30 after-load requires the postinitialization selector at +188 for {0:?}")]
    MissingInitialSelector(ObjectId),
    /// Passed up unchanged from `GrantClosureError`.
    #[error(transparent)]
    Grant(#[from] GrantClosureError),
    /// Passed up unchanged from `WorldStartError`.
    #[error(transparent)]
    WorldStart(#[from] WorldStartError),
}

impl ObjectArena {
    /// Builds a warpgate actor.
    pub fn allocate_warpgate_actor(
        &mut self,
        request: ActorConstructionRequest<'_>,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_actor(request)?;
        let null = self.actor_handles().unwrap().null_handle();
        let word_158 = self
            .actor_allocation
            .initial_dword(super::allocation::ActorAllocationDwordCarry::WarpgateHandle158);
        self.actor_mut(object)?.extension = ActorExtension::Warpgate(Box::new(WarpgateState {
            intermediate: StructureState {
                word_158,
                ..StructureState::new()
            },
            word_15c: 0,
            word_160: 0,
            word_164: 0,
            byte_166: 0,
            byte_167: 0,
            word_168: 0,
            position_16c: None,
            word_174: 0, // Immutable DWORD 00526068.
            word_178: 0,
            word_17c: 0,
            word_180: 0,
            handle_184: null,
            word_188: None,
            word_18c: 0,
            byte_18e: 0,
            byte_18f: 0,
            byte_190: 0,
            byte_191: 0,
            byte_192: 0,
            pelagia: false,
        }));
        Ok(object)
    }

    /// Gate `gate` becomes Pelagia's while it is still the hoop-locked gate
    /// to nowhere Level 1 places; anything else stays retail's.
    pub(crate) fn mark_pelagia_gate(&mut self, gate: ObjectId) {
        if let Ok(state) = self.warpgate_actor_mut(gate) {
            if state.word_164 as i16 > 0 && state.word_15c == 0 && state.word_180 == 0 {
                state.pelagia = true;
            }
        }
    }

    /// Pelagia's return gate (world 1, placement 73): retail aims it at Terra
    /// Nova and holds it with command 16's neutral team. The port retargets
    /// it at the Command Centre's first start and lifts the team, so no
    /// dropped scientist is asked for; `+167` stays 1 (Mission Complete).
    pub(crate) fn prepare_pelagia_return_gate(
        &mut self,
        gate: ObjectId,
    ) -> Result<(), ObjectError> {
        let state = self
            .warpgate_actor_mut(gate)
            .map_err(|_| ObjectError::NotActor(gate))?;
        state.word_15c = crate::pelagia::COMMAND_CENTRE;
        state.word_160 = 1;
        self.actor_mut(gate)
            .map_err(|_| ObjectError::NotActor(gate))?
            .team = 2;
        self.owned_mut(gate)
            .map_err(|_| ObjectError::NotActor(gate))?
            .state
            .base
            .dirty_word |= 2;
        Ok(())
    }

    /// Whether `gate` is Pelagia's with its lock still holding: a scientist
    /// of the player's side answers it, and its arrival wakes it.
    pub fn pelagia_gate_locked(&self, gate: ObjectId) -> bool {
        self.warpgate_actor(gate)
            .is_ok_and(|state| state.pelagia && state.word_164 as i16 > 0)
    }

    /// A scientist reached Pelagia's locked gate: retail's message 0x15
    /// counts the lock down, which at 0 retires the gate's hint (the first
    /// player's silent command 9, `0048C470`), and the gate takes world 1,
    /// start 1. Its own update then names the destination, lights and hums.
    /// A scientist arrival lights its bulb: it has something to tell the
    /// player, as one carrying an unowned grant does ([`crate::pelagia`]).
    /// Anything else arriving wakes it without the bulb: the bulb must
    /// never break the wake.
    pub fn wake_pelagia_gate(
        &mut self,
        gate: ObjectId,
        arrival: ObjectId,
        context: &crate::object_runtime::PlayerCommandContext<'_>,
    ) -> Result<(), String> {
        if self
            .warpgate_count_down(gate, PELAGIA_WAKE)
            .map_err(|error| format!("0048C470 0x15: {error}"))?
        {
            if let Some(first) = self.first_player() {
                self.apply_player_command(
                    crate::object_runtime::PlayerCommandRequest {
                        player: first,
                        operation: crate::object_runtime::PlayerCommandOperation::Set {
                            raw_id: PELAGIA_GATE_HINT,
                            silent: 1,
                        },
                    },
                    context,
                )
                .map_err(|error| format!("0046C760(9): {error}"))?;
            }
        }
        if let Ok(state) = self.warpgate_actor_mut(gate) {
            state.word_15c = crate::pelagia::WORLD;
            state.word_160 = 1;
        }
        // The bulb, if a scientist arrived: retail's +29D only ever reflects
        // grants, and the report carries none, but it has something to tell.
        // World 18 places no class 88, so the loader's flag the model's
        // vehicle unit branch reads stays set and the bulb draws.
        if self.scientist_actor(arrival).is_ok() {
            self.mark_pelagia_reporter(arrival)
                .map_err(|error| format!("Pelagia reporter: {error}"))?;
        }
        Ok(())
    }

    /// The warpgate state of this actor, or an error if it is not a warpgate.
    pub fn warpgate_actor(&self, object: ObjectId) -> Result<&WarpgateState, WarpgateError> {
        match &self
            .actor(object)
            .map_err(|_| WarpgateError::NotWarpgate(object))?
            .extension
        {
            ActorExtension::Warpgate(state) => Ok(state),
            _ => Err(WarpgateError::NotWarpgate(object)),
        }
    }

    fn warpgate_actor_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut WarpgateState, WarpgateError> {
        match &mut self
            .actor_mut(object)
            .map_err(|_| WarpgateError::NotWarpgate(object))?
            .extension
        {
            ActorExtension::Warpgate(state) => Ok(state),
            _ => Err(WarpgateError::NotWarpgate(object)),
        }
    }

    /// `0048C630`, the gate's `+AC`, which `0047D670` calls at state 1: flag
    /// 1 off (`00479F20(0)`), dirty `+39 |= 1`, model `0x11E` refreshed
    /// (`0047A110`); a model the H8 pool cannot give (negative, past its
    /// count, or neither resident nor loadable, as the current world's
    /// resources answer here) disposes the gate (`00479FA0`); then `+168`
    /// is cleared.
    pub fn retire_warpgate(
        &mut self,
        gate: ObjectId,
        runtime: &ResidentRuntime,
    ) -> Result<(), ObjectError> {
        self.warpgate_actor(gate)
            .map_err(|_| ObjectError::NotActor(gate))?;
        self.set_flag1(gate, false)?;
        self.owned_mut(gate)?.state.base.dirty_word |= 0x100;
        self.actor_mut(gate)?.rotating.visual.model_word = GATE_DEATH_MODEL;
        self.refresh_visual_model(gate, runtime)?;
        if crate::object_runtime::visual::resident_model_resource(runtime, GATE_DEATH_MODEL)?
            .is_none()
        {
            self.dispose(gate)?;
        }
        self.warpgate_actor_mut(gate)
            .map_err(|_| ObjectError::NotActor(gate))?
            .word_168 = 0;
        Ok(())
    }

    /// 0048B390 runs the visual context, 0047AC10 payload, then the two
    /// intermediate/class payload copies. Missing data is a host preflight.
    pub fn initialize_warpgate_actor(
        &mut self,
        object: ObjectId,
        request: ActorInitializationRequest<'_>,
        runtime: &ResidentRuntime,
        math: &NativeBasisMath,
    ) -> Result<(), ObjectError> {
        self.warpgate_actor(object)?;
        let payload = request
            .payload
            .warpgate
            .as_ref()
            .ok_or(WarpgateError::MissingPayload)?;
        self.initialize_actor(object, request, runtime, math)?;
        let state = self.warpgate_actor_mut(object)?;
        state.intermediate.capacity = payload.signed_dword_44.value;
        state.intermediate.clamp_current();
        let disable_selector =
            state.intermediate.capacity != 0 && state.intermediate.stored_count == 0;
        state.intermediate.words_146_14a = Some(payload.words_48_4c.value);
        state.word_15c = payload.dword_50.value;
        state.word_160 = payload.dword_54.value;
        if disable_selector {
            self.actor_mut(object)?.team = 0;
            self.owned_mut(object)?.state.base.dirty_word |= 2;
        }
        Ok(())
    }

    /// 0048BBF0 and its 0040D9C0 parent. All specialized operands are copied
    /// scalars; no H14 address is retained by these commands.
    pub fn apply_warpgate_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        if command.target != InstanceCommandTarget::Constructor(30)
            || !matches!(self.actor(object)?.extension, ActorExtension::Warpgate(_))
        {
            return Err(ActorCommandError::WrongTarget);
        }
        let code = command.code.value;
        if code <= 15 {
            return self.apply_actor_command(object, command, context);
        }
        let ActorExtension::Warpgate(state) = &mut self.actor_mut(object)?.extension else {
            unreachable!()
        };
        use InstanceCommandPayload::*;
        let mut dirty_0200 = false;
        match (code, &command.payload) {
            (16, Actor40d800Maximum(value)) => {
                state.intermediate.capacity = i32::from(value.value);
                state.intermediate.clamp_current();
            }
            (17, Actor40d800Flag14e(value)) => {
                state.intermediate.byte_14e = u8::from(value.value != 0)
            }
            (18, Actor40d800Refill(value)) => {
                if value.value != 0 {
                    let delta = state.intermediate.capacity;
                    dirty_0200 = delta != 0;
                    state.intermediate.stored_count =
                        state.intermediate.stored_count.wrapping_add(delta);
                    state.intermediate.clamp_current();
                }
            }
            (19, Actor40d800Word144(value)) => state.intermediate.word_144 = value.value,
            (20, Actor40d800Words146(value)) => {
                state.intermediate.words_146_14a = Some(value.value)
            }
            (21, WarpgatePlacement180(value)) => state.word_180 = u32::from(value.value),
            (22, WarpgateByte15c(value)) => state.word_15c = u32::from(value.value),
            (23, WarpgateByte160(value)) => state.word_160 = u32::from(value.value),
            (24, WarpgateByte164(value)) => state.word_164 = u16::from(value.value),
            (25, WarpgateByte18f(value)) => state.byte_18f = value.value,
            (26, WarpgateByte167(value)) => state.byte_167 = value.value,
            (27, WarpgateFlag18e(value)) => state.byte_18e = u8::from(value.value != 0),
            (28, WarpgateFlag166(value)) => state.byte_166 = u8::from(value.value != 0),
            (29, WarpgateFlag190(value)) => state.byte_190 = u8::from(value.value != 0),
            (30, WarpgateFlag191(value)) => state.byte_191 = u8::from(value.value != 0),
            (31, WarpgateFlag192(value)) => state.byte_192 = u8::from(value.value != 0),
            (32, WarpgateWord18c(value)) => state.word_18c = value.value,
            (16..=32, _) => return Err(ActorCommandError::Payload(code)),
            _ => return Ok(false),
        }
        if dirty_0200 {
            self.owned_mut(object)?.state.base.dirty_word |= 0x0200;
        }
        Ok(true)
    }

    /// 0048C4F0 deliberately does not call 0040E000/0047AAD0. World-start
    /// queries occur after grant handling and the +188 selector snapshot.
    pub fn finish_warpgate_initialization(
        &mut self,
        object: ObjectId,
        context: ActorCommandContext<'_>,
        world: &mut WorldStartContext<'_>,
    ) -> Result<(), WarpgateError> {
        let clearable = self.warpgate_actor(object)?.byte_166 != 0;
        let actor = self
            .actor(object)
            .map_err(|_| WarpgateError::InvalidObject(object))?;
        let grant = actor.grant_id;
        if clearable && grant != 0 && grant != 72 {
            if let Some(grants) = context.first_player_grants {
                if grant_is_owned(grants, u32::from(grant))? {
                    let state = self.warpgate_actor_mut(object)?;
                    state.byte_166 = 0;
                    state.word_164 = 0;
                }
            }
        }
        let selector = self
            .actor(object)
            .map_err(|_| WarpgateError::InvalidObject(object))?
            .team;
        self.warpgate_actor_mut(object)?.word_188 = Some(selector);
        let start = world.resolve_position()?;
        let mut position = self
            .object(object)
            .map_err(|_| WarpgateError::InvalidObject(object))?
            .base
            .position_words
            .ok_or(WarpgateError::MissingPosition(object))?;
        let distance = position
            .into_iter()
            .zip(start)
            .fold(0_u32, |sum, (at, origin)| {
                let difference = i32::from(at.wrapping_sub(origin) as i16);
                sum.wrapping_add(difference.wrapping_mul(difference) as u32)
            });
        if distance < 1_000_000 {
            let selection = self.warpgate_actor(object)?.byte_18f;
            let basis = self
                .actor(object)
                .map_err(|_| WarpgateError::InvalidObject(object))?
                .rotating
                .basis;
            position[0] = position[0].wrapping_add(start_offset(basis.words[7]));
            position[2] = position[2].wrapping_add(start_offset(basis.words[9]));
            world.publish_override(position, (selection != 0).then_some(selection));
            self.owned_mut(object)
                .map_err(|_| WarpgateError::InvalidObject(object))?
                .state
                .base
                .dirty_word |= 2;
            self.actor_mut(object)
                .map_err(|_| WarpgateError::InvalidObject(object))?
                .team = 2;
        }
        Ok(())
    }

    /// 0048B230 consumes the actual selected world-completion bitset and then
    /// resolves the optional one-based placement reference. +20's flag is separate.
    pub fn initialize_warpgate_after_load(
        &mut self,
        object: ObjectId,
        world_completion: &[u32; 4],
    ) -> Result<(), WarpgateError> {
        self.warpgate_actor(object)?;
        let signed_index = self
            .actor(object)
            .map_err(|_| WarpgateError::InvalidObject(object))?
            .death_index as i8;
        if crate::object_runtime::world_load::world_completion_bit(world_completion, signed_index) {
            let initial = self
                .warpgate_actor(object)?
                .word_188
                .ok_or(WarpgateError::MissingInitialSelector(object))?;
            self.actor_mut(object)
                .map_err(|_| WarpgateError::InvalidObject(object))?
                .team = if initial == 2 { 18 } else { 2 };
            self.owned_mut(object)
                .map_err(|_| WarpgateError::InvalidObject(object))?
                .state
                .base
                .dirty_word |= 2;
        }
        let reference = self.warpgate_actor(object)?.word_180;
        if reference != 0 {
            let handle = self
                .actor_handle_by_placement(reference as i32)
                .map_err(|_| WarpgateError::InvalidObject(object))?;
            self.warpgate_actor_mut(object)?.handle_184 = handle;
        }
        Ok(())
    }

    /// 0048C470's code 0x15: the signed WORD +164 drops by the argument's
    /// low WORD; true when it reaches 0 or below, where native sets the
    /// first player's silent command 9.
    pub(in crate::object_runtime) fn warpgate_count_down(
        &mut self,
        object: ObjectId,
        argument: u32,
    ) -> Result<bool, ObjectError> {
        let state = self
            .warpgate_actor_mut(object)
            .map_err(|_| ObjectError::LinkMessageBoundary(object))?;
        let count = (state.word_164 as i16).wrapping_sub(argument as i16);
        state.word_164 = count as u16;
        Ok(count < 1)
    }

    /// 0048C4C6, 0048C470's code 0x14: the argument's low WORD is added to
    /// +164 (wrapping); the reply is 0.
    pub(super) fn warpgate_count_up(
        &mut self,
        object: ObjectId,
        argument: u32,
    ) -> Result<(), ObjectError> {
        let state = self.warpgate_actor_mut(object)?;
        state.word_164 = state.word_164.wrapping_add(argument as u16);
        Ok(())
    }

    /// 0048C470, class 30's +98. Codes 0xD, 0x14 and 0x15 have their own
    /// arms, which stay boundaries here; every other code, the link messages
    /// among them, runs the family's 0040DE70.
    pub(super) fn warpgate_message(
        &mut self,
        object: ObjectId,
        code: i32,
    ) -> Result<FamilyLinkChange, ObjectError> {
        if matches!(code, 0xd | 0x14 | 0x15) {
            return Err(ObjectError::LinkMessageBoundary(object));
        }
        self.structure_message(object, code)
    }
}

fn start_offset(bits: u32) -> u16 {
    let integral = (f64::from(f32::from_bits(bits)) * -450.0).trunc();
    const BOUND: f64 = 9_223_372_036_854_775_808.0;
    if integral.is_finite() && (-BOUND..BOUND).contains(&integral) {
        integral as i64 as u16
    } else {
        0 // Masked x87 integer-indefinite from __ftol has zero low WORD.
    }
}

mod pass;
pub use pass::{GateEntry, GateRecord, WarpgatePassError, WarpgatePassHost};
mod update;
pub use update::{
    GateExit, WarpgateTickRequest, WarpgateUpdateError, WarpgateUpdateHost, WarpgateView,
};

#[cfg(test)]
#[path = "warpgate_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "warpgate_native_tests.rs"]
mod native_tests;
