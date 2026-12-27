//! The world frame's scene in world space, for the Vulkan device's path
//! tracer ([the plan](../../../docs/INFESTATION-RT-IMPLEMENTATION.md)).
//!
//! Read-only taps beside the game's own draws copy what those draws already
//! produced: model and terrain triangles before projection, the camera, the
//! sun and the point lights. Nothing here feeds back into the game, so
//! gameplay, replays and every renderer's frames stay as they were.
//!
//! Positions are relative to the eye, in world units, so the 16-bit world's
//! wrap never reaches the tracer and `f32` keeps its precision near the eye.

use inf_formats::SpriteRenderMode;

use crate::{
    crystal_flares::{cross, dot},
    model_lighting::ModelLighting,
    render_resources::RenderResource,
    scene_terrain::TerrainMesh,
};

/// One vertex of the feed: eye-relative position, the world normal it is
/// lit along (zero where none is known: the face's own then), texture
/// coordinates over the sprite (0..1), its colour, the shade
/// retail lit it with (a shade of 128 is one; alpha 0 where it has none),
/// and the fog retail gave it (the far colour, and in alpha how much).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [u8; 4],
    pub shade: [u8; 4],
    pub fog: [u8; 4],
    /// Where this point was in the last traced frame, less where it is now,
    /// in world units: a moving model's own motion, which the upscalers and
    /// the anti-aliasing follow. Zero for what keeps still.
    pub motion: [f32; 3],
}

impl SceneVertex {
    /// The point `share` of the way to `other`, all it carries blended; a
    /// shade only where both have one.
    pub(crate) fn toward(&self, other: &Self, share: f32) -> Self {
        fn blend<const N: usize>(a: [f32; N], b: [f32; N], share: f32) -> [f32; N] {
            std::array::from_fn(|i| a[i] * (1.0 - share) + b[i] * share)
        }
        let bytes = |a: [u8; 4], b: [u8; 4]| {
            blend(a.map(f32::from), b.map(f32::from), share).map(|c| (c + 0.5) as u8)
        };
        Self {
            position: blend(self.position, other.position, share),
            normal: blend(self.normal, other.normal, share),
            uv: blend(self.uv, other.uv, share),
            color: bytes(self.color, other.color),
            shade: if self.shade[3] == 255 && other.shade[3] == 255 {
                bytes(self.shade, other.shade)
            } else {
                [0; 4]
            },
            fog: bytes(self.fog, other.fog),
            motion: blend(self.motion, other.motion, share),
        }
    }
}

/// Where each drawn object's model vertices were in the last traced frame,
/// as absolute world positions, so a moving model's pixels report its own
/// motion rather than the camera's. The frame keeps it between feeds.
#[derive(Debug, Default)]
pub struct MotionHistory {
    last: MotionFrame,
    now: MotionFrame,
    /// The last key looked up, with its places in `now` and `last`: a
    /// draw's vertices come one after another under one key.
    cursor: Option<(MotionKey, usize, Option<usize>)>,
}

/// One frame's positions: each key's slot list, found through `index`.
#[derive(Debug, Default)]
struct MotionFrame {
    index: crate::fast_hash::FastMap<MotionKey, usize>,
    slots: Vec<Vec<Option<[f64; 3]>>>,
}

impl MotionFrame {
    fn clear(&mut self) {
        self.index.clear();
        self.slots.clear();
    }
}

/// A model an object drew: the object, the model, and how many draws of
/// that model the object had made before it in the frame (the wheels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MotionKey {
    object: crate::object_runtime::ObjectId,
    model: u16,
    ordinal: u16,
}

/// The models the object drawing now has drawn so far this frame, each by
/// its model and transform with its ordinal among the object's draws of
/// that model: the key its motion is remembered by.
#[derive(Debug, Default)]
pub(crate) struct ObjectDraws {
    object: Option<crate::object_runtime::ObjectId>,
    draws: Vec<(u16, crate::model_context::ModelTransform, u16)>,
}

impl ObjectDraws {
    /// `object`'s models start drawing.
    pub(crate) fn begin(&mut self, object: crate::object_runtime::ObjectId) {
        self.object = Some(object);
        self.draws.clear();
    }

    /// The object's models are drawn.
    pub(crate) fn end(&mut self) {
        self.object = None;
    }

    /// The key of model `model` drawn in `transform` by the object drawing
    /// now: none outside an object's draw.
    pub(crate) fn key(
        &mut self,
        model: u16,
        transform: crate::model_context::ModelTransform,
    ) -> Option<MotionKey> {
        let object = self.object?;
        let ordinal = match self
            .draws
            .iter()
            .find(|&&(drawn, at, _)| drawn == model && at == transform)
        {
            Some(&(_, _, ordinal)) => ordinal,
            None => {
                let ordinal = self
                    .draws
                    .iter()
                    .filter(|&&(drawn, _, _)| drawn == model)
                    .count() as u16;
                self.draws.push((model, transform, ordinal));
                ordinal
            }
        };
        Some(MotionKey {
            object,
            model,
            ordinal,
        })
    }
}

/// The most a point moves between two frames and still counts as motion:
/// past it, a respawn or a jump, which starts again.
const MOST_MOTION: f64 = 2048.0;

impl MotionHistory {
    /// The frame is traced: its positions become the last frame's.
    pub fn finish_frame(&mut self) {
        std::mem::swap(&mut self.last, &mut self.now);
        self.now.clear();
        self.cursor = None;
    }

    /// Record vertex `slot` of `key` at `at` and give where it was in the
    /// last frame, less `at`, across the world's wrap in X and Z: zero on
    /// its first frame.
    fn displacement(&mut self, key: MotionKey, slot: usize, at: [f64; 3]) -> [f32; 3] {
        let (now_at, last_at) = match self.cursor {
            Some((known, now_at, last_at)) if known == key => (now_at, last_at),
            _ => {
                let now_at = *self.now.index.entry(key).or_insert_with(|| {
                    self.now.slots.push(Vec::new());
                    self.now.slots.len() - 1
                });
                let last_at = self.last.index.get(&key).copied();
                self.cursor = Some((key, now_at, last_at));
                (now_at, last_at)
            }
        };
        let now = &mut self.now.slots[now_at];
        if now.len() <= slot {
            now.resize(slot + 1, None);
        }
        now[slot] = Some(at);
        let Some(Some(then)) = last_at.and_then(|last| self.last.slots[last].get(slot)) else {
            return [0.0; 3];
        };
        let delta: [f64; 3] = std::array::from_fn(|axis| {
            let delta = then[axis] - at[axis];
            if axis == 1 {
                delta
            } else {
                (delta + 32768.0).rem_euclid(65536.0) - 32768.0
            }
        });
        if delta.iter().any(|delta| delta.abs() > MOST_MOTION) {
            return [0.0; 3];
        }
        delta.map(|delta| delta as f32)
    }
}

/// How a triangle's surface takes light in the tracer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SceneSurface {
    /// Lit by the tracer from its texture and vertex colour.
    #[default]
    Opaque,
    /// Drawn unlit by retail (opcodes D8, DA, E0 and E2): it keeps its
    /// brightness and lights what is near it.
    Emissive,
    /// Drawn unlit as [`Self::Emissive`] is, but seen rather than a light
    /// the tracer samples: the modern sky's land band and the lamps' lenses
    /// (whose lamps light as lamps).
    Shown,
    /// The world's liquid surface.
    Water,
    /// Retail's painted backdrop, the ring the sky shows on: the raster
    /// still draws it, and the tracer's reflections see it.
    Sky,
    /// An additive sprite sunk under the water (a token on a lake's bed):
    /// the raster's blend would fail the traced water's depth, so the
    /// water adds its texels where the view through it crosses them, as
    /// retail's blend adds them (pt_trace.comp's sunk_glow). It stops no
    /// ray and casts no shadow.
    Glow,
}

/// A triangle of three feed vertices with its texture (an index into
/// [`SceneFeed::textures`], or none) and surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTriangle {
    pub vertices: [u32; 3],
    pub texture: Option<u32>,
    pub surface: SceneSurface,
    /// The model the triangle came from (an H8 slot), or none for terrain.
    pub model: Option<u16>,
    /// The light its model was shaded with: an index into
    /// [`SceneFeed::model_lights`], or none for the world's sun.
    pub light: Option<u32>,
    /// Its sprite is masked: the raster's blend shows through its keyed
    /// texels (alpha 0), which rays pass.
    pub cutout: bool,
    /// Its draw fogs it over a range or in a colour of its own (retail's
    /// actor flash, `0047DEA0`: a hit vehicle's red): the distance fog
    /// leaves it its vertex fog.
    pub own_fog: bool,
    /// One of a flat wall, whatever curve its corners' normals tell of
    /// ([`crate::corner_directions`]): the tracer's shadow rays leave the
    /// wall itself.
    pub flat_wall: bool,
    /// The object whose draw made it: an index into
    /// [`SceneFeed::objects`], or none outside an object's draw.
    pub object: Option<u32>,
    /// Its object lies outside the view (or is the craft round a
    /// first-person eye), or it is an underside seen from above
    /// ([`SceneFeedBuilder::culled`]): the scene's own rays meet it
    /// (shadows, reflections, bounces), the eye's do not.
    pub culled: bool,
    /// The eye misses it in a building open to it
    /// ([`SceneFeedBuilder::end_model`]); other rays meet it, except that
    /// those looking for light leave a hull out ([`Self::hull`]).
    pub open: bool,
    /// Part of a building open to the eye, seen or missed. For what stands
    /// under its roof the rays that look for light leave it out; every other
    /// ray meets it.
    pub hull: bool,
}

/// An object drawn this frame, for thermal vision's heat by object: which
/// it is, where (world units, wrapping at 16 bits), and its root model (an
/// H8 slot, as [`SceneTriangle::model`]; none when it has none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneObject {
    pub id: crate::object_runtime::ObjectId,
    pub position: [i32; 3],
    pub root: Option<u16>,
}

/// The light retail shaded a model with (`004901B0`'s inputs), which the
/// draws set per model: the world's tint plus the light grid at the model,
/// or a scene's own. In the tracer's units, where a shade of 128 is one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneModelLight {
    /// Signed, as retail keeps it before clamping.
    pub ambient: [f32; 3],
    pub color: [f32; 3],
    /// Towards the light.
    pub direction: [f32; 3],
    /// How much of the light retail gave the model the tracer keeps, 0 to
    /// 1, the rest traced: the pick-ups' share, which retail lit in their
    /// own pulsing colour, unshadowed, so they read in any light
    /// (2026-10-23: far less affected by light).
    pub own: f32,
}

impl SceneModelLight {
    /// Builds the model's light from the lighting the original gave it.
    pub fn from_model(lighting: ModelLighting) -> Self {
        let directional = lighting.directional_word.to_le_bytes();
        Self {
            ambient: lighting.ambient.map(|channel| channel as f32 / 128.0),
            color: std::array::from_fn(|channel| f32::from(directional[channel]) / 128.0),
            direction: lighting.direction,
            own: 0.0,
        }
    }
}

/// The eye and its projection. `basis` holds the view's right, up and
/// forward axes in world space; a point at view-space `(x, y, z)` lands at
/// native pixel `centre + focal * (x, -y) / z`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneCamera {
    pub eye: [f64; 3],
    pub basis: [[f32; 3]; 3],
    pub focal: [f32; 2],
    pub centre: [f32; 2],
    /// The native frame the projection's pixels are in.
    pub native: [u32; 2],
    /// Near plane distance and the depth mapping's far distance.
    pub near: f32,
    pub far: f32,
    /// The camera jumped here ([`crate::director`]): the last frame's
    /// picture tells this one nothing.
    pub cut: bool,
}

/// The world's directional light, in the tracer's linear units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneSun {
    /// Towards the light, unit length.
    pub direction: [f32; 3],
    pub color: [f32; 3],
    pub ambient: [f32; 3],
}

/// A point light, eye-relative.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneLight {
    pub position: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
}

/// A glowing model's light (the tuning's glows: the crystals), where its
/// blended faces gather: eye-relative, a face's sprite (an index into
/// [`SceneFeed::textures`] once traced) and colour, whose mean it shines
/// in, its strength and reach, how far apart its faces give lights of
/// their own (0: a quarter of its reach), and the model.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneGlow {
    pub position: [f32; 3],
    /// The other end of a line light (a laser beam), or none for a point.
    pub end: Option<[f32; 3]>,
    pub texture: Option<u32>,
    pub color: [u8; 4],
    pub strength: f32,
    pub reach: f32,
    pub gather: f32,
    pub model: u16,
    /// Which draw of a model, with all it nests, laid it
    /// ([`SceneFeedBuilder::begin_model`]). None (0): a light that gathers
    /// nothing.
    pub root: u32,
    /// Where the blast that laid it stands (world units) and its H8 slot,
    /// if one did ([`SceneFeedBuilder::blast`]).
    pub blast: Option<([i32; 3], i16)>,
    /// How far across its gathered faces reach (world units; 0: a point;
    /// twice its farthest face from its middle as gathered, that face's
    /// size added),
    /// the size its highlights on metal take (2026-12-08: a silo's core
    /// mirrored as a 40-unit point left the metal by it dark).
    pub size: f32,
    /// How many faces it gathers.
    pub faces: u32,
    /// A lamp's (the tuning's `"lamp"`): a light of retail's grid beside it
    /// shines from it in its stead ([`SceneFeed::place_object_lights`]).
    pub lamp: bool,
    /// A lamp's that keeps its own light (the tuning's `"keep"`): the light
    /// of retail's beside it gives none instead.
    pub keep: bool,
    /// The light of a model the tuning marks `"drawn"` (a machine's lamps, a
    /// missile, a flame, a blast's dome): water mirrors it as it does the
    /// model, faintly from above, and not through what stands between.
    pub mounted: bool,
    /// Shines from a line along its gathered parts' longest side, over that
    /// share of it from its least end (the tuning's `"line"`,
    /// [`SceneFeed::stretch_line_glows`]).
    pub line: Option<[f32; 2]>,
    /// The box round every point its gathered parts reach, eye-relative:
    /// least and most on each axis.
    pub span: [[f32; 3]; 2],
    /// The sprites its faces show, each with how many faces show it (the
    /// first four), so it shines in all of theirs whichever is drawn
    /// first.
    pub sprites: [(u32, u16); 4],
    /// A barrier's beam ([`SceneEmitter::shaft`]), no model's, or a glowing
    /// bar of a model's ([`SceneFeedBuilder::bar_glow`]): such lines light
    /// together.
    pub shaft: bool,
    /// A painted lamp's (the tuning's `"texels"`): it shines in the mean of
    /// its sprites' texels at least this bright, as they do, not of them all.
    pub texels: Option<f32>,
}

/// `rgb` at full brightness: its hue (white for black).
pub(crate) fn hue(rgb: [u8; 3]) -> [u8; 3] {
    match rgb.into_iter().max().unwrap_or(0) {
        0 => [255; 3],
        peak => rgb.map(|channel| {
            ((u32::from(channel) * 255 + u32::from(peak) / 2) / u32::from(peak)) as u8
        }),
    }
}

impl SceneGlow {
    /// One more face shows `texture`; past four sprites, the face counts
    /// without its colour.
    fn add_sprite(&mut self, texture: Option<u32>) {
        let Some(texture) = texture else {
            return;
        };
        if let Some(slot) = self
            .sprites
            .iter_mut()
            .find(|(sprite, count)| *count > 0 && *sprite == texture)
        {
            slot.1 = slot.1.saturating_add(1);
        } else if let Some(slot) = self.sprites.iter_mut().find(|(_, count)| *count == 0) {
            *slot = (texture, 1);
        }
    }
}

/// A Force Field's dome as its draw lays it (port option, the tracer's): its
/// centre (eye-relative), its radius and its height above the centre (a
/// dome above, a wall below), the hue of the light its draw sets (0 to 1,
/// the brightest channel 1) and its band's sprite (an index into
/// [`SceneFeed::textures`] once traced), in whose mean colour times that
/// hue its surface lights what is near it
/// ([`crate::modern_tuning::FieldDomeTuning`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneDome {
    pub centre: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub hue: [f32; 3],
    pub texture: Option<u32>,
}

/// A vehicle's exhaust (the tuning's trails): where it is, eye-relative,
/// how it pushes its puffs (world units a second), and their look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneExhaust {
    pub position: [f32; 3],
    pub push: [f32; 3],
    pub look: u8,
}

/// A model's faces that glow while its vehicle thrusts
/// ([`crate::modern_tuning::MaterialTuning::thrust_glows`]): its triangles
/// in [`SceneFeed::triangles`], where the model stands (eye-relative), the
/// glow's gain, its easing seconds, the engine load it glows fully at and
/// its colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneThrustGlow {
    pub triangles: std::ops::Range<usize>,
    pub position: [f32; 3],
    pub gain: f32,
    pub seconds: f32,
    pub load: f32,
    pub color: [f32; 3],
}

/// A blended sprite the raster adds over the traced world (a particle's,
/// a bolt's streak, a beam segment, a model's effect billboard), for
/// mirrored effects: where it starts or sits (eye-relative), its span to its
/// other end (`[0.0; 3]` for a round billboard), its world half-size, its
/// sprite (an index into [`SceneFeed::textures`] once traced), the colour
/// it is drawn in, and whether it is a shaft of light
/// ([`crate::model_primitives::PrimitiveCommand::shaft`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneEmitter {
    pub position: [f32; 3],
    pub span: [f32; 3],
    pub radius: f32,
    pub texture: Option<u32>,
    pub color: [u8; 3],
    pub shaft: bool,
}

/// A place the player's craft stirs a puddle from: eye-relative, and how
/// hard, 0 to 1 (negative: the water's, [`crate::scene_waves`]), whether it
/// is the hull's rather than a wheel's, the craft's velocity over the
/// ground (X and Z, world units a second), and, the hull's, how fast the
/// water climbs it while its surface crosses the hull (units a second;
/// below zero the craft comes out).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneWake {
    pub position: [f32; 3],
    pub strength: f32,
    pub hull: bool,
    pub velocity: [f32; 2],
    pub sink: f32,
}

/// A wheel model drawn by an object: the object (an index into
/// [`SceneFeed::objects`]), its hub (eye-relative, the wheel model's
/// origin) and how far its corners reach from it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneWheel {
    pub object: u32,
    pub hub: [f32; 3],
    pub radius: f32,
}

/// A splash on the water ([`crate::process_particles::splashes`]),
/// eye-relative, with its age (0 to 1) and scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneSplash {
    pub position: [f32; 3],
    pub age: f32,
    pub scale: f32,
}

/// A blended edge of a model whose arcs span a field (the active
/// warpgate's lightning, [`crate::scene_field`]): its ends (eye-relative),
/// and the field's strength and colour by the tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneArc {
    pub model: u16,
    pub ends: [[f32; 3]; 2],
    pub strength: f32,
    pub color: [f32; 3],
}

/// A vehicle's lamp ([`crate::world_scene::place_lamps`]): where it is
/// (eye-relative), the way its beam points, the beam's across and up, its
/// colour, and whether it is a rear lamp (its beam the tuning's rear one).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneLamp {
    pub position: [f32; 3],
    pub axis: [f32; 3],
    pub across: [f32; 3],
    pub up: [f32; 3],
    pub color: [f32; 3],
    pub rear: bool,
}

/// A power transformer's core the trace's frame redraws as flowing plasma
/// ([`crate::scene_plasma`]): its ends (eye-relative, retail's points, which
/// the middle of its sprite spans), retail's half-width for it, its sprite
/// (an index into the builder's sprites, whose texels it takes) and the
/// colour the raster would draw them in at each end (0 to 1; none past the
/// fog's end).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneCore {
    pub ends: [[f32; 3]; 2],
    pub half_width: f32,
    pub sprite: u32,
    pub tint: [[f32; 3]; 2],
}

/// An explosion's fireball ([`crate::process_particles::splashes`]): where
/// it is (world units, X and Z wrapping at 16 bits), how far under the
/// water's surface (negative above it; none where no water lies under it),
/// and whether it is of the larger kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneBlast {
    pub world: [u16; 3],
    pub depth: Option<f32>,
    pub large: bool,
}

/// The world's fog: colour, and the distances it starts and is complete,
/// and the colour retail's far terrain fades into beyond it (H7 `0x73`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneFog {
    pub color: [f32; 3],
    pub start: f32,
    pub end: f32,
    pub far_color: [f32; 3],
    /// Retail draws its coarse far terrain out to 1.5 times the fog's end
    /// (a world's view), so the haze completes there; without it (the
    /// briefing's camera pane) it completes at the fog's end.
    pub far_ring: bool,
}

/// Retail's dynamic light grid ([`crate::world_lighting`]) as the frame's
/// draws left it: lamps, vehicles, particles and explosions deposit signed
/// RGB into it, and the tracer adds it as retail does (twice the value on
/// the ground; once in a model's ambient and once in its sun colour).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneLightGrid {
    /// World X and Z of cell (0, 0), as `0045B180` published them.
    pub anchors: [u16; 2],
    /// The terrain spacing: coarse ground (256) reads every other cell.
    pub spacing: u16,
    /// 90 by 90 cells of 128 units, X-major, Z-minor.
    pub cells: Vec<[i8; 3]>,
    /// The executable's colour beyond the grid (`00526068`).
    pub outside: [i8; 3],
    /// Settings +80: off, the ground takes no grid light (models still do).
    pub ground: bool,
    /// The lights deposited this frame, so the tracer can shadow them.
    pub sources: Vec<SceneLightSource>,
}

/// A deposited light: eye-relative, a little above the ground under its
/// X/Z (the grid knows no height), its reach and its colour (128 is one),
/// and where it shines from: the actor carrying it or the particle shedding
/// it, else its own place. A particle's light may be shadowed by anything;
/// an actor's light by nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneLightSource {
    pub position: [f32; 3],
    pub radius: f32,
    pub rgb: [f32; 3],
    pub particle: bool,
    pub emitter: [f32; 3],
    /// How much it warms what it lights under thermal vision: a particle's
    /// own colour's brightest channel; lamps, infrared's among them, none.
    pub heat: f32,
    /// The object whose light it is, if an object's: it shines from that
    /// object's glowing parts where its draw laid some
    /// ([`SceneFeed::place_object_lights`]).
    pub object: Option<crate::object_runtime::ObjectId>,
}

/// A raining or snowing world's weather in one frame: the share of its
/// tuned fall falling now (its storm), how wet the ground and the models
/// are, and how far its puddles have filled, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneWeather {
    pub fall: f32,
    pub wet_ground: f32,
    pub wet_models: f32,
    pub puddles: f32,
}

/// How far across, in world units, from an object light's own X/Z its
/// object's glowing parts may lie to shine it ([`SceneFeed::place_object_lights`]):
/// a factory's dock light takes the glow round its dock, not its roof lamp.
const GLOW_NEAR: f32 = 400.0;
/// How far across from an object light the furniture's glowing parts may
/// lie to shine it, where its object laid none: the lamp post an invisible
/// terrain light stands by (within 128 in retail's worlds).
const LAMP_GLOW_NEAR: f32 = 200.0;

/// One world frame's scene.
#[derive(Clone, Debug, Default)]
pub struct SceneFeed {
    /// How far night has fallen ([`crate::world_scene::nightfall`]), for
    /// the weather that waits for it.
    pub nightfall: f32,
    /// Whether that weather may fall here: Pelagia's rain is the rework's,
    /// so world 1 has it only with the rework on.
    pub night_weather: bool,
    /// A raining or snowing world's weather now ([`crate::world_weather`]);
    /// none keeps the fall and the sky as tuned.
    pub weather: Option<SceneWeather>,
    /// The sparks running through struck crystals now.
    pub sparks: Vec<crate::crystal_flares::CrystalSpark>,
    /// Where the player's craft stirs the puddles it drives through, from
    /// the eye, and how hard (0 to 1): each wheel on the ground, or its
    /// middle where it draws no wheels ([`crate::world_scene`]'s
    /// `craft_wakes`).
    pub wakes: Vec<SceneWake>,
    /// Where the craft's spray falls back on the puddles and rings them
    /// ([`crate::craft_spray`]): each eye-relative, at the water, and how
    /// far through its life it is (0 to 1), the nearest first.
    pub spray_rings: Vec<[f32; 4]>,
    /// The wheels drawn this frame ([`crate::scene_capture`]).
    pub wheels: Vec<SceneWheel>,
    pub camera: SceneCamera,
    pub vertices: Vec<SceneVertex>,
    pub triangles: Vec<SceneTriangle>,
    /// Texture content keys ([`crate::d3d_texture::CpuTexture::content_key`])
    /// and the sprite (an H3 slot) each was resolved from, where the trace
    /// knows it (else -1): the tuning's materials by sprite.
    pub textures: Vec<(u64, i16)>,
    pub sun: SceneSun,
    /// The world's first light, in the sun's units, which its light falls
    /// from (Artoria's generators); none follows nothing.
    pub light_base: Option<[f32; 3]>,
    pub lights: Vec<SceneLight>,
    pub fog: SceneFog,
    /// The frame's clear colour, the sky retail shows.
    pub sky: [f32; 3],
    /// The modern sky's horizon where the fog's far colour is not its
    /// world's: the briefing's camera pane, whose fog takes retail's pane
    /// colour, keeps its world's here; none takes the fog's far colour.
    pub sky_horizon: Option<[f32; 3]>,
    /// The ground ([`crate::scene_terrain`]): the same mesh until the
    /// terrain changes, in world units rather than relative to the eye.
    pub terrain: Option<std::sync::Arc<TerrainMesh>>,
    /// The same ground's grid for Vulkan's raster on a world the rain may
    /// wet, never drawn: the device uploads it ahead, and while the rain
    /// wets the ground ([`Self::raster_wet_ground`]) its wet ground and
    /// puddles read the heights and normals (the frame block's grid), where
    /// [`Self::terrain`] would take the place of retail's ground.
    pub raster_ground: Option<std::sync::Arc<TerrainMesh>>,
    /// Each blend rank's texture, an index into [`Self::textures`] (none:
    /// untextured).
    pub terrain_textures: Vec<Option<u32>>,
    /// Retail's dynamic lights, complete once the world's draws ran.
    pub light_grid: Option<SceneLightGrid>,
    /// The lights models were shaded with ([`SceneTriangle::light`]).
    pub model_lights: Vec<SceneModelLight>,
    /// Whether the feed holds the water within sight
    /// ([`crate::scene_water`]): the raster then leaves its water strips.
    pub water: bool,
    /// The wave clock the water's heights were taken at.
    pub water_clock: u32,
    /// The game's clock in microseconds (the animation clock's), which the
    /// tracer's eruptions age by.
    pub clock_micros: u64,
    /// How far from the eye the water mesh reaches (on X and Z); beyond it
    /// the tracer takes the water's plane.
    pub water_reach: f32,
    /// The water's plane, in world height, where the world has water: the
    /// frame block's water level where no ground mesh brings it (Vulkan's
    /// raster, its rain stopping there).
    pub water_level: Option<f32>,
    /// The water round the eye for its memory (Vulkan's remaster,
    /// [`crate::scene_waves`]), where the world has water.
    pub waves: Option<crate::scene_waves::WaveGround>,
    /// Where the water wet the craft the camera follows
    /// ([`crate::craft_wet`]): its wet line (eye-relative height) and how
    /// wet it is (0: dry).
    pub craft_wet: [f32; 2],
    /// Port option, the remastered camera: the eye is under the water's
    /// live surface (the world draw's own decision,
    /// [`crate::world_scene::WorldDrawReceipt::under_water`]), where the
    /// tracer lays the water round it as a medium; never over lava or under
    /// infrared vision.
    pub eye_under: bool,
    /// The water's texture, an index into [`Self::textures`].
    pub water_texture: Option<u32>,
    /// The water's own colour where no texture brings it (Vulkan's raster:
    /// its lamps' hue in the water).
    pub water_hue: Option<[f32; 3]>,
    /// The world's number (the mission's `+A0`), for its tuning.
    pub world: u32,
    /// How far a darkened world's fog has rolled in, 0 to 1
    /// ([`crate::modern_tuning::ModernTuning::fog_at`]).
    pub darkened: f32,
    /// The names of the models the triangles came from, by H8 slot, for
    /// their tuning (thermal vision's heat).
    pub model_names: crate::fast_hash::FastMap<u16, Box<str>>,
    /// Infrared vision is on.
    pub infrared: bool,
    /// The objects drawn ([`SceneTriangle::object`]).
    pub objects: Vec<SceneObject>,
    /// Where the guns' shots were born this frame (world units, wrapping
    /// at 16 bits): the bolts and the cannon's sparks, which warm the guns
    /// that fired them.
    pub shots: Vec<[u16; 3]>,
    /// Retail's splashes, for rings on the traced water.
    pub splashes: Vec<SceneSplash>,
    /// The explosions' fireballs, which throw the traced water up where
    /// they go off in it.
    pub blasts: Vec<SceneBlast>,
    /// The glowing models' lights.
    pub glows: Vec<SceneGlow>,
    /// The blended sprites that add light, which the water and metal
    /// mirror under Eye candy.
    pub emitters: Vec<SceneEmitter>,
    /// The Force Fields' domes, which light what is near their surface.
    pub domes: Vec<SceneDome>,
    /// The arcs that span fields of energy.
    pub arcs: Vec<SceneArc>,
    /// The live warpgates near the eye the frame redraws
    /// ([`crate::scene_warpgate`]): their light, arcs and openings.
    pub gates: Vec<crate::scene_warpgate::SceneGate>,
    /// The world the nearest of them leads to, whose sky the device makes
    /// for their surfaces.
    pub far_sky: Option<std::sync::Arc<crate::scene_warpgate::FarWorld>>,
    /// The transformers' cores the trace's frame redraws.
    pub cores: Vec<SceneCore>,
    /// The vehicles' headlamps, which light in place of retail's pool.
    pub lamps: Vec<SceneLamp>,
    /// The vehicles' exhausts the tuning's trails name, as drawn, and where
    /// the vehicles stand whose players thrust them (both eye-relative):
    /// their exhausts leave trails ([`crate::scene_trails`]).
    pub exhausts: Vec<SceneExhaust>,
    pub thrusts: Vec<[f32; 3]>,
    /// The faces that glow while their vehicle thrusts.
    pub thrust_glows: Vec<SceneThrustGlow>,
    /// Where the players' vehicles stand (eye-relative) and their engine
    /// loads ([`crate::object_runtime::ObjectArena::engine_loads`]).
    pub engine_loads: Vec<([f32; 3], f32)>,
    /// The player's craft the camera follows (eye-relative), which the
    /// clouds keep in sight; none in first person, while the player steers
    /// the Cranial Implanter's missile, and without a world.
    pub craft: Option<[f32; 3]>,
    /// The holes in the clouds, nearest first (its wake through them, what
    /// flies fast through them, the blasts'): each from one end to the other,
    /// eye-relative, its radius and how much of the cloud it clears; and
    /// the blasts' flashes lighting them, the brightest first: where, how far
    /// its light reaches, its light and how much of the flash is left
    /// ([`crate::cloud_wake`]).
    pub cloud_holes: Vec<[f32; 8]>,
    pub cloud_flashes: Vec<[f32; 8]>,
    /// The native pixels the traced view fills, inclusive (left, top, right,
    /// bottom): a pane such as the briefing's camera; none for the whole
    /// frame.
    pub clip: Option<[i16; 4]>,
    /// How far along a primary hit's normal its shadow rays start, past the
    /// half unit every ray takes: the traced menu's low-poly planets, lit
    /// along smooth normals, would otherwise shadow themselves in blocks.
    pub shadow_lift: f32,
}

impl SceneFeed {
    /// [`Self::raster_ground`] while the rain wets the ground.
    pub fn raster_wet_ground(&self) -> Option<&std::sync::Arc<TerrainMesh>> {
        self.raster_ground
            .as_ref()
            .filter(|_| self.weather.is_some_and(|weather| weather.wet_ground > 0.0))
    }

    /// Port option, the tracer's: each object's light from retail's grid
    /// shines from the middle of the glowing parts its draws laid this
    /// frame (its faces retail drew unlit, its additive faces), each by its
    /// area: a silo's green core, a factory's blue lights, the human
    /// factory's yellow emitter inside, those within [`GLOW_NEAR`] across
    /// of the light's own X/Z (a factory lights at its dock). The grid
    /// knows no height, and its lights stood on the ground (2026-12-08: the
    /// user, "light doesn't propagate from the glowy thing but from the
    /// ground"). Else it shines from the nearest lamp's glow within
    /// [`LAMP_GLOW_NEAR`] across (the tuning's `"lamp"` glows: a lamp post's
    /// flare, its own or the post's an invisible terrain light stands by),
    /// which then gives no light of its own, so a lamp retail lit is lit
    /// once, unless that lamp keeps its own light (the tuning's `"keep"`:
    /// the transformer's orange core, by a dim fill of retail's), when the
    /// light gives none instead; else from the furniture's glowing faces
    /// there. An object that
    /// laid none of these keeps the light where it stood, lifted by its
    /// model's tuned height (`materials.light_heights`,
    /// [`crate::world_scene`]'s light feed).
    pub fn place_object_lights(&mut self) {
        let Some(grid) = self.light_grid.as_mut() else {
            return;
        };
        if grid.sources.iter().all(|source| source.object.is_none()) {
            return;
        }
        // Each object's glowing faces, and the furniture's (no object's):
        // their middles and areas.
        let mut glowing: crate::fast_hash::FastMap<
            crate::object_runtime::ObjectId,
            Vec<([f64; 3], f64)>,
        > = Default::default();
        let mut furniture: Vec<([f64; 3], f64)> = Vec::new();
        for triangle in &self.triangles {
            if !matches!(
                triangle.surface,
                SceneSurface::Emissive | SceneSurface::Glow
            ) {
                continue;
            }
            let object = triangle
                .object
                .and_then(|index| self.objects.get(index as usize));
            let [a, b, c] = triangle
                .vertices
                .map(|vertex| self.vertices[vertex as usize].position.map(f64::from));
            let [u, v] =
                [b, c].map(|corner| std::array::from_fn::<f64, 3, _>(|k| corner[k] - a[k]));
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let area = 0.5 * cross.iter().map(|k| k * k).sum::<f64>().sqrt();
            if area <= 0.0 {
                continue;
            }
            let middle = std::array::from_fn(|k| (a[k] + b[k] + c[k]) / 3.0);
            match object {
                Some(object) => glowing.entry(object.id).or_default().push((middle, area)),
                None => furniture.push((middle, area)),
            }
        }
        // The area-weighted middle of `faces` within `near` across of the
        // light at X/Z `x`, `z`, if any.
        let middle_of = |faces: &[([f64; 3], f64)], x: f64, z: f64, near: f64| {
            let (sum, weight) = faces
                .iter()
                .filter(|(middle, _)| (middle[0] - x).hypot(middle[2] - z) <= near)
                .fold(([0.0; 3], 0.0), |(mut sum, weight), (middle, area)| {
                    for k in 0..3 {
                        sum[k] += middle[k] * area;
                    }
                    (sum, weight + area)
                });
            (weight > 0.0).then(|| sum.map(|k: f64| (k / weight) as f32))
        };
        // The lamps' glows a light of retail's took, which give none of
        // their own, and the lights of retail's a lamp that keeps its own
        // light stands in for, which give none.
        let mut taken = vec![false; self.glows.len()];
        let mut stood_in = vec![false; grid.sources.len()];
        for (source, stood_in) in grid.sources.iter_mut().zip(&mut stood_in) {
            let Some(object) = source.object else {
                continue;
            };
            let [x, _, z] = source.position.map(f64::from);
            let own = glowing
                .get(&object)
                .and_then(|faces| middle_of(faces, x, z, f64::from(GLOW_NEAR)));
            let beside = |glow: &SceneGlow| {
                let [gx, _, gz] = glow.position.map(f64::from);
                glow.lamp && (gx - x).hypot(gz - z) <= f64::from(LAMP_GLOW_NEAR)
            };
            // A lamp that keeps its own light beside it (the transformer's
            // core by a dim fill of retail's) lights in its stead.
            if own.is_none() && self.glows.iter().any(|glow| glow.keep && beside(glow)) {
                *stood_in = true;
                continue;
            }
            // Else the lamps' glows beside it, its own or a lamp post's
            // (retail's invisible terrain lights stand by the posts they
            // light for), from the middle of all of them (a lamp of two
            // glowing parts), which it takes; else the furniture's glowing
            // faces beside it.
            let mut lamp = || {
                let (mut sum, mut weight) = ([0.0f64; 3], 0.0f64);
                for (index, glow) in self.glows.iter().enumerate() {
                    if !beside(glow) {
                        continue;
                    }
                    taken[index] = true;
                    let faces = f64::from(glow.faces.max(1));
                    for k in 0..3 {
                        sum[k] += f64::from(glow.position[k]) * faces;
                    }
                    weight += faces;
                }
                (weight > 0.0).then(|| sum.map(|k| (k / weight) as f32))
            };
            let emitter = own.or_else(&mut lamp);
            if let Some(emitter) =
                emitter.or_else(|| middle_of(&furniture, x, z, f64::from(LAMP_GLOW_NEAR)))
            {
                source.emitter = emitter;
            }
        }
        let mut index = 0;
        self.glows.retain(|_| {
            index += 1;
            !taken[index - 1]
        });
        let mut index = 0;
        grid.sources.retain(|_| {
            index += 1;
            !stood_in[index - 1]
        });
    }

    /// Port option, the tracer's: each glow the tuning makes a line
    /// (`"line"`: the transformer's tall core) shines from a line through its
    /// middle along its parts' longest side, over the share of them the
    /// tuning gives from their least end (the core's foot stands in its
    /// housing), as a glowing tube lights (`pt_trace.comp`'s `is_tube`),
    /// not from its middle alone. After [`Self::place_object_lights`], whose
    /// lights of retail's take a lamp's glow at its middle.
    pub fn stretch_line_glows(&mut self) {
        for glow in self.glows.iter_mut().filter(|glow| glow.end.is_none()) {
            let Some([from, to]) = glow.line else {
                continue;
            };
            let [least, most] = glow.span;
            let (axis, length) =
                (0..3)
                    .map(|axis| (axis, most[axis] - least[axis]))
                    .fold(
                        (0, 0.0),
                        |best, next| if next.1 > best.1 { next } else { best },
                    );
            if length < 1.0 {
                continue;
            }
            let mut start = glow.position;
            let mut end = glow.position;
            start[axis] = least[axis] + length * from;
            end[axis] = least[axis] + length * to;
            glow.position = start;
            glow.end = Some(end);
        }
    }

    /// Begin a frame's feed for `camera`, keeping the allocations.
    pub fn begin(&mut self, camera: SceneCamera) {
        self.camera = camera;
        self.vertices.clear();
        self.triangles.clear();
        self.textures.clear();
        self.lights.clear();
        self.terrain = None;
        self.raster_ground = None;
        self.terrain_textures.clear();
        self.light_grid = None;
        self.model_lights.clear();
        self.water = false;
        self.water_reach = 0.0;
        self.water_level = None;
        self.waves = None;
        self.craft_wet = [0.0; 2];
        self.eye_under = false;
        self.water_texture = None;
        self.water_hue = None;
        self.model_names.clear();
        self.objects.clear();
        self.wakes.clear();
        self.spray_rings.clear();
        self.wheels.clear();
        self.shots.clear();
        self.splashes.clear();
        self.blasts.clear();
        self.glows.clear();
        self.emitters.clear();
        self.domes.clear();
        self.arcs.clear();
        self.gates.clear();
        self.cores.clear();
        self.lamps.clear();
        self.exhausts.clear();
        self.thrusts.clear();
        self.thrust_glows.clear();
        self.engine_loads.clear();
        self.clip = None;
        self.sky_horizon = None;
    }

    /// The feed index of a texture, added on first use.
    pub fn texture(&mut self, content_key: u64) -> u32 {
        match self
            .textures
            .iter()
            .position(|(key, _)| *key == content_key)
        {
            Some(index) => index as u32,
            None => {
                self.textures.push((content_key, -1));
                (self.textures.len() - 1) as u32
            }
        }
    }

    /// Cut triangle `at` at the near clip, as retail's raster draws it: the
    /// part nearer than that is open to the eye.
    fn cut_near(&mut self, at: usize) {
        let triangle = self.triangles[at];
        let corners = triangle
            .vertices
            .map(|vertex| self.vertices[vertex as usize]);
        let past =
            corners.map(|corner| dot(corner.position, self.camera.basis[2]) - self.camera.near);
        let near = past.map(|past| past < 0.0);
        // The corner alone on its side of the clip, if one is.
        let alone = |&corner: &usize| {
            [1, 2]
                .iter()
                .all(|on| near[corner] != near[(corner + on) % 3])
        };
        let Some(lone) = (0..3).find(alone) else {
            self.triangles[at].open |= near[0];
            return;
        };
        let cuts = [1, 2].map(|on| {
            // From the nearer end, whichever is alone, so that two triangles
            // meet on the edge they share.
            let other = (lone + on) % 3;
            let [from, to] = if near[lone] {
                [lone, other]
            } else {
                [other, lone]
            };
            let share = past[from] / (past[from] - past[to]);
            self.vertices
                .push(corners[from].toward(&corners[to], share));
            self.vertices.len() as u32 - 1
        });
        let [tip, next, last] = [0, 1, 2].map(|on| triangle.vertices[(lone + on) % 3]);
        let piece = |vertices, open| SceneTriangle {
            vertices,
            open,
            ..triangle
        };
        let added = self.triangles.len();
        self.triangles[at] = piece([tip, cuts[0], cuts[1]], near[lone]);
        self.triangles
            .push(piece([cuts[0], next, last], !near[lone]));
        self.triangles
            .push(piece([cuts[0], last, cuts[1]], !near[lone]));
        // All of a thruster's light glows.
        let mut glows = self.thrust_glows.iter();
        if let Some(glow) = glows.find(|glow| glow.triangles.contains(&at)).cloned() {
            self.thrust_glows.push(SceneThrustGlow {
                triangles: added..added + 2,
                ..glow
            });
        }
    }

    /// Add a polygon as a fan of triangles over `vertices`.
    pub fn polygon(
        &mut self,
        vertices: &[SceneVertex],
        texture: Option<u32>,
        surface: SceneSurface,
        model: Option<u16>,
        light: Option<u32>,
        cutout: bool,
    ) {
        if vertices.len() < 3 {
            return;
        }
        let first = self.vertices.len() as u32;
        self.vertices.extend_from_slice(vertices);
        for index in 1..vertices.len() as u32 - 1 {
            self.triangles.push(SceneTriangle {
                vertices: [first, first + index, first + index + 1],
                texture,
                surface,
                model,
                light,
                cutout,
                own_fog: false,
                flat_wall: false,
                object: None,
                culled: false,
                open: false,
                hull: false,
            });
        }
    }
}

/// A feed a scene collects while it draws a world: the feed, and the H3
/// sprites its textured triangles name, with the variant the raster draws
/// them in. Until the trace resolves them, triangle textures index
/// [`Self::sprites`].
pub struct SceneFeedBuilder<'r> {
    pub feed: SceneFeed,
    pub sprites: Vec<(i16, RenderResource<'r>, SpriteRenderMode)>,
    /// The sprites (indices into `sprites`) that are the modern sky's land
    /// band, to trace with their painted sky cut away as that band says
    /// ([`crate::d3d_texture::cut_band`]).
    pub band_cuts: Vec<(u32, crate::modern_tuning::BandTuning)>,
    /// A billboard the modern sky keeps (the Moon), captured and waiting
    /// for its command's corners: its sprite index, its model and whether
    /// the sprite is masked.
    pub sky_billboard: Option<(u32, u16, bool)>,
    /// An additive billboard sunk under the water, captured and waiting
    /// for its command's corners, which the tracer takes as a
    /// [`SceneSurface::Glow`] so the water shows it (its sprite index and
    /// its model); the raster leaves the command it places.
    pub sunk_billboard: Option<(u32, u16)>,
    /// The hue the primitive being prepared draws its blended parts in.
    pub drawn_hue: [u8; 3],
    /// Where the raster's native screen points lie in the camera's frame: a
    /// pane drawn on the 4:3 canvas in a wider frame (the briefing's camera)
    /// takes the canvas origin, which the raster adds only as it draws; else
    /// none. The tracer's own projections are the frame's already.
    pub raster_origin: [i32; 2],
    /// The primitive being prepared was added to [`SceneSurface::Glow`] in 3D
    /// or is a sign for the player, which nothing mirrors, while the raster
    /// still draws it for the primary view.
    pub glow_fed: bool,
    /// Each terrain blend rank's sprite index, until the trace resolves
    /// them into [`SceneFeed::terrain_textures`].
    pub terrain_sprites: Vec<Option<u32>>,
    /// The water's sprite index, until the trace resolves it into
    /// [`SceneFeed::water_texture`].
    pub water_sprite: Option<u32>,
    /// The display's material channel shifts, for flat colours.
    pub material_shifts: [u32; 3],
    /// Each model face this frame by its exact corners: the faces drawn
    /// over those corners, the raster's last one to stay
    /// ([`Self::settle_faces`]).
    faces: crate::fast_hash::FastMap<u64, FaceChain>,
    /// The raster's submissions ([`Self::submitted`]) of blended faces
    /// that a traced face over the same corners was drawn after
    /// ([`Self::raster_face`]): retail's later draw covered them, so the
    /// raster leaves them over the traced world.
    pub covered: Vec<u32>,
    /// Every face remembered this frame, in order; each chain's faces link
    /// on through [`FeedFace::next`].
    face_list: Vec<FeedFace>,
    /// The faces the primitive being prepared added (places in
    /// `face_list`), until the raster submits it.
    pending: Vec<usize>,
    /// Each sprite's index in [`Self::sprites`] by its id and mode.
    sprite_index: crate::fast_hash::FastMap<(i16, std::mem::Discriminant<SpriteRenderMode>), u32>,
    /// Counts the raster's submissions of fed primitives.
    submissions: u32,
    /// The models take only the tracer's light: their faces keep neither
    /// retail's shade nor the light it shaded them with (the traced main
    /// menu, its planets lit from its sun).
    pub lit_by_trace: bool,
    /// The water's plane, eye-relative, where the world has water.
    pub water_plane: Option<f32>,
    /// The share of retail's light the models drawn now keep
    /// ([`SceneModelLight::own`]): a pick-up's while it draws, else 0.
    pub own_light: f32,
    /// The models drawn now are fogged by their draw's own fog
    /// ([`SceneTriangle::own_fog`]).
    pub own_fog: bool,
    /// The world's fade and far colour as its draw published them, which a
    /// model's draw may replace with its own (the actor flash).
    pub world_fog: Option<([i32; 2], u32)>,
    /// Where drawn objects' vertices were in the last traced frame, lent by
    /// the frame for this feed.
    pub motion: MotionHistory,
    /// The object whose models are drawing, with the models it has drawn
    /// so far this frame.
    drawing: ObjectDraws,
    /// The motion key of the last model and transform looked up: a draw's
    /// vertices come one after another.
    motion_key: Option<(u16, crate::model_context::ModelTransform, Option<MotionKey>)>,
    /// How many models, each with all it nests, have been drawn
    /// ([`Self::begin_model`]).
    root: u32,
    /// The height the model being drawn stands at, eye-relative, if it
    /// stands on the ground ([`Self::begin_model`]).
    pub(crate) foot: Option<f32>,
    /// That object's index in [`SceneFeed::objects`].
    object: Option<u32>,
    /// The blast drawing now (`fading_visual.rs`), none while anything else
    /// draws: how much of its life it has left, from 1 down to 0, which its
    /// light goes down with, and where it stands (world units) with its H8
    /// slot.
    pub blast: Option<(f32, ([i32; 3], i16))>,
    /// The height of the picture the trace is shown at, in pixels, which
    /// round parts are split for (0: the camera's native frame).
    pub target_height: f32,
    /// Each model this frame by its global index: the round part it is, if
    /// any ([`crate::round_parts`]).
    pub(crate) round_parts:
        crate::fast_hash::FastMap<u16, Option<std::rc::Rc<crate::round_parts::RoundModel>>>,
    /// Each model this frame by its global index: the directions the tracer
    /// lights its corners along where the stored ones tear its walls.
    pub(crate) corner_directions: crate::fast_hash::FastMap<
        u16,
        Option<std::rc::Rc<crate::corner_directions::CornerDirections>>,
    >,
    /// Each tread sprite this frame: its brightness column by column, from
    /// its darkest (0) to its brightest (1), for the treads' lugs.
    pub(crate) tread_profiles: crate::fast_hash::FastMap<i16, Option<std::rc::Rc<[f32]>>>,
    /// Each model this frame by its global index: whether the tuning gives
    /// it exhausts ([`crate::scene_capture`]'s `trail_exhausts`).
    pub(crate) exhaust_models: crate::fast_hash::FastMap<u16, bool>,
    /// Each model this frame by its global index: whether the tuning gives
    /// it faces that glow with its thrust (`scene_capture`'s `thrust_glow`).
    pub(crate) thrust_models: crate::fast_hash::FastMap<u16, bool>,
    /// Each model this frame by its global index: whether the tuning has any
    /// of its parts glow (`scene_capture`'s `model_glow`).
    pub(crate) glow_models: crate::fast_hash::FastMap<u16, bool>,
    /// A round part's split corners, kept from draw to draw.
    pub(crate) split_corners: Vec<SceneVertex>,
    /// The models drawing now are for the tracer alone, outside the view
    /// ([`crate::software_scene::SoftwareScene::feed_only`]), or a face is
    /// one the eye never sees (`scene_capture`'s `hidden_underside`): their
    /// faces are [`SceneTriangle::culled`].
    pub culled: bool,
    /// Retail drops the face being fed seen from behind; true where its
    /// corners run the other way round.
    pub(crate) one_sided: Option<bool>,
    /// The face being fed is a triangle fan, and whether retail shows or
    /// drops each of its triangles by itself ([`Self::end_model`]).
    pub(crate) fan: Option<bool>,
    /// Where the faces of the model being drawn, with all it nests, begin.
    first_face: usize,
    /// The view starts in or near one of its models ([`Self::pass_eye`]).
    near_eye: bool,
}

/// How far ahead of the picture's near window its models open
/// ([`SceneFeedBuilder::end_model`]), as a share of its distance: before the
/// window cuts a hole into them, which showed their insides.
const VIEW_LEAD: f32 = 1.25;

/// The solid angle of a triangle seen from `at`: above zero from behind it,
/// below from its front, which its corners run round as retail's do. Those of
/// a closed body add up to 4 pi from inside it, and to 0 from outside.
fn behind(corners: &[[f32; 3]; 3], at: [f32; 3]) -> f32 {
    let [a, b, c] = corners.map(|corner| offset(at, corner));
    let [far_a, far_b, far_c] = [a, b, c].map(|corner| dot(corner, corner).sqrt());
    let spread = far_a * far_b * far_c + dot(a, b) * far_c + dot(b, c) * far_a + dot(c, a) * far_b;
    2.0 * dot(a, cross(b, c)).atan2(spread)
}

fn offset(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|axis| to[axis] - from[axis])
}

/// A model face's key: its exact corners, in any order.
fn face_key(corners: &[SceneVertex]) -> u64 {
    position_key(corners.iter().map(|corner| corner.position))
}

/// The key of a face at `corners` (eye-relative positions), in any order.
fn position_key(corners: impl ExactSizeIterator<Item = [f32; 3]>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = crate::fast_hash::FxHasher::default();
    let mut inline = [[0_u32; 3]; 16];
    let mut spilled = Vec::new();
    let count = corners.len();
    let positions: &mut [[u32; 3]] = if count <= inline.len() {
        &mut inline[..count]
    } else {
        spilled.resize(count, [0; 3]);
        &mut spilled
    };
    for (position, corner) in positions.iter_mut().zip(corners) {
        *position = corner.map(f32::to_bits);
    }
    positions.sort_unstable();
    positions.hash(&mut hasher);
    hasher.finish()
}

/// The first and last of the faces remembered over one set of corners, as
/// places in [`SceneFeedBuilder::face_list`], and how many.
#[derive(Clone, Copy, Debug)]
struct FaceChain {
    first: usize,
    last: usize,
    count: usize,
}

/// A model face in the feed: its triangles, and where the raster's queue
/// drew it (its sort key, as the queue's signed depth, and its
/// submission), or none when the raster drew nothing of it this frame
/// (culled or clipped away).
#[derive(Clone, Debug)]
struct FeedFace {
    triangles: std::ops::Range<usize>,
    drawn: Option<(i32, u32)>,
    /// The next face over the same corners, if any.
    next: Option<usize>,
    /// As [`SceneFeedBuilder::one_sided`] and [`SceneFeedBuilder::fan`].
    one_sided: Option<bool>,
    fan: Option<bool>,
    /// The eye sees nothing of it: drawn for the tracer alone
    /// ([`SceneFeedBuilder::culled`]), or open ([`SceneTriangle::open`]).
    culled: bool,
    /// A blended face the raster keeps, with no triangles of its own
    /// ([`SceneFeedBuilder::raster_face`]).
    raster_only: bool,
    /// Its model opened to the eye ([`SceneFeedBuilder::end_model`]).
    opened: bool,
}

impl FeedFace {
    /// Whether the raster draws this face after `other`: its queue replays
    /// a sorted group by descending signed key, equal keys in submission
    /// order (`draw_queue.rs`), and a face it never drew comes first. A
    /// face drawn for the tracer alone never wins over the view's: the
    /// raster drew none of it.
    fn drawn_after(&self, other: &FeedFace) -> bool {
        if self.culled != other.culled {
            return other.culled;
        }
        match (self.drawn, other.drawn) {
            (Some((key, order)), Some((other_key, other_order))) => {
                key < other_key || (key == other_key && order > other_order)
            }
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => self.triangles.start > other.triangles.start,
        }
    }
}

impl<'r> SceneFeedBuilder<'r> {
    /// Starts a scene feed for a camera and the material shifts.
    pub fn new(camera: SceneCamera, material_shifts: [u32; 3]) -> Self {
        let mut feed = SceneFeed::default();
        feed.begin(camera);
        Self {
            feed,
            sprites: Vec::new(),
            band_cuts: Vec::new(),
            sky_billboard: None,
            sunk_billboard: None,
            drawn_hue: [255; 3],
            raster_origin: [0; 2],
            glow_fed: false,
            terrain_sprites: Vec::new(),
            water_sprite: None,
            material_shifts,
            faces: Default::default(),
            covered: Vec::new(),
            face_list: Vec::new(),
            pending: Vec::new(),
            sprite_index: Default::default(),
            submissions: 0,
            lit_by_trace: false,
            water_plane: None,
            own_light: 0.0,
            own_fog: false,
            world_fog: None,
            motion: MotionHistory::default(),
            drawing: ObjectDraws::default(),
            motion_key: None,
            root: 0,
            foot: None,
            object: None,
            blast: None,
            target_height: 0.0,
            round_parts: Default::default(),
            corner_directions: Default::default(),
            exhaust_models: Default::default(),
            thrust_models: Default::default(),
            glow_models: Default::default(),
            split_corners: Vec::new(),
            tread_profiles: Default::default(),
            culled: false,
            one_sided: None,
            fan: None,
            first_face: 0,
            near_eye: false,
        }
    }

    /// `object`'s models start drawing, from model `root` (and its name,
    /// which a root that draws only children leaves the feed without) at
    /// world `position`: their vertices take its motion, their faces its
    /// heat.
    pub fn begin_object(
        &mut self,
        object: crate::object_runtime::ObjectId,
        position: [i32; 3],
        root: Option<u16>,
        name: Option<&[u8]>,
    ) {
        if let (Some(root), Some(name)) = (root, name) {
            self.feed
                .model_names
                .entry(root)
                .or_insert_with(|| String::from_utf8_lossy(name).into());
        }
        self.drawing.begin(object);
        self.motion_key = None;
        self.object = Some(self.feed.objects.len() as u32);
        self.feed.objects.push(SceneObject {
            id: object,
            position,
            root,
        });
    }

    /// A corner (eye-relative) of a wheel model whose hub, its origin, is
    /// at `hub`, drawn by the object drawing now: the wheel is kept once per
    /// hub, reaching as far as its farthest corner.
    pub fn wheel_corner(&mut self, hub: [f32; 3], corner: [f32; 3]) {
        let Some(object) = self.object else {
            return;
        };
        let reach = (0..3)
            .map(|axis| (corner[axis] - hub[axis]).powi(2))
            .sum::<f32>()
            .sqrt();
        match self
            .feed
            .wheels
            .iter_mut()
            .find(|wheel| wheel.object == object && wheel.hub == hub)
        {
            Some(wheel) => wheel.radius = wheel.radius.max(reach),
            None => self.feed.wheels.push(SceneWheel {
                object,
                hub,
                radius: reach,
            }),
        }
    }

    /// The object's models are drawn.
    pub fn end_object(&mut self) {
        self.drawing.end();
        self.motion_key = None;
        self.object = None;
        self.blast = None;
    }

    /// The motion of vertex slot `slot` of model `model`, drawn in
    /// `transform` by the object drawing now, at eye-relative `position`:
    /// zero outside an object's draw and on a vertex's first frame.
    pub fn vertex_motion(
        &mut self,
        model: u16,
        transform: crate::model_context::ModelTransform,
        slot: u16,
        position: [f32; 3],
    ) -> [f32; 3] {
        let key = match self.motion_key {
            Some((known, at, key)) if known == model && at == transform => key,
            _ => {
                let key = self.drawing.key(model, transform);
                self.motion_key = Some((model, transform, key));
                key
            }
        };
        let Some(key) = key else {
            return [0.0; 3];
        };
        let eye = self.feed.camera.eye;
        let at = std::array::from_fn(|axis| eye[axis] + f64::from(position[axis]));
        self.motion.displacement(key, usize::from(slot), at)
    }

    /// Add a model's face as [`SceneFeed::polygon`] does, remembered by its
    /// exact corners. Retail's models draw some faces twice over the same
    /// corners, in different sprites (the hovercraft's fans). The raster's
    /// depth test lets whichever it draws last win that tie, where a ray
    /// would take either from frame to frame; [`Self::settle_faces`] keeps
    /// that one.
    #[allow(clippy::too_many_arguments)]
    pub fn face(
        &mut self,
        corners: &[SceneVertex],
        texture: Option<u32>,
        surface: SceneSurface,
        model: Option<u16>,
        light: Option<u32>,
        cutout: bool,
    ) {
        let first = self.feed.triangles.len();
        self.feed
            .polygon(corners, texture, surface, model, light, cutout);
        self.remember(face_key(corners), first, surface);
    }

    /// Add a model's face split onto its round part's shape
    /// ([`crate::round_parts`]): `vertices` and the `triangles` over them,
    /// remembered by the face's own `corners` as [`Self::face`] remembers
    /// a face.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn split_face(
        &mut self,
        corners: &[SceneVertex],
        vertices: &[SceneVertex],
        triangles: &[[u32; 3]],
        texture: Option<u32>,
        surface: SceneSurface,
        model: Option<u16>,
        light: Option<u32>,
        cutout: bool,
    ) {
        let first = self.feed.triangles.len();
        let base = self.feed.vertices.len() as u32;
        self.feed.vertices.extend_from_slice(vertices);
        for triangle in triangles {
            self.feed.triangles.push(SceneTriangle {
                vertices: triangle.map(|index| base + index),
                texture,
                surface,
                model,
                light,
                cutout,
                own_fog: false,
                flat_wall: false,
                object: None,
                culled: false,
                open: false,
                hull: false,
            });
        }
        self.remember(face_key(corners), first, surface);
    }

    /// The triangles from `first` on are a face keyed `key`, drawn by the
    /// object drawing now under its fog. Additive glow layers do not compete
    /// with opaque faces drawn over the same corners.
    fn remember(&mut self, key: u64, first: usize, surface: SceneSurface) {
        for triangle in &mut self.feed.triangles[first..] {
            triangle.own_fog = self.own_fog;
            triangle.object = self.object;
            triangle.culled = self.culled;
        }
        if surface == SceneSurface::Glow {
            return;
        }
        let place = self.face_list.len();
        self.face_list.push(FeedFace {
            triangles: first..self.feed.triangles.len(),
            drawn: None,
            next: None,
            one_sided: self.one_sided,
            fan: self.fan,
            culled: self.culled,
            raster_only: false,
            opened: false,
        });
        self.chain(key, place);
    }

    /// A blended face the raster keeps over the traced world (a half-alpha
    /// or darkening sprite) at eye-relative `corners`: it joins the faces
    /// over the same corners, so one the raster drew after it covers it
    /// there ([`Self::covered`]), as retail's later draw did (2026-10-31:
    /// the hangar's green glass lay over its whole traced wall).
    pub fn raster_face(&mut self, corners: &[[f32; 3]]) {
        if self.culled || corners.len() < 3 {
            return;
        }
        let place = self.face_list.len();
        let end = self.feed.triangles.len();
        self.face_list.push(FeedFace {
            triangles: end..end,
            drawn: None,
            next: None,
            one_sided: None,
            fan: None,
            culled: false,
            raster_only: true,
            opened: false,
        });
        self.chain(position_key(corners.iter().copied()), place);
    }

    /// Face `place` is keyed `key`: on the chain over its corners, and
    /// waiting for the raster's submission.
    fn chain(&mut self, key: u64, place: usize) {
        match self.faces.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut chain) => {
                let chain = chain.get_mut();
                self.face_list[chain.last].next = Some(place);
                chain.last = place;
                chain.count += 1;
            }
            std::collections::hash_map::Entry::Vacant(chain) => {
                chain.insert(FaceChain {
                    first: place,
                    last: place,
                    count: 1,
                });
            }
        }
        self.pending.push(place);
    }

    /// A strip `half_width` to each side of the line from `ends[0]` to
    /// `ends[1]` (eye-relative world positions), turned to face the eye as
    /// retail's edges face the screen, its texture's `v` running across it
    /// from 0 to 1, as [`Self::face`] adds faces. It is two faces meeting
    /// along the line, whose normals turn from one side through the eye to
    /// the other, so the tracer lights it as the rod it stands for. `corner`
    /// gives each end's corners all but their position, normal and `v`.
    #[allow(clippy::too_many_arguments)]
    pub fn ribbon(
        &mut self,
        ends: [[f32; 3]; 2],
        half_width: f32,
        corner: [SceneVertex; 2],
        texture: Option<u32>,
        model: Option<u16>,
        light: Option<u32>,
        cutout: bool,
    ) {
        let unit = |v: [f32; 3]| {
            let length = v.iter().map(|c| c * c).sum::<f32>().sqrt();
            (length > 1.0e-6).then(|| v.map(|c| c / length))
        };
        let cross = |a: [f32; 3], b: [f32; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let along: [f32; 3] = std::array::from_fn(|i| ends[1][i] - ends[0][i]);
        let middle: [f32; 3] = std::array::from_fn(|i| -(ends[0][i] + ends[1][i]) * 0.5);
        let (Some(along), Some(to_eye)) = (unit(along), unit(middle)) else {
            return;
        };
        // A line pointing at the eye shows no width.
        let Some(side) = unit(cross(along, to_eye)) else {
            return;
        };
        if half_width <= 0.0 {
            return;
        }
        let facing = cross(side, along);
        let at = |end: usize, across: f32, normal: [f32; 3], v: f32| SceneVertex {
            position: std::array::from_fn(|i| ends[end][i] + side[i] * across),
            normal,
            uv: [corner[end].uv[0], v],
            ..corner[end]
        };
        let back = side.map(|c| -c);
        for (outer, normal, v) in [(half_width, side, 0.0), (-half_width, back, 1.0)] {
            self.face(
                &[
                    at(0, outer, normal, v),
                    at(0, 0.0, facing, 0.5),
                    at(1, 0.0, facing, 0.5),
                    at(1, outer, normal, v),
                ],
                texture,
                SceneSurface::Opaque,
                model,
                light,
                cutout,
            );
        }
    }

    /// A model starts drawing, with all it nests: a tower, a tree, a craft.
    /// One on the ground stands `foot` high.
    pub fn begin_model(&mut self, foot: Option<i32>) {
        self.root += 1;
        self.foot = foot.map(|y| (f64::from(y) - self.feed.camera.eye[1]) as f32);
        self.first_face = self.face_list.len();
        self.near_eye = false;
    }

    /// The eye is `past` the box of a model being drawn.
    pub(crate) fn pass_eye(&mut self, past: f32) {
        self.near_eye |= past <= VIEW_LEAD * self.feed.camera.near;
    }

    /// The model begun has drawn. If the eye is within its walls, or its
    /// view starts there, they open to the eye, which misses what retail's
    /// raster drops there: a wall seen from behind that it shows from its
    /// front alone, told for all of it by its first triangle (but for the
    /// fans that go by each), and a fan's triangle that reaches nearer than
    /// the near clip (`model_primitives/fan.rs`). What is left starts at that
    /// clip ([`Self::settle_faces`]). The game's camera backs into the
    /// buildings behind the craft, and their dark insides hid it.
    /// From anywhere else the eye sees a wall from both its sides, as every
    /// other ray does: some have no back.
    pub(crate) fn end_model(&mut self) {
        /// The view round a point in a building is shut in past this share:
        /// most have no floor, which leaves less than half of it open, and a
        /// lone wall never shuts in more. Beside a building it is 0.28 at
        /// most.
        const SHUT_IN: f32 = 0.5;
        /// The fronts of inner walls count against that and leave less than
        /// half in the factory's room and behind the enemy spawner's shut
        /// door, whose back hid the craft before it. There the backs alone
        /// shut in more than the first of these, and less the fronts still
        /// more than the second.
        const BACKS: [f32; 2] = [0.7, 0.1];
        if !self.near_eye || self.culled {
            return;
        }
        // Its walls, their corners running round as those of the one side
        // retail shows do, or of the one the corners' normals point to.
        let mut walls = Vec::new();
        for face in &self.face_list[self.first_face..] {
            for triangle in &self.feed.triangles[face.triangles.clone()] {
                let corners = triangle
                    .vertices
                    .map(|vertex| self.feed.vertices[vertex as usize]);
                let mut wall = corners.map(|corner| corner.position);
                let reversed = face.one_sided.or_else(|| {
                    let out = cross(offset(wall[0], wall[1]), offset(wall[0], wall[2]));
                    let lean: f32 = corners.iter().map(|corner| dot(out, corner.normal)).sum();
                    (lean != 0.0).then_some(lean < 0.0)
                });
                let Some(reversed) = reversed else {
                    continue;
                };
                if reversed {
                    wall.swap(1, 2);
                }
                walls.push(wall);
            }
        }
        let within = |at: &[f32; 3]| {
            let (mut whole, mut backs) = (0.0, 0.0);
            for wall in &walls {
                let share = behind(wall, *at) / (4.0 * std::f32::consts::PI);
                whole += share;
                backs += share.max(0.0);
            }
            whole > SHUT_IN || backs > BACKS[0] && whole > BACKS[1]
        };
        if !within(&[0.0; 3]) && !self.view_starts().iter().any(within) {
            return;
        }
        let (ahead, near) = (self.feed.camera.basis[2], self.feed.camera.near);
        for face in &mut self.face_list[self.first_face..] {
            let triangles = &mut self.feed.triangles[face.triangles.clone()];
            let mut first = None;
            for triangle in triangles.iter_mut() {
                let wall = triangle
                    .vertices
                    .map(|vertex| self.feed.vertices[vertex as usize].position);
                let from_behind = |reversed| (behind(&wall, [0.0; 3]) > 0.0) != reversed;
                let mut unseen = face.one_sided.is_some_and(from_behind);
                if face.fan != Some(true) {
                    unseen = *first.get_or_insert(unseen);
                }
                triangle.open = triangle.culled
                    || unseen
                    || face.fan.is_some() && wall.iter().any(|corner| dot(*corner, ahead) < near);
                // What glows is met still, for its own light.
                triangle.hull = triangle.surface == SceneSurface::Opaque;
            }
            face.culled |= !face.raster_only && triangles.iter().all(|triangle| triangle.open);
            face.opened = true;
        }
    }

    /// Where the picture's rays start (eye-relative): nine points of its
    /// near window, moved ahead of it by [`VIEW_LEAD`].
    fn view_starts(&self) -> [[f32; 3]; 9] {
        let camera = &self.feed.camera;
        std::array::from_fn(|point| {
            let [x, y] = [(point % 3, 0), (point / 3, 1)].map(|(third, axis)| {
                let pixel = camera.native[axis] as f32 * third as f32 / 2.0;
                (pixel - camera.centre[axis]) / camera.focal[axis]
            });
            let far = VIEW_LEAD * camera.near / (x * x + y * y + 1.0).sqrt();
            self.world([x * far, -y * far, far])
        })
    }

    /// Gather a glowing model's face centred at `centre` into its light: the
    /// model's first within its gather (a quarter of its reach unless the
    /// tuning says), else a new one. Faces of another strength (a wreck's dim
    /// flames beside its bright ones) are a light of their own, and so are
    /// another draw's unless they stand on one spot (the lamps where a landing
    /// pad's four parts meet): two towers near one another shared one light
    /// between them, outside both, and which two did changed with the order
    /// the view drew them in, so their light jumped as it turned. A blast is
    /// one light, however far its wave has spread, with any other of its kind
    /// on its spot (a dying tank makes four).
    pub fn glow(&mut self, centre: [f32; 3], light: SceneGlow) {
        /// How near one another two draws' lamps count as one.
        const ONE_SPOT: f32 = 64.0;
        let gather = if light.gather > 0.0 {
            light.gather
        } else {
            light.reach * 0.25
        };
        let near = |glow: &&mut SceneGlow| {
            let apart: f32 = (0..3).map(|i| (glow.position[i] - centre[i]).powi(2)).sum();
            let gather = match glow.root {
                root if root == self.root => gather,
                0 => 0.0,
                _ => gather.min(ONE_SPOT),
            };
            !glow.shaft
                && glow.strength == light.strength
                && glow.blast == light.blast
                && (light.blast.is_some() || glow.model == light.model && apart < gather.powi(2))
        };
        match self.feed.glows.iter_mut().find(near) {
            Some(glow) => {
                glow.faces += 1;
                glow.add_sprite(light.texture);
                for axis in 0..3 {
                    glow.span[0][axis] = glow.span[0][axis].min(light.span[0][axis]);
                    glow.span[1][axis] = glow.span[1][axis].max(light.span[1][axis]);
                }
                let share = 1.0 / glow.faces as f32;
                for (axis, value) in glow.position.iter_mut().enumerate() {
                    *value += (centre[axis] - *value) * share;
                }
                // Across: twice its farthest face from its middle, that
                // face's own size added.
                let apart = (0..3)
                    .map(|axis| (centre[axis] - glow.position[axis]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                glow.size = glow.size.max(2.0 * apart + light.size);
            }
            None => {
                let root = self.root;
                self.lone_glow(centre, SceneGlow { root, ..light });
            }
        }
    }

    /// A vehicle's exhaust, once however many of its model's primitives lay
    /// it.
    pub fn exhaust(&mut self, exhaust: SceneExhaust) {
        let laid = |other: &SceneExhaust| {
            other.look == exhaust.look
                && (0..3).all(|axis| (other.position[axis] - exhaust.position[axis]).abs() < 1.0)
        };
        if !self.feed.exhausts.iter().any(laid) {
            self.feed.exhausts.push(exhaust);
        }
    }

    /// A light of its own at `centre`, gathering nothing: the guns' bolts,
    /// whose twin guns fire side by side.
    pub fn lone_glow(&mut self, centre: [f32; 3], light: SceneGlow) {
        let mut glow = SceneGlow {
            position: centre,
            faces: 1,
            sprites: Default::default(),
            ..light
        };
        glow.add_sprite(light.texture);
        self.feed.glows.push(glow);
    }

    /// A glowing bar between `ends`: a line of light, which lights together
    /// with the barriers' beams, and which the bars of its model right above
    /// or below it (a fence's three) share, at their mean height.
    pub fn bar_glow(&mut self, ends: [[f32; 3]; 2], light: SceneGlow) {
        let level = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[2] - b[2]) < 1.0;
        let same = |glow: &&mut SceneGlow| {
            glow.shaft
                && glow.model == light.model
                && level(glow.position, ends[0])
                && glow.end.is_some_and(|end| level(end, ends[1]))
        };
        let Some(glow) = self.feed.glows.iter_mut().find(same) else {
            let bar = SceneGlow {
                end: Some(ends[1]),
                shaft: true,
                ..light
            };
            return self.lone_glow(ends[0], bar);
        };
        glow.faces += 1;
        glow.add_sprite(light.texture);
        let share = 1.0 / glow.faces as f32;
        glow.position[1] += (ends[0][1] - glow.position[1]) * share;
        if let Some(end) = glow.end.as_mut() {
            end[1] += (ends[1][1] - end[1]) * share;
        }
    }

    /// A new primitive is being captured, whose blended edges retail draws in
    /// `effect_color` (0055F268): the last one's faces wait no more.
    pub fn begin_primitive(&mut self, effect_color: u32) {
        let [r, g, b, _] = effect_color.to_le_bytes();
        self.drawn_hue = hue([r, g, b]);
        self.pending.clear();
        self.sky_billboard = None;
        self.sunk_billboard = None;
        self.glow_fed = false;
    }

    /// A raster command's corners in the camera's frame
    /// ([`Self::raster_origin`]).
    fn framed(&self, corners: [([i32; 2], i32); 4]) -> [([i32; 2], i32); 4] {
        let [x, y] = self.raster_origin;
        corners.map(|([cx, cy], depth)| ([cx + x, cy + y], depth))
    }

    /// The waiting sky billboard ([`Self::sky_billboard`]) at the corners
    /// its command drew: native screen points and their view depths, from
    /// the top left round, as a sky face for the tracer to add to its sky.
    pub fn place_sky_billboard(&mut self, corners: [([i32; 2], i32); 4]) {
        let Some((sprite, model, masked)) = self.sky_billboard.take() else {
            return;
        };
        let corners = self.framed(corners);
        let camera = self.feed.camera;
        let [right, up, forward] = camera.basis;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let vertices: Vec<SceneVertex> = corners
            .iter()
            .zip(uvs)
            .map(|(&([x, y], depth), uv)| {
                let z = depth as f32;
                let across = (x as f32 - camera.centre[0]) * z / camera.focal[0];
                let rise = -(y as f32 - camera.centre[1]) * z / camera.focal[1];
                SceneVertex {
                    position: std::array::from_fn(|axis| {
                        right[axis] * across + up[axis] * rise + forward[axis] * z
                    }),
                    normal: [0.0; 3],
                    uv,
                    color: [255; 4],
                    shade: [0; 4],
                    fog: [0; 4],
                    motion: [0.0; 3],
                }
            })
            .collect();
        self.face(
            &vertices,
            Some(sprite),
            SceneSurface::Sky,
            Some(model),
            None,
            masked,
        );
    }

    /// The waiting sunk billboard ([`Self::sunk_billboard`]) at the corners
    /// its command drew: native screen points and their view depths, from
    /// the top left round, in the quad's `color`, as the tracer's own
    /// [`SceneSurface::Glow`], which the water shows through it. True when
    /// it was placed, so the raster leaves the command's own draw; a corner
    /// behind the eye places nothing and the raster draws it as ever.
    pub fn place_sunk_billboard(&mut self, corners: [([i32; 2], i32); 4], color: [u8; 3]) -> bool {
        let Some((sprite, model)) = self.sunk_billboard.take() else {
            return false;
        };
        // A corner behind the eye has no world place to take.
        if corners.iter().any(|(_, depth)| *depth <= 0) {
            return false;
        }
        let corners = self.framed(corners);
        let camera = self.feed.camera;
        let [right, up, forward] = camera.basis;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let vertices: Vec<SceneVertex> = corners
            .iter()
            .zip(uvs)
            .map(|(&([x, y], depth), uv)| {
                let z = depth as f32;
                let across = (x as f32 - camera.centre[0]) * z / camera.focal[0];
                let rise = -(y as f32 - camera.centre[1]) * z / camera.focal[1];
                SceneVertex {
                    position: std::array::from_fn(|axis| {
                        right[axis] * across + up[axis] * rise + forward[axis] * z
                    }),
                    normal: [0.0; 3],
                    uv,
                    color: [color[0], color[1], color[2], 255],
                    shade: [0; 4],
                    fog: [0; 4],
                    motion: [0.0; 3],
                }
            })
            .collect();
        self.face(
            &vertices,
            Some(sprite),
            SceneSurface::Glow,
            Some(model),
            None,
            false,
        );
        true
    }

    /// The raster submitted the primitive just captured, with queue key
    /// `depth`: its faces are drawn in that place (the first submission
    /// counts, for a primitive split by clipping or mirrored).
    pub fn submitted(&mut self, depth: u32) -> u32 {
        self.submissions = self.submissions.wrapping_add(1);
        for place in self.pending.drain(..) {
            if let Some(face) = self.face_list.get_mut(place) {
                face.drawn = Some((depth as i32, self.submissions));
            }
        }
        self.submissions
    }

    /// Whether faces of the primitive just captured wait for its submission.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Of the faces drawn over the same corners, keep the one the raster
    /// drew last; the others' triangles shrink to nothing. Then cut what the
    /// eye still sees of the models open to it at the near clip: the rays
    /// start round the eye, nearer than that toward the picture's edges,
    /// where walls retail never shows stood in the picture.
    pub fn settle_faces(&mut self) {
        self.pending.clear();
        let list = &self.face_list;
        let chain_of =
            |first: usize| std::iter::successors(Some(first), move |&place| list[place].next);
        for chain in self.faces.values() {
            if chain.count < 2 {
                continue;
            }
            let Some(winner) = chain_of(chain.first)
                .filter(|&place| !list[place].raster_only)
                .reduce(|best, next| {
                    if list[next].drawn_after(&list[best]) {
                        next
                    } else {
                        best
                    }
                })
            else {
                continue;
            };
            // The raster's blended faces the winner was drawn after.
            let covering = self.covered.len();
            for place in chain_of(chain.first) {
                if let (true, Some((_, order))) = (list[place].raster_only, list[place].drawn) {
                    if list[winner].drawn_after(&list[place]) {
                        self.covered.push(order);
                    }
                }
            }
            // A masked winner shows the face drawn under it through its keyed
            // texels (the hangar's windows): the last opaque one stays, a
            // thousandth farther from the eye so rays never tie the two, or a
            // hundredth when a blend it covers lies between them (the device
            // lays that up to about half a hundredth back, vk_device's
            // COVERED_DEPTH and its slope).
            let cutout = |place: usize| self.feed.triangles[list[place].triangles.start].cutout;
            let under = (!list[winner].triangles.is_empty() && cutout(winner))
                .then(|| {
                    chain_of(chain.first)
                        .filter(|&place| {
                            place != winner && !list[place].triangles.is_empty() && !cutout(place)
                        })
                        .reduce(|best, next| {
                            if list[next].drawn_after(&list[best]) {
                                next
                            } else {
                                best
                            }
                        })
                })
                .flatten();
            if let Some(under) = under {
                let push = if self.covered.len() > covering {
                    1.01
                } else {
                    1.001
                };
                let mut pushed: Vec<u32> = self.feed.triangles[list[under].triangles.clone()]
                    .iter()
                    .flat_map(|triangle| triangle.vertices)
                    .collect();
                pushed.sort_unstable();
                pushed.dedup();
                for index in pushed {
                    let vertex = &mut self.feed.vertices[index as usize];
                    vertex.position = vertex.position.map(|c| c * push);
                }
            }
            for place in chain_of(chain.first) {
                if place == winner || Some(place) == under {
                    continue;
                }
                for triangle in &mut self.feed.triangles[list[place].triangles.clone()] {
                    let [first, ..] = triangle.vertices;
                    triangle.vertices = [first; 3];
                }
            }
        }
        for face in list.iter().filter(|face| face.opened && !face.culled) {
            for at in face.triangles.clone() {
                if !self.feed.triangles[at].open {
                    self.feed.cut_near(at);
                }
            }
        }
        self.faces.clear();
        self.face_list.clear();
    }

    /// The sprite index of H3 `id` in `mode`, added on first use.
    pub fn sprite(&mut self, id: i16, resource: RenderResource<'r>, mode: SpriteRenderMode) -> u32 {
        let sprites = &mut self.sprites;
        *self
            .sprite_index
            .entry((id, std::mem::discriminant(&mode)))
            .or_insert_with(|| {
                sprites.push((id, resource, mode));
                (sprites.len() - 1) as u32
            })
    }

    /// Mark sprite `index` as `band`'s land.
    pub fn cut_band(&mut self, index: u32, band: crate::modern_tuning::BandTuning) {
        if !self.band_cuts.iter().any(|(known, _)| *known == index) {
            self.band_cuts.push((index, band));
        }
    }

    /// The index of `light` in the feed's model lights, added on first use
    /// (a model's primitives share one, so the last is checked first), with
    /// the share of it the models drawn now keep.
    pub fn model_light(&mut self, light: SceneModelLight) -> u32 {
        let light = SceneModelLight {
            own: self.own_light,
            ..light
        };
        let lights = &mut self.feed.model_lights;
        if lights.last() != Some(&light) {
            match lights.iter().position(|known| *known == light) {
                Some(index) => return index as u32,
                None => lights.push(light),
            }
        }
        (lights.len() - 1) as u32
    }

    /// A view-space point (the camera frame the game projects in) as an
    /// eye-relative world position: the basis rows are orthonormal, so the
    /// inverse is the transpose.
    pub fn world<T: Into<f64> + Copy>(&self, view: [T; 3]) -> [f32; 3] {
        let [right, up, forward] = self.feed.camera.basis;
        let [x, y, z] = view.map(|value| value.into() as f32);
        std::array::from_fn(|axis| right[axis] * x + up[axis] * y + forward[axis] * z)
    }

    /// A raw H7 material word as RGB, as the flat consumers convert it
    /// (`004C13B9`): display-dependent shifts, the blue one on the low byte.
    pub fn material_rgb(&self, material: u32) -> [u8; 3] {
        material_rgb(material, self.material_shifts)
    }
}

/// A raw H7 material word as RGB under the display's `shifts`, as the flat
/// consumers convert it (`004C13B9`).
pub(crate) fn material_rgb(material: u32, shifts: [u32; 3]) -> [u8; 3] {
    [
        ((material >> (shifts[0].wrapping_add(1) & 31)) & 0xf8) as u8,
        ((material >> (shifts[1].wrapping_add(1) & 31)) & 0xf8) as u8,
        (u32::from(material as u8) << (shifts[2].wrapping_sub(1) & 31) & 0xf8) as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The walls (left, right, near, far) and the roof of a house 400 wide
    /// and long and 300 high, their corners round each as retail runs them,
    /// drawn for an eye at `eye` over its floor's middle that looks level
    /// along Z; those of `both` show from both sides, and are fans where
    /// `fan`. Their `uv` tells where they stand. Its floor (7) is kept for the
    /// shadows alone.
    fn house(
        eye: [f32; 3],
        sides: &[usize],
        both: &[usize],
        fan: bool,
    ) -> SceneFeedBuilder<'static> {
        let camera = SceneCamera {
            // Level, ahead along Z: 90 degrees wide.
            basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            focal: [320.0; 2],
            centre: [320.0, 240.0],
            native: [640, 480],
            near: 64.0,
            ..Default::default()
        };
        let house = [
            [[-1, 0, 1], [-1, 1, 1], [-1, 1, -1], [-1, 0, -1]],
            [[1, 0, -1], [1, 1, -1], [1, 1, 1], [1, 0, 1]],
            [[-1, 0, -1], [-1, 1, -1], [1, 1, -1], [1, 0, -1]],
            [[1, 0, 1], [1, 1, 1], [-1, 1, 1], [-1, 0, 1]],
            [[-1, 1, -1], [-1, 1, 1], [1, 1, 1], [1, 1, -1]],
            // The roof with a corner bent up, and the far wall's lining.
            [[-1, 1, -1], [-1, 1, 1], [1, 1, 1], [1, 3, -1]],
            [[-1, 0, 1], [-1, 1, 1], [1, 1, 1], [1, 0, 1]],
            [[-1, 0, -1], [1, 0, -1], [1, 0, 1], [-1, 0, 1]],
        ];
        let out = [
            [-1, 0, 0],
            [1, 0, 0],
            [0, 0, -1],
            [0, 0, 1],
            [0, 1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, -1, 0],
        ];
        let mut builder = SceneFeedBuilder::new(camera, [0; 3]);
        builder.begin_model(None);
        builder.pass_eye(0.0);
        for (place, &side) in sides.iter().enumerate() {
            let mut corners = house[side].map(|[x, y, z]: [i8; 3]| {
                let position = [
                    f32::from(x) * 200.0 - eye[0],
                    f32::from(y) * 300.0 - eye[1],
                    f32::from(z) * 200.0 - eye[2],
                ];
                SceneVertex {
                    position,
                    normal: out[side].map(|axis: i8| f32::from(axis)),
                    uv: [position[0] + position[1], position[2]],
                    ..Default::default()
                }
            });
            // Every other one the other way round, and marked so.
            let reversed = place % 2 == 1;
            if reversed {
                corners.reverse();
            }
            builder.one_sided = (!both.contains(&side)).then_some(reversed);
            builder.fan = (fan && both.contains(&side)).then_some(false);
            builder.culled = side == 7;
            builder.face(&corners, None, SceneSurface::Opaque, None, None, false);
        }
        builder.culled = false;
        builder
    }

    /// A house without a floor opens to a view that starts in it: its walls,
    /// all seen from behind, are left to the other rays. The view of one
    /// that skims its roof starts in it too, and sees the roof still. From
    /// outside it stands whole, and a wall without a back does to an eye
    /// close behind it. Walls that show from both sides stay, though they shut
    /// the view in as the others do, but for a fan's that reach nearer than the
    /// near clip. A bent wall opens whole by its first triangle, and one with a
    /// lining over the same corners leaves that to the eye.
    #[test]
    fn a_house_opens_to_a_view_that_starts_in_it() {
        let open = |eye: [f32; 3], sides: &[usize], both: &[usize], fan: bool| -> Vec<bool> {
            let mut builder = house(eye, sides, both, fan);
            builder.end_model();
            let walls = builder.feed.triangles.chunks(2).map(|wall| {
                assert_eq!(wall[0].open, wall[1].open);
                wall[0].open
            });
            let walls = walls.collect();
            builder.settle_faces();
            let feed = &builder.feed;
            let shows = |t: &SceneTriangle| t.open || t.vertices[0] != t.vertices[1];
            assert!(feed.triangles.iter().all(shows), "no one to see it");
            walls
        };
        let all = [0, 1, 2, 3, 4];
        let whole = |eye, sides| open(eye, sides, &[], false);
        assert_eq!(whole([0.0, 150.0, 0.0], &all), [true; 5], "inside");
        assert_eq!(whole([150.0, 40.0, 100.0], &all), [true; 5], "in a corner");
        assert_eq!(whole([0.0, 150.0, 155.0], &all), [true; 5], "at its end");
        let skims = whole([0.0, 330.0, -100.0], &all);
        assert_eq!(skims, [true, true, true, true, false], "over the roof");
        assert_eq!(whole([0.0, 150.0, -500.0], &all), [false; 5], "before it");
        assert_eq!(whole([260.0, 150.0, 0.0], &all), [false; 5], "beside it");
        assert_eq!(whole([0.0, 150.0, 100.0], &[3]), [false], "a lone wall");
        let floored = whole([0.0, 150.0, 0.0], &[0, 1, 2, 3, 4, 7]);
        assert_eq!(floored, [true; 6], "with a floor for the shadows");
        let both = [0, 1, 2, 3, 4];
        let shows = open([0.0, 150.0, 0.0], &all, &both, false);
        assert_eq!(shows, [false; 5], "from both sides");
        let back = open([0.0, 150.0, 0.0], &all, &[0, 1, 2, 4], false);
        assert_eq!(back, [false, false, false, true, false], "its back alone");
        // The far wall alone stands before the eye whole.
        let fans = open([0.0, 150.0, 0.0], &all, &both, true);
        assert_eq!(fans, [true, true, true, false, true], "fans");
        assert_eq!(open([0.0, 150.0, -500.0], &all, &both, true), [false; 5]);
        assert_eq!(open([0.0, 150.0, 150.0], &all, &both, true), [true; 5]);
        let bent = whole([-150.0, 290.0, 150.0], &[0, 1, 2, 3, 5]);
        assert_eq!(bent, [true; 5], "under a bent roof");
        let lined = whole([0.0, 150.0, -100.0], &[0, 1, 2, 6, 4, 3]);
        assert_eq!(lined, [true, true, true, false, true, true], "lined");
        // Close to the lining its front outweighs what the others shut in.
        let close = whole([0.0, 100.0, 100.0], &[0, 1, 2, 6, 4, 3]);
        assert_eq!(close, lined, "close to its lining");
    }

    /// All that is opaque of an opened house is its hull, whichever of its walls
    /// the eye sees from where it looks, and what it misses of them for the near
    /// clip; what glows is not, nor is anything of a house that stays shut.
    #[test]
    fn an_opened_house_is_hull_whatever_the_eye_sees_of_it() {
        let sides = [0, 1, 2, 6, 4, 3, 7];
        for (eye, opens) in [
            ([0.0, 150.0, 0.0], true),
            ([150.0, 40.0, 100.0], true),
            ([0.0, 330.0, -100.0], true),
            ([0.0, 150.0, -500.0], false),
        ] {
            for (both, fan) in [(&[][..], false), (&sides, false), (&sides, true)] {
                let mut builder = house(eye, &sides, both, fan);
                builder.feed.triangles[0].surface = SceneSurface::Emissive;
                builder.end_model();
                builder.settle_faces();
                for triangle in &builder.feed.triangles {
                    let opaque = triangle.surface == SceneSurface::Opaque;
                    assert_eq!(triangle.hull, opens && opaque, "{eye:?} {triangle:?}");
                }
            }
        }
    }

    /// Of the walls an opened house still shows, those beside the eye start at
    /// the near clip, as retail draws them; the other rays meet all of them,
    /// and what glows with a thrust does so whole. Beside a house that stays
    /// shut nothing is cut.
    #[test]
    fn what_an_opened_house_shows_starts_at_the_near_clip() {
        let all = [0, 1, 2, 3, 4];
        for (eye, opens) in [([0.0, 150.0, 0.0], true), ([260.0, 150.0, 0.0], false)] {
            let mut builder = house(eye, &all, &all, false);
            let area = |feed: &SceneFeed| -> f32 {
                let areas = feed.triangles.iter().map(|triangle| {
                    let [a, b, c] = triangle
                        .vertices
                        .map(|vertex| feed.vertices[vertex as usize].position);
                    let across = cross(offset(a, b), offset(a, c));
                    0.5 * dot(across, across).sqrt()
                });
                areas.sum()
            };
            let whole = area(&builder.feed);
            builder.feed.thrust_glows.push(SceneThrustGlow {
                triangles: 0..builder.feed.triangles.len(),
                ..Default::default()
            });
            builder.end_model();
            builder.settle_faces();
            let feed = &builder.feed;
            assert!((area(feed) - whole).abs() < 1.0, "{} {whole}", area(feed));
            let glows = feed.thrust_glows.iter();
            let glowing: usize = glows.map(|glow| glow.triangles.len()).sum();
            assert_eq!(glowing, feed.triangles.len());
            for vertex in &feed.vertices {
                let [x, y, z] = vertex.position;
                let apart = (vertex.uv[0] - x - y).abs() + (vertex.uv[1] - z).abs();
                assert!(apart < 0.01, "{vertex:?}");
            }
            let depths = |open: bool| {
                let kept = feed.triangles.iter().filter(move |t| t.open == open);
                kept.flat_map(|t| t.vertices)
                    .map(|vertex| feed.vertices[vertex as usize].position[2])
            };
            let nearest = depths(false).fold(f32::MAX, f32::min);
            let farthest = depths(true).fold(f32::MIN, f32::max);
            if opens {
                assert!((nearest - 64.0).abs() < 0.01, "{nearest}");
                assert!((farthest - 64.0).abs() < 0.01, "{farthest}");
            } else {
                assert_eq!((nearest, farthest), (-200.0, f32::MIN));
                assert_eq!(feed.triangles.len(), 10);
            }
        }
    }

    #[test]
    fn a_polygon_becomes_a_fan_and_textures_are_shared() {
        let mut feed = SceneFeed::default();
        feed.begin(SceneCamera::default());
        let texture = feed.texture(42);
        assert_eq!(feed.texture(7), 1);
        assert_eq!(feed.texture(42), texture);
        let vertex = SceneVertex::default();
        feed.polygon(
            &[vertex; 5],
            Some(texture),
            SceneSurface::Opaque,
            Some(3),
            Some(0),
            true,
        );
        let fans: Vec<[u32; 3]> = feed.triangles.iter().map(|t| t.vertices).collect();
        assert_eq!(fans, [[0, 1, 2], [0, 2, 3], [0, 3, 4]]);
        assert!(feed.triangles.iter().all(|t| t.cutout));
        feed.polygon(&[vertex; 2], None, SceneSurface::Opaque, None, None, false);
        assert_eq!(feed.triangles.len(), 3);
        feed.begin(SceneCamera::default());
        assert!(feed.vertices.is_empty() && feed.textures.is_empty());
    }

    /// The view frame's transpose takes a view-space point back to the
    /// eye-relative world, and flat colours convert as the consumers do.
    #[test]
    fn view_points_and_materials_convert() {
        let camera = SceneCamera {
            basis: [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            ..SceneCamera::default()
        };
        // RGB555: red shifts right 7 into 0xF8, green 2, blue left 2.
        let builder = SceneFeedBuilder::new(camera, [6, 1, 3]);
        // Right is world -Z and forward world +X: 100 ahead, 20 right.
        assert_eq!(builder.world([20, 0, 100]), [100.0, 0.0, -20.0]);
        assert_eq!(builder.material_rgb(0x7fff), [0xf8, 0xf8, 0xf8]);
        assert_eq!(builder.material_rgb(0x7c00), [0xf8, 0, 0]);
    }

    /// Faces drawn twice over the same corners keep the one the raster's
    /// queue draws last: the smaller signed key, then the later submission,
    /// and a face it drew over one it never drew; of two it never drew, the
    /// later. One drawn for the tracer alone (outside the view) never wins
    /// over the view's, though submitted after it. The others' triangles
    /// shrink to nothing, but for the last opaque face under a masked
    /// winner, kept a thousandth farther from the eye; a face alone stays.
    #[test]
    fn faces_drawn_twice_keep_the_rasters_last() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let corner = |x: f32, z: f32| SceneVertex {
            position: [x, 0.0, z],
            ..SceneVertex::default()
        };
        let quad = |x: f32| {
            [
                corner(x, 0.0),
                corner(x + 1.0, 0.0),
                corner(x + 1.0, 1.0),
                corner(x, 1.0),
            ]
        };
        // Each face: where, a texture to tell it by, and the queue key the
        // raster submitted it at, if it did.
        let faces: [(f32, u32, Option<u32>); 13] = [
            (0.0, 1, Some(100)),
            (0.0, 2, Some(100)),
            (10.0, 3, Some(100)),
            (10.0, 4, Some(200)),
            (20.0, 5, Some(0x4000_0000)),
            (20.0, 6, Some(0xc000_0000)),
            (30.0, 7, None),
            (30.0, 8, Some(500)),
            (40.0, 9, Some(1)),
            (50.0, 10, None),
            (50.0, 11, None),
            (60.0, 12, Some(100)),
            (60.0, 13, Some(100)),
        ];
        for (x, texture, key) in faces {
            builder.begin_primitive(0);
            builder.culled = texture == 13;
            let corners = quad(x);
            // The same corners in another order are the same face.
            let corners: Vec<_> = if texture % 2 == 0 {
                corners.iter().rev().copied().collect()
            } else {
                corners.to_vec()
            };
            builder.face(
                &corners,
                Some(texture),
                SceneSurface::Opaque,
                Some(1),
                None,
                texture == 2,
            );
            if let Some(key) = key {
                builder.submitted(key);
            }
        }
        builder.settle_faces();
        let mut kept: Vec<u32> = builder
            .feed
            .triangles
            .iter()
            .filter(|t| t.vertices[0] != t.vertices[1] || t.vertices[1] != t.vertices[2])
            .map(|t| t.texture.unwrap())
            .collect();
        kept.dedup();
        assert_eq!(kept, [1, 2, 3, 6, 8, 9, 11, 12]);
        let under = builder
            .feed
            .triangles
            .iter()
            .find(|t| t.texture == Some(1))
            .unwrap();
        assert_eq!(
            builder.feed.vertices[under.vertices[2] as usize].position,
            [1.001, 0.0, 1.001]
        );
        let masked: Vec<bool> = builder
            .feed
            .triangles
            .iter()
            .filter(|t| t.texture == Some(2))
            .map(|t| t.cutout)
            .collect();
        assert_eq!(masked, [true, true]);
        // A face laid for the tracer alone is marked so, and no other.
        assert!(builder
            .feed
            .triangles
            .iter()
            .all(|t| t.culled == (t.texture == Some(13))));
    }

    /// A blended face the raster keeps is covered by a traced face drawn
    /// after it over the same corners (the hangar's glass under its wall),
    /// not by one drawn before it, and never wins over the traced faces.
    #[test]
    fn a_later_traced_face_covers_a_raster_blend() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let quad = |x: f32| {
            [
                [x, 0.0, 0.0],
                [x + 1.0, 0.0, 0.0],
                [x + 1.0, 0.0, 1.0],
                [x, 0.0, 1.0],
            ]
        };
        let vertices = |x: f32| {
            quad(x).map(|position| SceneVertex {
                position,
                ..SceneVertex::default()
            })
        };
        // At 0: glass blended at key 300, the wall after it at key 100. At
        // 10: a wall at 300, a blend over it after at key 100.
        let mut orders = Vec::new();
        for (x, blend_key, wall_key) in [(0.0, 300, 100), (10.0, 100, 300)] {
            builder.begin_primitive(0);
            builder.raster_face(&quad(x));
            orders.push(builder.submitted(blend_key));
            builder.begin_primitive(0);
            builder.face(
                &vertices(x),
                Some(1),
                SceneSurface::Opaque,
                Some(1),
                None,
                true,
            );
            builder.submitted(wall_key);
        }
        builder.settle_faces();
        assert_eq!(builder.covered, [orders[0]]);
        let walls = builder
            .feed
            .triangles
            .iter()
            .filter(|t| t.vertices[0] != t.vertices[1])
            .count();
        assert_eq!(walls, 4);
    }

    /// A ribbon faces the eye: its corners stand its half width to each
    /// side of its line, across the view, with `v` 0 and 1 there and 0.5
    /// on the line, whose normals face the eye; two faces of two triangles.
    /// A line pointing at the eye, or of no length or width, adds nothing.
    #[test]
    fn a_ribbon_faces_the_eye_across_its_line() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let corner = |u: f32| SceneVertex {
            uv: [u, 0.0],
            ..SceneVertex::default()
        };
        // An upright line 100 ahead on +Z.
        let ends = [[0.0, 0.0, 100.0], [0.0, 50.0, 100.0]];
        builder.ribbon(
            ends,
            4.0,
            [corner(0.0), corner(1.0)],
            Some(3),
            Some(7),
            None,
            true,
        );
        assert_eq!(builder.feed.triangles.len(), 4);
        let mut sides = Vec::new();
        for vertex in &builder.feed.vertices {
            let [x, y, z] = vertex.position;
            assert_eq!(z, 100.0, "across the view: {vertex:?}");
            assert_eq!(vertex.uv[0], y / 50.0);
            match vertex.uv[1] {
                v if v == 0.5 => {
                    assert_eq!(x, 0.0);
                    assert_eq!(vertex.normal, [0.0, 0.0, -1.0]);
                }
                v => {
                    assert_eq!(x.abs(), 4.0);
                    assert_eq!(vertex.normal, [x / 4.0, 0.0, 0.0]);
                    // One side is v 0, the other v 1.
                    sides.push((x > 0.0, v));
                }
            }
        }
        sides.sort_by(|a, b| a.partial_cmp(b).unwrap());
        sides.dedup();
        assert_eq!(sides.len(), 2);
        assert_ne!(sides[0].1, sides[1].1);
        assert!(builder
            .feed
            .triangles
            .iter()
            .all(|t| t.cutout && t.model == Some(7)));
        let at_eye = [[0.0, 0.0, 10.0], [0.0, 0.0, 20.0]];
        builder.ribbon(at_eye, 4.0, [corner(0.0); 2], None, None, None, false);
        builder.ribbon([ends[0]; 2], 4.0, [corner(0.0); 2], None, None, None, false);
        builder.ribbon(ends, 0.0, [corner(0.0); 2], None, None, None, false);
        assert_eq!(builder.feed.triangles.len(), 4);
    }

    /// A fence's three bars share one line of light at their mean height;
    /// the next span's have their own.
    #[test]
    fn bars_above_one_another_share_a_line_of_light() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let light = SceneGlow {
            model: 574,
            ..SceneGlow::default()
        };
        for (from, to) in [(0.0, 256.0), (256.0, 512.0)] {
            for height in [96.0, 32.0, 64.0] {
                builder.bar_glow([[from, height, 9.0], [to, height, 9.0]], light);
            }
        }
        let bars = |glow: &SceneGlow| (glow.shaft, glow.faces, glow.position, glow.end);
        let expected = |from, to| (true, 3, [from, 64.0, 9.0], Some([to, 64.0, 9.0]));
        assert_eq!(
            builder.feed.glows.iter().map(bars).collect::<Vec<_>>(),
            [expected(0.0, 256.0), expected(256.0, 512.0)]
        );
    }

    /// A glowing model's faces gather into one light per cluster, at their
    /// mean; another model's, or faces past a quarter of its reach, make
    /// their own.
    #[test]
    fn glowing_faces_gather_into_lights() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let light = SceneGlow {
            strength: 0.5,
            reach: 400.0,
            model: 7,
            ..SceneGlow::default()
        };
        builder.glow([0.0, 0.0, 0.0], light);
        builder.glow([20.0, 40.0, 0.0], light);
        builder.glow([500.0, 0.0, 0.0], light);
        builder.glow([0.0, 0.0, 10.0], SceneGlow { model: 8, ..light });
        // A cluster keeps every sprite its faces show, however they come.
        let sprite = |texture| SceneGlow {
            texture: Some(texture),
            ..light
        };
        builder.glow([500.0, 10.0, 0.0], sprite(4));
        builder.glow([500.0, 20.0, 0.0], sprite(5));
        builder.glow([500.0, 30.0, 0.0], sprite(4));
        let glows = &builder.feed.glows;
        assert_eq!(glows.len(), 3);
        assert_eq!((glows[0].position, glows[0].faces), ([10.0, 20.0, 0.0], 2));
        assert_eq!(glows[1].faces, 4);
        assert_eq!(glows[1].sprites, [(4, 2), (5, 1), (0, 0), (0, 0)]);
        assert_eq!(glows[2].model, 8);
        // A glow that gathers nearer keeps faces 92 apart (the VTOL's two
        // jets) as lights of their own.
        let jets = SceneGlow {
            gather: 32.0,
            model: 9,
            ..light
        };
        builder.glow([0.0, 0.0, 0.0], jets);
        builder.glow([65.0, 0.0, 65.0], jets);
        builder.glow([65.0, 0.0, 65.0], jets);
        assert_eq!(builder.feed.glows.len(), 5);
        assert_eq!(builder.feed.glows[4].faces, 2);
        // So does one of another strength, however near.
        let dim = SceneGlow {
            strength: 4.0,
            ..light
        };
        builder.glow([0.0, 0.0, 0.0], dim);
        assert_eq!(builder.feed.glows.len(), 6);
        assert_eq!(builder.feed.glows[5].strength, 4.0);
        // And those of another draw of the model (a tower right beside),
        // but for a lamp on the very spot (two parts of a landing pad).
        builder.begin_model(None);
        builder.glow([-60.0, 0.0, 0.0], light);
        builder.glow([-62.0, 0.0, 0.0], light);
        assert_eq!(builder.feed.glows.len(), 7);
        assert_eq!(
            (
                builder.feed.glows[6].position[0],
                builder.feed.glows[6].faces
            ),
            (-61.0, 2)
        );
        builder.begin_model(None);
        builder.glow([-58.0, 0.0, 0.0], light);
        assert_eq!(builder.feed.glows.len(), 7);
        assert_eq!(builder.feed.glows[6].position[0], -60.0);
    }

    /// A vertex of an object's model reports where it was in the last
    /// frame, its second draw of the same model keeps its own history, a
    /// jump past the most motion starts again, and models drawn outside an
    /// object's draw keep still.
    #[test]
    fn an_objects_vertices_report_their_own_motion() {
        let object = crate::object_runtime::ObjectArena::new()
            .allocate(crate::object_runtime::ObjectClassKind::VisualBase);
        let transform = |x| crate::model_context::ModelTransform {
            view_position: [x, 0, 0],
            view_basis: crate::menu::MenuBasis::INITIAL,
        };
        let mut history = MotionHistory::default();
        for (frame, x) in [(0, 0.0), (1, 30.0), (2, 4000.0)] {
            let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
            builder.motion = std::mem::take(&mut history);
            assert_eq!(
                builder.vertex_motion(7, transform(0), 2, [x, 0.0, 0.0]),
                [0.0; 3],
                "outside an object's draw"
            );
            builder.begin_object(object, [0; 3], Some(7), None);
            let first = builder.vertex_motion(7, transform(0), 2, [x, 0.0, 0.0]);
            let second = builder.vertex_motion(7, transform(64), 2, [x + 100.0, 5.0, 0.0]);
            builder.end_object();
            match frame {
                0 => assert_eq!((first, second), ([0.0; 3], [0.0; 3])),
                1 => assert_eq!((first, second), ([-30.0, 0.0, 0.0], [-30.0, 0.0, 0.0])),
                _ => assert_eq!((first, second), ([0.0; 3], [0.0; 3]), "a jump starts again"),
            }
            builder.motion.finish_frame();
            history = builder.motion;
        }
    }

    /// Models shaded alike share one light; a new light is added.
    #[test]
    fn model_lights_are_shared() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let lighting = ModelLighting {
            direction: [0.0, 1.0, 0.0],
            directional_word: 0x0040_8000,
            ambient: [-8, 32, 64],
            ambient_word: 0,
        };
        let light = SceneModelLight::from_model(lighting);
        assert_eq!(light.color, [0.0, 1.0, 0.5]);
        assert_eq!(light.ambient, [-0.0625, 0.25, 0.5]);
        let other = SceneModelLight {
            ambient: [0.0; 3],
            ..light
        };
        assert_eq!(builder.model_light(light), 0);
        assert_eq!(builder.model_light(other), 1);
        assert_eq!(builder.model_light(light), 0);
        assert_eq!(builder.model_light(other), 1);
        assert_eq!(builder.feed.model_lights.len(), 2);
    }

    /// A pick-up drawn in the same light as another model keeps its share
    /// of it in a light of its own; the models after it keep none.
    #[test]
    fn a_pickup_keeps_its_share_of_retails_light() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let light = SceneModelLight::from_model(ModelLighting {
            direction: [0.0, 1.0, 0.0],
            directional_word: 0x0040_8000,
            ambient: [-8, 32, 64],
            ambient_word: 0,
        });
        assert_eq!(builder.model_light(light), 0);
        builder.own_light = 0.85;
        assert_eq!(builder.model_light(light), 1);
        assert_eq!(builder.feed.model_lights[1].own, 0.85);
        builder.own_light = 0.0;
        assert_eq!(builder.model_light(light), 0);
        assert_eq!(builder.feed.model_lights[0].own, 0.0);
    }

    /// An object's light from retail's grid shines from the middle of that
    /// object's glowing faces near it (its far ones left out); a light
    /// whose object laid none there, from the furniture's glowing faces
    /// beside it (a lamp post); one by a lamp's glow, from that glow, which
    /// then gives no light of its own; one with none stays where it stood;
    /// and a particle's is never moved.
    #[test]
    fn object_lights_shine_from_their_glowing_parts() {
        use crate::object_runtime::ObjectId;
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let [gate, post, marker, bare] = [1, 2, 3, 4].map(ObjectId::for_test);
        // A glowing upright square, `size` across, its middle at `at`.
        let square = |builder: &mut SceneFeedBuilder<'_>, at: [f32; 3], size: f32, surface| {
            let h = size / 2.0;
            let corner = |dx: f32, dy: f32| SceneVertex {
                position: [at[0] + dx, at[1] + dy, at[2]],
                ..SceneVertex::default()
            };
            let corners = [corner(-h, -h), corner(h, -h), corner(h, h), corner(-h, h)];
            builder.face(&corners, None, surface, None, None, false);
        };
        builder.begin_object(gate, [0; 3], None, None);
        // The gate's portal 300 up, a glowing ring at its foot (three
        // times the portal's area at 40 up), and a far light 900 away.
        square(
            &mut builder,
            [0.0, 300.0, 0.0],
            100.0,
            SceneSurface::Emissive,
        );
        square(&mut builder, [0.0, 40.0, 50.0], 173.2, SceneSurface::Glow);
        square(
            &mut builder,
            [900.0, 500.0, 0.0],
            100.0,
            SceneSurface::Emissive,
        );
        // An opaque face, which is no glow.
        square(&mut builder, [0.0, 600.0, 0.0], 400.0, SceneSurface::Opaque);
        builder.end_object();
        // A lamp post's head (furniture: no object) beside the post light.
        square(
            &mut builder,
            [2000.0, 450.0, 0.0],
            40.0,
            SceneSurface::Emissive,
        );
        let light = |at: [f32; 3], object: Option<ObjectId>, particle: bool| SceneLightSource {
            position: at,
            radius: 500.0,
            emitter: at,
            particle,
            object,
            ..SceneLightSource::default()
        };
        builder.feed.light_grid = Some(SceneLightGrid {
            sources: vec![
                light([0.0, 10.0, 0.0], Some(gate), false),
                light([2100.0, 10.0, 0.0], Some(post), false),
                light([5000.0, 10.0, 0.0], Some(marker), false),
                light([0.0, 10.0, 0.0], None, true),
                light([20000.0, 10.0, 0.0], Some(bare), false),
            ],
            ..SceneLightGrid::default()
        });
        // Three lamps' parts: two beside a light of retail's (a flare 150 up,
        // another part 350 up), which shines from their middle and takes
        // both, one beside none, which stays a light of its own; and a glow
        // that is no lamp's beside the post light, which it leaves.
        let flare = |at: [f32; 3], lamp| SceneGlow {
            position: at,
            strength: 1.0,
            reach: 800.0,
            lamp,
            ..SceneGlow::default()
        };
        builder.feed.glows = vec![
            flare([5050.0, 150.0, 0.0], true),
            flare([4950.0, 350.0, 0.0], true),
            flare([9000.0, 150.0, 0.0], true),
            flare([2100.0, 50.0, 30.0], false),
        ];
        builder.feed.place_object_lights();
        let sources = &builder.feed.light_grid.as_ref().unwrap().sources;
        let [gate_light, post_light, marker_light, spark, bare_light] =
            [0, 1, 2, 3, 4].map(|index| sources[index].emitter);
        let glows: Vec<_> = builder
            .feed
            .glows
            .iter()
            .map(|glow| glow.position)
            .collect();
        assert_eq!(glows, [[9000.0, 150.0, 0.0], [2100.0, 50.0, 30.0]]);
        // The portal's and the ring's middle by their areas: (300 + 3 * 40) / 4.
        assert!((gate_light[1] - 105.0).abs() < 1.0, "{gate_light:?}");
        assert!(gate_light[0].abs() < 1.0, "{gate_light:?}");
        assert_eq!(post_light, [2000.0, 450.0, 0.0]);
        assert_eq!(marker_light, [5000.0, 250.0, 0.0]);
        assert_eq!(spark, [0.0, 10.0, 0.0]);
        assert_eq!(bare_light, [20000.0, 10.0, 0.0]);
    }

    /// A lamp that keeps its own light (the transformer's core) stands in for
    /// the light of retail's beside it, which gives none, and keeps its
    /// glow: retail's dim fills beside 8 transformers had taken their orange
    /// glow away (2026-12-10). A lamp that does not keep its light is still
    /// taken by the light beside it, and a light by no lamp keeps shining.
    #[test]
    fn a_lamp_that_keeps_its_light_stands_in_for_retails() {
        use crate::object_runtime::ObjectId;
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let [fill, post, bare] = [1, 2, 3].map(ObjectId::for_test);
        let light = |at: [f32; 3], object| SceneLightSource {
            position: at,
            radius: 500.0,
            emitter: at,
            object: Some(object),
            ..SceneLightSource::default()
        };
        builder.feed.light_grid = Some(SceneLightGrid {
            sources: vec![
                light([60.0, 10.0, 0.0], fill),
                light([3000.0, 10.0, 0.0], post),
                light([9000.0, 10.0, 0.0], bare),
            ],
            ..SceneLightGrid::default()
        });
        let glow = |at: [f32; 3], keep| SceneGlow {
            position: at,
            strength: 1.0,
            reach: 800.0,
            lamp: true,
            keep,
            ..SceneGlow::default()
        };
        builder.feed.glows = vec![
            glow([0.0, 195.0, 0.0], true),
            glow([3000.0, 150.0, 0.0], false),
        ];
        builder.feed.place_object_lights();
        let glows: Vec<_> = builder
            .feed
            .glows
            .iter()
            .map(|glow| glow.position)
            .collect();
        assert_eq!(glows, [[0.0, 195.0, 0.0]]);
        let grid = builder.feed.light_grid.as_ref().unwrap();
        let sources: Vec<_> = grid.sources.iter().map(|source| source.emitter).collect();
        assert_eq!(sources, [[3000.0, 150.0, 0.0], [9000.0, 10.0, 0.0]]);
    }

    /// A line glow gathered from parts end to end shines from a line through
    /// its middle along their longest side, over the tuning's share of it
    /// (the transformer's core, upright, above its foot in the housing); a
    /// point glow stays a point.
    #[test]
    fn a_line_glow_stretches_along_its_parts() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let part = |span: [[f32; 3]; 2], model, line| SceneGlow {
            strength: 1.0,
            reach: 800.0,
            model,
            line,
            span,
            ..SceneGlow::default()
        };
        // Two upright edges of one core, 108 to 195 and 195 to 282 up, which
        // shines from a quarter of the way up to its top.
        let core = Some([0.25, 1.0]);
        builder.glow(
            [100.0, 151.5, 0.0],
            part([[100.0, 108.0, -4.0], [100.0, 195.0, 4.0]], 1, core),
        );
        builder.glow(
            [100.0, 238.5, 0.0],
            part([[100.0, 195.0, -4.0], [100.0, 282.0, 4.0]], 1, core),
        );
        builder.glow(
            [500.0, 50.0, 0.0],
            part([[490.0, 40.0, 0.0], [510.0, 60.0, 0.0]], 2, None),
        );
        builder.feed.stretch_line_glows();
        let glows = &builder.feed.glows;
        assert_eq!(glows.len(), 2);
        assert_eq!(glows[0].position, [100.0, 151.5, 0.0]);
        assert_eq!(glows[0].end, Some([100.0, 282.0, 0.0]));
        assert_eq!(glows[1].position, [500.0, 50.0, 0.0]);
        assert_eq!(glows[1].end, None);
    }

    /// An additive model face over an opaque face's own corners (a crystal's
    /// shell, a flame layer) is a glow layer, not a rival draw: settling the
    /// faces shrinks neither.
    #[test]
    fn an_additive_glow_layer_keeps_the_opaque_face_under_it() {
        let mut builder = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        let corner = |x: f32, z: f32| SceneVertex {
            position: [x, 0.0, z],
            ..SceneVertex::default()
        };
        let corners = [corner(0.0, 0.0), corner(10.0, 0.0), corner(10.0, 10.0)];
        builder.face(
            &corners,
            Some(1),
            SceneSurface::Opaque,
            Some(3),
            None,
            false,
        );
        builder.submitted(10);
        builder.face(&corners, Some(2), SceneSurface::Glow, Some(3), None, false);
        builder.submitted(5);
        builder.settle_faces();
        for triangle in &builder.feed.triangles {
            let [a, b, c] = triangle.vertices;
            assert!(a != b && b != c, "{:?} shrank", triangle.surface);
        }
    }

    /// A sunk billboard becomes the tracer's glow, which the water adds
    /// below it: two triangles at its command's corners, the waiting slot
    /// taken, and the raster told it was placed.
    #[test]
    fn a_sunk_billboard_becomes_the_tracers_glow() {
        let camera = SceneCamera {
            basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            focal: [320.0, 240.0],
            centre: [320.0, 240.0],
            ..SceneCamera::default()
        };
        let mut builder = SceneFeedBuilder::new(camera, [6, 1, 3]);
        builder.sunk_billboard = Some((4, 12));
        let corners = [
            ([100, 80], 400),
            ([300, 80], 400),
            ([300, 240], 400),
            ([100, 240], 400),
        ];
        assert!(builder.place_sunk_billboard(corners, [200, 180, 40]));
        assert!(
            builder.sunk_billboard.is_none(),
            "the waiting slot is taken"
        );
        let faces: Vec<_> = builder
            .feed
            .triangles
            .iter()
            .filter(|triangle| triangle.surface == SceneSurface::Glow)
            .collect();
        assert_eq!(faces.len(), 2);
        for face in faces {
            assert_eq!(face.model, Some(12));
            assert_eq!(face.texture, Some(4));
        }
        // The corners are the command's, eye-relative: four of them, each
        // its depth out, and the top pair level with each other.
        let vertices = &builder.feed.vertices;
        assert_eq!(vertices.len(), 4);
        assert!(
            vertices
                .iter()
                .all(|vertex| vertex.color == [200, 180, 40, 255]),
            "in the quad's own colour"
        );
        let length =
            |position: [f32; 3]| position.iter().map(|axis| axis * axis).sum::<f32>().sqrt();
        assert!(
            vertices
                .iter()
                .all(|vertex| length(vertex.position) >= 399.0),
            "every corner stands its depth out"
        );
        assert!(vertices
            .iter()
            .all(|vertex| vertex.position.iter().all(|axis| axis.is_finite())));
        // A corner behind the eye places nothing.
        let mut behind = SceneFeedBuilder::new(camera, [6, 1, 3]);
        behind.sunk_billboard = Some((4, 12));
        assert!(!behind.place_sunk_billboard(
            [
                ([100, 80], -10),
                ([300, 80], 400),
                ([300, 240], 400),
                ([100, 240], 400),
            ],
            [255; 3],
        ));
        assert!(behind.feed.triangles.is_empty());
        // Nothing waiting places nothing.
        let mut empty = SceneFeedBuilder::new(camera, [6, 1, 3]);
        assert!(!empty.place_sunk_billboard(corners, [255; 3]));
        assert!(empty.feed.triangles.is_empty());
    }

    /// Dual fire's two bolts fly 136 apart (guns at -70 and +66), within a
    /// quarter of a plasma bolt's 700 reach: gathered, they would light from
    /// their middle; each bolt keeps a light of its own.
    #[test]
    fn side_by_side_bolts_keep_their_own_lights() {
        let bolt = SceneGlow {
            texture: Some(3),
            strength: 0.5,
            reach: 700.0,
            model: u16::MAX,
            ..Default::default()
        };
        let mut gathered = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        gathered.glow([-70.0, -180.0, 800.0], bolt);
        gathered.glow([66.0, -180.0, 800.0], bolt);
        let glows = &gathered.feed.glows;
        assert_eq!((glows.len(), glows[0].position[0]), (1, -2.0));
        let mut lone = SceneFeedBuilder::new(SceneCamera::default(), [6, 1, 3]);
        lone.lone_glow([-70.0, -180.0, 800.0], bolt);
        lone.lone_glow([66.0, -180.0, 800.0], bolt);
        let positions: Vec<f32> = lone
            .feed
            .glows
            .iter()
            .map(|glow| glow.position[0])
            .collect();
        assert_eq!(positions, [-70.0, 66.0]);
        assert!(lone.feed.glows.iter().all(|glow| glow.faces == 1));
    }
}
