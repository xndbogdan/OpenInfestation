//! Flag0 object drawing, complete manager 00479570 and represented near
//! policies.
//!
//! The same embedded node moves before fresh fields, terrain and virtual policy;
//! only normal drain exchanges physical header owners and publishes53B890.
//! Mutable terrain services preserve native acquisition/read ordering. Model
//! services borrow the captured source and current caller context, retaining
//! their command/RNG prefix on error. Immutable lighting/executable loans and
//! exclusive arena/context custody exclude arbitrary native alias mutation.
//! Flash consumes actual retained save fields and reached material lookup;
//! offline vehicle drawing shares tint, Common and retained profiling custody.
//! Network vehicle/other custom phases remain explicit required owners. Omission
//! retains each current object's prefix without a successful native return.

use inf_formats::{FrontendExecutable, FrontendExecutableError};
use thiserror::Error;

use super::{
    mark_flag_change, ActorExtension, ActorTerrainHost, DerivedActorClass, DerivedActorError,
    ObjectArena, ObjectClass, ObjectError, ObjectId, ObjectList, ObjectModelCallbackError,
    ObjectNode, ObjectNodeKind,
};
use crate::{
    frontend_scene::{SceneCommand, SceneFade, SceneView},
    menu::MenuBasis,
    model_execution::ModelRootMode,
    terrain_runtime::{spacing_pair, TerrainRuntime, TerrainSpacing},
    world_lighting::WorldLightGrid,
};

mod flash;
#[cfg(test)]
mod tests;
mod vehicle;

/// Packet520A44: model geometry and captured object+3C are distinct owners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectModelPacket {
    pub source: ObjectId,
    pub model_slot: i16,
    pub position: [i32; 3],
    pub basis: MenuBasis,
}

/// What the name tag over a network vehicle reads (`004205CF..004207C6`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleNameTag {
    /// `+32`.
    pub position: [u16; 3],
    /// The owner field of `+84` (bits 27..31), whose initials show.
    pub slot: u8,
    /// `+B4 + 0x25`: the H6 style that colours it.
    pub style: i32,
}

/// Actual caller context. Manager visibility captures entry far once; near
/// callbacks mutate this same context independently of published globals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectDrawContext {
    pub view: SceneView,
    pub near: i32,
    pub far: i32,
    pub far_color: u32,
}

/// Process-global custody, not a new per-world renderer preset. Startup439630
/// initializes547590; later unowned native writers are outside this live owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectDrawProcessState {
    pub completion_53b890: u8,
    pub shared_basis: MenuBasis,
    /// 0046D3E0 startup (the CRT jump 0046D3D0); 0046D940 is the sole
    /// admitted runtime writer.
    pub pickup_basis: MenuBasis,
    pub profiling: super::ProcessProfiling,
}

impl ObjectDrawProcessState {
    /// Reads the draw routine's startup values from the retail executable.
    pub fn native_startup(
        executable: FrontendExecutable<'_>,
    ) -> Result<Self, FrontendExecutableError> {
        Ok(Self {
            completion_53b890: executable.mapped(0x0053_b890, 1)?.bytes[0],
            //00439630 ->0040D6A0. No per-call identity replacement belongs to
            //the static visual+48 leaf401390, which reads this retained basis.
            shared_basis: MenuBasis::INITIAL,
            pickup_basis: MenuBasis::INITIAL,
            profiling: super::ProcessProfiling::native_startup(executable)?,
        })
    }
    /// 0046D940, reached at the end of 0048E2E0: signed frame input SAR6.
    pub fn advance_pickup_rotation(
        &mut self,
        microseconds: i32,
        math: &inf_formats::native_basis::NativeBasisMath,
    ) {
        let mut basis = inf_formats::native_basis::NativeBasis {
            words: self.pickup_basis.words,
        };
        math.rotate(&mut basis, microseconds >> 6);
        self.pickup_basis.words = basis.words;
    }
}

/// Current process lighting loan. Vehicle publication and47AFC0 share the
/// same mutable tint word. Settings+80 does not gate47AFC0;
/// its fresh object flag80 does. No grid clear or anchor publication occurs.
pub struct ObjectDrawLighting<'a> {
    pub grid: &'a WorldLightGrid,
    pub tint_word: &'a mut u32,
    pub direction: [f32; 3],
    pub spacing: TerrainSpacing,
    pub executable: FrontendExecutable<'a>,
}

/// One model draw: the arena lent for the duration of the model and the other values the draw
/// reads.
pub struct ObjectModelDrawSubmission<'a> {
    /// The current manager lends its real arena for the duration of this model.
    /// Source+10 writes must be visible to subsequent callbacks and objects.
    pub arena: &'a mut ObjectArena,
    pub packet: ObjectModelPacket,
    pub root: ModelRootMode,
    pub context: &'a ObjectDrawContext,
}

/// Complete scene/model phases, not arbitrary successful virtual callbacks.
/// The production model service owns the actual live clock/source/queue/RNG.
pub trait Flag0ObjectDrawHost {
    /// The error type these services fail with.
    type Error;

    /// Sends a scene command.
    fn scene(&mut self, command: SceneCommand) -> Result<(), Self::Error>;
    /// The attract-demo flag.
    fn attract_demo(&mut self) -> u8;
    /// 004391B0()+64C, the UI state class 42's draw reads.
    fn ui_state(&mut self) -> Option<u32> {
        None
    }
    /// Live settings +7C, which a cannon shot's draw reads through its
    /// target refresh. None stops that draw.
    fn settings_7c(&mut self) -> Option<u32> {
        None
    }
    /// The live process null 0054E894, which the charge's draw compares
    /// with its +154. None stops that draw.
    fn process_null_handle(&mut self) -> Option<crate::object_runtime::ActorHandle> {
        None
    }
    /// The sine quarter table's basis turns, which the flamethrower's draw
    /// reaches through 0047A720. None stops that draw.
    fn basis_math(&mut self) -> Option<inf_formats::native_basis::NativeBasisMath> {
        None
    }
    /// Settings +00..+4F as the network game reads them (the process
    /// words' copy), which a network vehicle's draw reads. None stops it.
    fn network_settings(&mut self) -> Option<[u32; 20]> {
        None
    }
    /// The resident models a draw's own model change refreshes from
    /// (0047A110), as Powerball's vehicles' does. None stops that draw.
    fn resident_models(&mut self) -> Option<&crate::ResidentRuntime> {
        None
    }
    /// The host's team flag `0054E81C`, which Powerball's vehicles' draw
    /// reads. None stops that draw.
    fn network_team_flag(&mut self) -> Option<u8> {
        None
    }
    /// `004205F7..004207C6`, the name tag: the slot's initials (`0054E71C`,
    /// "%5.5s") in the owner's colour, at the vehicle's point projected
    /// through the view, as a sorted overlay item (`004A42B0` with
    /// `00423370`, which the renderer's `+0C`, `004A3AB0`, draws).
    fn name_tag(
        &mut self,
        _tag: VehicleNameTag,
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::VehicleNameTag,
        ))
    }
    /// The H6 style word `argument` (0055EEC8, loaded if absent).
    fn style_word(&mut self, _argument: i32) -> Result<u32, ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::VehicleNetwork,
        ))
    }
    /// The sine quarter table 0053DF00, which the zone's draw reads inline.
    /// None stops that draw.
    fn sine_quarter(&mut self) -> Option<[u16; 4096]> {
        None
    }
    /// 00440640's 00490030: the H12 light (+4/+8/+C, X and Z quartered by
    /// signed division) normalized like 0044FE17, in the style's colour.
    fn gate_light(
        &mut self,
        _style: u16,
    ) -> Result<SceneCommand, ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::GateLight,
        ))
    }
    /// Actual reached H7 lookup. Native checks/indexing consume signed
    /// LOWWORD; the complete supplied argument remains visible to the host.
    fn material_color(&mut self, argument: i32)
        -> Result<u32, ObjectDrawServiceError<Self::Error>>;
    /// Draws one object's model.
    fn model(
        &mut self,
        request: ObjectModelDrawSubmission<'_>,
    ) -> Result<(), ObjectDrawServiceError<Self::Error>>;
    ///0048CDB0 consumes the very same actor+140 owner after native draw
    ///callbacks capture weapon positions. The host lends current process RNG.
    fn drain_weapon_fire(
        &mut self,
        _arena: &mut ObjectArena,
        _actor: ObjectId,
    ) -> Result<usize, ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::MissingWeaponFiringServices,
        ))
    }
    /// 00486B30 for a ribbon with two or more nodes.
    fn draw_ribbon(
        &mut self,
        _arena: &mut ObjectArena,
        _ribbon: ObjectId,
        _context: &ObjectDrawContext,
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::EngineTrailRibbon,
        ))
    }
    /// 004777A0, the Force Field's dome, after its +2C 00477370 has set the
    /// light, while the field is on.
    fn draw_force_field(
        &mut self,
        _arena: &mut ObjectArena,
        _field: ObjectId,
        _context: &ObjectDrawContext,
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::ForceFieldForceField,
        ))
    }
    /// 00485E60's 0048FE60 and beam 00485520, after the laser's pose and
    /// reach: its quads, which draw the RNG.
    fn draw_laser(
        &mut self,
        _arena: &mut ObjectArena,
        _laser: ObjectId,
        _context: &ObjectDrawContext,
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::LaserLaser,
        ))
    }
    /// 00411570, the barrier's +2C, over its bolts in order: a bolt on the
    /// ground births its spark (004894A0), then each bolt deeper than 0x40
    /// is joined to both posts by beams.
    fn draw_barrier(
        &mut self,
        _arena: &mut ObjectArena,
        _barrier: ObjectId,
        _context: &ObjectDrawContext,
        _bolts: &[super::BarrierBolt],
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::BarrierBarrier,
        ))
    }
    /// Port option, not retail: whether a barrier the view turns away is
    /// drawn all the same, without its sparks: its beams reach into the view
    /// from out of it.
    fn whole_barriers(&self) -> bool {
        false
    }
    /// 0046FB50 after its 0047AFC0, a race gate's posts, each a top and a
    /// foot in draw order.
    fn draw_gate(
        &mut self,
        _arena: &mut ObjectArena,
        _gate: ObjectId,
        _context: &ObjectDrawContext,
        _posts: &[([u16; 3], [u16; 3])],
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::RaceGate,
        ))
    }
    /// 0042D7D0, the zone's +2C: particle type 2 at each point in order
    /// (00489A90(2, point, 0)).
    fn draw_zone(
        &mut self,
        _arena: &mut ObjectArena,
        _zone: ObjectId,
        _points: &[[u16; 3]],
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::HelniazineZoneZone,
        ))
    }
    /// 0046DAF0 owns collection, oriented particle emission and model policy.
    fn draw_timed_pickup(
        &mut self,
        _arena: &mut ObjectArena,
        _object: ObjectId,
        _context: &mut ObjectDrawContext,
        _process: &mut ObjectDrawProcessState,
        _lighting: &ObjectDrawLighting<'_>,
    ) -> Result<(), ObjectDrawServiceError<Self::Error>> {
        Err(ObjectDrawServiceError::UnownedCallback(
            ObjectDrawCallbackBoundary::MissingPickupServices,
        ))
    }
}

/// The ways object draw service can fail.
#[derive(Debug, PartialEq, Eq)]
pub enum ObjectDrawServiceError<E> {
    /// Reached required model fields/operations belong here only with
    /// recoverable queue custody. Queue/flush/custody errors remain Backend.
    UnownedCallback(ObjectDrawCallbackBoundary),
    /// The drawing backend failed.
    Backend(E),
}

/// What to do when an object's draw callback fails during the flag-0 pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flag0ObjectDrawFailurePolicy {
    /// Stop the pass.
    #[default]
    Stop,
    /// Retain the reached node/flags/context/model prefix, omit only this
    /// object's remaining draw callback phases, then read the fresh head.
    UnownedObjectDrawCallbackApproximation,
}

/// A request to run the flag-0 object draw pass: the context, the cone and the other inputs.
pub struct Flag0ObjectDrawRequest<'a, T, H> {
    pub context: &'a mut ObjectDrawContext,
    /// The near-callback cone: retail's, or the view's own where it reaches
    /// past retail's.
    pub cone: ObjectDrawCone,
    pub process: &'a mut ObjectDrawProcessState,
    /// Fresh full-DWORD55F448; this typed loan excludes arbitrary native aliases.
    pub network_flag: &'a u32,
    pub terrain: &'a mut T,
    pub lighting: ObjectDrawLighting<'a>,
    pub host: &'a mut H,
    pub failure_policy: Flag0ObjectDrawFailurePolicy,
}

/// The cone of manager `00479570`: an object reaches its near callback when its squared
/// distance is below twice the square of its depth along the view (plus its
/// extent), a 45-degree cone. Every original tier's focal is half its width,
/// so the cone matches the display's horizontal field of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectDrawCone {
    /// Retail's cone, with its native DWORD wrapping.
    Retail,
    /// Port option, the view a frame draws: on each axis (across, down)
    /// `half` pixels of it from the centre to its farther edge over that
    /// axis's `focal`. Its corners reach furthest, so the cone is
    /// `1 + (half[0] / focal[0])^2 + (half[1] / focal[1])^2` times the
    /// squared depth.
    View { half: [u32; 2], focal: [u32; 2] },
}

impl ObjectDrawCone {
    /// The cone of the view `projection` draws, out to its corners.
    /// Retail's tiers draw half their width at a focal of half their width
    /// and 3/4 of that down: a view reaching no further on either axis is
    /// retail's, and keeps retail's cone and with it retail's frame (what
    /// its corners show beyond the cone stays undrawn, as in retail). The
    /// Remastered camera's narrower focal (and its speed kick) and a
    /// widescreen frame reach further.
    pub fn for_projection(projection: crate::model_context::ModelProjection) -> Self {
        let half = [0, 1].map(|axis| {
            let [size, centre] = [projection.viewport[axis], projection.center[axis]];
            centre.max(size.wrapping_sub(centre)).max(0).unsigned_abs()
        });
        let focal = projection.focal.map(|focal| focal.max(1).unsigned_abs());
        if half[0] <= focal[0] && u64::from(half[1]) * 4 <= u64::from(focal[1]) * 3 {
            Self::Retail
        } else {
            Self::View { half, focal }
        }
    }

    /// Whether `squared` (the distance squared) lies inside the cone of a
    /// positive `depth`.
    fn admits(self, squared: u32, depth: i32) -> bool {
        match self {
            Self::Retail => squared < depth.wrapping_mul(depth).wrapping_mul(2) as u32,
            Self::View { half, focal } => {
                let [hx, hy] = half.map(u128::from);
                let [fx, fy] = focal.map(|focal| u128::from(focal) * u128::from(focal));
                let depth = depth.unsigned_abs() as u128;
                u128::from(squared) * fx * fy
                    < depth * depth * (fx * fy + hx * hx * fy + hy * hy * fx)
            }
        }
    }
}

/// A point at which a draw callback stops because the port does not own the rest.
#[derive(Debug, PartialEq, Eq)]
pub enum ObjectDrawCallbackBoundary {
    /// The dying effect's update stopped.
    DyingEffectStopped,
    /// The behavior registry's resource classes (the actors'
    /// 0047D910/00456180/00457620/00485E60/004860C0) without the services
    /// their draws read. 0048D820's objects leave the flag-0 list before any
    /// draw pass.
    BehaviorResource,
    /// The flamethrower's draw (004323B0) turns its basis, which needs the
    /// sine table.
    FlamethrowerBasis,
    /// The ribbon's own +2C 00486B30 with two or more nodes.
    EngineTrailRibbon,
    /// A reached ribbon draw that stopped: zero lengths or unwritten bytes.
    EngineTrailRibbonDraw {
        reason: String,
    },
    /// The Force Field's dome 004777A0.
    ForceFieldForceField,
    /// A reached dome that stopped: an unwritten projection byte, a zero
    /// divisor or a missing world input.
    ForceFieldForceFieldDraw {
        reason: String,
    },
    /// The laser's beam 00485520.
    LaserLaser,
    /// A reached beam that stopped: an unwritten aim or projection byte.
    LaserLaserDraw {
        reason: String,
    },
    /// The barrier's own +2C 00411570.
    BarrierBarrier,
    /// A reached barrier draw that stopped: an unwritten field, a zero
    /// divisor or an unprojected byte.
    BarrierBarrierDraw {
        reason: String,
    },
    /// A race gate's posts, `0046FB50`.
    RaceGate,
    /// A reached gate draw that stopped.
    RaceGateDraw {
        reason: String,
    },
    /// The zone's own +2C 0042D7D0.
    HelniazineZoneZone,
    /// The zone's draw turns its points by its timer +13C, which case 0x4A
    /// leaves to allocator residue: held while that start is unknown.
    HelniazineZoneZoneTimer,
    /// A reached zone draw that stopped: an unwritten field or no sine
    /// table.
    HelniazineZoneZoneDraw {
        reason: String,
    },
    /// The ball's 00403D30 placing a held ball: an unwritten field or no
    /// sine table.
    BallDraw {
        reason: String,
    },
    /// The object's construction was stopped.
    StoppedConstruction,
    /// Weapon firing services were not supplied.
    MissingWeaponFiringServices,
    /// Pickup services were not supplied.
    MissingPickupServices,
    /// The pickup draw stopped, with the reason.
    Pickup {
        reason: String,
    },
    /// The weapon fire stopped, with the reason.
    WeaponFire {
        reason: String,
    },
    /// The charge's draw 00456180: the process null or a field it reads.
    StickyCharge {
        reason: String,
    },
    /// The object's position.
    Position,
    /// The object's terrain light storage.
    TerrainLightStorage,
    /// Class 42's draw needs the UI state.
    UiState,
    /// The course gate's draw needs the H12 light and its style.
    GateLight,
    /// A flash field of the actor.
    ActorFlashField {
        offset: u16,
    },
    /// A network vehicle's draw without the session's settings.
    VehicleNetwork,
    /// Powerball's (mode 4) vehicle model swaps, 00420551..004205A2,
    /// without the resident models or the network game's team flag.
    VehiclePowerball,
    /// The name tag over a network vehicle that moved lately (settings +2C,
    /// vehicle +5A0) without its host's draw: 004A42B0's overlay item,
    /// 004205B2..004207C6.
    VehicleNameTag,
    /// The name tag's draw failed.
    VehicleNameTagDraw {
        reason: String,
    },
    /// A custom vertex of an object.
    CustomVertex {
        object: ObjectId,
        selector: i32,
        reason: super::ObjectCustomVertexError,
    },
    /// A model callback failed.
    ModelValue(ObjectModelCallbackError),
    /// Named per-model containment, not a successful native root return.
    /// The host must authenticate recoverable queue custody before choosing
    /// this arm for a required resource, opcode or vertex/value boundary.
    ModelFeature {
        model_slot: i16,
        reason: String,
    },
    /// A material feature the draw does not own.
    MaterialFeature {
        argument: i32,
        reason: String,
    },
    /// Port option: an object's draw in the tracer's draw of the models outside the view,
    /// on a copy of the game, wrote a runtime allocation it must leave
    /// ([`super::refusing_writes`]).
    ShownDrawWrite,
}

/// An object the flag-0 draw pass skipped, and why.
#[derive(Debug, PartialEq, Eq)]
pub struct Flag0ObjectDrawOmission {
    pub object: ObjectId,
    pub reason: ObjectDrawCallbackBoundary,
}

/// Portable invocation diagnostics, not original allocation/callback counters.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Flag0ObjectDrawOutcome {
    pub visited: usize,
    pub near_callbacks: usize,
    pub common_models: usize,
    pub late_models: usize,
    pub empty_behaviors: usize,
    pub firing_drains: usize,
    pub emitted_shots: usize,
    pub omissions: Vec<Flag0ObjectDrawOmission>,
    /// Port option: the objects inside the pass's radius whose near
    /// callback would draw but that its cone turned away (behind the eye,
    /// beside the view), in the order the pass met them: the tracer's
    /// models outside the view ([`ObjectArena::draw_near_callbacks`]). It
    /// decides nothing in the pass.
    pub culled: Vec<CulledObject>,
}

/// An object the pass's cone turned away: where it was, eye-relative in
/// world units (the cone's own differences, Y up), and its extent `+28`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CulledObject {
    pub id: ObjectId,
    pub offset: [i32; 3],
    pub extent: i32,
}

/// The ways flag0 object draw can fail.
#[derive(Debug, Error)]
pub enum Flag0ObjectDrawError<T, H> {
    /// Passed up unchanged from `super::ActorConstructionError`.
    #[error(transparent)]
    ActorConstruction(#[from] super::ActorConstructionError),
    /// Passed up unchanged from `ObjectError`.
    #[error(transparent)]
    Object(#[from] ObjectError),
    /// Passed up unchanged from `DerivedActorError`.
    #[error(transparent)]
    Derived(#[from] DerivedActorError),
    /// Passed up unchanged from `super::ProfilingError`.
    #[error(transparent)]
    Profiling(#[from] super::ProfilingError),
    /// Draw pass selected unavailable embedded Flag0 node value.
    #[error("draw pass selected unavailable embedded Flag0 node {0:?}")]
    NodeCustody(ObjectNode),
    /// Object draw callback requires reason.
    #[error("object {object:?} draw callback requires {reason:?}")]
    UnownedCallback {
        object: ObjectId,
        reason: ObjectDrawCallbackBoundary,
    },
    /// Current object terrain acquisition failed (the underlying error is carried along).
    #[error("current object terrain acquisition failed: {0}")]
    Terrain(T),
    /// Object draw backend failed (the underlying error is carried along).
    #[error("object draw backend failed: {0}")]
    Host(H),
    /// Passed up unchanged from `FrontendExecutableError`.
    #[error(transparent)]
    Executable(#[from] FrontendExecutableError),
}

impl ObjectArena {
    /// Runs the flag-0 draw pass over the objects, drawing each with its model.
    pub fn run_flag0_object_draw_pass<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        mut request: Flag0ObjectDrawRequest<'_, T, H>,
    ) -> Result<Flag0ObjectDrawOutcome, Flag0ObjectDrawError<T::Error, H::Error>> {
        let mut outcome = Flag0ObjectDrawOutcome::default();
        crate::event_log::object_draw(request.context.view.eye, request.context.far);
        //47957B..59E captures entry far and low-WORD eye, independently of
        //the live far later changed by47D910 or consumed by particle_emitter.
        let entry_far = request.context.far;
        let eye = request.context.view.eye.map(|value| value as u16);
        while let Some(&node) = self.list(ObjectList::Flag0Primary).first() {
            let owned = self.owned(node.object)?;
            if node.kind != ObjectNodeKind::Flag0
                || owned.memberships[ObjectNodeKind::Flag0 as usize]
                    != self.list_owners[ObjectList::Flag0Primary as usize]
            {
                return Err(Flag0ObjectDrawError::NodeCustody(node));
            }
            // 0047F7F0 links the node before the secondary list's tail.
            self.move_node(
                node.object,
                ObjectNodeKind::Flag0,
                ObjectList::Flag0Secondary,
            );
            outcome.visited += 1;
            crate::crash_log::step_object(crate::crash_log::Step::ObjectDraw, node.object.slot());
            super::allocation::take_refused();
            let result =
                self.draw_flag0_object(node.object, eye, entry_far, &mut request, &mut outcome);
            match result {
                Err(Flag0ObjectDrawError::UnownedCallback { object, reason })
                    if request.failure_policy
                        == Flag0ObjectDrawFailurePolicy::UnownedObjectDrawCallbackApproximation =>
                {
                    outcome
                        .omissions
                        .push(Flag0ObjectDrawOmission { object, reason });
                }
                // Port option: in the tracer's draw of the models outside the view
                // (only there are writes refused), a refused write ends this
                // object's draw, not the pass's.
                Err(_) if super::allocation::take_refused() => {
                    outcome.omissions.push(Flag0ObjectDrawOmission {
                        object: node.object,
                        reason: ObjectDrawCallbackBoundary::ShownDrawWrite,
                    });
                }
                Err(error) => return Err(error),
                Ok(()) => {}
            }
        }
        self.swap_flag0_lists();
        request.process.completion_53b890 = 1; //479827, only normal drain.
        Ok(outcome)
    }

    /// Port option, not retail: the near callbacks (`+2C`) of `objects` (a
    /// pass's [`Flag0ObjectDrawOutcome::culled`]), each admitted as the
    /// manager admits one, for the tracer's feed alone. Those callbacks
    /// write game state, so the world draw runs this only on its copies of
    /// the game (`world_scene`'s `GameAsDrawn`), whose runtime allocations
    /// refuse writes: an object whose draw meets one is left out of that
    /// draw. One a later draw took off the list is passed
    /// over.
    pub fn draw_near_callbacks<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        objects: &[ObjectId],
        mut request: Flag0ObjectDrawRequest<'_, T, H>,
    ) -> Result<Flag0ObjectDrawOutcome, Flag0ObjectDrawError<T::Error, H::Error>> {
        let mut outcome = Flag0ObjectDrawOutcome::default();
        for &source in objects {
            if !self
                .list(ObjectList::Flag0Primary)
                .iter()
                .any(|node| node.object == source)
            {
                continue;
            }
            crate::crash_log::step_object(crate::crash_log::Step::ObjectDraw, source.slot());
            let flags = self.object(source)?.base.flags | 0x0200_0000;
            mark_flag_change(&mut self.owned_mut(source)?.state.base, flags);
            outcome.near_callbacks += 1;
            super::allocation::take_refused();
            match self.draw_near_callback(source, &mut request, &mut outcome) {
                Err(Flag0ObjectDrawError::UnownedCallback { object, reason })
                    if request.failure_policy
                        == Flag0ObjectDrawFailurePolicy::UnownedObjectDrawCallbackApproximation =>
                {
                    outcome
                        .omissions
                        .push(Flag0ObjectDrawOmission { object, reason });
                }
                Err(_) if super::allocation::take_refused() => {
                    outcome.omissions.push(Flag0ObjectDrawOmission {
                        object: source,
                        reason: ObjectDrawCallbackBoundary::ShownDrawWrite,
                    });
                }
                Err(error) => return Err(error),
                Ok(()) => {}
            }
        }
        Ok(outcome)
    }

    /// Port option, not retail: the first player's craft when its view is
    /// first person (its view mode `+D0` above 0, where 00420510 draws no
    /// hull). It changes nothing.
    pub fn first_person_craft(&self) -> Option<ObjectId> {
        let (vehicle, _) = self.first_player_drive()?;
        (self.actor(vehicle).ok()?.mode_byte as i8 > 0).then_some(vehicle)
    }

    /// Port option, not retail: [`Self::first_person_craft`] with its view
    /// mode cleared, so its draw lays the hull as from behind. Only for a
    /// copy of the game ([`Self::draw_near_callbacks`]): the tracer's feed
    /// takes the hull, which the eye's rays skip.
    pub fn show_first_person_hull(&mut self) -> Option<ObjectId> {
        let vehicle = self.first_person_craft()?;
        self.actor_mut(vehicle).ok()?.mode_byte = 0;
        Some(vehicle)
    }

    /// Whether `source`'s near callback would draw something
    /// ([`Self::draw_near_callback`]): not the classes it only parks or
    /// lets fire, a ribbon without a second node, a light whose gate is shut.
    fn near_callback_draws(&self, source: ObjectId) -> Result<bool, ObjectError> {
        Ok(match &self.object(source)?.class {
            ObjectClass::Base
            | ObjectClass::SlowPlayerSpawner(_)
            | ObjectClass::BannerLauncher(_)
            | ObjectClass::FurnitureMarker(_)
            | ObjectClass::MapAnnotation(_)
            | ObjectClass::ParticleEmitter(_)
            | ObjectClass::WakeTrigger(_) => false,
            ObjectClass::EngineTrail(state) => state.nodes.len() >= 2,
            ObjectClass::TerrainLight { light, .. }
            | ObjectClass::RotatingTerrainLight { light, .. } => {
                light.as_ref().is_some_and(|light| light.draw_gate != 0)
            }
            _ => true,
        })
    }

    fn draw_flag0_object<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        eye: [u16; 3],
        entry_far: i32,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        if self.construction_is_stopped(source)? {
            return Err(Flag0ObjectDrawError::UnownedCallback {
                object: source,
                reason: ObjectDrawCallbackBoundary::StoppedConstruction,
            });
        }
        //Whole XYZ containment precedes clear: no native per-axis fault claim.
        let [x, y, z] = self.draw_position(source)?;
        let flags = self.object(source)?.base.flags & !0x0200_0000;
        mark_flag_change(&mut self.owned_mut(source)?.state.base, flags);
        let dx = i32::from(x.wrapping_sub(eye[0]) as i16);
        let dz = i32::from(z.wrapping_sub(eye[2]) as i16);
        let horizontal = dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)) as u32;
        let mut radius = i32::from(self.object(source)?.base.size).wrapping_add(entry_far);
        let terrain = request
            .terrain
            .terrain(self, source)
            .map_err(Flag0ObjectDrawError::Terrain)?;
        let excess = ground_excess(y, x, z, terrain);
        if excess > 0 {
            radius = radius.wrapping_add(excess.wrapping_mul(6));
        }
        if horizontal < radius.wrapping_mul(radius) as u32 {
            //4796A8 fresh Y after the acquisition, but saved X/Z differences.
            let current_y = self.draw_position(source)?[1];
            let dy = i32::from(current_y.wrapping_sub(eye[1]) as i16);
            let words = request.context.view.basis.words;
            let coefficient = |axis: usize| f64::from(f32::from_bits(words[7 + axis]));
            let dot = (f64::from(dy) * coefficient(1) + f64::from(dz) * coefficient(2))
                + f64::from(dx) * coefficient(0);
            let dot = super::actor::native_trunc_low32(dot)
                .wrapping_add(i32::from(self.object(source)?.base.size));
            let squared = horizontal.wrapping_add(dy.wrapping_mul(dy) as u32);
            if dot > 0 && request.cone.admits(squared, dot) {
                let flags = self.object(source)?.base.flags | 0x0200_0000;
                mark_flag_change(&mut self.owned_mut(source)?.state.base, flags);
                outcome.near_callbacks += 1;
                self.draw_near_callback(source, request, outcome)?;
            } else if request.host.whole_barriers() && self.barrier(source).is_ok() {
                self.draw_barrier(source, request, false)?;
            } else if self.near_callback_draws(source)? {
                outcome.culled.push(CulledObject {
                    id: source,
                    offset: [dx, dy, dz],
                    extent: i32::from(self.object(source)?.base.size),
                });
            }
        }
        //Near callback precedes fresh original-source pending and+18.
        if self.object(source)?.base.flags & 0x0100_0000 == 0 {
            return Ok(());
        }
        let Some(component) = self.draw_component_18(source)? else {
            return Ok(()); //NULL preserves source pending and skips+7C.
        };
        if self.object(component)?.base.flags & 0x0200_0000 == 0 {
            let packet = self.draw_packet(component, request.process)?;
            submit_model(self, packet, ModelRootMode::ManagerLate, request)?;
            outcome.late_models += 1;
        }
        let flags = self.object(source)?.base.flags & !0x0100_0000;
        mark_flag_change(&mut self.owned_mut(source)?.state.base, flags);
        if self.actor_behavior_presence_7c(component)? {
            self.draw_weapon_fire(component, request, outcome)?;
        }
        Ok(())
    }

    fn draw_weapon_fire<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        actor: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        if self
            .actor_behavior_storage(actor)?
            .as_ref()
            .is_some_and(|behavior| behavior.fire_head_00.is_none())
        {
            //The native empty branch does not acquire factory, audio or RNG.
            outcome.empty_behaviors += 1;
            return Ok(());
        }
        outcome.firing_drains += 1;
        let count = request
            .host
            .drain_weapon_fire(self, actor)
            .map_err(|error| match error {
                ObjectDrawServiceError::UnownedCallback(reason) => unowned(actor, reason),
                ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
            })?;
        outcome.emitted_shots += count;
        Ok(())
    }

    fn draw_near_callback<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        match &self.object(source)?.class {
            // 00409990 (00479E90(0)): these tables' draw only parks them.
            ObjectClass::Base
            | ObjectClass::SlowPlayerSpawner(_)
            | ObjectClass::BannerLauncher(_)
            | ObjectClass::FurnitureMarker(_)
            | ObjectClass::MapAnnotation(_) => {
                self.set_flag0(source, false)?;
                Ok(())
            }
            ObjectClass::ParticleEmitter(_) => {
                self.set_particle_emitter_draw_distance(source, request.context.far)?;
                Ok(())
            }
            // 00486B30 returns before any work without a second node.
            ObjectClass::EngineTrail(state) if state.nodes.len() < 2 => Ok(()),
            ObjectClass::EngineTrail(_) => request
                .host
                .draw_ribbon(self, source, request.context)
                .map_err(|error| match error {
                    ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                    ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
                }),
            ObjectClass::TimedPickup(_) => request
                .host
                .draw_timed_pickup(
                    self,
                    source,
                    request.context,
                    request.process,
                    &request.lighting,
                )
                .map_err(|error| match error {
                    ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                    ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
                }),
            // 00461C30/00461C60: the gate, then 0047AFC0, which takes the
            // basis from +48: selector 19's the shared one, selector 54's
            // its own.
            ObjectClass::TerrainLight { light, .. }
            | ObjectClass::RotatingTerrainLight { light, .. } => {
                let gate = light
                    .as_ref()
                    .ok_or_else(|| {
                        unowned(source, ObjectDrawCallbackBoundary::TerrainLightStorage)
                    })?
                    .draw_gate;
                if gate == 0 {
                    return Ok(());
                }
                self.draw_common_visual(source, request, outcome)
            }
            // 004012D0 draws nothing; with +4C set it fires outside UI state 3.
            ObjectClass::WakeTrigger(_) => {
                let ui_state = request
                    .host
                    .ui_state()
                    .ok_or_else(|| unowned(source, ObjectDrawCallbackBoundary::UiState))?;
                self.draw_wake_trigger(source, ui_state)?;
                Ok(())
            }
            // 00440640: the gate's light, then the common visual draw.
            ObjectClass::CourseGate(state) => {
                let style = if state.passed_72 != 0 { 0x28 } else { 0x0e };
                let light = request
                    .host
                    .gate_light(style)
                    .map_err(|error| match error {
                        ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                        ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
                    })?;
                request
                    .host
                    .scene(light)
                    .map_err(Flag0ObjectDrawError::Host)?;
                self.draw_common_visual(source, request, outcome)
            }
            // Selectors 22, 50 and 58 share the visual base's +2C 0047AFC0.
            ObjectClass::Visual(_)
            | ObjectClass::FadingVisual(_)
            | ObjectClass::WaterSplash(_)
            | ObjectClass::HintTrigger(_)
            | ObjectClass::AltitudeCeiling(_)
            | ObjectClass::TimedSpawner(_)
            | ObjectClass::RotatingVisual(_)
            | ObjectClass::SpawnMarker(_)
            | ObjectClass::SavePad(_)
            | ObjectClass::SinkingGround(_)
            | ObjectClass::RouteNode { .. } => self.draw_common_visual(source, request, outcome),
            // 00475D10: the visual in its holder's colour (H6 style 0x26 and
            // the holder, else 0x0E) as the published tint, restored after.
            ObjectClass::ArenaTerritory(territory) => {
                let style = match territory.owner_90 {
                    0 => 0x0e,
                    owner => 0x26 + i32::from(owner),
                };
                let tint = match request.host.style_word(style) {
                    Ok(word) => word,
                    Err(ObjectDrawServiceError::Backend(error)) => {
                        return Err(Flag0ObjectDrawError::Host(error))
                    }
                    Err(ObjectDrawServiceError::UnownedCallback(reason)) => {
                        return Err(unowned(source, reason))
                    }
                };
                let saved = std::mem::replace(&mut *request.lighting.tint_word, tint);
                let drawn = self.draw_common_visual(source, request, outcome);
                *request.lighting.tint_word = saved;
                drawn
            }
            ObjectClass::Flamethrower(_) => self.draw_flamethrower(source, request, outcome),
            // 0047AFC0 for the race and selector 71; a gate's 0046FB50 runs
            // it first, then draws its posts.
            ObjectClass::Race(race) => {
                let gate = matches!(race.part, super::RacePart::Gate(_));
                self.draw_common_visual(source, request, outcome)?;
                if gate {
                    self.draw_race_gate(source, request)?;
                }
                Ok(())
            }
            ObjectClass::Actor(actor) => {
                if matches!(&actor.extension, ActorExtension::DyingEffect(_)) {
                    return self.draw_dying_effect(source, request, outcome);
                }
                // 0045BB50, the banner's +2C: where its carrier is, then the
                // visual's 0047AFC0.
                if matches!(&actor.extension, ActorExtension::Banner(_)) {
                    self.place_banner_for_draw(source)?;
                    return self.draw_common_visual(source, request, outcome);
                }
                // 00403D30, the ball's +2C: a held ball at its holder's
                // reach (00403750), then the visual's 0047AFC0.
                if matches!(&actor.extension, ActorExtension::Boulders(state) if state.ball_148.is_some())
                {
                    let stopped = |reason: String| {
                        unowned(source, ObjectDrawCallbackBoundary::BallDraw { reason })
                    };
                    let sine = request
                        .host
                        .sine_quarter()
                        .ok_or_else(|| stopped("the sine table 0053DF00".into()))?;
                    self.place_drawn_ball::<std::convert::Infallible>(source, &sine)
                        .map_err(|error| match error {
                            super::BallError::Object(error) => error.into(),
                            other => stopped(other.to_string()),
                        })?;
                    return self.draw_common_visual(source, request, outcome);
                }
                if matches!(&actor.extension, ActorExtension::Barrier(_)) {
                    return self.draw_barrier(source, request, true);
                }
                if matches!(&actor.extension, ActorExtension::HelniazineZone(_)) {
                    return self.draw_helniazine_zone(source, request);
                }
                if matches!(&actor.extension, ActorExtension::ForceField(_)) {
                    return self.draw_force_field(source, request);
                }
                if matches!(&actor.extension, ActorExtension::FallingRock(_)) {
                    return self.draw_falling_rock(source, request, outcome);
                }
                // 0046E480, the Prison Unit's +2C: the common 0047D910, then
                // its hold's 004126E0, each held actor's own +2C.
                if let ActorExtension::PrisonUnit(prison) = &actor.extension {
                    let held = prison.hold_144.handles.clone();
                    self.draw_common_actor(source, request, outcome)?;
                    for handle in held {
                        if let Some(prisoner) = self
                            .resolve_actor_handle(handle)
                            .map_err(|_| ObjectError::MissingActorRegistry)?
                        {
                            self.draw_near_callback(prisoner, request, outcome)?;
                        }
                    }
                    return Ok(());
                }
                if matches!(&actor.extension, ActorExtension::BehaviorResource(_)) {
                    // 004860C0: the cannon shot's draw only moves and aims it;
                    // the laser's 00485E60 then reaches and draws its beam.
                    let settings_7c = request.host.settings_7c();
                    if let (true, Some(settings_7c)) = (self.is_cannon_shot(source), settings_7c) {
                        let network = *request.network_flag != 0;
                        self.pose_cannon_shot(source, network, settings_7c)
                            .map_err(|error| {
                                unowned(
                                    source,
                                    ObjectDrawCallbackBoundary::WeaponFire {
                                        reason: error.to_string(),
                                    },
                                )
                            })?;
                        if !self.is_laser(source) {
                            return Ok(());
                        }
                        self.reach_laser(source, network)?;
                        return request
                            .host
                            .draw_laser(self, source, request.context)
                            .map_err(|error| match error {
                                ObjectDrawServiceError::UnownedCallback(reason) => {
                                    unowned(source, reason)
                                }
                                ObjectDrawServiceError::Backend(error) => {
                                    Flag0ObjectDrawError::Host(error)
                                }
                            });
                    }
                    // 00456180: the charge first returns to the actor it
                    // sticks to, then draws as the grenade does.
                    if self.is_sticky_charge(source) {
                        let charge = |reason: String| {
                            unowned(source, ObjectDrawCallbackBoundary::StickyCharge { reason })
                        };
                        let null = request
                            .host
                            .process_null_handle()
                            .ok_or_else(|| charge("the process null 0054E894".into()))?;
                        self.pose_sticky_charge(source, null)
                            .map_err(|error| charge(error.to_string()))?;
                        return self.draw_common_actor(source, request, outcome);
                    }
                    // 0047D910: the grenade's draw is the common one; its
                    // model word 0xFFFF takes it off the list.
                    if self.is_thrown(source) {
                        return self.draw_common_actor(source, request, outcome);
                    }
                    // The Bomb's 00525AB4 keeps the common 0047D910.
                    if self.is_bomb(source) {
                        return self.draw_common_actor(source, request, outcome);
                    }
                    // 00457620: the missiles' too, unless live and flagged
                    // 0x10 (a player's unit), when the player holding it
                    // (0046B090) looks out of it instead.
                    if self.is_missile(source) {
                        let flags = self.object(source)?.base.flags;
                        if flags & 0x8000_0000 == 0 && flags & 0x10 != 0 {
                            if self.player_holding(self.actor(source)?.handle)?.is_some() {
                                return Ok(());
                            }
                        }
                        return self.draw_common_actor(source, request, outcome);
                    }
                    return Err(unowned(
                        source,
                        ObjectDrawCallbackBoundary::BehaviorResource,
                    ));
                }
                if matches!(&actor.extension, ActorExtension::Derived(state)
                    if matches!(&state.class, DerivedActorClass::AcamVehicle(_)))
                {
                    if request.host.attract_demo() != 0 {
                        self.set_flag0(source, false)?;
                        return Ok(());
                    }
                    return self.draw_ordinary_vehicle(source, request, outcome);
                }
                // The common 0047D910, which the +2C of selectors 8, 9, 10,
                // 21, 34, 35 and 36 (00427E60) and of 12 and 13 (004690E0,
                // through 00427E60) only forward to.
                self.draw_common_actor(source, request, outcome)
            }
        }
    }

    /// `0041D79C..0041D8D5`: the HUD lends a carried actor a position and a
    /// basis, calls its own draw `+2C` with the HUD's view, then gives back
    /// its position and its basis. Port omissions in the draw still give the
    /// pose back.
    pub fn draw_with_lent_pose<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        actor: ObjectId,
        position: [u16; 3],
        basis: MenuBasis,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
    ) -> Result<Flag0ObjectDrawOutcome, Flag0ObjectDrawError<T::Error, H::Error>> {
        let saved_position = self.object(actor)?.base.position_words;
        let saved_basis = self.actor(actor)?.rotating.basis;
        self.owned_mut(actor)?.state.base.position_words = Some(position);
        self.actor_mut(actor)?.rotating.basis = basis;
        let mut outcome = Flag0ObjectDrawOutcome::default();
        let drawn = self.draw_near_callback(actor, request, &mut outcome);
        self.owned_mut(actor)?.state.base.position_words = saved_position;
        self.actor_mut(actor)?.rotating.basis = saved_basis;
        drawn.map(|()| outcome)
    }

    /// `00477370`, the Force Field's +2C: the H12 light words (+4/+8/+C,
    /// X and Z quartered by signed division) normalized like 0044FE17 in
    /// grey 0x20 (00490030), the context at the field (0048FE60, which the
    /// host's projection takes), then the dome 004777A0 while it is on.
    fn draw_force_field<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let [x, y, z] = request
            .terrain
            .terrain(self, source)
            .map_err(Flag0ObjectDrawError::Terrain)?
            .light_direction_raw();
        let grey = super::actor::FORCE_FIELD_LIGHT_GREY;
        request
            .host
            .scene(SceneCommand::DirectionalLight {
                direction: crate::terrain_runtime::normalize_terrain_light([x / 4, y, z / 4]),
                rgb: [grey; 3],
            })
            .map_err(Flag0ObjectDrawError::Host)?;
        if !self.force_field(source)?.on_176 {
            return Ok(());
        }
        request
            .host
            .draw_force_field(self, source, request.context)
            .map_err(|error| match error {
                ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
            })
    }

    /// `00411570`: the bolts' ground heights read H12/0 at each bolt on the
    /// ground, then the host births the sparks (none unless `sparks`, a port
    /// option: [`Flag0ObjectDrawHost::whole_barriers`]) and draws the beams.
    fn draw_barrier<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        sparks: bool,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let stopped = |reason: String| {
            unowned(
                source,
                ObjectDrawCallbackBoundary::BarrierBarrierDraw { reason },
            )
        };
        let geometry = self
            .barrier_geometry(source)
            .map_err(|error| stopped(error.to_string()))?;
        let mut bolts = geometry
            .bolts(|xz| {
                request
                    .terrain
                    .terrain(self, source)
                    .map(|terrain| terrain.height_at(xz))
            })
            .map_err(|error| match error.split_host() {
                Err(error) => Flag0ObjectDrawError::Terrain(error),
                Ok(super::BarrierError::Object(error)) => error.into(),
                Ok(other) => stopped(other.to_string()),
            })?;
        for bolt in &mut bolts {
            bolt.spark &= sparks;
        }
        request
            .host
            .draw_barrier(self, source, request.context, &bolts)
            .map_err(|error| match error {
                ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
            })
    }

    /// `0046FB50`'s posts: their tops (`0046FC59`), then each foot 50 under
    /// the ground below its top (H12/0's `00450A30`).
    fn draw_race_gate<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let tops = self.gate_post_tops(source).map_err(|error| {
            unowned(
                source,
                ObjectDrawCallbackBoundary::RaceGateDraw {
                    reason: error.to_string(),
                },
            )
        })?;
        let mut posts = Vec::with_capacity(tops.len());
        for top in tops {
            let ground = request
                .terrain
                .terrain(self, source)
                .map_err(Flag0ObjectDrawError::Terrain)?
                .height_at([top[0], top[2]]);
            let foot = i32::from(ground).wrapping_sub(super::POST_SINK) as u16;
            posts.push((top, [top[0], foot, top[2]]));
        }
        request
            .host
            .draw_gate(self, source, request.context, &posts)
            .map_err(|error| match error {
                ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
            })
    }

    /// `0042D7D0`, the zone's +2C, which draws no model: its points, each on
    /// the ground under it (H12/0) plus 0x32, which the host births.
    fn draw_helniazine_zone<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let stopped = |reason: String| {
            unowned(
                source,
                ObjectDrawCallbackBoundary::HelniazineZoneZoneDraw { reason },
            )
        };
        let sine = request
            .host
            .sine_quarter()
            .ok_or_else(|| stopped("the sine table 0053DF00".into()))?;
        let points =
            self.helniazine_zone_draw_points(source, &sine)
                .map_err(|error| match error {
                    super::HelniazineZoneError::Object(error) => error.into(),
                    super::HelniazineZoneError::TimerResidue { .. } => {
                        unowned(source, ObjectDrawCallbackBoundary::HelniazineZoneZoneTimer)
                    }
                    other => stopped(other.to_string()),
                })?;
        let mut births = Vec::with_capacity(points.len());
        for [x, z] in points {
            let ground = request
                .terrain
                .terrain(self, source)
                .map_err(Flag0ObjectDrawError::Terrain)?
                .height_at([x, z]);
            births.push([x, super::actor::helniazine_zone_point_height(ground), z]);
        }
        request
            .host
            .draw_zone(self, source, &births)
            .map_err(|error| match error {
                ObjectDrawServiceError::UnownedCallback(reason) => unowned(source, reason),
                ObjectDrawServiceError::Backend(error) => Flag0ObjectDrawError::Host(error),
            })
    }

    ///4054C0 captures the referent position, temporarily lends helper XYZ and
    ///flag0 to its real+2C, then restores only after normal callback return.
    fn draw_dying_effect<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        self.draw_dying_effect_with(source, |arena, owner| {
            arena.draw_near_callback(owner, request, outcome)
        })
        .map_err(|error| match error {
            super::DyingEffectError::Service { error, .. } => error,
            super::DyingEffectError::Object(error) => error.into(),
            super::DyingEffectError::Construction(error) => error.into(),
            super::DyingEffectError::PreviouslyStopped(_)
            | super::DyingEffectError::Unwritten { .. } => {
                unowned(source, ObjectDrawCallbackBoundary::DyingEffectStopped)
            }
        })
    }

    fn draw_common_actor<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let [x, y, z] = self.draw_position(source)?;
        let terrain = request
            .terrain
            .terrain(self, source)
            .map_err(Flag0ObjectDrawError::Terrain)?;
        let excess = ground_excess(y, x, z, terrain);
        let saved_far = request.context.far;
        if excess > 0 {
            request.context.far = saved_far.wrapping_add(excess.wrapping_mul(4));
            request
                .host
                .scene(SceneCommand::PublishFade(SceneFade::new([
                    request.context.near,
                    request.context.far,
                ])))
                .map_err(Flag0ObjectDrawError::Host)?;
        }
        let c8 = self.actor(source)?.word_c8;
        if c8 != 0 {
            let ca = self.actor(source)?.word_ca.ok_or_else(|| {
                unowned(
                    source,
                    ObjectDrawCallbackBoundary::ActorFlashField { offset: 0xca },
                )
            })?;
            //47D9D2..E8's signed quotient. The flash consumer sign-extends
            //its LOWWORD; do not clamp this full positive DWORD first.
            let intensity = i32::from(c8) * 32767 / 31250;
            //Native MOV DX preserves an unspecified high half. Canonical H7
            //checks/indexing use only LOWWORD and its actual NULL callback
            //4EFBF0 ignores the full argument. This host domain excludes a
            //replacement miss callback that observes those unknown bits.
            flash::enter::<T::Error, H>(
                self,
                source,
                request.context,
                intensity,
                i32::from(ca),
                request.host,
            )?;
        }
        let drawn = self.draw_common_visual(source, request, outcome);
        // Native always finishes the model and restores below. A port
        // omission (an unowned model value or callback) stands in for that
        // normal draw, so the flash and far distance still return; otherwise
        // everything drawn after this actor keeps its fog. Host, terrain and
        // object faults keep their reached prefix.
        let drawn = match drawn {
            Err(error @ Flag0ObjectDrawError::UnownedCallback { .. }) => Err(error),
            Err(error) => return Err(error),
            Ok(()) => Ok(()),
        };
        //47D9F9 rereads C8 after model.
        if self.actor(source)?.word_c8 != 0 {
            flash::restore::<T::Error, H>(self, source, request.context, request.host)?;
        }
        if excess > 0 {
            request.context.far = saved_far;
            request
                .host
                .scene(SceneCommand::PublishFade(SceneFade::new([
                    request.context.near,
                    request.context.far,
                ])))
                .map_err(Flag0ObjectDrawError::Host)?;
        }
        drawn
    }

    /// 00454000, the rock's +2C: the context's fade bounds both 0x3FFF,
    /// which 0048FB00 publishes, the common actor draw 0047D910, then the
    /// context's own bounds back and published. As for the common actor
    /// draw, a port omission in the draw stands in for it and the bounds
    /// still return.
    fn draw_falling_rock<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let saved = [request.context.near, request.context.far];
        let fade = super::actor::ROCK_DRAW_FADE;
        request.context.near = fade;
        request.context.far = fade;
        request
            .host
            .scene(SceneCommand::PublishFade(SceneFade::new([fade, fade])))
            .map_err(Flag0ObjectDrawError::Host)?;
        let drawn = match self.draw_common_actor(source, request, outcome) {
            Err(error @ Flag0ObjectDrawError::UnownedCallback { .. }) => Err(error),
            Err(error) => return Err(error),
            Ok(()) => Ok(()),
        };
        [request.context.near, request.context.far] = saved;
        request
            .host
            .scene(SceneCommand::PublishFade(SceneFade::new(saved)))
            .map_err(Flag0ObjectDrawError::Host)?;
        drawn
    }

    /// 004323B0, the flamethrower's +2C: its basis turned a quarter in its
    /// Y-Z plane (0047A720(0x4000)), the common visual draw at the thrower,
    /// again at the flame's root, then the thrower's position and the saved
    /// basis back. As for the common actor draw, a port omission in the
    /// first draw stands in for it and the second still runs.
    fn draw_flamethrower<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        let math = request
            .host
            .basis_math()
            .ok_or_else(|| unowned(source, ObjectDrawCallbackBoundary::FlamethrowerBasis))?;
        let saved = self.flamethrower_turn_for_draw(source, &math)?;
        let first = self.draw_common_visual(source, request, outcome);
        if let Err(error) = &first {
            if !matches!(error, Flag0ObjectDrawError::UnownedCallback { .. }) {
                self.flamethrower_draw_restore(source, saved)?;
                return first;
            }
        }
        self.flamethrower_draw_at_root(source)?;
        let second = self.draw_common_visual(source, request, outcome);
        self.flamethrower_draw_restore(source, saved)?;
        first.and(second)
    }

    fn draw_common_visual<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
        &mut self,
        source: ObjectId,
        request: &mut Flag0ObjectDrawRequest<'_, T, H>,
        outcome: &mut Flag0ObjectDrawOutcome,
    ) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
        if self.draw_model_word(source)? == u16::MAX {
            self.set_flag0(source, false)?;
            return Ok(()); //Before any packet XYZ/+48/light read.
        }
        let packet = self.draw_packet(source, request.process)?;
        if self.object(source)?.base.flags & 0x80 == 0 {
            //Fresh position at47B062/75 is independent of captured packet.
            let [x, _, z] = self.draw_position(source)?;
            let light = object_grid_light([x, z], &request.lighting)?;
            let tint = request.lighting.tint_word.to_le_bytes();
            let ambient = std::array::from_fn(|i| i32::from(tint[i] >> 2) + i32::from(light[i]));
            request
                .host
                .scene(SceneCommand::AmbientLight(ambient))
                .map_err(Flag0ObjectDrawError::Host)?;
            let rgb = std::array::from_fn(|i| {
                (i32::from(tint[i]) + i32::from(light[i])).clamp(0, 255) as u8
            });
            request
                .host
                .scene(SceneCommand::DirectionalLight {
                    direction: request.lighting.direction,
                    rgb,
                })
                .map_err(Flag0ObjectDrawError::Host)?;
        }
        submit_model(self, packet, ModelRootMode::CommonVisual, request)?;
        outcome.common_models += 1;
        Ok(())
    }

    fn draw_position<T, H>(
        &self,
        source: ObjectId,
    ) -> Result<[u16; 3], Flag0ObjectDrawError<T, H>> {
        self.object(source)?
            .base
            .position_words
            .ok_or_else(|| unowned(source, ObjectDrawCallbackBoundary::Position))
    }

    fn draw_model_word(&self, source: ObjectId) -> Result<u16, ObjectError> {
        Ok(match &self.object(source)?.class {
            ObjectClass::Visual(visual)
            | ObjectClass::TerrainLight { visual, .. }
            | ObjectClass::RouteNode { visual, .. } => visual.model_word,
            ObjectClass::FadingVisual(state) => state.visual.model_word,
            ObjectClass::WaterSplash(state) => state.visual.model_word,
            ObjectClass::HintTrigger(state) => state.visual.model_word,
            ObjectClass::AltitudeCeiling(state) => state.visual.model_word,
            ObjectClass::TimedSpawner(state) => state.visual.model_word,
            ObjectClass::WakeTrigger(state) => state.visual.model_word,
            ObjectClass::CourseGate(gate) => gate.rotating.visual.model_word,
            ObjectClass::RotatingVisual(rotating)
            | ObjectClass::RotatingTerrainLight { rotating, .. } => rotating.visual.model_word,
            ObjectClass::SavePad(pad) => pad.rotating.visual.model_word,
            ObjectClass::SpawnMarker(marker) => marker.rotating.visual.model_word,
            ObjectClass::ArenaTerritory(territory) => territory.rotating.visual.model_word,
            ObjectClass::Race(race) => race.rotating.visual.model_word,
            ObjectClass::SinkingGround(patch) => patch.rotating.visual.model_word,
            ObjectClass::Flamethrower(flame) => flame.rotating.visual.model_word,
            ObjectClass::TimedPickup(pickup) => pickup.visual.model_word,
            ObjectClass::Actor(actor) => actor.rotating.visual.model_word,
            _ => return Err(ObjectError::NotVisual(source)),
        })
    }

    /// Port option, the tracer's: the H8 slot of the model `source` draws
    /// (a light's object, whose model sets where its light shines from);
    /// none for an object that draws no model: a terrain light whose draw
    /// gate is 0 (00461C30) names a model it never draws.
    pub(crate) fn model_slot_of(&self, source: ObjectId) -> Option<u16> {
        if let ObjectClass::TerrainLight { light, .. }
        | ObjectClass::RotatingTerrainLight { light, .. } = &self.object(source).ok()?.class
        {
            if light.as_ref().is_none_or(|light| light.draw_gate == 0) {
                return None;
            }
        }
        self.draw_model_word(source)
            .ok()
            .filter(|&word| word != 0 && word != 0xffff)
    }

    /// Port setting, not retail: the model, position and basis `source`
    /// draws with, as its draw takes them, for Ultra ground's footings
    /// ([`crate::ultra_footings`]); none for an object that draws no model.
    pub(crate) fn drawn_model(
        &self,
        source: ObjectId,
        process: &ObjectDrawProcessState,
    ) -> Option<ObjectModelPacket> {
        self.draw_packet::<(), ()>(source, process).ok()
    }

    fn draw_packet<T, H>(
        &self,
        source: ObjectId,
        process: &ObjectDrawProcessState,
    ) -> Result<ObjectModelPacket, Flag0ObjectDrawError<T, H>> {
        let model_slot = self.draw_model_word(source)? as i16;
        let position = self
            .draw_position(source)?
            .map(|word| i32::from(word as i16));
        let basis = match &self.object(source)?.class {
            ObjectClass::RotatingVisual(rotating)
            | ObjectClass::RotatingTerrainLight { rotating, .. } => MenuBasis {
                words: rotating.basis.words,
            },
            ObjectClass::SavePad(pad) => MenuBasis {
                words: pad.rotating.basis.words,
            },
            ObjectClass::SpawnMarker(marker) => MenuBasis {
                words: marker.rotating.basis.words,
            },
            ObjectClass::ArenaTerritory(territory) => MenuBasis {
                words: territory.rotating.basis.words,
            },
            ObjectClass::Race(race) => MenuBasis {
                words: race.rotating.basis.words,
            },
            ObjectClass::SinkingGround(patch) => MenuBasis {
                words: patch.rotating.basis.words,
            },
            // 00521A40's +48 is 004026B0, its own basis: 004323B0 turned it.
            ObjectClass::Flamethrower(flame) => MenuBasis {
                words: flame.rotating.basis.words,
            },
            ObjectClass::CourseGate(gate) => MenuBasis {
                words: gate.rotating.basis.words,
            },
            ObjectClass::Actor(actor) => MenuBasis {
                words: actor.rotating.basis.words,
            },
            ObjectClass::Visual(_)
            | ObjectClass::FadingVisual(_)
            | ObjectClass::WaterSplash(_)
            | ObjectClass::HintTrigger(_)
            | ObjectClass::AltitudeCeiling(_)
            | ObjectClass::TimedSpawner(_)
            | ObjectClass::WakeTrigger(_)
            | ObjectClass::TerrainLight { .. }
            | ObjectClass::RouteNode { .. } => process.shared_basis,
            _ => return Err(ObjectError::NotVisual(source).into()),
        };
        Ok(ObjectModelPacket {
            source,
            model_slot,
            position,
            basis,
        })
    }

    /// Canonical object-wide+18, distinct from actor+58/+64 queries.
    fn draw_component_18(&self, source: ObjectId) -> Result<Option<ObjectId>, ObjectError> {
        Ok(match &self.object(source)?.class {
            ObjectClass::Actor(_) => Some(source),
            ObjectClass::Base
            | ObjectClass::SlowPlayerSpawner(_)
            | ObjectClass::BannerLauncher(_)
            | ObjectClass::FurnitureMarker(_)
            | ObjectClass::ParticleEmitter(_)
            | ObjectClass::EngineTrail(_)
            | ObjectClass::MapAnnotation(_)
            | ObjectClass::Visual(_)
            | ObjectClass::FadingVisual(_)
            | ObjectClass::WaterSplash(_)
            | ObjectClass::HintTrigger(_)
            | ObjectClass::AltitudeCeiling(_)
            | ObjectClass::TimedSpawner(_)
            | ObjectClass::WakeTrigger(_)
            | ObjectClass::CourseGate(_)
            | ObjectClass::RotatingVisual(_)
            | ObjectClass::SpawnMarker(_)
            | ObjectClass::ArenaTerritory(_)
            | ObjectClass::Race(_)
            | ObjectClass::SavePad(_)
            | ObjectClass::SinkingGround(_)
            | ObjectClass::Flamethrower(_)
            | ObjectClass::TimedPickup(_)
            | ObjectClass::TerrainLight { .. }
            | ObjectClass::RotatingTerrainLight { .. }
            | ObjectClass::RouteNode { .. } => None,
        })
    }
}

fn unowned<T, H>(
    object: ObjectId,
    reason: ObjectDrawCallbackBoundary,
) -> Flag0ObjectDrawError<T, H> {
    Flag0ObjectDrawError::UnownedCallback { object, reason }
}

fn ground_excess(y: u16, x: u16, z: u16, terrain: &TerrainRuntime) -> i32 {
    let height = terrain.raw_height_at([x, z]) as i16;
    let plane = (terrain.plane_base() >> terrain.plane_shift()) as i16;
    i32::from(y as i16)
        .wrapping_sub(i32::from(height.max(plane)))
        .wrapping_sub(256)
}

fn object_grid_light(
    xz: [u16; 2],
    lighting: &ObjectDrawLighting<'_>,
) -> Result<[i8; 3], FrontendExecutableError> {
    let anchors = lighting.grid.anchors();
    let (_, mask) = spacing_pair(lighting.spacing);
    let align = ((!i32::from(mask)) >> 7) as u32;
    let cells: [u32; 2] = std::array::from_fn(|i| {
        (u32::from(xz[i]).wrapping_sub(u32::from(anchors[i])) >> 7) & 0x1ff & align
    });
    let [x, z] = cells;
    let bytes = if x < 90 && z < 90 {
        let at = ((z + x * 90) * 3) as usize;
        &lighting.grid.cells()[at..at + 3]
    } else {
        &lighting.executable.mapped(0x0052_6068, 4)?.bytes[..3]
    };
    Ok(std::array::from_fn(|i| bytes[i] as i8))
}

fn submit_model<T: ActorTerrainHost, H: Flag0ObjectDrawHost>(
    arena: &mut ObjectArena,
    packet: ObjectModelPacket,
    root: ModelRootMode,
    request: &mut Flag0ObjectDrawRequest<'_, T, H>,
) -> Result<(), Flag0ObjectDrawError<T::Error, H::Error>> {
    match request.host.model(ObjectModelDrawSubmission {
        arena,
        packet,
        root,
        context: request.context,
    }) {
        Ok(()) => Ok(()),
        Err(ObjectDrawServiceError::Backend(error)) => Err(Flag0ObjectDrawError::Host(error)),
        Err(ObjectDrawServiceError::UnownedCallback(reason)) => Err(unowned(packet.source, reason)),
    }
}
