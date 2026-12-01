//! The Seismic Stabiliser (class 49).
//!
//! Class 49, the Seismic Stabiliser: 00476380 over 0040D800 over the
//! shared actor (final 00527908). Its table is the bridge's 0051FF54 but for
//! +00 (004763C0), +04 (the commands 004763F0), +1C (the ground fit
//! 00476470), +24 (the update 004765A0), +34 (the after-load 0047FE90), +98
//! (the family's own 0040DE70), +AC (the death 00476520) and +B4 (the damage
//! gate 00476720).
//!
//! It starts sunk below the ground and, once no link holds it, rises,
//! carrying a square of terrain up with it. It takes damage only at full
//! height. Its death grants +7A, starts the camera shake and the terrain
//! dust (process 005483B0), starts the mission's doom countdown at +15C
//! seconds, retires the actor it is linked to when that link resolves, and
//! flashes the world (00487D70) when its own copy of the countdown ends.

use inf_formats::{InstanceCommandPayload, InstanceCommandTarget, InstanceCommandView};
use thiserror::Error;

use super::{
    structure::StructureState, ActorCommandContext, ActorCommandError, ActorConstructionError,
    ActorConstructionRequest, ActorExtension, ActorHandle, BridgeTerrain,
};
use crate::object_runtime::{ObjectArena, ObjectError, ObjectId, PlayerId};
use crate::terrain_runtime::TerrainRuntime;

#[cfg(test)]
#[path = "seismic_stabiliser_tests.rs"]
mod tests;

/// Terrain cells are 0x80 apart across the square.
const STEP: i32 = 0x80;

/// 00476380's writes after 0040D800, and the fields its methods own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeismicStabiliserState {
    pub intermediate: StructureState,
    /// +158: half the raised square's side, which the fit rounds down to
    /// 0x80.
    pub word_158: u16,
    /// +15A: how far below the ground it starts.
    pub word_15a: u16,
    /// +15C: the doom countdown's seconds; 10.
    pub dword_15c: u32,
    /// +160, +162, +164, +166 (WORDs): the sunk height, the ground, the
    /// current height and the height last written to the terrain, from the
    /// fit.
    pub heights_160: Option<[u16; 4]>,
    /// +168: microseconds left after the death; zero before it.
    pub dword_168: u32,
    /// +16C: command 24's one-based placement reference, which the fit turns
    /// into that actor's handle or the process NULL. The constructor leaves
    /// it unwritten, so a placement without command 24 (leaf 27's) reaches
    /// the fit as `None` and the fit stores the process NULL.
    pub dword_16c: Option<u32>,
}

impl SeismicStabiliserState {
    fn new() -> Self {
        Self {
            intermediate: StructureState::new(),
            word_158: 0,
            word_15a: 0,
            dword_15c: 10,
            heights_160: None,
            dword_168: 0,
            dword_16c: None,
        }
    }
}

/// The ways seismic stabiliser can fail.
#[derive(Debug, Error)]
pub enum SeismicStabiliserError<E> {
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `ActorConstructionError`.
    #[error(transparent)]
    Construction(#[from] ActorConstructionError),
    /// Stabiliser ... has no position.
    #[error("stabiliser {0:?} has no position")]
    Position(ObjectId),
    /// Stabiliser ...'s ground fit needs H12/0.
    #[error("stabiliser {0:?}'s ground fit needs H12/0")]
    Terrain(ObjectId),
    /// Stabiliser ... reads its heights before the fit wrote them.
    #[error("stabiliser {0:?} reads its heights before the fit wrote them")]
    UnwrittenHeights(ObjectId),
    /// `00476523` uses 00488AA0's result without a NULL test.
    #[error("stabiliser {0:?}'s death needs a first player (00488AA0)")]
    MissingPlayer(ObjectId),
    /// Stabiliser object service at address: error.
    #[error("stabiliser {object:?} service at {address:08X}: {error}")]
    Host {
        object: ObjectId,
        address: u32,
        error: E,
    },
}

impl<E> SeismicStabiliserError<E> {
    /// The host's own error, or this stop without it.
    pub fn split_host(self) -> Result<SeismicStabiliserError<std::convert::Infallible>, E> {
        Ok(match self {
            Self::Host { error, .. } => return Err(error),
            Self::Object(error) => SeismicStabiliserError::Object(error),
            Self::Construction(error) => SeismicStabiliserError::Construction(error),
            Self::Position(object) => SeismicStabiliserError::Position(object),
            Self::Terrain(object) => SeismicStabiliserError::Terrain(object),
            Self::UnwrittenHeights(object) => SeismicStabiliserError::UnwrittenHeights(object),
            Self::MissingPlayer(object) => SeismicStabiliserError::MissingPlayer(object),
        })
    }
}

/// What the update reaches.
pub trait SeismicStabiliserUpdateHost {
    /// The error type these services fail with.
    type Error;
    /// The terrain and the spacing owner `00450350`'s fine scope borrows.
    fn terrain(&mut self) -> BridgeTerrain<'_>;
    /// `0047DFD0(delta)`, the status visual, while the countdown runs.
    fn status_visual(
        &mut self,
        arena: &mut ObjectArena,
        object: ObjectId,
        delta: u32,
    ) -> Result<(), Self::Error>;
    /// `00487D70(position, 0xF00, 0)`, the world flash, as it ends.
    fn flash(&mut self, arena: &mut ObjectArena, position: [u16; 3]) -> Result<(), Self::Error>;
}

/// What the death reaches, in order.
pub trait SeismicStabiliserDeathHost {
    /// The error type these services fail with.
    type Error;
    /// `004750C0(+7A)` on the first player's grants +9C.
    fn grant(
        &mut self,
        arena: &mut ObjectArena,
        player: PlayerId,
        id: u16,
    ) -> Result<(), Self::Error>;
    /// Process DWORD `005483B0 = 1`: the camera shake and the terrain dust.
    fn terrain_event(&mut self);
    /// The mission's doom countdown: W+24 = `micros`, W+17 = 1.
    fn start_doom(&mut self, micros: u32);
    /// `0047CE90` on the linked actor, alive in state 3.
    fn retire(&mut self, arena: &mut ObjectArena, actor: ObjectId) -> Result<(), Self::Error>;
}

impl ObjectArena {
    /// `0046110E..00461131` (the switch's case 49), then 00476380: the
    /// family 0040D800, +15C = 10, +158/+15A/+168 zero.
    pub fn allocate_seismic_stabiliser(
        &mut self,
        request: ActorConstructionRequest<'_>,
    ) -> Result<ObjectId, ActorConstructionError> {
        let object = self.allocate_actor(request)?;
        self.actor_mut(object)?.extension =
            ActorExtension::SeismicStabiliser(Box::new(SeismicStabiliserState::new()));
        Ok(object)
    }

    /// The seismic stabiliser state of this object, or an error if it is not a seismic stabiliser.
    pub fn seismic_stabiliser(
        &self,
        object: ObjectId,
    ) -> Result<&SeismicStabiliserState, ObjectError> {
        match &self.actor(object)?.extension {
            ActorExtension::SeismicStabiliser(state) => Ok(state),
            _ => Err(ObjectError::NotSeismicStabiliser(object)),
        }
    }

    /// Mutable access to the seismic stabiliser state of this object, or an error if it is not one.
    pub fn seismic_stabiliser_mut(
        &mut self,
        object: ObjectId,
    ) -> Result<&mut SeismicStabiliserState, ObjectError> {
        match &mut self.actor_mut(object)?.extension {
            ActorExtension::SeismicStabiliser(state) => Ok(state),
            _ => Err(ObjectError::NotSeismicStabiliser(object)),
        }
    }

    /// 004763F0: shared commands through 15, 0040D9C0 for 16..20, then a
    /// WORD for 21 (+158) and 22 (+15A) and a DWORD for 23 (+15C) and 24
    /// (+16C); a higher code refuses.
    pub fn apply_seismic_stabiliser_command(
        &mut self,
        object: ObjectId,
        command: &InstanceCommandView,
        context: ActorCommandContext<'_>,
    ) -> Result<bool, ActorCommandError> {
        if command.target != InstanceCommandTarget::Constructor(49) {
            return Err(ActorCommandError::WrongTarget);
        }
        self.seismic_stabiliser(object)?;
        let code = command.code.value;
        if code <= 15 {
            return self.apply_actor_command(object, command, context);
        }
        let state = self.seismic_stabiliser_mut(object)?;
        if let Some(result) = state.intermediate.apply_command(code, &command.payload) {
            let dirty_0200 = result.map_err(ActorCommandError::Payload)?;
            if dirty_0200 {
                self.owned_mut(object)?.state.base.dirty_word |= 0x0200;
            }
            return Ok(true);
        }
        use InstanceCommandPayload::*;
        match (code, &command.payload) {
            (21, SeismicStabiliserWord158(value)) => state.word_158 = value.value,
            (22, SeismicStabiliserWord15a(value)) => state.word_15a = value.value,
            (23, SeismicStabiliserSeconds15c(value)) => state.dword_15c = value.value,
            (24, SeismicStabiliserReference16c(value)) => state.dword_16c = Some(value.value),
            (21..=24, _) => return Err(ActorCommandError::Payload(code)),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 00476470, the stabiliser's +1C: +158 keeps its multiple of 0x80; the
    /// ground under it (`00450A30`) is +162, sinking +15A gives +160 and the
    /// current height +164, and +166 is one above, so the first update
    /// writes the terrain. The link +16C becomes the actor placed at that
    /// one-based reference (`0047F770`) or the process NULL. Then the
    /// family's 0040E000.
    pub fn finish_seismic_stabiliser_initialization(
        &mut self,
        object: ObjectId,
        terrain: Option<&TerrainRuntime>,
    ) -> Result<(), SeismicStabiliserError<std::convert::Infallible>> {
        // A missing H12/0 stops at the ground read, before any write.
        self.fit_seismic_stabiliser(object, |xz| {
            terrain.map(|terrain| terrain.height_at(xz)).ok_or(())
        })
        .map_err(|error| {
            error
                .split_host()
                .unwrap_or(SeismicStabiliserError::Terrain(object))
        })
    }

    /// [`Self::finish_seismic_stabiliser_initialization`] over a supplied ground
    /// height (`00450A30`).
    pub fn fit_seismic_stabiliser<E>(
        &mut self,
        object: ObjectId,
        height: impl FnOnce([u16; 2]) -> Result<i16, E>,
    ) -> Result<(), SeismicStabiliserError<E>> {
        let [x, _, z] = self
            .object(object)?
            .base
            .position_words
            .ok_or(SeismicStabiliserError::Position(object))?;
        let ground = height([x, z]).map_err(|error| SeismicStabiliserError::Host {
            object,
            address: 0x0047_64a6,
            error,
        })? as u16;
        let state = self.seismic_stabiliser_mut(object)?;
        state.word_158 &= 0xff80;
        let sunk = ground.wrapping_sub(state.word_15a);
        state.heights_160 = Some([sunk, ground, sunk, sunk.wrapping_add(1)]);
        // 00476470 hands +16C to 0047F770 whatever it holds and stores the
        // result's handle, or the process NULL [0054E894].
        //
        // An unwritten +16C is allocator residue: 004603B0 case 0x31 is
        // operator_new(0x170) with no zeroing, and neither 00476380 nor
        // 0040D800 touches +16C, so retail reads whatever a previous user of
        // the block left there. That value is heap history the port cannot
        // reproduce, so the residue takes the NULL path: what 0047F770
        // reaches for every value that is negative, zero or names no live
        // placement ordinal. A residue that happens to name one retires that
        // actor in retail; the port leaves that half unreproduced rather than
        // inventing a target.
        let reference = state.dword_16c;
        let handle = match reference {
            Some(reference) => self.actor_handle_by_placement(reference as i32)?,
            None => self
                .actor_handles()
                .ok_or(ActorConstructionError::MissingRegistry)?
                .null_handle(),
        };
        self.seismic_stabiliser_mut(object)?.dword_16c = Some(handle.raw());
        Ok(self.finish_structure_initialization(object)?)
    }

    /// 004765A0, the stabiliser's +24. Before its death it holds at the
    /// sunk height while a link holds it (+14D set, +14C clear) and steps
    /// up once; from there it rises by `delta >> 13` a call to the ground.
    /// Whenever its height differs from the height last written, every cell
    /// of the square, 0x80 apart from minus +158 to under +158 across X and
    /// Z, takes that height under the fine spacing, and it stands at it.
    /// After its death it counts +168 down with the status visual and, at
    /// the end, flashes the world and disposes itself.
    pub fn tick_seismic_stabiliser<H: SeismicStabiliserUpdateHost>(
        &mut self,
        object: ObjectId,
        delta: u32,
        host: &mut H,
    ) -> Result<(), SeismicStabiliserError<H::Error>> {
        let fail = |address| {
            move |error| SeismicStabiliserError::Host {
                object,
                address,
                error,
            }
        };
        let left = self.seismic_stabiliser(object)?.dword_168 as i32;
        if left != 0 {
            if left > delta as i32 {
                self.seismic_stabiliser_mut(object)?.dword_168 =
                    left.wrapping_sub(delta as i32) as u32;
                return host
                    .status_visual(self, object, delta)
                    .map_err(fail(0x0047_65c1));
            }
            let position = self.seismic_stabiliser_position(object)?;
            host.flash(self, position).map_err(fail(0x0047_65dc))?;
            self.dispose(object)?;
            return Ok(());
        }
        let links = self.structure(object)?;
        let (linked, held) = (links.byte_14d != 0, links.byte_14c != 0);
        let state = self.seismic_stabiliser_mut(object)?;
        let [sunk, ground, mut height, written] = state
            .heights_160
            .ok_or(SeismicStabiliserError::UnwrittenHeights(object))?;
        if height == sunk {
            if linked && !held {
                height = height.wrapping_add(1);
            }
        } else if (height as i16) < (ground as i16) {
            height = height.wrapping_add((delta >> 13) as u16);
            if (height as i16) > (ground as i16) {
                height = ground;
            }
        }
        state.heights_160 = Some([sunk, ground, height, written]);
        if height == written {
            return Ok(());
        }
        let half = i32::from(state.word_158);
        let [x, _, z] = self.seismic_stabiliser_position(object)?;
        let mut terrain = host.terrain();
        terrain.fine();
        let mut across = half.wrapping_neg();
        while i32::from(across as i16) < half {
            let mut along = half.wrapping_neg();
            while i32::from(along as i16) < half {
                let cell = [x.wrapping_add(across as u16), z.wrapping_add(along as u16)];
                terrain
                    .terrain
                    .write_raw_height(cell, i32::from(height as i16));
                along = along.wrapping_add(STEP);
            }
            across = across.wrapping_add(STEP);
        }
        if let Some(position) = &mut self.owned_mut(object)?.state.base.position_words {
            position[1] = height;
        }
        terrain.restore();
        if let Some(heights) = &mut self.seismic_stabiliser_mut(object)?.heights_160 {
            heights[3] = height;
        }
        Ok(())
    }

    /// 00476720, the stabiliser's +B4: the shared 0047CBC0 only once its
    /// height has reached the ground.
    pub fn seismic_stabiliser_admits_damage(&self, object: ObjectId) -> Result<bool, ObjectError> {
        Ok(match self.seismic_stabiliser(object)?.heights_160 {
            Some([_, ground, height, _]) => (ground as i16) <= (height as i16),
            None => false,
        })
    }

    /// 00476520, the stabiliser's +AC, which 0047D670 reaches at state 1:
    /// the first player is granted +7A, the terrain event starts, the
    /// stabiliser and the mission count +15C seconds down (wrapping
    /// microseconds) with the mission's doom flag set, and the linked actor
    /// retires if the handle resolves and that actor is alive. A link that
    /// does not resolve, the process NULL among them, retires nothing and
    /// sends no message.
    pub fn retire_seismic_stabiliser<H: SeismicStabiliserDeathHost>(
        &mut self,
        object: ObjectId,
        host: &mut H,
    ) -> Result<(), SeismicStabiliserError<H::Error>> {
        let fail = |address| {
            move |error| SeismicStabiliserError::Host {
                object,
                address,
                error,
            }
        };
        let player = self
            .first_player()
            .ok_or(SeismicStabiliserError::MissingPlayer(object))?;
        let grant = self.actor(object)?.grant_id;
        host.grant(self, player, grant).map_err(fail(0x0047_6535))?;
        host.terrain_event();
        let state = self.seismic_stabiliser_mut(object)?;
        let micros = state.dword_15c.wrapping_mul(1_000_000);
        state.dword_168 = micros;
        host.start_doom(micros);
        let link = state.dword_16c;
        let link = match link {
            Some(link) => ActorHandle::from_raw(link),
            // Every placed stabiliser's +16C was normalised by 00476470, so
            // only a stabiliser that never fitted reaches here unwritten.
            None => self
                .actor_handles()
                .ok_or(ActorConstructionError::MissingRegistry)?
                .null_handle(),
        };
        if let Some(actor) = self.resolve_actor_handle(link)? {
            if self.actor(actor)?.life_state == 3 {
                host.retire(self, actor).map_err(fail(0x0047_6594))?;
            }
        }
        Ok(())
    }

    /// 0047FE90, the stabiliser's and the Siren's +34: a completed placement
    /// (0048EA80 over its signed +78) disposes it.
    pub(crate) fn seismic_stabiliser_after_load(
        &mut self,
        object: ObjectId,
        world_completion: &[u32; 4],
    ) -> Result<(), ObjectError> {
        let index = self.actor(object)?.death_index as i8;
        if crate::object_runtime::world_load::world_completion_bit(world_completion, index) {
            self.dispose(object)?;
        }
        Ok(())
    }

    fn seismic_stabiliser_position(&self, object: ObjectId) -> Result<[u16; 3], ObjectError> {
        self.object(object)?
            .base
            .position_words
            .ok_or(ObjectError::ActorPositionUnknown(object))
    }
}
