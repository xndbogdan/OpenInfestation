//! Unit tests for the force fields' and the barriers' draws.

use super::*;

/// What a force field or barrier test draws from: its world loaded.
struct FieldWorld {
    assets: FrontendAssets,
    resident: ResidentRuntime,
    world: WorldSession,
    /// The field, or the barrier.
    field: crate::object_runtime::ObjectId,
    tables: PrimitiveTables,
    camera_inputs: WorldCameraFixture,
    furniture: WorldFurnitureFixture,
    animation: AnimationClock,
}

impl FieldWorld {
    /// Tabuchi (world 9), with its field faded in, as after its first half
    /// second of updates.
    fn tabuchi() -> Self {
        let mut tabuchi = Self::load(9, |arena, actor| arena.force_field(actor).is_ok());
        let field = tabuchi.field;
        let arena = &mut tabuchi.world.arena;
        assert!(arena.force_field(field).unwrap().on_176);
        arena
            .supply_force_field_fade(field, crate::object_runtime::FORCE_FIELD_FADE)
            .unwrap();
        tabuchi
    }

    /// World `mission`, and its first actor that `is` the one to draw.
    fn load(
        mission: u32,
        is: impl Fn(&crate::object_runtime::ObjectArena, crate::object_runtime::ObjectId) -> bool,
    ) -> Self {
        let (assets, resident, world, _maps) = load_campaign_world(
            4,
            mission,
            crate::terrain_runtime::TerrainSpacing::Units256,
            crate::world_backend::OfflineWorldLoadPolicy::RetainedManager { text_data: None },
        );
        let field = world
            .arena
            .actor_list()
            .iter()
            .copied()
            .find(|&actor| is(&world.arena, actor))
            .expect("the world's field or barrier");
        let tables = PrimitiveTables::from_executable(
            FrontendExecutable::parse(assets.executable_bytes()).unwrap(),
        )
        .unwrap();
        let camera_inputs = WorldCameraFixture::new(&assets);
        let furniture = WorldFurnitureFixture::new(&assets, &world);
        let mut animation = AnimationClock::default();
        animation.advance(256 * 20_000);
        Self {
            assets,
            resident,
            world,
            field,
            tables,
            camera_inputs,
            furniture,
            animation,
        }
    }

    /// The field's centre, or the barrier's.
    fn centre(&self) -> [u16; 3] {
        self.world
            .arena
            .object(self.field)
            .unwrap()
            .base
            .position_words
            .unwrap()
    }

    /// One frame from `eye` looking along `basis`: the outcome, and the
    /// pixels' D6 quads and unsupported commands.
    fn draw(&mut self, eye: [u16; 3], basis: MenuBasis) -> (WorldDrawOutcome, [usize; 2]) {
        supply_native_camera(&mut self.world, eye, basis);
        let frame = crate::presentation::NativeFrame::original([1024, 768]);
        let resources = RenderResources::new(&self.resident);
        let startup = frontend_startup(&self.resident, frame).unwrap();
        let [width, height] = frame.size;
        let mut pixels = SoftwareFrame::new(width, height, [17, 23, 31, 255]);
        let mut scene = SoftwareScene::new(SoftwareSceneRequest {
            model_process: crate::model_process::ModelProcessOwners::supplied_scene_fixture(
                crate::model_scratch::ProcessModelScratch::isolated_unknown_fixture(),
                (startup.scene).environment,
            ),
            resources,
            tables: &self.tables,
            frame: &mut pixels,
            config: startup.scene,
        })
        .unwrap();
        scene.set_terrain(Some(self.world.terrain.clone()));
        let mut host = ResidentSceneHost {
            resources,
            backend: &mut scene,
        };
        let mut object_light_policy =
            FixtureObjectLightPolicy::new(false, self.world.terrain.sampling().spacing);
        let executable = FrontendExecutable::parse(self.assets.executable_bytes()).unwrap();
        let outcome = draw_world_frame(
            WorldDrawRequest {
                camera_clearance: None,
                camera_orbit: None,
                terrain_event_5483b0: 0,
                terrain_dust_enabled: false,
                map: None,
                pickup_text_data: None,
                weapon_tables: None,
                object_draw_process:
                    &mut crate::object_runtime::ObjectDrawProcessState::native_startup(executable)
                        .unwrap(),
                attract_demo: &false,
                world: &mut self.world,
                animation: &self.animation,
                particles: &mut crate::process_particles::ProcessParticleRuntime::default(),
                light_grid: &mut crate::world_lighting::WorldLightGrid::default(),
                object_light_policy: &mut object_light_policy,
                object_light_failure_policy:
                    crate::object_runtime::Flag0LightFailurePolicy::UnownedObjectLightCallbackApproximation,
                executable,
                camera: self
                    .camera_inputs
                    .inputs(&self.resident, self.animation.value()),
                furniture: self.furniture.inputs(),
                sound: None,
            },
            WorldFrameInputs {
                focal_src: startup.projection.focal,
                focal_kick: 1.0,
                scale_5c0: 0,
                special_view_active: false,
                surface: [width as i32, height as i32],
                z_buffering: true,
                dynamic_lighting: false,
                arena_bytes: world_arena_bytes(
                    [width as i32, height as i32],
                    startup.projection.focal,
                ),
                mirror_copy: crate::model_vertices::MirrorCopySource::Partner,
                hovercraft_fans: false,
                guided_mounts: false,
                camera_settings: crate::object_runtime::CameraSettings {
                    first_person: 0,
                    camera_style: 0,
                },
                settings_7c: 0,
                settings_70: 0,
                network_initials: [[0; 6]; crate::network::game::SLOTS],
                network_team_flag: 0,
                infrared: false,
                game: crate::presentation::GameView::Retail,
                traced_particles: false,
                gate_bend: false,
                pelagia_rework: false,
                game_far: None,
            },
            &mut host,
        )
        .unwrap();
        drop(host);
        let stats = [scene.pixels.stats.d6_quads, scene.pixels.stats.unsupported];
        drop(scene);
        (outcome, stats)
    }
}

/// Tabuchi's Force Field (world 9) seen from outside, on and off: the world
/// draw reaches its +2C without an omission either way, and on, its dome's
/// D6 quads reach the pixels.
#[test]
fn tabuchi_force_field_dome_reaches_the_pixels() {
    let mut field = FieldWorld::tabuchi();
    let [x, y, z] = field.centre();
    // 4000 short of its centre along Z, looking along +Z, above its top.
    let eye = [x, y.wrapping_add(900), z.wrapping_sub(4000)];
    let (on, on_pixels) = field.draw(eye, MenuBasis::INITIAL);
    field
        .world
        .arena
        .switch_force_field(field.field, false, 0)
        .unwrap();
    let (off, off_pixels) = field.draw(eye, MenuBasis::INITIAL);
    assert_eq!(on.skips.object_draw, off.skips.object_draw, "{on:?}");
    assert_eq!(on_pixels[1], 0, "{on_pixels:?}");
    assert!(
        on_pixels[0] > off_pixels[0],
        "on {on_pixels:?}, off {off_pixels:?}"
    );
}

/// The traced frame's dome (port option): the whole of Tabuchi's field in
/// the tracer's glows whichever way the eye looks. Facing it, every
/// segment is in the view's glows, and the quads the raster draws give no
/// mirrored discs; with its centre behind the eye (the field outside the
/// view, drawn for the tracer alone), every segment is in the glows outside
/// the view; switched off, none. The pixels are the raster's either way.
#[test]
fn the_tracer_takes_the_whole_dome_in_and_out_of_view() {
    let mut field = FieldWorld::tabuchi();
    let [x, y, z] = field.centre();
    let state = field.world.arena.force_field(field.field).unwrap();
    let radius = state.radius_154;
    let (segments, meridians) = crate::object_runtime::ForceFieldDome::rings(0);
    // Each segment a quad of two triangles.
    let whole = (2 * segments * meridians) as usize;
    // Facing it from 4000 short of its centre, as above, and from just
    // past its rim, looking on along +Z, away from it.
    let facing = [x, y.wrapping_add(900), z.wrapping_sub(4000)];
    let away = [x, y.wrapping_add(300), z.wrapping_add(radius as u16 + 300)];
    crate::software_scene::FEED_UNTRACED.set(true);
    let mut glows = Vec::new();
    let mut pixels = Vec::new();
    for on in [true, false] {
        field
            .world
            .arena
            .switch_force_field(field.field, on, 0)
            .unwrap();
        for eye in [facing, away] {
            let (_, drawn) = field.draw(eye, MenuBasis::INITIAL);
            glows.push(crate::software_scene::FEED_GLOWS.take());
            pixels.push(drawn[0]);
        }
    }
    crate::software_scene::FEED_UNTRACED.set(false);
    let [facing_on, away_on, facing_off, away_off] = [glows[0], glows[1], glows[2], glows[3]];
    // Most of the dome, at most all of it: a segment wholly past the far
    // distance lays nothing.
    let most = |count: usize| count > whole / 2 && count <= whole;
    assert!(most(facing_on[0] - facing_off[0]), "{glows:?}");
    assert_eq!(facing_on[1], facing_off[1], "{glows:?}");
    assert_eq!(
        facing_on[2], facing_off[2],
        "no discs of the dome: {glows:?}"
    );
    assert!(most(away_on[1] - away_off[1]), "{glows:?}");
    assert_eq!(away_on[0], away_off[0], "{glows:?}");
    assert!(pixels[0] > pixels[2], "{pixels:?}");
}

/// The barriers' beams' light (port option): Level 1's barrier (world 18)
/// gives the tracer one light a bolt, and both beams of each as shafts of
/// light for the water to mirror and show, whether it is in the view or
/// behind the eye.
#[test]
fn the_tracer_takes_a_barriers_light_in_and_out_of_view() {
    let mut barrier = FieldWorld::load(18, |arena, actor| arena.barrier_posts(actor).is_ok());
    let geometry = barrier.world.arena.barrier_geometry(barrier.field);
    let bolts = geometry.unwrap().bolts as usize;
    assert!(bolts > 1);
    let [x, y, z] = barrier.centre();
    crate::software_scene::FEED_UNTRACED.set(true);
    // Looking along +Z, the barrier 1500 ahead, then 1200 behind.
    let beams = [z.wrapping_sub(1500), z.wrapping_add(1200)].map(|z| {
        barrier.draw([x, y.wrapping_add(300), z], MenuBasis::INITIAL);
        let [.., lights, shafts] = crate::software_scene::FEED_GLOWS.take();
        [lights, shafts]
    });
    crate::software_scene::FEED_UNTRACED.set(false);
    assert_eq!(beams, [[bolts, 2 * bolts]; 2]);
}
