//! A warpgate under Vulkan ([the plan](../../../docs/rt-plans/warpgate-effect.md)),
//! in six stages. Asleep, it is dark but for a rare tick of static on its
//! ring's emitters. As something comes near it wakes: the emitters spit
//! sparks, then throw bolts inward that lengthen and meet in the middle,
//! and dust creeps toward it. It breaches: a film of liquid splashes out from
//! there to the ring with a flash, a jolt of the view, a shock through the
//! air and a ring of dust off the ground. Open, the film ripples over the far
//! world, seen through it as through a window, the scenery behind the gate is
//! drawn in round the ring, arcs run along the ring without a pause and shed
//! sparks, a bolt strikes the ground now and then and dust streams in. Where
//! ground stands in the opening (Sanrel-Dek's round gate, until its ridge
//! falls) the arcs leap to it as well and the bolts come oftener. What
//! crosses draws the film to it and sets it heaving. When everything has left
//! the film winds up, tears into strands and snaps.
//!
//! Looks only: this reads the gate's state (`+168`, `+17C`, `+15C`, `+180`,
//! its ring and the things near it, [`WarpgateView`]) and the animation
//! clock (00546F30/34), and writes nothing the game reads. Its sparks and
//! dust are its own, with random numbers of its own, never the game's
//! particle pool or generator.

use crate::object_runtime::{GateExit, WarpgateView};
use crate::scene_feed::SceneCamera;

/// The gates a frame shows at most, the nearest first.
pub const MOST_GATES: usize = 2;
/// How near the nearest thing is as the gate's program reads it (its model
/// callback 0048B330, selector 1: `(1200 - +17C) / 1200`).
const SCAN: f32 = 1200.0;
/// Waking takes this long with the nearest thing holding off, the breach
/// this long, and the closing this long.
const WAKE_SECONDS: f32 = 3.5;
const BREACH_SECONDS: f32 = 1.2;
const CLOSE_SECONDS: f32 = 1.5;
/// The film takes this long from the breach to reach all round the ring,
/// however something coming in hurries the stage.
const FILM_SECONDS: f32 = 0.45;
/// Something coming in fast hurries the waking: it is done by this charge,
/// and the breach by the next.
const WAKE_BY: [f32; 2] = [0.3, 0.7];
const BREACH_BY: [f32; 2] = [0.7, 0.9];
/// The opening's radius in the approved sketch, which its speeds and sizes
/// are in pixels of.
const SKETCH_RADIUS: f32 = 84.0;
/// A gate farther than this from the eye keeps its stage but has no
/// lightning, sparks or dust, and does not show.
const PARTICLE_REACH: f32 = 8000.0;
/// The jolts and the flash fade out between these distances from the eye.
const JOLT_REACH: [f32; 2] = [1500.0, 4000.0];
/// How near the ring's plane (a share of the radius) a thing inside the
/// ring sets off the crossing's surge, and how far it frees the next.
const CROSS_NEAR: f32 = 0.25;
const CROSS_FREE: f32 = 0.5;
/// This near its nose is in the film.
const DIP_NEAR: f32 = 0.5;
/// Once it has stood between the eye and the craft for the first of these
/// seconds a gate starts to clear, and is clear at the second: a craft
/// driving in goes into a film.
const CLEARS: [f32; 2] = [0.4, 0.65];
/// A bolt strikes the ground after a wait between these, by chance and more
/// often a short one, for this long.
const STRIKE_WAIT: [f32; 2] = [3.0, 13.0];
const STRIKE_SECONDS: f32 = 0.22;
/// How long an arc along the ring lasts, and the longest pause before the
/// next in its place.
const ARC_SPAN: [f32; 2] = [0.3, 1.2];
const ARC_PAUSE: f32 = 0.2;
/// How far round the ring an arc runs by the time it breaks, in radians
/// (`gate`'s emitters are 0.63 apart, `gatering`'s 0.79), and how much of the
/// ring there is to each arc.
const ARC_RUN: [f32; 2] = [0.6, 1.3];
const ARC_ROOM: f32 = 0.94;
/// Ground standing this far up in the opening (from its middle, in radii)
/// starts to draw the gate's lightning into it, and draws it all at the
/// second: the ridge through Sanrel-Dek's round gate comes to its middle, any
/// other gate's ground to its foot.
const EARTHS: [f32; 2] = [-0.75, -0.2];
/// How long an arc into that ground lasts, and the longest pause before the
/// next in its place; the sparks a second each throws up off it; and the
/// share of [`STRIKE_WAIT`] a bolt then waits.
const EARTH_SPAN: [f32; 2] = [0.12, 0.45];
const EARTH_PAUSE: f32 = 0.08;
const EARTH_SPARKS: f32 = 55.0;
const EARTH_WAIT: f32 = 0.6;
/// The ground a bolt strikes is no lower than this under the opening's
/// middle, in radii: none leaps into a gulf under its gate.
const STRIKE_DEPTH: f32 = 2.0;
/// The sparks and dust kept at most.
const MOST_PARTICLES: usize = 1200;
/// The cues kept for the sound at most, when nothing takes them.
const MOST_CUES: usize = 64;

/// The ring of a gate model (H8 slot `model`), in the model's units: how
/// high its opening's middle stands over the gate's base and the radius of
/// the circle through its inner corners (62 `gate`'s are 508 up at the top,
/// 461 up 143 across, 339 and 188 up 232 across); half its depth at that rim
/// (62's inner corners stand 49 to each side of its plane), where its sparks
/// leave its faces; and those corners, its emitters: the first one's angle in
/// degrees (0 level on one side, 90 the top), how many would go all round,
/// and how many there are, over the top to the other side. The ring of 62 and
/// of 548 (`gatesmall`, the scientists') is open at the foot; that of 480
/// (`gatering`) goes all round. 548's is built a quarter turn round, facing
/// along the gate's X (`turned`): its scientists pass from anywhere near it
/// (0048B4EE), so only the eye can tell.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GateRing {
    pub model: u16,
    pub opening: [f32; 2],
    pub depth: f32,
    pub first: f32,
    pub sides: usize,
    pub corners: usize,
    #[serde(default)]
    pub turned: bool,
}

impl GateRing {
    /// Whether it goes all the way round.
    pub fn closed(&self) -> bool {
        self.corners >= self.sides
    }

    /// Emitter `index`'s angle on it.
    pub fn emitter(&self, index: usize) -> f32 {
        (self.first + index as f32 * 360.0 / self.sides as f32).to_radians()
    }

    /// How far out its inner rim is at `angle`, in the opening's radius: all
    /// of it at a corner, less along the straight sides between.
    fn rim_at(&self, angle: f32) -> f32 {
        let half = std::f32::consts::PI / self.sides as f32;
        half.cos() / ((angle - self.emitter(0)).rem_euclid(2.0 * half) - half).cos()
    }

    /// The angle from its first emitter over the top to its last, or all
    /// round.
    fn sweep(&self) -> f32 {
        let gaps = if self.closed() {
            self.sides
        } else {
            self.corners - 1
        };
        self.emitter(gaps) - self.emitter(0)
    }
}

/// A gate as the game has it and the ring it stands in.
pub type RingedGate = (WarpgateView, GateRing);

/// A gate's stage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Asleep,
    /// Waking, 0 to 1.
    Waking(f32),
    /// The breach, 0 to 1.
    Breach(f32),
    Open,
    /// Closing, 0 to 1.
    Closing(f32),
}

/// What the gate's sound hears of a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CueKind {
    /// An emitter's spark.
    Tick,
    Breach,
    /// A bolt striking the ground.
    Strike,
    Crossing,
    /// The gate snapping shut.
    Snap,
}

/// A moment for the gate's sound: what, and where from the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub kind: CueKind,
    pub at: [f32; 3],
}

/// A spark, a mote of dust or a puff of the breach's ring of dust.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Spark,
    Dust,
    Puff,
}

/// One of a gate's sparks or motes: from the opening's middle, in the
/// world's axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub kind: Kind,
    pub at: [f32; 3],
    pub velocity: [f32; 3],
    pub life: f32,
    pub span: f32,
}

/// A bolt striking the ground: what its shapes come from, where on the
/// ring's face it leaves from and where it lands (from the opening's middle)
/// and how much of it is left, 1 to 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub seed: u64,
    pub from: [f32; 3],
    pub ground: [f32; 3],
    pub left: f32,
}

/// An arc of an open gate: it leaps from an emitter to the ring beside it,
/// its far end runs on along the ring as it stands off it, and it breaks; or,
/// where ground stands in the opening ([`EARTHS`]), it leaps to that ground
/// and creeps over it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RimArc {
    /// What its shapes come from.
    pub seed: u64,
    /// Its ends, on the ring's face toward the eye (or on the ground), and
    /// the point its middle bows toward, from the opening's middle.
    pub ends: [[f32; 3]; 2],
    pub bow: [f32; 3],
    /// Its seconds so far (below 0: about to strike) and all it has.
    pub life: f32,
    pub span: f32,
    /// Its emitter's angle; how far round from there its far end is as it
    /// strikes and as it breaks; and how far its middle stands in from the
    /// ring and off its face, in its own lengths.
    from: f32,
    runs: [f32; 2],
    stands: [f32; 2],
    /// Where it lands on the ground instead: across the gate and off its
    /// plane, and how far across it has crept by the time it breaks.
    lands: Option<[f32; 3]>,
}

impl RimArc {
    /// Whether it burns.
    pub fn lives(&self) -> bool {
        (0.0..self.span).contains(&self.life)
    }

    /// Whether it leaps to the ground.
    pub fn earths(&self) -> bool {
        self.lands.is_some()
    }

    /// What its shape at `clock` comes from.
    pub fn shape(&self, clock: f64) -> u64 {
        hash(self.seed ^ (clock * SHAPES) as u64)
    }

    /// How bright it burns at `clock`: flaring as it strikes, flickering, and
    /// thinning out as it breaks.
    pub fn bright(&self, clock: f64) -> f32 {
        (0.55 + 0.45 * unit(self.shape(clock)) + 0.6 * (-20.0 * self.life).exp())
            * ((self.span - self.life) / 0.12).min(1.0)
    }

    /// How much of its life is over, 0 to 1.
    fn aged(&self) -> f32 {
        (self.life / self.span).clamp(0.0, 1.0)
    }

    /// Its far end's angle, along the ring.
    fn to(&self) -> f32 {
        self.from + self.runs[0] + (self.runs[1] - self.runs[0]) * self.aged()
    }
}

/// The arcs of a gate at once: as many as run along a whole ring clear of
/// the ground.
pub const ARCS: usize = 7;

/// How far round the ring `shape` from the angle `from`, `way` (1 or -1)
/// about it, an arc has room: none of `arcs` runs there, an open ring ends at
/// its foot, and any where it goes `under` the ground.
fn room_beside(
    shape: &GateRing,
    arcs: &[RimArc; ARCS],
    from: f32,
    way: f32,
    under: impl Fn(f32) -> bool,
) -> f32 {
    let tau = std::f32::consts::TAU;
    let end = if shape.closed() {
        tau
    } else {
        way * (shape.emitter(if way > 0.0 { shape.corners - 1 } else { 0 }) - from)
    };
    let free = arcs
        .iter()
        .filter(|arc| arc.span > 0.0 && !arc.earths())
        .filter_map(|arc| {
            let ends = [0.0, arc.runs[1]].map(|run| way * (arc.from + run - from));
            let far = ends[0].max(ends[1]);
            // Round a whole ring every arc is ahead, however far.
            let ahead = if shape.closed() {
                (far - 1.0e-3).rem_euclid(tau) + 1.0e-3
            } else {
                far
            };
            (ahead > 1.0e-3).then_some(ends[0].min(ends[1]) + ahead - far)
        })
        .fold(end, f32::min);
    let ground = (1..=(ARC_RUN[1] * 10.0) as usize)
        .map(|step| step as f32 * 0.1)
        .find(|run| under(from + way * run));
    ground.map_or(free, |run| free.min(run - 0.1))
}

/// One gate's effect, kept from frame to frame.
#[derive(Clone, Debug)]
struct GateState {
    /// The gate's scan point, which names it.
    key: [u16; 3],
    stage: Stage,
    /// Seconds in the stage, and since the gate was first seen.
    stage_seconds: f32,
    clock: f64,
    /// The film's own seconds, faster while it is stirred.
    waves: f64,
    /// Seconds since the breach, the last crossing and the last snap.
    since: [f32; 3],
    crossed: bool,
    /// Something's nose is in the film, or has been and it is still near.
    dipped: bool,
    strike: Option<Strike>,
    /// When the next bolt strikes, by `clock`; none until the gate is open.
    next_strike: Option<f64>,
    arcs: [RimArc; ARCS],
    /// The emitters under the ground, a bit each; how far that ground stands
    /// in the opening ([`EARTHS`]), 0 to 1; and how high it is under the
    /// opening's middle, or where something passes through, from that middle
    /// in radii.
    buried: u32,
    earthed: f32,
    foot: f32,
    particles: Vec<Particle>,
    /// When the next spark may tick for the sound.
    tick_after: f64,
    /// What has touched the open surface of late, each a ring of ripples
    /// spreading from there.
    touches: Vec<Touch>,
    /// The seconds it has stood between the eye and the craft, up to the last
    /// of [`CLEARS`], and how clear its film is to the eye, 0 to 1.
    between: f32,
    clear: f32,
}

/// Something touching a gate's surface: where (the opening's radius 1), how
/// long ago (seconds) and how hard (0 to 1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub at: [f32; 2],
    pub age: f32,
    pub strength: f32,
}

/// The touches a surface shows at once, and how long one's ripples last
/// (`gate_glimpse.glsl`'s GATE_TOUCH_SECONDS).
pub const TOUCHES: usize = 2;
pub const TOUCH_SECONDS: f32 = 2.6;
/// A touch's ripples die away at this rate (the shader's damping).
const TOUCH_DAMPING: f32 = 1.2;

impl Touch {
    /// How much of it is left.
    fn left(&self) -> f32 {
        self.strength * (-TOUCH_DAMPING * self.age).exp()
    }

    /// As the warp pass takes it: its place in two bytes, its age in 12
    /// bits of [`TOUCH_SECONDS`] and its strength in 4 (0: none).
    fn packed(&self) -> u32 {
        let age = ((self.age / TOUCH_SECONDS).clamp(0.0, 1.0) * 4095.0).round() as u32;
        let strength = (self.strength.clamp(0.0, 1.0) * 15.0).round() as u32;
        packed_place(self.at) | age << 16 | strength << 28
    }
}

/// Something on its way through a gate's surface: where across it (the
/// opening's radius 1), how near it (1 in it, 0 a radius off) and whether on
/// the eye's side of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Passing {
    pub at: [f32; 2],
    pub near: f32,
    pub before: bool,
}

impl Passing {
    /// As the warp pass takes it: its place in two bytes, how near it is in
    /// the next (0: nothing passes), then its side in a bit.
    fn packed(&self) -> u32 {
        let near = (self.near.clamp(0.0, 1.0) * 255.0).round() as u32;
        packed_place(self.at) | near << 16 | u32::from(self.before) << 24
    }
}

/// A place on the surface in two bytes (`gate_glimpse.glsl`'s `gate_place`).
fn packed_place(at: [f32; 2]) -> u32 {
    let [x, y] = at.map(|value| ((value.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u32);
    x | y << 8
}

/// The ring's bolts and arcs take a new shape this many times a second.
pub(crate) const SHAPES: f64 = 17.0;

/// A gate's name for its random shapes, from its scan point.
pub(crate) fn gate_name(key: [u16; 3]) -> u64 {
    hash(u64::from(key[0]) << 32 | u64::from(key[2]))
}

const BREACH: usize = 0;
const CROSSING: usize = 1;
const SNAP: usize = 2;

/// Every warpgate's effect in a world, stepped once a frame drawn.
#[derive(Clone, Debug, Default)]
pub struct GateEffects {
    gates: Vec<GateState>,
    last_micros: Option<u64>,
    random: u64,
    /// The latest moments for the sound, and how many there have been in
    /// all: the sound takes those it has not heard.
    pub cues: Vec<Cue>,
    pub cue_count: u64,
    /// The camera's right and forward axes as last drawn, for the sound.
    pub listener: Option<[[f32; 3]; 2]>,
    /// What the sound hears of each gate, as last stepped.
    pub heard: Vec<Heard>,
}

/// What the gates' sound takes of a frame ([`crate::gate_sound`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GateEars {
    pub heard: Vec<Heard>,
    pub cues: Vec<Cue>,
    pub cue_count: u64,
    pub listener: Option<[[f32; 3]; 2]>,
}

impl GateEffects {
    /// What the gates' sound takes of the effects as last stepped.
    pub fn ears(&self) -> GateEars {
        GateEars {
            heard: self.heard.clone(),
            cues: self.cues.clone(),
            cue_count: self.cue_count,
            listener: self.listener,
        }
    }
}

/// A gate as its sound hears it: where from the eye, how far the charge has
/// risen (waking), how open it is and how far it has closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub at: [f32; 3],
    pub wake: f32,
    pub open: f32,
    pub close: f32,
    /// How far ground stands in its opening ([`EARTHS`]), 0 to 1.
    pub earthed: f32,
}

type Point = [f32; 3];

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: Point) -> f32 {
    dot(a, a).sqrt()
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scaled(a: Point, by: f32) -> Point {
    a.map(|value| value * by)
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ramp(from: f32, to: f32, x: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// Where across the opening the thing crossing `view`'s gate is (the
/// opening's radius 1), no farther out than the ring.
fn place_across(view: &WarpgateView, [height, radius]: [f32; 2]) -> [f32; 2] {
    let [x, y] = view.crossing_at;
    let at = [x / radius, (y + view.radius - height) / radius];
    at.map(|value| value / at[0].hypot(at[1]).max(1.0))
}

/// SplitMix64.
pub(crate) fn hash(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A value in 0..1 for `seed`.
pub(crate) fn unit(seed: u64) -> f32 {
    (hash(seed) >> 40) as f32 / (1u64 << 24) as f32
}

/// The gate's charge from `+17C`.
pub fn charge(nearest: u16) -> f32 {
    ((SCAN - f32::from(nearest)) / SCAN).clamp(0.0, 1.0)
}

/// The light's flicker at `seconds`, 0.7 to 1.
pub fn flicker(seconds: f64) -> f32 {
    0.85 + 0.15 * ((seconds * 23.0).sin() * (seconds * 7.3).sin()) as f32
}

impl GateState {
    fn new(key: [u16; 3], lit: bool) -> Self {
        Self {
            key,
            // A gate first seen lit (the one the craft arrives by) stands
            // open already.
            stage: if lit { Stage::Open } else { Stage::Asleep },
            stage_seconds: 1.0,
            clock: 0.0,
            waves: 0.0,
            since: [f32::INFINITY; 3],
            crossed: lit,
            dipped: lit,
            strike: None,
            next_strike: None,
            arcs: Default::default(),
            buried: 0,
            earthed: 0.0,
            foot: 0.0,
            particles: Vec::new(),
            tick_after: 0.0,
            touches: Vec::new(),
            between: if lit { CLEARS[1] } else { 0.0 },
            clear: 0.0,
        }
    }

    /// How clear the film is to the eye, `middle` the opening's from there:
    /// all clear from behind, where a gate is no way in (it passes what comes
    /// from before it, 0048B86B; a `turned` ring has no such side), and from
    /// before it while it stands between the eye and the `craft` the eye
    /// follows, a while after that went through.
    fn see_through(&mut self, middle: Point, craft: Option<Point>, frame: &Frame, seconds: f32) {
        let before = dot(middle, frame.through);
        let blocks = craft.map_or(0.0, |craft| {
            let share = before / dot(craft, frame.through);
            if !(0.0..1.0).contains(&share) {
                return 0.0;
            }
            let at = add(scaled(craft, share), scaled(middle, -1.0));
            1.0 - smoothstep(1.1, 1.6, length(at) / frame.radius)
        });
        let way = if blocks > 0.0 { seconds } else { -seconds };
        self.between = (self.between + way).clamp(0.0, CLEARS[1]);
        self.clear = if before < 0.0 && !frame.shape.turned {
            1.0
        } else {
            blocks * ramp(CLEARS[0], CLEARS[1], self.between)
        };
    }

    /// The surface's step: its waves run on, up to three times as fast while
    /// it is stirred (ground standing in it stirs it a little all the time),
    /// and its ripples spread; something putting its nose in
    /// it touches it there (a bolt to the ground where it leaves the ring:
    /// [`GateEffects::strike`]). The oldest ripples die; of too many, the
    /// faintest goes.
    fn stir(&mut self, view: &WarpgateView, seconds: f32, opening: [f32; 2]) {
        let stirred = self.heaving().max(0.3 * self.earthed).min(1.0);
        self.waves += f64::from(seconds * (1.0 + 2.0 * stirred));
        for touch in &mut self.touches {
            touch.age += seconds;
        }
        self.touches.retain(|touch| touch.age < TOUCH_SECONDS);
        let dips = view
            .crossing
            .is_some_and(|depth| depth.abs() < DIP_NEAR * view.radius);
        if dips && !self.dipped && self.film() > 0.5 {
            // As if a moment old: they start at its outline.
            self.touches.push(Touch {
                at: place_across(view, opening),
                age: 0.1,
                strength: 0.85,
            });
        }
        self.dipped = dips || (self.dipped && view.crossing.is_some());
        while self.touches.len() > TOUCHES {
            let faintest = (0..self.touches.len())
                .min_by(|&a, &b| self.touches[a].left().total_cmp(&self.touches[b].left()))
                .expect("more than none");
            self.touches.remove(faintest);
        }
    }

    /// How far the waking has come and how open the surface is, each 0 to 1.
    fn wake(&self) -> f32 {
        match self.stage {
            Stage::Waking(wake) => wake,
            _ => 0.0,
        }
    }

    fn open(&self) -> f32 {
        match self.stage {
            Stage::Breach(breach) => (breach * 5.0).min(1.0),
            Stage::Open => 1.0,
            Stage::Closing(close) => 1.0 - close * close * close,
            _ => 0.0,
        }
    }

    fn close(&self) -> f32 {
        match self.stage {
            Stage::Closing(close) => close,
            _ => 0.0,
        }
    }

    /// How much of the opening the film covers (`gate_glimpse.glsl`'s
    /// `gate_hold`), 0 to 1.
    fn film(&self) -> f32 {
        (self.since[BREACH] / FILM_SECONDS).min(self.open())
    }

    /// How hard the film heaves from its breach and the last crossing, 1 at
    /// each and dying away.
    fn heaving(&self) -> f32 {
        let [breach, crossing, _] = self.since;
        (-(breach - 0.3).max(0.0) * 1.6).exp() + (-crossing * 2.2).exp()
    }

    /// The crossing's surge, 1 as it happens and fading.
    fn surge(&self, rate: f32) -> f32 {
        (-self.since[CROSSING] * rate).exp()
    }

    /// The stage's next step: the events it sets off.
    fn advance(&mut self, view: &WarpgateView, turned: bool, seconds: f32) -> Vec<CueKind> {
        let mut events = Vec::new();
        let charge = charge(view.nearest);
        let before = self.stage;
        self.stage = match self.stage {
            Stage::Asleep if view.lit => Stage::Waking(0.0),
            Stage::Asleep => Stage::Asleep,
            Stage::Waking(wake) if view.lit => {
                let wake =
                    (wake + seconds / WAKE_SECONDS).max(ramp(WAKE_BY[0], WAKE_BY[1], charge));
                if wake >= 1.0 {
                    events.push(CueKind::Breach);
                    Stage::Breach(0.0)
                } else {
                    Stage::Waking(wake)
                }
            }
            // The thing left before the breach: the charge runs down.
            Stage::Waking(wake) => {
                let wake = wake - seconds / CLOSE_SECONDS;
                if wake <= 0.0 {
                    Stage::Asleep
                } else {
                    Stage::Waking(wake)
                }
            }
            Stage::Breach(breach) => {
                let hurried = if view.lit {
                    ramp(BREACH_BY[0], BREACH_BY[1], charge)
                } else {
                    0.0
                };
                let breach = (breach + seconds / BREACH_SECONDS).max(hurried);
                if breach >= 1.0 {
                    Stage::Open
                } else {
                    Stage::Breach(breach)
                }
            }
            Stage::Open if view.lit => Stage::Open,
            Stage::Open => Stage::Closing(0.0),
            Stage::Closing(close) => {
                let close = close + seconds / CLOSE_SECONDS;
                if close >= 1.0 {
                    events.push(CueKind::Snap);
                    Stage::Asleep
                } else {
                    Stage::Closing(close)
                }
            }
        };
        if std::mem::discriminant(&before) != std::mem::discriminant(&self.stage) {
            self.stage_seconds = 0.0;
        } else {
            self.stage_seconds += seconds;
        }
        // Something inside the ring, at its plane: the crossing. From behind
        // it goes through nothing ([`Self::see_through`]).
        match view.crossing {
            Some(depth) if depth.abs() < CROSS_NEAR * view.radius => {
                if !self.crossed && self.open() > 0.0 && (depth < 0.0 || turned) {
                    events.push(CueKind::Crossing);
                }
                self.crossed = true;
            }
            Some(depth) if depth.abs() < CROSS_FREE * view.radius => {}
            _ => self.crossed = false,
        }
        for since in &mut self.since {
            *since += seconds;
        }
        for event in &events {
            match event {
                CueKind::Breach => self.since[BREACH] = 0.0,
                CueKind::Crossing => self.since[CROSSING] = 0.0,
                CueKind::Snap => self.since[SNAP] = 0.0,
                _ => {}
            }
        }
        events
    }
}

/// The gate's frame and sizes for a step: its axes, its ring and the
/// opening's radius.
struct Frame {
    across: Point,
    up: Point,
    through: Point,
    shape: GateRing,
    radius: f32,
    /// Half the ring's depth at its inner rim.
    depth: f32,
    /// A sketch pixel in world units.
    pixel: f32,
}

impl Frame {
    /// The point on the ring's plane at `angle`, `out` radii from the
    /// middle.
    fn ring(&self, angle: f32, out: f32) -> Point {
        add(
            scaled(self.across, angle.cos() * out * self.radius),
            scaled(self.up, angle.sin() * out * self.radius),
        )
    }

    /// Whether the ring at `angle` is under the ground.
    fn under(&self, angle: f32, floor: &impl Fn([f32; 2]) -> f32) -> bool {
        let at = self.ring(angle, 1.0);
        at[1] < floor([at[0], at[2]])
    }
}

impl GateEffects {
    fn next(&mut self) -> f32 {
        self.random = self.random.wrapping_add(1);
        unit(self.random)
    }

    fn between(&mut self, from: f32, to: f32) -> f32 {
        from + self.next() * (to - from)
    }

    /// How many of `rate` come this step: its whole part, and one more by
    /// its fraction.
    fn many(&mut self, rate: f32) -> usize {
        let whole = rate.floor();
        whole as usize + usize::from(self.next() < rate - whole)
    }

    /// The angle of one of `shape`'s emitters clear of the ground, by
    /// chance.
    fn emitter(&mut self, gate: &GateState, shape: &GateRing) -> Option<f32> {
        let clear = |index: &usize| gate.buried >> index & 1 == 0;
        let count = (0..shape.corners).filter(clear).count();
        let pick = (self.next() * count as f32) as usize;
        (0..shape.corners)
            .filter(clear)
            .nth(pick)
            .map(|index| shape.emitter(index))
    }

    /// A spark or a puff thrown up off the ground at `at`.
    fn thrown(&mut self, frame: &Frame, at: Point, kind: Kind) -> Particle {
        let way = self.between(0.0, std::f32::consts::TAU);
        let (slow, span) = match kind {
            Kind::Puff => (0.35, [0.5, 0.9]),
            _ => (1.0, [0.15, 0.42]),
        };
        let speed = self.between(110.0, 420.0) * frame.pixel * slow;
        let mut velocity = add(
            scaled(frame.across, way.cos() * speed),
            scaled(frame.through, way.sin() * speed),
        );
        velocity[1] += self.between(0.4, 1.1) * speed;
        Particle {
            kind,
            at: add(at, [0.0, 4.0, 0.0]),
            velocity,
            life: 0.0,
            span: self.between(span[0], span[1]),
        }
    }

    /// Step every gate of `views` to the animation clock `micros`, the eye
    /// at `eye` (world words) and the craft it follows at `craft` from there;
    /// `ground` gives the ground's height under a point from a gate's scan
    /// point (across X and Z, in world units), from that point's own height.
    pub fn step(
        &mut self,
        views: &[RingedGate],
        micros: u64,
        eye: [i32; 3],
        craft: Option<[f32; 3]>,
        ground: impl Fn([u16; 3], [f32; 2]) -> f32,
    ) {
        let seconds = self
            .last_micros
            .map_or(0.0, |last| micros.saturating_sub(last) as f32 / 1.0e6)
            .min(0.1);
        self.last_micros = Some(micros);
        let cues_before = self.cues.len();
        let mut gates = std::mem::take(&mut self.gates);
        gates.retain(|gate| views.iter().any(|(view, _)| view.centre == gate.key));
        self.heard.clear();
        for (view, shape) in views {
            let [height, radius] = shape.opening;
            let index = match gates.iter().position(|gate| gate.key == view.centre) {
                Some(index) => index,
                None => {
                    gates.push(GateState::new(view.centre, view.lit));
                    gates.len() - 1
                }
            };
            let gate = &mut gates[index];
            let [x_axis, y_axis, z_axis] = view.axes;
            let frame = Frame {
                across: x_axis,
                up: y_axis,
                through: z_axis,
                shape: *shape,
                radius,
                depth: shape.depth,
                pixel: radius / SKETCH_RADIUS,
            };
            // The opening's middle stands up the gate's Y axis from its scan
            // point (half its size up).
            let lift = height - view.radius;
            let middle: Point = std::array::from_fn(|axis| {
                f32::from(i32::from(view.centre[axis]).wrapping_sub(eye[axis]) as i16)
                    + lift * y_axis[axis]
            });
            let floor = |[x, z]: [f32; 2]| {
                let at = [x + lift * y_axis[0], z + lift * y_axis[2]];
                ground(view.centre, at) - lift * y_axis[1]
            };
            gate.clock += f64::from(seconds);
            let events = gate.advance(view, shape.turned, seconds);
            gate.stir(view, seconds, shape.opening);
            gate.see_through(middle, craft, &frame, seconds);
            let across = view
                .crossing
                .map_or(0.0, |_| place_across(view, shape.opening)[0]);
            // Down the gate's own axis: one stands on a cliff, on its side.
            let (mut above, mut below) = (0.0, 1.5);
            for _ in 0..11 {
                let down = 0.5 * (above + below);
                let [x, y, z] = add(
                    scaled(x_axis, across * radius),
                    scaled(y_axis, -down * radius),
                );
                *(if y > floor([x, z]) {
                    &mut above
                } else {
                    &mut below
                }) = down;
            }
            gate.foot = -below;
            let near = length(middle) < PARTICLE_REACH;
            if near {
                gate.buried = (0..shape.corners)
                    .filter(|&emitter| frame.under(shape.emitter(emitter), &floor))
                    .fold(0, |buried, emitter| buried | 1 << emitter);
                gate.earthed = ramp(EARTHS[0], EARTHS[1], floor([0.0; 2]) / radius);
                self.arc(gate, &frame, seconds, &floor, middle);
                self.spawn(gate, &frame, &events, seconds, &floor);
                self.strike(gate, &frame, seconds, &floor, middle);
                move_particles(gate, &frame, seconds);
            } else {
                gate.particles.clear();
                gate.strike = None;
                gate.arcs = Default::default();
            }
            for kind in events {
                self.cues.push(Cue { kind, at: middle });
            }
            // A spark's tick for the sound, a few a second at most.
            let ticking = match gate.stage {
                Stage::Asleep => 0.0,
                Stage::Waking(wake) => 2.0 + 10.0 * wake,
                _ => 5.0,
            };
            let sparks = gate
                .particles
                .iter()
                .any(|spark| spark.kind == Kind::Spark && spark.span - spark.life < seconds * 1.5);
            if near && sparks && gate.clock >= gate.tick_after && seconds > 0.0 {
                let wait = if ticking > 0.0 {
                    self.between(0.5, 1.5) / ticking
                } else {
                    0.0
                };
                gate.tick_after = gate.clock + f64::from(wait);
                self.cues.push(Cue {
                    kind: CueKind::Tick,
                    at: middle,
                });
            }
            self.heard.push(Heard {
                at: middle,
                wake: gate.wake(),
                open: gate.open(),
                close: gate.close(),
                earthed: gate.earthed,
            });
        }
        self.cue_count += (self.cues.len() - cues_before) as u64;
        let extra = self.cues.len().saturating_sub(MOST_CUES);
        self.cues.drain(..extra);
        self.gates = gates;
    }

    /// The step's new sparks and dust.
    fn spawn(
        &mut self,
        gate: &mut GateState,
        frame: &Frame,
        events: &[CueKind],
        seconds: f32,
        floor: &impl Fn([f32; 2]) -> f32,
    ) {
        let tau = std::f32::consts::TAU;
        let pixel = frame.pixel;
        let mut born = Vec::new();
        let (emitter_rate, rim_rate, dust_rate) = match gate.stage {
            Stage::Asleep => (0.7, 0.0, 0.0),
            Stage::Waking(wake) => (4.0 + 44.0 * wake * wake, 0.0, 30.0 * wake),
            Stage::Breach(breach) if breach < 0.8 => (0.0, 0.0, 90.0),
            Stage::Breach(_) | Stage::Open => (0.0, 24.0, 90.0),
            Stage::Closing(_) => (0.0, 28.0, 0.0),
        };
        // An emitter spits a spark out along the ring's plane.
        for _ in 0..self.many(emitter_rate * seconds) {
            let Some(emitter) = self.emitter(gate, &frame.shape) else {
                break;
            };
            let way = emitter + self.between(-1.3, 1.3);
            let speed = self.between(110.0, 460.0) * pixel;
            // Off the ring's face on one side, and away from it.
            let side = if self.next() < 0.5 { 1.0 } else { -1.0 };
            let aside = side * self.between(0.1, 0.5) * speed;
            born.push(Particle {
                kind: Kind::Spark,
                at: add(
                    frame.ring(emitter, 1.0),
                    scaled(frame.through, side * frame.depth),
                ),
                velocity: add(
                    frame.ring(way, speed / frame.radius),
                    scaled(frame.through, aside),
                ),
                life: 0.0,
                span: self.between(0.12, 0.38),
            });
        }
        // A spark flies off the rim sideways, where an arc runs on it.
        let feet = gate
            .arcs
            .map(|arc| (arc.lives() && !arc.earths()).then(|| arc.to()));
        for _ in 0..self.many(rim_rate * seconds) {
            let foot = feet[(self.next() * ARCS as f32) as usize % ARCS];
            let angle = match foot.or(feet.into_iter().flatten().next()) {
                Some(foot) => foot + self.between(-0.06, 0.06),
                None => self.between(0.0, tau),
            };
            let along =
                self.between(210.0, 580.0) * pixel * if self.next() < 0.5 { 1.0 } else { -1.0 };
            let out = self.between(35.0, 230.0) * pixel;
            let side = if self.next() < 0.5 { 1.0 } else { -1.0 };
            let aside = side * self.between(0.1, 0.5) * along.abs();
            let velocity = add(
                add(
                    frame.ring(angle + tau / 4.0, along / frame.radius),
                    frame.ring(angle, out / frame.radius),
                ),
                scaled(frame.through, aside),
            );
            born.push(Particle {
                kind: Kind::Spark,
                at: add(
                    frame.ring(angle, 1.0),
                    scaled(frame.through, side * frame.depth),
                ),
                velocity,
                life: 0.0,
                span: self.between(0.15, 0.42),
            });
        }
        for arc in gate.arcs {
            if arc.lives() && arc.earths() {
                for _ in 0..self.many(EARTH_SPARKS * seconds) {
                    born.push(self.thrown(frame, arc.ends[1], Kind::Spark));
                }
            }
        }
        // A mote of dust, off the ground round the gate or, a few, in the
        // air low by it.
        for _ in 0..self.many(dust_rate * seconds) {
            let x = self.between(-4.0, 4.0) * frame.radius;
            let z = self.between(-3.0, 3.0) * frame.radius;
            let flat = add(scaled(frame.across, x), scaled(frame.through, z));
            let low = floor([flat[0], flat[2]]);
            let y = if self.next() < 0.2 {
                self.between(low, 0.3 * frame.radius)
            } else {
                low + 2.0
            };
            born.push(Particle {
                kind: Kind::Dust,
                at: [flat[0], y, flat[2]],
                velocity: [0.0; 3],
                life: 0.0,
                span: 2.0,
            });
        }
        for event in events {
            let (count, speeds) = match event {
                CueKind::Breach => (170, [260.0, 1700.0]),
                CueKind::Crossing => (64, [210.0, 1100.0]),
                CueKind::Snap => (96, [210.0, 1350.0]),
                _ => continue,
            };
            for _ in 0..count {
                let angle = self.between(0.0, tau);
                // A spray, no wheel of spokes: most slow, a few fast, each
                // its own way.
                let speed = (speeds[0] + (speeds[1] - speeds[0]) * self.next().powf(1.5)) * pixel;
                let way = angle + self.between(-0.6, 0.6);
                let aside = self.between(-0.8, 0.8) * speed;
                born.push(Particle {
                    kind: Kind::Spark,
                    at: frame.ring(angle, 0.8),
                    velocity: add(
                        frame.ring(way, speed / frame.radius),
                        scaled(frame.through, aside),
                    ),
                    life: 0.0,
                    span: self.between(0.18, 0.6),
                });
            }
            if *event == CueKind::Breach {
                // The ring of dust blown off the ground under the gate.
                for _ in 0..120 {
                    let angle = self.between(0.0, tau);
                    let speed = self.between(330.0, 640.0) * pixel;
                    let way = add(
                        scaled(frame.across, angle.cos()),
                        scaled(frame.through, angle.sin()),
                    );
                    let from = scaled(way, 40.0 * pixel);
                    let mut velocity = scaled(way, speed);
                    velocity[1] += self.between(0.0, 60.0) * pixel;
                    born.push(Particle {
                        kind: Kind::Puff,
                        at: [from[0], floor([from[0], from[2]]) + 4.0, from[2]],
                        velocity,
                        life: 0.0,
                        span: self.between(0.5, 1.0),
                    });
                }
            }
        }
        let room = MOST_PARTICLES.saturating_sub(gate.particles.len());
        born.truncate(room);
        gate.particles.extend(born);
    }

    /// The gate's arcs while the film fills its ring, on the eye's side of
    /// it: along the ring, as many as there is ring clear of the ground for,
    /// and the rest into ground that stands in the opening. Each strikes at an
    /// emitter, breaks and after a moment strikes elsewhere.
    fn arc(
        &mut self,
        gate: &mut GateState,
        frame: &Frame,
        seconds: f32,
        floor: &impl Fn([f32; 2]) -> f32,
        middle: Point,
    ) {
        let running = gate.film() >= 1.0 && gate.close() == 0.0;
        let shape = frame.shape;
        let face = -dot(middle, frame.through).signum() * frame.depth;
        let clear = shape.corners - gate.buried.count_ones() as usize;
        let along = shape.sweep() * clear as f32 / shape.corners as f32 / ARC_ROOM;
        for index in 0..ARCS {
            let mut arc = gate.arcs[index];
            arc.life += seconds;
            if arc.life >= arc.span {
                gate.arcs[index] = RimArc::default();
                let new = if !running {
                    None
                } else if index < along.round() as usize {
                    self.along_ring(gate, frame, floor)
                } else {
                    self.into_ground(gate, frame)
                };
                let Some(new) = new else {
                    continue;
                };
                arc = new;
            }
            let on_face = |angle: f32, out: f32, off: f32| {
                add(frame.ring(angle, out), scaled(frame.through, face * off))
            };
            let start = on_face(arc.from, shape.rim_at(arc.from), 1.0);
            if let Some([across, off, creep]) = arc.lands {
                let at = on_face(
                    0.0,
                    (across + creep * arc.aged()) / frame.radius,
                    off / frame.depth,
                );
                let ground = [at[0], floor([at[0], at[2]]), at[2]];
                // The ground has gone from under it.
                if ground[1] < -1.2 * frame.radius {
                    arc.life = arc.span;
                }
                arc.ends = [start, ground];
                arc.bow = scaled(add(start, ground), 0.5);
                gate.arcs[index] = arc;
                continue;
            }
            // Its far end hops as it runs; its middle follows the ring round,
            // standing off it the farther the longer it is.
            let turn = (gate.clock * SHAPES) as u64;
            let to = arc.to() + 0.06 * (unit(arc.seed ^ turn) - 0.5);
            let [half, half_way] = [0.5 * (to - arc.from), 0.5 * (to + arc.from)];
            arc.ends = [start, on_face(to, shape.rim_at(to), 1.0)];
            let [inward, off] = arc.stands.map(|share| share * 2.0 * half.abs());
            arc.bow = on_face(
                half_way,
                2.0 * (shape.rim_at(half_way) - inward) - half.cos(),
                1.0 + 2.0 * off * frame.radius / frame.depth,
            );
            gate.arcs[index] = arc;
        }
    }

    /// An arc along the ring from any emitter clear of the ground toward
    /// either side of it, over a stretch none of the others has; none where
    /// there is none.
    fn along_ring(
        &mut self,
        gate: &GateState,
        frame: &Frame,
        floor: &impl Fn([f32; 2]) -> f32,
    ) -> Option<RimArc> {
        let shape = &frame.shape;
        let under = |angle: f32| frame.under(angle, floor);
        let ways = 2 * shape.corners;
        let first = (self.next() * ways as f32) as usize;
        let (from, way, room) = (first..first + ways)
            .map(|pick| {
                (
                    pick / 2 % shape.corners,
                    if pick % 2 == 0 { 1.0 } else { -1.0 },
                )
            })
            .filter(|(emitter, _)| gate.buried >> emitter & 1 == 0)
            .map(|(emitter, way)| {
                let from = shape.emitter(emitter);
                (from, way, room_beside(shape, &gate.arcs, from, way, under))
            })
            .find(|&(_, _, room)| room > ARC_RUN[0])?;
        let most = room.min(self.between(ARC_RUN[0], ARC_RUN[1]));
        Some(RimArc {
            seed: hash(self.random),
            life: -self.between(0.0, ARC_PAUSE),
            span: self.between(ARC_SPAN[0], ARC_SPAN[1]),
            from,
            runs: [way * self.between(0.15, 0.35), way * most],
            stands: [self.between(-0.05, 0.2), self.between(0.05, 0.3)],
            ..RimArc::default()
        })
    }

    /// An arc into the ground that stands in the opening, along the line the
    /// film meets it in; none, the likelier the lower the ground is.
    fn into_ground(&mut self, gate: &GateState, frame: &Frame) -> Option<RimArc> {
        if self.next() >= gate.earthed {
            return None;
        }
        let from = self.emitter(gate, &frame.shape)?;
        let across = from.cos() * self.between(0.25, 0.95) + self.between(-0.35, 0.35);
        Some(RimArc {
            seed: hash(self.random),
            life: -self.between(0.0, EARTH_PAUSE),
            span: self.between(EARTH_SPAN[0], EARTH_SPAN[1]),
            from,
            lands: Some([
                across * frame.radius,
                self.between(0.4, 1.8) * frame.depth,
                self.between(-0.25, 0.25) * frame.radius,
            ]),
            ..RimArc::default()
        })
    }

    /// The bolt to the ground, now and then while the gate stands open: after
    /// a wait of its own each time ([`STRIKE_WAIT`]).
    fn strike(
        &mut self,
        gate: &mut GateState,
        frame: &Frame,
        seconds: f32,
        floor: &impl Fn([f32; 2]) -> f32,
        middle: Point,
    ) {
        if let Some(strike) = &mut gate.strike {
            strike.left -= seconds / STRIKE_SECONDS;
        }
        gate.strike = gate
            .strike
            .filter(|strike| strike.left > 0.0 && gate.stage == Stage::Open);
        if gate.stage != Stage::Open {
            gate.next_strike = None;
            return;
        }
        if gate.next_strike.is_some_and(|at| gate.clock < at) {
            return;
        }
        let [least, most] =
            STRIKE_WAIT.map(|wait| wait * (1.0 - (1.0 - EARTH_WAIT) * gate.earthed));
        let wait = least + (most - least) * self.next().powi(2);
        let due = gate.next_strike.replace(gate.clock + f64::from(wait));
        if due.is_none() {
            // It has only now opened.
            return;
        }
        // To the ground clear of the opening, left or right of it, on the
        // eye's side of the gate, or, where that falls away or is a cliff's
        // face, to the first before the gate that is neither, if there is
        // any; from the ring's lower half, or its upper where ground stands
        // less in the way from there; and no farther than that ground.
        let hand = if self.next() < 0.5 { 1.0 } else { -1.0 };
        let low = self.between(0.1, 0.8);
        let turned = |low: f32| {
            if hand > 0.0 {
                -low
            } else {
                std::f32::consts::PI + low
            }
        };
        let side = -dot(middle, frame.through).signum();
        let x = hand * self.between(1.1, 2.4) * frame.radius;
        let z = side * self.between(0.25, 1.15) * frame.radius;
        let landing = (0..16).map(|step| step as f32).find_map(|step| {
            let at = add(
                scaled(frame.across, x * (1.0 - 0.07 * step)),
                scaled(frame.through, z + side * 0.25 * step * frame.radius),
            );
            let height = |x: f32, z: f32| floor([at[0] + x, at[2] + z]);
            let (ground, by) = (height(0.0, 0.0), 0.2 * frame.radius);
            let rises = [
                height(by, 0.0) - height(-by, 0.0),
                height(0.0, by) - height(0.0, -by),
            ];
            let level = rises[0].hypot(rises[1]) < 2.0 * by;
            (level && ground > -STRIKE_DEPTH * frame.radius).then_some([at[0], ground, at[2]])
        });
        let Some(aimed) = landing else {
            return;
        };
        let way = |angle: f32, step: usize| {
            let from = add(
                frame.ring(angle, 1.0),
                scaled(frame.through, side * frame.depth),
            );
            add(
                from,
                scaled(add(aimed, scaled(from, -1.0)), step as f32 / 40.0),
            )
        };
        let [upper, lower] = [-low, low].map(turned).map(|angle| {
            let stands = |at: Point| at[1] <= floor([at[0], at[2]]);
            let clear = (0..40).find(|&step| stands(way(angle, step)));
            (clear.unwrap_or(40), angle)
        });
        let (step, angle) = if upper.0 > lower.0 { upper } else { lower };
        if step == 0 {
            return;
        }
        let [x, _, z] = way(angle, step);
        let ground = [x, floor([x, z]), z];
        gate.strike = Some(Strike {
            seed: hash(self.random),
            from: way(angle, 0),
            ground,
            left: 1.0,
        });
        // It leaves the rim with a touch on the surface there.
        gate.touches.push(Touch {
            at: [angle.cos() * 0.97, angle.sin() * 0.97],
            age: 0.0,
            strength: 0.5,
        });
        // It throws up sparks and a little dust where it lands.
        for index in 0..14 {
            let kind = if index < 10 { Kind::Spark } else { Kind::Puff };
            gate.particles.push(self.thrown(frame, ground, kind));
        }
        self.cues.push(Cue {
            kind: CueKind::Strike,
            at: add(middle, ground),
        });
    }

    /// The gates as the frame shows them, the nearest [`MOST_GATES`] to
    /// the eye at `eye` that are not asleep, or whose snap still shows
    /// (their sparks show for every gate near, [`Self::particles`]): `sky`
    /// gives the colours of the place one leads to.
    pub fn scene(
        &self,
        views: &[RingedGate],
        eye: [i32; 3],
        mut sky: impl FnMut(GateExit) -> Option<[[f32; 3]; 3]>,
    ) -> Vec<SceneGate> {
        let mut shown: Vec<(f32, SceneGate)> = self
            .gates
            .iter()
            .filter_map(|gate| {
                let (view, shape) = views.iter().find(|(view, _)| view.centre == gate.key)?;
                let [height, radius] = shape.opening;
                let [x_axis, y_axis, _] = view.axes;
                let lift = height - view.radius;
                let centre: Point = std::array::from_fn(|axis| {
                    f32::from(i32::from(view.centre[axis]).wrapping_sub(eye[axis]) as i16)
                        + lift * y_axis[axis]
                });
                let far = length(centre);
                if far > PARTICLE_REACH {
                    return None;
                }
                let (wake, open) = (gate.wake(), gate.film());
                let [breach, crossing, snap] = gate.since;
                // The breach throws the film out; it swings back and settles.
                let swing = if breach < 3.0 {
                    (-2.6 * breach).exp() * (3.0 * std::f32::consts::PI * breach).sin()
                } else {
                    0.0
                };
                let flick = flicker(gate.clock);
                // A crossing's surge of light takes a few frames to rise.
                let surge = gate.surge(3.0) - gate.surge(28.0);
                // The air bends the harder for each blow, and as the film
                // closes, until it snaps.
                let held = open.max(0.3 * wake)
                    * (1.0 + 0.6 * (-4.0 * breach).exp() + 0.4 * gate.surge(4.0));
                let lens = match gate.stage {
                    Stage::Closing(close) => 1.0 + 0.6 * close,
                    _ => held.max(1.6 * (-9.0 * snap).exp()),
                };
                // Where the bolts meet: as they do, and into the breach.
                let (charge, left) = match gate.stage {
                    Stage::Waking(wake) => (wake, 1.0),
                    _ => (1.0, ramp(0.2, 0.05, breach)),
                };
                let meet = ramp(0.55, 0.55 + 1.0 / 2.4, charge)
                    * left
                    * (0.7 + 0.3 * unit((gate.clock * 30.0) as u64));
                // The bolts light the ground and the ring as they meet.
                let lit = open * flick * (1.0 + 2.0 * surge) + 0.25 * wake * wake + 0.6 * meet;
                // The jolts, the flash and the shocks.
                let reach = 1.0 - smoothstep(JOLT_REACH[0], JOLT_REACH[1], far);
                let mut zoom = 0.0;
                let mut shake = 0.0;
                for (since, strength) in [(breach - 0.08, 0.08), (crossing, 0.03), (snap, 0.04)] {
                    if since > 0.0 && since < 1.2 {
                        zoom += strength * (-since * 4.5).exp();
                        shake += strength * (160.0 / 960.0) * (-since * 5.0).exp();
                    }
                }
                // The view draws back in the last moments before the breach.
                zoom -= 0.012 * ramp(5.0 / 7.0, 1.0, wake).powi(2);
                let beat = (gate.clock * 40.0) as u64;
                // A crack of light, most of it gone in a fifth of a second.
                let flash = [
                    (breach, 1.3, 13.0),
                    (crossing, 0.55, 13.0),
                    (snap, 0.7, 14.0),
                ]
                .into_iter()
                .map(|(since, strength, rate): (f32, f32, f32)| strength * (-since * rate).exp())
                .fold(0.0, f32::max);
                // Too faint to see, the flash is over.
                let flash = if flash < 0.004 { 0.0 } else { flash };
                let pixel = radius / SKETCH_RADIUS;
                let shocks = [(breach - 0.1, 760.0), (crossing, 520.0), (snap, 620.0)].map(
                    |(since, speed): (f32, f32)| {
                        if since > 0.0 && since < 1.1 {
                            [radius + since * speed * pixel, 1.0 - since / 1.1]
                        } else {
                            [0.0; 2]
                        }
                    },
                );
                let scene = SceneGate {
                    centre,
                    across: x_axis.map(|value| value * radius),
                    up: y_axis.map(|value| value * radius),
                    stage: gate.stage,
                    wake,
                    open,
                    close: gate.close(),
                    ripple: 1.0 + 4.0 * gate.heaving() + 1.5 * gate.earthed,
                    swing,
                    lit: lit + 2.5 * (-breach * 4.5).exp(),
                    // Too faint to see, the bend is over.
                    lens: if lens < 0.004 { 0.0 } else { lens },
                    meet,
                    clock: gate.clock,
                    waves: gate.waves,
                    strike: gate.strike,
                    arcs: gate.arcs,
                    shape: *shape,
                    buried: gate.buried,
                    earthed: gate.earthed,
                    sky: view.exit.and_then(&mut sky),
                    far: view.exit,
                    touches: std::array::from_fn(|index| {
                        gate.touches.get(index).copied().unwrap_or_default()
                    }),
                    foot: gate.foot,
                    clear: gate.clear,
                    passing: view.crossing.map(|depth| Passing {
                        at: place_across(view, shape.opening),
                        near: 1.0 - (depth / view.radius).abs(),
                        before: depth * dot(centre, view.axes[2]) < 0.0,
                    }),
                    zoom: zoom * reach,
                    shake: [unit(beat) - 0.5, unit(beat ^ 0x900) - 0.5]
                        .map(|by| by * shake * reach),
                    flash: flash * reach,
                    shocks,
                    key: gate.key,
                };
                Some((far, scene))
            })
            .filter(|(_, gate)| gate.stage != Stage::Asleep || gate.jolts())
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        shown
            .into_iter()
            .take(MOST_GATES)
            .map(|(_, gate)| gate)
            .collect()
    }

    /// Every near gate's sparks and dust, asleep or not, with its name and
    /// its middle from the eye at `eye`.
    pub fn particles(
        &self,
        views: &[RingedGate],
        eye: [i32; 3],
    ) -> Vec<([u16; 3], Point, &[Particle])> {
        self.gates
            .iter()
            .filter(|gate| !gate.particles.is_empty())
            .filter_map(|gate| {
                let (view, shape) = views.iter().find(|(view, _)| view.centre == gate.key)?;
                let lift = shape.opening[0] - view.radius;
                let centre: Point = std::array::from_fn(|axis| {
                    f32::from(i32::from(view.centre[axis]).wrapping_sub(eye[axis]) as i16)
                        + lift * view.axes[1][axis]
                });
                Some((gate.key, centre, gate.particles.as_slice()))
            })
            .collect()
    }
}

/// Move `gate`'s sparks and dust by `seconds`: the sparks fall, the dust is
/// drawn to the opening with a swirl and dies in it, the puffs and the sparks
/// slow in the air.
fn move_particles(gate: &mut GateState, frame: &Frame, seconds: f32) {
    let pixel = frame.pixel;
    let pull = match gate.stage {
        Stage::Waking(wake) => 0.35 * wake,
        _ => gate.open(),
    };
    let surface = frame.radius * gate.open();
    for particle in &mut gate.particles {
        particle.life += seconds;
        match particle.kind {
            Kind::Spark => {
                particle.velocity = scaled(particle.velocity, 1.0 - 2.2 * seconds);
                particle.velocity[1] -= 380.0 * pixel * seconds;
            }
            Kind::Dust => {
                let far = length(particle.at).max(1.0);
                let toward = scaled(particle.at, -1.0 / far);
                let swirl = cross(frame.through, toward);
                let by = pull * (200.0 * pixel + 44000.0 * pixel * pixel / far) * seconds;
                particle.velocity = add(
                    particle.velocity,
                    scaled(add(toward, scaled(swirl, 0.55)), by),
                );
                particle.velocity = scaled(particle.velocity, 1.0 - 1.2 * seconds);
                if far < surface * 0.9 || (far < 12.0 * pixel && pull > 0.0) {
                    particle.life = particle.span;
                }
            }
            Kind::Puff => particle.velocity = scaled(particle.velocity, 1.0 - 2.4 * seconds),
        }
        particle.at = add(particle.at, scaled(particle.velocity, seconds));
    }
    gate.particles
        .retain(|particle| particle.life < particle.span);
}

/// The world a gate leads to as its surface shows it, read once from that
/// world's own data: its colours as Vulkan's sky draws it (overhead, at the
/// horizon, its fog's), retail's sky colour, its far terrain's (its tuned
/// fog's, where it has one) and its sun (what its sky is made from), where the opening's middle stands in it
/// (over the place a craft comes out at) and which way a craft faces there
/// (radians from +z toward +x), and its ground.
#[derive(Clone, Debug, PartialEq)]
pub struct FarWorld {
    pub exit: GateExit,
    pub world: u32,
    pub colours: [[f32; 3]; 3],
    pub sky: [f32; 3],
    pub far_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub sun: crate::scene_feed::SceneSun,
    pub light_base: [f32; 3],
    pub nightfall: f32,
    /// The sun's light on its ground, dimmer where the tracer has the world
    /// stand at dusk.
    pub light: [f32; 3],
    pub eye: [f32; 3],
    pub heading: f32,
    /// The ground's tiles and how many of them make a side
    /// ([`crate::scene_terrain::ground_tiles`]), and the world units a step
    /// of their height bytes rises.
    pub ground: (usize, Vec<u8>),
    pub rise: f32,
    /// Its highest ground, and its water's plane where it has one, with how
    /// much of the sky that mirrors at least (0: lava, which mirrors none).
    pub top: f32,
    pub water: Option<(f32, f32)>,
    /// Where its fog starts and ends as its own feed would have them
    /// ([`crate::scene_feed::SceneFog`]), and, under the tracer, the low and
    /// high ground its mist and fog lie by.
    pub fade: [f32; 2],
    pub levels: Option<[f32; 2]>,
    /// The fog on its ground: where it starts and ends, and the tracer's
    /// thickness there and how that grows (`pt_air.glsl`), or 0 for the
    /// raster's, whose textured ground fades out evenly between them.
    pub fog: [f32; 4],
    /// The tracer's mist: its density in thousandths a unit, how fast it
    /// thins with height, over which height, and the share it keeps.
    pub mist: [f32; 4],
    pub blends: BlendAtlas,
}

/// The textures of a world's ground tiles side by side, RGBA8, for a shader
/// to filter: [`BLEND_COLUMNS`] to a row and `rows` of them, the 55 blends by
/// rank, the water's and then a painted sky's ten, each `side` texels; and
/// the same at half the size and so on, down to a texel, each level under the
/// last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlendAtlas {
    pub side: usize,
    pub rows: usize,
    pub texels: Vec<u8>,
}

/// The atlas's textures along a row.
pub const BLEND_COLUMNS: usize = 8;

impl BlendAtlas {
    /// The atlas of `textures`, each its side and its texels by row; one of
    /// another size than the first is read at the nearest texel, and one
    /// that is missing stays black.
    pub fn new(textures: &[Option<(usize, usize, Vec<[u8; 4]>)>]) -> Self {
        let side = textures
            .iter()
            .flatten()
            .map(|(width, height, _)| width.max(height).next_power_of_two())
            .next()
            .unwrap_or(1);
        let mut atlas = Self {
            side,
            rows: textures.len().div_ceil(BLEND_COLUMNS),
            texels: Vec::new(),
        };
        let mut level: Vec<Vec<[u8; 4]>> = textures
            .iter()
            .map(|texture| match texture {
                Some((width, height, texels)) => (0..side * side)
                    .map(|at| texels[at / side * height / side * width + at % side * width / side])
                    .collect(),
                None => vec![[0, 0, 0, 255]; side * side],
            })
            .collect();
        let mut across = side;
        loop {
            let from = atlas.texels.len();
            atlas
                .texels
                .resize(from + atlas.rows * across * atlas.width() * 4, 0);
            for (index, texels) in level.iter().enumerate() {
                let [column, row] = [index % BLEND_COLUMNS, index / BLEND_COLUMNS];
                for (y, line) in texels.chunks_exact(across).enumerate() {
                    let at = ((row * across + y) * atlas.width() + column * across) * 4 + from;
                    atlas.texels[at..at + across * 4].copy_from_slice(line.as_flattened());
                }
            }
            if across == 1 {
                return atlas;
            }
            across /= 2;
            for texels in &mut level {
                *texels = (0..across * across)
                    .map(|at| {
                        let [x, y] = [at % across * 2, at / across * 2];
                        let four = [[0, 0], [1, 0], [0, 1], [1, 1]]
                            .map(|[right, down]| texels[(y + down) * across * 2 + x + right]);
                        std::array::from_fn(|channel| {
                            let sum: u32 = four.iter().map(|texel| u32::from(texel[channel])).sum();
                            (sum / 4) as u8
                        })
                    })
                    .collect();
            }
        }
    }

    pub fn width(&self) -> usize {
        BLEND_COLUMNS * self.side
    }

    pub fn height(&self) -> usize {
        self.texels.len() / 4 / self.width().max(1)
    }
}

/// The texels of a far world's facts ([`far_facts`]).
pub const FAR_FACTS: usize = 8;

/// What `vk_warp.frag` knows of `far` beside its ground, four floats each:
/// where the opening's middle stands and the heading there; its light on the
/// ground and its water's plane; its fog; and its colours overhead, at the
/// horizon and in the fog, with the rise of a height byte's step, a blend
/// texture's side and the highest ground; the least its water mirrors, the
/// rows of its textures (more than seven where its sky is painted) and how
/// far the view reaches there; and its mist.
pub fn far_facts(far: &FarWorld) -> [[f32; 4]; FAR_FACTS] {
    let with = |[r, g, b]: [f32; 3], w: f32| [r, g, b, w];
    let (plane, mirrors) = far.water.unwrap_or((-1.0e9, 0.0));
    [
        with(far.eye, far.heading),
        with(far.light, plane),
        far.fog,
        with(far.colours[0], far.rise),
        with(far.colours[1], far.blends.side as f32),
        with(far.colours[2], far.top),
        [mirrors, far.blends.rows as f32, far.fade[1], 0.0],
        far.mist,
    ]
}

/// The gate's own light, a cold white-blue (`gate_glimpse.glsl`'s
/// `GATE_COLD`).
pub const COLD: [f32; 3] = [0.74, 0.86, 1.0];

/// The colour an open gate lights what stands round it in: a little of its
/// own cold light, and the far world's that wells up in it, the hue of that
/// world's horizon at its fullest (`gate_glimpse.glsl`'s `gate_glow`).
fn spill(sky: Option<[[f32; 3]; 3]>) -> [f32; 3] {
    sky.map_or(COLD, |[_, horizon, _]| {
        let grey = 0.7 * horizon.into_iter().fold(f32::MAX, f32::min);
        let full = horizon.into_iter().fold(0.0, f32::max) - grey;
        std::array::from_fn(|channel| {
            0.2 * COLD[channel] + 0.8 * (horizon[channel] - grey) / full.max(0.01)
        })
    })
}

/// A gate as the frame shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneGate {
    /// The opening's middle, eye-relative.
    pub centre: [f32; 3],
    /// The gate's X and Y axes, each its radius long: the ring's plane.
    pub across: [f32; 3],
    pub up: [f32; 3],
    pub stage: Stage,
    /// How far the waking has come, how open the surface is and how far it
    /// has closed, each 0 to 1.
    pub wake: f32,
    pub open: f32,
    pub close: f32,
    /// How hard the surface ripples: 1 at rest, more after the breach and a
    /// crossing, and with ground in the opening.
    pub ripple: f32,
    /// The film's swing from the breach: out toward the viewer, back, and
    /// out again, dying away.
    pub swing: f32,
    /// The gate's light, flickering: about 1 open, more in a flash.
    pub lit: f32,
    /// How hard the scenery behind is drawn in round the ring.
    pub lens: f32,
    /// The glow where the waking bolts meet.
    pub meet: f32,
    /// Seconds since the gate was first seen, and the film's own.
    pub clock: f64,
    pub waves: f64,
    pub strike: Option<Strike>,
    pub arcs: [RimArc; ARCS],
    /// Its ring, and the emitters on it that are under the ground, a bit
    /// each.
    pub shape: GateRing,
    pub buried: u32,
    /// How far ground stands in the opening ([`EARTHS`]), 0 to 1.
    pub earthed: f32,
    /// The far world's sky, horizon and far ground colours (0 to 1, as
    /// drawn), none where its data could not be read.
    pub sky: Option<[[f32; 3]; 3]>,
    /// Where it leads.
    pub far: Option<GateExit>,
    /// What has touched its surface of late, and what is on its way
    /// through it.
    pub touches: [Touch; TOUCHES],
    pub passing: Option<Passing>,
    /// How high the ground stands under its middle, or where something
    /// passes through, from the middle in radii (-1 at the opening's foot).
    pub foot: f32,
    /// How clear the film is to the eye, 0 to 1: this world shows through it.
    pub clear: f32,
    /// The view's jolt toward the gate (a share of its size), its shake (a
    /// share of the view's width) and the flash, each already faded by the
    /// gate's distance.
    pub zoom: f32,
    pub shake: [f32; 2],
    pub flash: f32,
    /// The shocks through the air: each one's radius and strength (0: none).
    pub shocks: [[f32; 2]; 3],
    /// The gate's scan point, which names it.
    pub key: [u16; 3],
}

impl SceneGate {
    /// The opening's radius.
    pub fn radius(&self) -> f32 {
        length(self.across)
    }

    /// The unit normal through the opening.
    pub fn through(&self) -> [f32; 3] {
        let normal = cross(self.across, self.up);
        let size = length(normal).max(1.0e-6);
        normal.map(|value| value / size)
    }

    /// The point on the ring's plane at `angle`, `out` radii from the
    /// middle, eye-relative.
    pub fn ring(&self, angle: f32, out: f32) -> [f32; 3] {
        add(
            self.centre,
            add(
                scaled(self.across, angle.cos() * out),
                scaled(self.up, angle.sin() * out),
            ),
        )
    }

    /// Whether the view jolts, flashes or a shock runs.
    pub fn jolts(&self) -> bool {
        self.zoom != 0.0 || self.flash > 0.004 || self.shocks.iter().any(|shock| shock[1] > 0.0)
    }

    /// The light of its lightning ([`FOOT_REACH`]), the brightest first: the
    /// bolt's and its arcs' where they meet the ground, a little over it, and
    /// its arcs' along the ring; where, eye-relative, and how bright.
    pub fn feet(&self) -> impl Iterator<Item = ([f32; 3], f32)> + '_ {
        let bolt = self.strike.map(|strike| (strike.ground, 5.0 * strike.left));
        let arcs = |earths| {
            let arcs = self.arcs.iter();
            arcs.filter(move |arc| arc.lives() && arc.earths() == earths)
        };
        let over = |(at, bright)| (add(at, [0.0, 30.0, 0.0]), bright);
        let into_ground = arcs(true).map(|arc| (arc.ends[1], arc.bright(self.clock)));
        // Off the ring's face as far as that is deep: it lights the ring.
        let off = scaled(
            self.through(),
            -dot(self.centre, self.through()).signum() * self.shape.depth,
        );
        let along_ring =
            arcs(false).map(move |arc| (add(arc.bow, off), 0.5 * arc.bright(self.clock)));
        let lands = bolt.into_iter().chain(into_ground).map(over);
        lands
            .chain(along_ring)
            .map(|(at, bright)| (add(self.centre, at), bright))
    }

    /// Its emitters clear of the ground: each one's number and angle.
    pub fn emitters(&self) -> impl Iterator<Item = (usize, f32)> {
        let Self { shape, buried, .. } = *self;
        (0..shape.corners)
            .filter(move |index| buried >> index & 1 == 0)
            .map(move |index| (index, shape.emitter(index)))
    }

    /// The light it throws on what stands round it: the far world's
    /// ([`spill`]), and a flash's own, cold and white.
    pub fn light(&self) -> [f32; 3] {
        let (spill, flash) = (spill(self.sky), FLASH_LIGHT * self.flash);
        std::array::from_fn(|channel| spill[channel] * self.sheds() + COLD[channel] * flash)
    }

    /// How hard its own light falls on what stands round it: [`OPEN_LIGHT`]
    /// open, no more in a flare, whose light is its flash's, and little where
    /// its film is clear.
    fn sheds(&self) -> f32 {
        (OPEN_LIGHT + (1.0 - OPEN_LIGHT) * self.clear) * self.lit.min(1.0)
    }

    /// How much farther its light reaches in a flash.
    pub fn flare(&self) -> f32 {
        1.0 + 0.4 * self.flash
    }

    /// Whether anything of it shows over the world but its sparks.
    pub fn shows(&self) -> bool {
        self.open > 0.0 || self.wake > 0.0 || self.lens > 0.0 || self.meet > 0.0
    }

    /// Whether what stands at eye-relative `at` is before the ring's plane,
    /// on the eye's side of it.
    pub fn before(&self, at: [f32; 3]) -> bool {
        let through = self.through();
        let plane = dot(self.centre, through);
        (dot(at, through) - plane) * plane < 0.0
    }

    /// Whether the film hides what stands at eye-relative `at`: the eye's
    /// line to it runs through the opening, and it is not clear.
    pub fn hides(&self, at: [f32; 3]) -> bool {
        let through = self.through();
        let share = dot(self.centre, through) / dot(at, through);
        if self.open < 0.5 || self.clear > 0.5 || !(0.0..1.0).contains(&share) {
            return false;
        }
        let from = add(scaled(at, share), scaled(self.centre, -1.0));
        length(from) < self.radius()
    }
}

/// The clock's wrap for the shaders' waves (`gate_glimpse.glsl`'s
/// `GATE_CYCLE`).
const CYCLE: f64 = 3600.0;

/// A frame's gates as Vulkan's warp pass draws them over the world
/// (`vk_warp.frag`), with the view.
#[derive(Clone, Debug, PartialEq)]
pub struct GateWarp {
    pub camera: SceneCamera,
    pub gates: Vec<SceneGate>,
    /// The fans drawn over each gate's surface, added and depth-tested: its
    /// bolts, sparks and dust ([`crate::scene_gate`]); then, for before them
    /// all, those of the gates beyond the ones shown.
    pub fans: [Vec<Vec<crate::d3d_viewport::D3dTlVertex>>; MOST_GATES + 1],
    /// How far the world bends round the rim, a share of the radius.
    pub rim: f32,
    /// The view's jolts are on (the launcher's option).
    pub jolts: bool,
    /// The gate's light on what is round it, drawn by the pass (Vulkan's
    /// raster; the tracer lights it itself): its strength, and its reach in
    /// the opening's radii.
    pub light: Option<(f32, f32)>,
    /// The world the nearest gate leads to, whose sky and ground the device
    /// shows through the gates to it.
    pub far: Option<std::sync::Arc<FarWorld>>,
}

/// The floats of a gate in the tracer's frame block (`pt_frame.glsl`'s
/// `gates`), whose mirrors show its opening.
pub const MIRROR_FLOATS: usize = 28;

/// `gate` as the tracer's mirrors take it, eye-relative: its middle and
/// how open it is, its across axis and ripple, its up axis and how far it
/// has closed, the far world's zenith, horizon and ground colours with the
/// film's seconds, the light and whether the colours are known, whether its
/// ring goes all round and how clear its film is.
pub fn mirror_floats(gate: &SceneGate) -> [f32; MIRROR_FLOATS] {
    let [zenith, horizon, ground] = gate.sky.unwrap_or_default();
    let mut floats = [0.0; MIRROR_FLOATS];
    for (slot, (vector, w)) in [
        (gate.centre, gate.open),
        (gate.across, gate.ripple),
        (gate.up, gate.close),
        (zenith, (gate.waves % CYCLE) as f32),
        (horizon, gate.lit),
        (ground, f32::from(u8::from(gate.sky.is_some()))),
    ]
    .into_iter()
    .enumerate()
    {
        floats[4 * slot..4 * slot + 3].copy_from_slice(&vector);
        floats[4 * slot + 3] = w;
    }
    floats[24] = f32::from(u8::from(gate.shape.closed()));
    floats[25] = gate.clear;
    floats
}

/// The words of `vk_warp.frag`'s push constants (`Warp`).
pub const WARP_WORDS: usize = 32;
/// In the last of them, beside the pass: the device bound the far world's
/// sky, and its ground; the ring goes all round; and the pass is
/// [`feet_push`]'s.
pub const SHOWS_SKY: u32 = 2;
pub const SHOWS_GROUND: u32 = 4;
const CLOSED_RING: u32 = 8;
const FEET: u32 = 16;

/// The words every pass starts with: the view, the frame and the share of
/// the images the world fills.
fn view_words(camera: &SceneCamera, clock: f64, jitter: [f32; 2]) -> [f32; 8] {
    [
        camera.focal[0],
        camera.focal[1],
        camera.centre[0] + jitter[0],
        camera.centre[1] + jitter[1],
        camera.native[0] as f32,
        camera.native[1] as f32,
        camera.near,
        (clock % CYCLE) as f32,
    ]
}

/// The surface pass's push constants for `gate`: the world drawn over
/// `share` of the images' width and height, moved `jitter` native pixels
/// (the anti-aliasing's).
pub fn surface_push(
    warp: &GateWarp,
    gate: &SceneGate,
    share: [f32; 2],
    jitter: [f32; 2],
) -> [u32; WARP_WORDS] {
    let camera = &warp.camera;
    let [right, up, forward] = camera.basis;
    let view = |point: [f32; 3]| [dot(point, right), dot(point, up), dot(point, forward)];
    let [centre, across, up_axis] = [gate.centre, gate.across, gate.up].map(view);
    let (light, reach) = warp.light.unwrap_or((0.0, 1.0));
    let (sheds, flash) = (RASTER_SHEDS * gate.sheds(), FLASH_LIGHT * gate.flash);
    let mut floats = [0.0_f32; 28];
    floats[..8].copy_from_slice(&view_words(camera, gate.waves, jitter));
    floats[8..12].copy_from_slice(&[share[0], share[1], gate.ripple, gate.lens * warp.rim]);
    // It never wakes and closes at once.
    floats[12..16].copy_from_slice(&[centre[0], centre[1], centre[2], gate.wake - gate.close]);
    floats[16..20].copy_from_slice(&[across[0], across[1], across[2], gate.open]);
    floats[20..24].copy_from_slice(&[up_axis[0], up_axis[1], up_axis[2], gate.clear]);
    floats[24..28].copy_from_slice(&[
        gate.swing,
        gate.lit,
        light * (sheds + flash),
        reach * gate.radius() * gate.flare(),
    ]);
    let mut words = [0; WARP_WORDS];
    for (word, value) in words.iter_mut().zip(floats) {
        *word = value.to_bits();
    }
    // The touches on its surface; what is on its way through it, with how
    // far under the middle the ground is, in hundredths of a radius, in the
    // high seven bits; and with the pass the glow where the bolts meet, in
    // the second byte, the flash's share of its light, in the third, and how
    // far ground stands in it, in the last.
    words[28] = gate.touches[0].packed();
    words[29] = gate.touches[1].packed();
    words[30] = gate.passing.map_or(0, |passing| passing.packed());
    words[30] |= ((gate.foot * -100.0).clamp(0.0, 127.0).round() as u32) << 25;
    let byte = |share: f32| (share.clamp(0.0, 1.0) * 255.0).round() as u32;
    words[31] = byte(gate.meet) << 8 | byte(flash / (sheds + flash).max(1.0e-6)) << 16;
    words[31] |= byte(gate.earthed) << 24;
    if gate.shape.closed() {
        words[31] |= CLOSED_RING;
    }
    words
}

/// How far the light where its lightning meets the ground reaches
/// ([`SceneGate::feet`]), a share of the gate's own; of which a
/// frame's pass draws four.
pub const FOOT_REACH: f32 = 0.31;

/// The push constants of the pass that lights the ground where `gate`'s
/// lightning meets it, with the world drawn as [`surface_push`] has it, and
/// the native pixels it draws: none where no such light is seen, or the
/// frame lights itself (traced).
pub fn feet_push(
    warp: &GateWarp,
    gate: &SceneGate,
    share: [f32; 2],
    jitter: [f32; 2],
) -> Option<([u32; WARP_WORDS], [f32; 4])> {
    let (light, reach) = warp.light?;
    let reach = FOOT_REACH * reach * gate.radius();
    let mut floats = [0.0_f32; 28];
    floats[..8].copy_from_slice(&view_words(&warp.camera, gate.waves, jitter));
    floats[8..12].copy_from_slice(&[share[0], share[1], reach, 0.0]);
    let mut drawn: Option<[f32; 4]> = None;
    for (lamp, (at, bright)) in floats[12..].chunks_exact_mut(4).zip(gate.feet()) {
        let Some(rect) = surface_rect(&warp.camera, at, reach) else {
            continue;
        };
        let [x, y, z] = warp.camera.basis.map(|axis| dot(at, axis));
        // Harder than the tracer's: it only brightens the colour drawn.
        lamp.copy_from_slice(&[x, y, z, 1.5 * light * bright]);
        let [left, top, right, bottom] = drawn.unwrap_or(rect);
        drawn = Some([
            left.min(rect[0]),
            top.min(rect[1]),
            right.max(rect[2]),
            bottom.max(rect[3]),
        ]);
    }
    let mut words = [0; WARP_WORDS];
    for (word, value) in words.iter_mut().zip(floats) {
        *word = value.to_bits();
    }
    words[31] = FEET;
    Some((words, drawn?))
}

/// How hard the open gate lights the ground, its ring and the craft; and a
/// breach's flash, for a moment.
const OPEN_LIGHT: f32 = 2.5;
const FLASH_LIGHT: f32 = 5.0;
/// How much of the open gate's light plain Vulkan adds: the colours it
/// falls on hold retail's own light of the gate (0048BD40) already, which
/// the tracer's do not, and the two washed the ground out.
const RASTER_SHEDS: f32 = 0.4;

/// The jolt pass's push constants for `gate`, over the whole frame: none
/// where nothing jolts or the gate lies outside the view. With the
/// launcher's option off the view holds still: only the shocks and the
/// flash stay.
pub fn jolt_push(warp: &GateWarp, gate: &SceneGate) -> Option<[u32; WARP_WORDS]> {
    if !gate.jolts() {
        return None;
    }
    let camera = &warp.camera;
    // Only a gate the view faces jolts it: its ring's bounding sphere must
    // reach the camera's frustum, so a gate behind or off to the side leaves
    // the picture still. The depth fade does not decide facing.
    let mut facing = *camera;
    facing.far = f32::INFINITY;
    if !crate::world_scene::ViewFrustum::of(&facing).meets(gate.centre, gate.centre, gate.radius())
    {
        return None;
    }
    let [right, up, forward] = camera.basis;
    let centre = [
        dot(gate.centre, right),
        dot(gate.centre, up),
        dot(gate.centre, forward),
    ];
    let (zoom, shake) = if warp.jolts {
        (gate.zoom, gate.shake)
    } else {
        (0.0, [0.0; 2])
    };
    let mut floats = [0.0_f32; 28];
    floats[..8].copy_from_slice(&view_words(camera, gate.clock, [0.0; 2]));
    floats[8..12].copy_from_slice(&[1.0, 1.0, gate.radius(), 0.0]);
    floats[12..16].copy_from_slice(&[centre[0], centre[1], centre[2], gate.flash]);
    floats[16..20].copy_from_slice(&[
        gate.shocks[0][0],
        gate.shocks[1][0],
        gate.shocks[2][0],
        zoom,
    ]);
    floats[20..24].copy_from_slice(&[gate.shocks[0][1], gate.shocks[1][1], gate.shocks[2][1], 0.0]);
    floats[24..28].copy_from_slice(&[shake[0], shake[1], 0.0, 0.0]);
    let mut words = [0; WARP_WORDS];
    for (word, value) in words.iter_mut().zip(floats) {
        *word = value.to_bits();
    }
    words[31] = 1;
    Some(words)
}

/// The native pixels all within `reach` world units of eye-relative `middle`
/// can cover, none where that is behind the eye.
pub fn surface_rect(camera: &SceneCamera, middle: [f32; 3], reach: f32) -> Option<[f32; 4]> {
    let [right, up, forward] = camera.basis;
    let depth = dot(middle, forward);
    let size = [camera.native[0] as f32, camera.native[1] as f32];
    if depth < -reach {
        return None;
    }
    if depth < reach * 1.2 {
        return Some([0.0, 0.0, size[0], size[1]]);
    }
    let x = camera.centre[0] + camera.focal[0] * dot(middle, right) / depth;
    let y = camera.centre[1] - camera.focal[1] * dot(middle, up) / depth;
    // The sphere's outline reaches a little past its middle's.
    let out = reach / (depth - reach).max(1.0) * 1.05;
    let rect = [
        (x - out * camera.focal[0]).max(0.0),
        (y - out * camera.focal[1]).max(0.0),
        (x + out * camera.focal[0]).min(size[0]),
        (y + out * camera.focal[1]).min(size[1]),
    ];
    (rect[2] > rect[0] && rect[3] > rect[1]).then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring open at its foot, and one that goes all round.
    const RING: GateRing = GateRing {
        model: 62,
        opening: [200.0, 200.0],
        depth: 40.0,
        first: -18.0,
        sides: 10,
        corners: 7,
        turned: false,
    };
    const ROUND: GateRing = GateRing {
        model: 480,
        first: 0.0,
        sides: 8,
        corners: 8,
        ..RING
    };

    fn view(centre: [u16; 3], lit: bool, nearest: u16) -> RingedGate {
        let view = WarpgateView {
            model: 62,
            centre,
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            radius: 200.0,
            lit,
            nearest,
            exit: Some(GateExit::World { world: 4, pair: 0 }),
            crossing: None,
            crossing_at: [0.0; 2],
        };
        (view, RING)
    }

    fn run(effects: &mut GateEffects, views: &[RingedGate], micros: &mut u64, seconds: f32) {
        run_over(effects, views, micros, seconds, -200.0);
    }

    /// The same over ground at `height` from the opening's middle.
    fn run_over(
        effects: &mut GateEffects,
        views: &[RingedGate],
        micros: &mut u64,
        seconds: f32,
        height: f32,
    ) {
        for _ in 0..(seconds * 50.0).round() as usize {
            *micros += 20_000;
            effects.step(views, *micros, [0; 3], None, |_, _| height);
        }
    }

    fn stage(effects: &GateEffects) -> Stage {
        effects.gates[0].stage
    }

    /// Asleep until something is near; then waking for three and a half
    /// seconds, the breach, open; closing once it has left, and a snap.
    #[test]
    fn a_gate_wakes_breaches_opens_and_closes() {
        let mut effects = GateEffects::default();
        let mut micros = 0;
        let asleep = [view([0, 0, 900], false, 1200)];
        let near = [view([0, 0, 900], true, 1000)];
        run(&mut effects, &asleep, &mut micros, 1.0);
        assert_eq!(stage(&effects), Stage::Asleep);
        assert!(effects.scene(&asleep, [0; 3], |_| None).is_empty());
        run(&mut effects, &near, &mut micros, 2.0);
        assert!(matches!(stage(&effects), Stage::Waking(wake) if wake > 0.5 && wake < 0.65));
        assert!(effects.cues.iter().all(|cue| cue.kind == CueKind::Tick));
        run(&mut effects, &near, &mut micros, 1.7);
        assert!(matches!(stage(&effects), Stage::Breach(_)));
        assert_eq!(
            effects
                .cues
                .iter()
                .filter(|cue| cue.kind == CueKind::Breach)
                .count(),
            1
        );
        let shown = effects.scene(&near, [0; 3], |_| None);
        assert!(shown[0].flash > 0.0 && shown[0].zoom > 0.0 && shown[0].swing > 0.0);
        assert!(shown[0].shocks[0][1] > 0.0);
        run(&mut effects, &near, &mut micros, 1.5);
        assert_eq!(stage(&effects), Stage::Open);
        run(&mut effects, &near, &mut micros, 4.0);
        let shown = effects.scene(&near, [0; 3], |_| None);
        assert_eq!(
            (shown[0].open, shown[0].flash, shown[0].zoom),
            (1.0, 0.0, 0.0)
        );
        run(&mut effects, &asleep, &mut micros, 1.0);
        assert!(matches!(stage(&effects), Stage::Closing(_)));
        run(&mut effects, &asleep, &mut micros, 0.6);
        assert_eq!(stage(&effects), Stage::Asleep);
        assert!(effects.cues.iter().any(|cue| cue.kind == CueKind::Snap));
        // The snap's flash and shock still show though the gate sleeps.
        assert_eq!(effects.scene(&asleep, [0; 3], |_| None).len(), 1);
    }

    /// Something rushing in hurries the waking and the breach: the gate is
    /// open before it arrives. The film still takes its time to the ring.
    #[test]
    fn a_fast_approach_hurries_the_gate() {
        let mut effects = GateEffects::default();
        let mut micros = 0;
        run(
            &mut effects,
            &[view([0, 0, 900], false, 1200)],
            &mut micros,
            0.1,
        );
        run(
            &mut effects,
            &[view([0, 0, 900], true, 360)],
            &mut micros,
            0.04,
        );
        assert!(matches!(stage(&effects), Stage::Breach(_)));
        let close = [view([0, 0, 900], true, 100)];
        run(&mut effects, &close, &mut micros, 0.04);
        assert_eq!(stage(&effects), Stage::Open);
        let film = |effects: &GateEffects| effects.scene(&close, [0; 3], |_| None)[0].open;
        assert!(film(&effects) > 0.0 && film(&effects) < 0.3);
        run(&mut effects, &close, &mut micros, FILM_SECONDS);
        assert_eq!(film(&effects), 1.0);
    }

    /// A gate first seen lit stands open; a thing reaching its plane inside
    /// the ring surges it once, and again only after leaving, and its nose
    /// touches the film once. One that comes from behind surges only a ring
    /// that has no front.
    #[test]
    fn a_crossing_surges_once() {
        let mut effects = GateEffects::default();
        let mut micros = 0;
        let mut at = view([0, 0, 900], true, 0);
        run(&mut effects, &[at], &mut micros, 0.1);
        assert_eq!(stage(&effects), Stage::Open);
        let count = |effects: &GateEffects| {
            effects
                .cues
                .iter()
                .filter(|cue| cue.kind == CueKind::Crossing)
                .count()
        };
        at.0.crossing = Some(-150.0);
        run(&mut effects, &[at], &mut micros, 0.1);
        let dips = |effects: &GateEffects| {
            effects.gates[0]
                .touches
                .iter()
                .filter(|touch| touch.at == [0.0; 2])
                .count()
        };
        assert_eq!((count(&effects), dips(&effects)), (0, 0));
        for depth in [-30.0, 30.0] {
            at.0.crossing = Some(depth);
            run(&mut effects, &[at], &mut micros, 0.1);
        }
        assert_eq!((count(&effects), dips(&effects)), (1, 1));
        let shown = effects.scene(&[at], [0; 3], |_| None);
        assert!(shown[0].ripple > 2.0 && shown[0].flash > 0.0);
        at.0.crossing = None;
        run(&mut effects, &[at], &mut micros, 0.1);
        at.0.crossing = Some(-10.0);
        run(&mut effects, &[at], &mut micros, 0.1);
        assert_eq!(count(&effects), 2);
        for (turned, surges) in [(false, 2), (true, 3)] {
            at.1.turned = turned;
            for depth in [None, Some(150.0), Some(30.0), Some(-30.0)] {
                at.0.crossing = depth;
                run(&mut effects, &[at], &mut micros, 0.1);
            }
            assert_eq!(count(&effects), surges);
        }
    }

    /// The film is clear from behind, and from before it once it has stood a
    /// while between the eye and the craft: not as that goes through, nor
    /// while it is beside the ring. A gate that stood open as the craft came
    /// out of it is clear at once; a ring that has no front only for a craft
    /// beyond it.
    #[test]
    fn the_film_is_clear_between_the_eye_and_the_craft() {
        fn clear(effects: &mut GateEffects, gate: RingedGate, craft: Point, seconds: f32) -> f32 {
            for _ in 0..(seconds * 50.0).round() as usize {
                let micros = effects.last_micros.unwrap_or(0) + 20_000;
                effects.step(&[gate], micros, [0; 3], Some(craft), |_, _| -200.0);
            }
            effects.gates[0].clear
        }
        let (before, beyond) = ([0.0, 0.0, 600.0], [0.0, 0.0, 1200.0]);
        let ahead = view([0, 0, 900], true, 600);
        let mut effects = GateEffects::default();
        assert_eq!(clear(&mut effects, ahead, before, 1.0), 0.0);
        assert_eq!(clear(&mut effects, ahead, beyond, 0.3), 0.0);
        assert_eq!(clear(&mut effects, ahead, beyond, 0.5), 1.0);
        let shown = effects.scene(&[ahead], [0; 3], |_| None)[0];
        assert!(shown.open == 1.0 && !shown.hides([0.0, 0.0, 1800.0]));
        assert_eq!(clear(&mut effects, ahead, [900.0, 0.0, 1800.0], 0.1), 0.0);
        assert_eq!(clear(&mut GateEffects::default(), ahead, beyond, 0.1), 1.0);
        let mut behind = view([0, 0, 0_u16.wrapping_sub(900)], true, 600);
        for (turned, craft, expected) in [(false, beyond, 1.0), (true, beyond, 0.0)] {
            behind.1.turned = turned;
            let seen = clear(&mut GateEffects::default(), behind, craft, 0.1);
            assert_eq!(seen, expected);
        }
    }

    /// An open gate is hardly ever without an arc, each from the ring's
    /// inner rim to it, on the face toward the eye and over a stretch of its
    /// own, over the top of an open ring and all round a closed one. None
    /// strikes once it closes.
    #[test]
    fn arcs_run_along_the_ring_without_a_pause() {
        for (shape, reach) in [(RING, 216), (ROUND, 360)] {
            let half = std::f32::consts::PI / shape.sides as f32;
            for corner in (0..shape.corners).map(|corner| shape.emitter(corner)) {
                assert!((shape.rim_at(corner) - 1.0).abs() < 1.0e-4);
                assert!((shape.rim_at(corner + half) - half.cos()).abs() < 1.0e-4);
            }
            let lit = [(view([0, 0, 900], true, 600).0, shape)];
            let (mut effects, mut micros, mut quiet) = (GateEffects::default(), 0, 0);
            run(&mut effects, &lit, &mut micros, 0.5);
            let mut reached = [false; 360];
            for _ in 0..1000 {
                run(&mut effects, &lit, &mut micros, 0.04);
                let arcs = effects.gates[0].arcs.into_iter().filter(RimArc::lives);
                let arcs: Vec<RimArc> = arcs.collect();
                quiet += usize::from(arcs.is_empty());
                for [x, y, z] in arcs.iter().flat_map(|arc| arc.ends) {
                    let out = x.hypot(y) / 200.0;
                    let corner = (180.0 / shape.sides as f32).to_radians().cos();
                    assert!(
                        z == -40.0 && out > corner - 0.001 && out < 1.001,
                        "{out}, {z}"
                    );
                }
                // Half way between the degrees: no arc starts there.
                for (degree, reached) in reached.iter_mut().enumerate() {
                    let at = (degree as f32 + 0.5).to_radians();
                    let over = arcs.iter().filter(|arc| {
                        let (low, high) = (arc.from.min(arc.to()), arc.from.max(arc.to()));
                        (at - low).rem_euclid(std::f32::consts::TAU) < high - low
                    });
                    let over = over.count();
                    assert!(over < 2, "{over} arcs at {degree}");
                    *reached |= over > 0;
                }
            }
            assert!(quiet < 20, "{quiet}");
            let count = reached.iter().filter(|&&reached| reached).count();
            assert!(count <= reach && count > reach - 10, "{count} of {reach}");
            let left = [(view([0, 0, 900], false, 1200).0, shape)];
            run(&mut effects, &left, &mut micros, ARC_SPAN[1] + ARC_PAUSE);
            assert!(matches!(stage(&effects), Stage::Closing(_)));
            assert!(!effects.gates[0].arcs.iter().any(RimArc::lives));
        }
    }

    /// Ground standing up into the opening buries the emitters under it and
    /// draws arcs to itself, each with a light where it lands; ground at the
    /// foot of the ring does neither. The arcs along the ring light that.
    #[test]
    fn ground_in_the_opening_draws_arcs() {
        let lit = [(view([0, 0, 900], true, 600).0, ROUND)];
        for (height, buried, earthed) in [(-20.0, 0b1110_0000, true), (-200.0, 0, false)] {
            let (mut effects, mut micros, mut landed) = (GateEffects::default(), 0, 0);
            for _ in 0..200 {
                run_over(&mut effects, &lit, &mut micros, 0.04, height);
                let shown = effects.scene(&lit, [0; 3], |_| None)[0];
                assert_eq!((shown.buried, shown.earthed > 0.0), (buried, earthed));
                assert_eq!(shown.emitters().count(), 8 - buried.count_ones() as usize);
                let lands = shown.arcs.iter().filter(|arc| arc.lives() && arc.earths());
                let lands: Vec<&RimArc> = lands.collect();
                assert!(lands.iter().all(|arc| arc.ends[1][1] == height));
                let bolt = usize::from(shown.strike.is_some());
                let along = shown.arcs.iter().filter(|arc| arc.lives() && !arc.earths());
                assert_eq!(shown.feet().count(), lands.len() + bolt + along.count());
                landed += lands.len();
            }
            assert_eq!(landed > 200, earthed, "{landed}");
        }
    }

    /// A gate on its side stands on a cliff: its foot is where that is down
    /// its own axis, from the opening's middle.
    #[test]
    fn a_gate_on_a_cliff_finds_its_foot() {
        let opening = [250.0, 200.0];
        let (mut gate, _) = view([0, 0, 900], true, 600);
        gate.axes = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let mut effects = GateEffects::default();
        // The middle is 50 up that axis, 200 from the cliff.
        let cliff = |_, [x, _]: [f32; 2]| if x < 150.0 { -2000.0 } else { 2000.0 };
        effects.step(
            &[(gate, GateRing { opening, ..RING })],
            1,
            [0; 3],
            None,
            cliff,
        );
        let foot = effects.gates[0].foot;
        assert!((foot + 1.0).abs() < 0.01, "{foot}");
    }

    /// The bolts an open gate of `shape` throws at `ground` in ten minutes
    /// with the eye before it: when each struck, and itself.
    fn bolts(shape: GateRing, ground: impl Fn([f32; 2]) -> f32) -> Vec<(f32, Strike)> {
        let lit = [(view([0, 0, 900], true, 600).0, shape)];
        let (mut effects, mut struck) = (GateEffects::default(), Vec::new());
        for step in 1..=6000 {
            effects.step(&lit, step * 100_000, [0; 3], None, |_, at| ground(at));
            let mut cues = std::mem::take(&mut effects.cues).into_iter();
            if cues.any(|cue| cue.kind == CueKind::Strike) {
                struck.push((step as f32 * 0.1, effects.gates[0].strike.unwrap()));
            }
        }
        struck
    }

    /// Bolts strike the ground three to thirteen seconds apart, by chance
    /// and more often sooner; oftener where ground stands in the opening.
    #[test]
    fn bolts_strike_now_and_then() {
        for (shape, height, [least, most]) in
            [(RING, -200.0, [3.0, 13.0]), (ROUND, -20.0, [1.8, 7.8])]
        {
            let times: Vec<f32> = bolts(shape, |_| height).iter().map(|(at, _)| *at).collect();
            let mut waits: Vec<f32> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
            waits.sort_by(f32::total_cmp);
            let (short, long) = (waits[0], waits[waits.len() - 1]);
            assert!(short > least - 0.01 && short < least + 0.5, "{short}");
            assert!(long < most + 0.11 && long > most - 1.0, "{long}");
            let middle = waits[waits.len() / 2];
            assert!(middle < 0.7 * least + 0.3 * most, "{middle}");
        }
    }

    /// A bolt lands on level ground on the eye's side of the gate, past a
    /// gulf at its foot or short of a bank in its way, and none goes through
    /// ground.
    #[test]
    fn bolts_land_on_ground_the_eye_sees() {
        let flat = |_: [f32; 2]| -200.0;
        let gulf = |[_, z]: [f32; 2]| if z > -400.0 { -1500.0 } else { -260.0 };
        let bank = |[_, z]: [f32; 2]| {
            if (-140.0..-100.0).contains(&z) {
                -60.0
            } else {
                -200.0
            }
        };
        let grounds: [&dyn Fn([f32; 2]) -> f32; 3] = [&flat, &gulf, &bank];
        for (index, ground) in grounds.into_iter().enumerate() {
            let struck = bolts(RING, ground);
            assert!(struck.len() > 40, "{index}: {}", struck.len());
            for (
                _,
                Strike {
                    from, ground: at, ..
                },
            ) in &struck
            {
                assert!(from[2] == -40.0 && at[2] < -40.0 && at[1] == ground([at[0], at[2]]));
                assert!(at[1] > -400.0, "{index}: into the gulf, {at:?}");
                for share in (0..39).map(|step| step as f32 / 40.0) {
                    let way = add(*from, scaled(add(*at, scaled(*from, -1.0)), share));
                    assert!(
                        way[1] > ground([way[0], way[2]]),
                        "{index}: through {way:?}"
                    );
                }
            }
            let banked = struck
                .iter()
                .filter(|(_, bolt)| bolt.ground[1] == -60.0)
                .count();
            assert_eq!(banked > 0, index == 2);
        }
        // From the other side it is seen landing there.
        let mut effects = GateEffects::default();
        let behind = [view([0, 0, 900_u16.wrapping_neg()], true, 600)];
        run(&mut effects, &behind, &mut 0, 14.0);
        assert!(effects
            .cues
            .iter()
            .any(|cue| cue.kind == CueKind::Strike && cue.at[2] > -860.0));
        // Nothing but a gulf: none.
        assert!(bolts(RING, |_| -1500.0).is_empty());
    }

    /// The film hides what is behind it, not what is beside or before it.
    #[test]
    fn the_film_hides_what_is_behind_it() {
        let gate = SceneGate {
            centre: [0.0, 0.0, 900.0],
            across: [200.0, 0.0, 0.0],
            up: [0.0, 200.0, 0.0],
            open: 1.0,
            ..SceneGate::default()
        };
        assert!(gate.hides([380.0, 0.0, 1800.0]));
        for at in [[420.0, 0.0, 1800.0], [0.0, 0.0, 800.0], [0.0, 0.0, -900.0]] {
            assert!(!gate.hides(at), "{at:?}");
        }
        assert!(!SceneGate { open: 0.2, ..gate }.hides([0.0, 0.0, 1800.0]));
        // Before it is the eye's side of its plane, whichever way it faces.
        let turned = SceneGate {
            across: [-200.0, 0.0, 0.0],
            ..gate
        };
        for gate in [gate, turned] {
            assert!(gate.before([420.0, 0.0, 800.0]) && gate.before([0.0, 0.0, -900.0]));
            assert!(!gate.before([420.0, 0.0, 1000.0]));
        }
    }

    /// The same steps give the same sparks; the sparks fall and die, the
    /// dust ends in the opening, and a far gate keeps none.
    #[test]
    fn the_sparks_and_dust_are_its_own() {
        let near = [view([0, 0, 900], true, 600)];
        let mut micros = [0, 0];
        let mut pair = [GateEffects::default(), GateEffects::default()];
        for (effects, micros) in pair.iter_mut().zip(&mut micros) {
            run(effects, &near, micros, 3.0);
        }
        assert!(!pair[0].gates[0].particles.is_empty());
        assert_eq!(pair[0].gates[0].particles, pair[1].gates[0].particles);
        let most = pair[0].gates[0].particles.len();
        assert!(most <= MOST_PARTICLES);
        let asleep = [view([0, 0, 900], false, 1200)];
        run(&mut pair[0], &asleep, &mut micros[0], 6.0);
        assert!(pair[0].gates[0].particles.len() < 20);
        let far = [view([0, 0, 20000], true, 600)];
        let mut effects = GateEffects::default();
        let mut clock = 0;
        run(&mut effects, &far, &mut clock, 1.0);
        assert!(effects.gates[0].particles.is_empty());
    }

    /// The far world's textures side by side, each level under the last
    /// where `vk_warp.frag` looks for it, a missing one black, in as many
    /// rows as they take.
    #[test]
    fn the_far_worlds_textures_stand_in_levels() {
        let grey = |value: u8| [value, value, value, 255];
        let texture = Some((2, 2, [10, 20, 30, 40].map(grey).to_vec()));
        let atlas = BlendAtlas::new(&[texture.clone(), None]);
        assert_eq!((atlas.side, atlas.rows), (2, 1));
        assert_eq!((atlas.width(), atlas.height()), (16, 3));
        fn texel(atlas: &BlendAtlas, x: usize, y: usize) -> &[u8] {
            &atlas.texels[(y * atlas.width() + x) * 4..][..4]
        }
        let at = |x, y| texel(&atlas, x, y);
        assert_eq!([at(0, 0), at(1, 0)], [grey(10), grey(20)]);
        assert_eq!([at(0, 1), at(1, 1)], [grey(30), grey(40)]);
        assert_eq!(at(2, 0), grey(0));
        // `2 * rows * (side - across)` down: the same, half the size.
        assert_eq!([at(0, 2), at(1, 2)], [grey(25), grey(0)]);
        let nine = BlendAtlas::new(&vec![texture; 9]);
        assert_eq!((nine.rows, nine.height()), (2, 6));
        assert_eq!(
            [texel(&nine, 1, 3), texel(&nine, 0, 5)],
            [grey(40), grey(25)]
        );
        assert_eq!(texel(&nine, 2, 3), [0; 4]);
    }

    /// The gate's light has the hue of the far world's horizon at its
    /// fullest, a dark one's too, and is softer where its film is clear; it
    /// is its own where that world could not be read, and in a flash.
    #[test]
    fn the_gate_spills_the_far_worlds_light() {
        let night = spill(Some([[0.0; 3], [0.1, 0.0, 0.0], [1.0; 3]]));
        assert!(night[0] > 0.9 && night[0] > 4.0 * night[1] && night[1] > 0.0);
        assert_eq!(spill(None), COLD);
        let mut gate = SceneGate {
            sky: Some([[0.0; 3], [0.1, 0.0, 0.0], [1.0; 3]]),
            lit: 1.0,
            ..SceneGate::default()
        };
        assert_eq!(gate.light(), night.map(|channel| OPEN_LIGHT * channel));
        gate.clear = 1.0;
        assert_eq!(gate.light(), night);
        gate.flash = 1.0;
        assert!(gate.light()[2] > night[2] + 1.0 && gate.light()[2] > gate.light()[0]);
    }

    /// The passes see the gate in view space; the jolt pass only while
    /// something jolts, and without the view's jolt where the option is off;
    /// the lamps' only where its lightning meets the ground in view, and
    /// never for the tracer.
    #[test]
    fn the_passes_take_the_gate_in_view_space() {
        let camera = SceneCamera {
            basis: [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            focal: [500.0, 500.0],
            centre: [320.0, 240.0],
            native: [640, 480],
            near: 64.0,
            ..SceneCamera::default()
        };
        let gate = SceneGate {
            centre: [700.0, 10.0, 0.0],
            across: [0.0, 0.0, 200.0],
            up: [0.0, 200.0, 0.0],
            open: 1.0,
            ripple: 1.0,
            lens: 1.0,
            close: 0.25,
            clear: 0.5,
            shape: RING,
            sky: Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
            ..SceneGate::default()
        };
        let mut warp = GateWarp {
            camera,
            gates: vec![gate],
            fans: Default::default(),
            rim: 0.13,
            jolts: true,
            light: None,
            far: None,
        };
        let words = surface_push(&warp, &gate, [0.5, 0.75], [0.0; 2]);
        let float = |index: usize| f32::from_bits(words[index]);
        assert_eq!([float(8), float(9)], [0.5, 0.75]);
        assert_eq!(float(11), 0.13);
        assert_eq!([float(12), float(13), float(14)], [0.0, 10.0, 700.0]);
        assert_eq!([float(16), float(17), float(18)], [-200.0, 0.0, 0.0]);
        // How far it has closed, and how clear its film is.
        assert_eq!([float(15), float(23)], [-0.25, 0.5]);
        // No touch on its surface: each word's strength is none; nothing
        // passing, no bolts meeting, no flash and no ground in it.
        assert_eq!(&words[28..], &[0x8080, 0x8080, 0, 0]);
        assert_eq!(jolt_push(&warp, &gate), None);
        let jolted = SceneGate {
            zoom: 0.05,
            flash: 0.5,
            shape: ROUND,
            earthed: 1.0,
            foot: -0.45,
            passing: Some(Passing {
                at: [0.0; 2],
                near: 1.0,
                before: true,
            }),
            ..gate
        };
        // The ground 45 hundredths under its middle, something passing on
        // the eye's side; and all of its light is the flash's.
        assert_eq!(
            surface_push(&warp, &jolted, [1.0; 2], [0.0; 2])[30..],
            [
                45 << 25 | 1 << 24 | 0xff << 16 | 0x8080,
                0xff << 24 | 0xff << 16 | CLOSED_RING
            ]
        );
        let words = jolt_push(&warp, &jolted).unwrap();
        assert_eq!(f32::from_bits(words[19]), 0.05);
        assert_eq!(words[31], 1);
        // A gate behind the eye or outside the view does not jolt it.
        let behind = SceneGate {
            centre: [-700.0, 10.0, 0.0],
            ..jolted
        };
        assert_eq!(jolt_push(&warp, &behind), None);
        let aside = SceneGate {
            centre: [700.0, 3000.0, 0.0],
            ..jolted
        };
        assert_eq!(jolt_push(&warp, &aside), None);
        // A ring whose edge reaches the view still jolts it.
        let edge = SceneGate {
            centre: [700.0, 500.0, 0.0],
            ..jolted
        };
        assert!(jolt_push(&warp, &edge).is_some());
        warp.jolts = false;
        let words = jolt_push(&warp, &jolted).unwrap();
        assert_eq!(f32::from_bits(words[19]), 0.0);
        assert_eq!(f32::from_bits(words[15]), 0.5);
        // The mirrors take it eye-relative.
        let mirror = mirror_floats(&gate);
        assert_eq!(&mirror[..4], &[700.0, 10.0, 0.0, 1.0]);
        assert_eq!(mirror[23..26], [1.0, 0.0, 0.5]);
        assert_eq!(mirror_floats(&jolted)[24], 1.0);
        // The pass draws only where the gate reaches.
        let rect = surface_rect(&camera, gate.centre, 100.0).unwrap();
        assert!(rect[0] > 200.0 && rect[2] < 440.0 && rect[1] > 100.0 && rect[3] < 360.0);
        assert_eq!(surface_rect(&camera, [-700.0, 0.0, 0.0], 100.0), None);
        // A bolt landed 100 before the gate and 200 under its middle.
        let struck = SceneGate {
            strike: Some(Strike {
                seed: 0,
                from: [0.0; 3],
                ground: [-100.0, -200.0, 0.0],
                left: 1.0,
            }),
            ..gate
        };
        assert_eq!(feet_push(&warp, &struck, [1.0; 2], [0.0; 2]), None);
        warp.light = Some((0.8, 2.0));
        // Its flash falls whole on what holds retail's light of it already.
        for (lit, flash, light) in [
            (1.0, 0.0, RASTER_SHEDS * OPEN_LIGHT),
            (0.0, 1.0, FLASH_LIGHT),
        ] {
            let gate = SceneGate {
                lit,
                flash,
                clear: 0.0,
                ..gate
            };
            let words = surface_push(&warp, &gate, [1.0; 2], [0.0; 2]);
            assert_eq!(f32::from_bits(words[26]), 0.8 * light);
        }
        assert_eq!(feet_push(&warp, &gate, [1.0; 2], [0.0; 2]), None);
        let (words, rect) = feet_push(&warp, &struck, [1.0; 2], [0.0; 2]).unwrap();
        let float = |index: usize| f32::from_bits(words[index]);
        assert_eq!(words[31], FEET);
        assert_eq!(float(10), FOOT_REACH * 400.0);
        assert_eq!([float(12), float(13), float(14)], [0.0, -160.0, 600.0]);
        assert!(float(15) > 0.0 && float(19) == 0.0);
        let [x, y] = [320.0, 240.0 + 500.0 * 160.0 / 600.0];
        assert!(rect[0] < x && x < rect[2] && rect[1] < y && y < rect[3]);
    }
}
