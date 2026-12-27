//! The view shown drawn apart from the game's draw, and the tracer's draws
//! outside its view: whatever they are, the game plays as one pass of
//! retail's view plays it.

use super::*;

/// A sound host that plays every one-shot it is asked for, and keeps them.
#[derive(Default)]
struct Audio {
    calls: Vec<String>,
}

impl crate::process_sound::ProcessSoundVoiceTeardown for Audio {
    fn delete_voice(
        &mut self,
        record: crate::process_sound::ProcessSoundRef,
        voice: crate::process_sound::ProcessSoundVoiceRef,
    ) -> Result<(), crate::process_sound::ProcessSoundRecordError> {
        crate::process_sound::ProcessSoundVoiceTeardown::delete_voice(
            &mut crate::process_sound::RequiredProcessSoundVoiceTeardown,
            record,
            voice,
        )
    }
}

impl crate::process_sound::ProcessSoundAudio for Audio {
    type Error = crate::platform_audio::PlatformAudioError;
    fn operation(
        &mut self,
        request: crate::process_sound::ProcessSoundVoiceRequest<'_>,
    ) -> Result<
        crate::process_sound::ProcessSoundVoiceReply,
        crate::process_sound::ProcessSoundVoiceServiceFault<Self::Error>,
    > {
        use crate::process_sound::{
            ProcessSoundVoiceOperation as Operation, ProcessSoundVoiceReply as Reply,
            ProcessSoundVoiceRequest as Request, ProcessSoundVoiceServiceFault as Fault,
        };
        let Request::OneShot {
            resource,
            parameters,
            effects_volume,
            rng,
        } = request
        else {
            return Err(Fault::Required(match request {
                Request::Create { .. } => Operation::Create,
                Request::Start { .. } => Operation::Start,
                Request::Update { .. } => Operation::Update,
                Request::OneShot { .. } => unreachable!(),
            }));
        };
        self.calls.push(format!(
            "{} {parameters:?} {effects_volume} {rng:?}",
            resource.requested_slot()
        ));
        Ok(Reply::OneShot(true))
    }
}

/// The owners one world's frames lend the world draw.
struct Owners {
    process: crate::object_runtime::ObjectDrawProcessState,
    particles: crate::process_particles::ProcessParticleRuntime,
    light_grid: crate::world_lighting::WorldLightGrid,
    furniture: WorldFurnitureFixture,
    camera: WorldCameraFixture,
    sounds: crate::process_sound::ProcessSoundRuntime,
    tables: crate::object_runtime::ProcessActorBehaviorTables,
    map: crate::world_map::WorldMapState,
    policy: FixtureObjectLightPolicy,
    audio: Audio,
}

impl Owners {
    fn new(assets: &FrontendAssets, world: &WorldSession) -> Self {
        let executable = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
        Self {
            process: crate::object_runtime::ObjectDrawProcessState::native_startup(executable)
                .unwrap(),
            particles: Default::default(),
            light_grid: Default::default(),
            furniture: WorldFurnitureFixture::new(assets, world),
            camera: WorldCameraFixture::new(assets),
            sounds: crate::process_sound::ProcessSoundRuntime::new(executable).unwrap(),
            tables: crate::object_runtime::ProcessActorBehaviorTables::from_executable(executable)
                .unwrap(),
            map: crate::world_map::WorldMapState::new(),
            policy: FixtureObjectLightPolicy::new(true, world.terrain.sampling().spacing),
            audio: Audio::default(),
        }
    }

    /// These and `world` as a draw set apart from the game takes them.
    fn game<'a>(&'a mut self, world: &'a mut WorldSession) -> GameOwners<'a> {
        GameOwners {
            world,
            process: &mut self.process,
            particles: &mut self.particles,
            light_grid: &mut self.light_grid,
            furniture: &mut self.furniture.state,
            sounds: Some(&mut self.sounds),
            tables: Some(&mut self.tables),
            map: Some(&mut self.map),
        }
    }

    /// One world frame from the view `frame` makes.
    fn draw<'r>(
        &mut self,
        world: &mut WorldSession,
        resident: &ResidentRuntime,
        executable: FrontendExecutable<'_>,
        animation: &AnimationClock,
        frame: WorldFrameInputs,
        host: &mut ResidentSceneHost<'r, '_, SoftwareScene<'_, 'r>>,
    ) -> Result<WorldDrawOutcome, WorldDrawError> {
        let request = WorldDrawRequest {
            camera_clearance: None,
            camera_orbit: None,
            terrain_event_5483b0: 0,
            terrain_dust_enabled: false,
            map: Some(&mut self.map),
            pickup_text_data: None,
            weapon_tables: Some(&mut self.tables),
            world,
            animation,
            object_draw_process: &mut self.process,
            attract_demo: &false,
            particles: &mut self.particles,
            light_grid: &mut self.light_grid,
            executable,
            object_light_policy: &mut self.policy,
            object_light_failure_policy:
                crate::object_runtime::Flag0LightFailurePolicy::UnownedObjectLightCallbackApproximation,
            camera: self.camera.inputs(resident, animation.value()),
            furniture: self.furniture.inputs(),
            sound: Some(WorldDrawSound {
                queue: &mut self.sounds,
                sink: Some(&mut self.audio),
                effects_volume: 15,
                phase: 4,
            }),
        };
        draw_world_frame(request, frame, host)
    }

    /// What the view shown's draw may not change, as text: the world's RNG,
    /// arena, tint, mission save and statistics, world start, listeners,
    /// flash, light delta, the ground's furniture and plane, the game's
    /// focal and fade slews, the particles, light grid, furniture bases,
    /// sounds, weapon tables, map and object process state, the one-shots
    /// played, and the scene's process globals (RNG, environment, primitive
    /// state, furniture registers, tint, published graphics, the textures'
    /// sort ordinals) and model scratch, its bytes and all. The two worlds'
    /// loads number their arenas and allocations apart, so those numbers
    /// are left out; the long ones are kept as their digests.
    fn game_state(&self, world: &WorldSession, scene: &SoftwareScene<'_, '_>) -> Vec<String> {
        let scratch: Vec<Option<u8>> = (0..crate::model_scratch::MODEL_SCRATCH_BYTES)
            .step_by(4096)
            .flat_map(|at| scene.scratch.read_pool::<4096>(at).unwrap())
            .collect();
        let mut parts = vec![
            format!("{:08x}", world.rng),
            format!("{:?}", world.arena),
            format!("{:08x}", world.presentation.tint_word),
            format!("{:?}", world.mission.save),
            format!("{:?}", world.mission.record_0c),
            format!("{:?}", world.world_start),
            format!("{:?}", world.listeners),
            format!("{:?}", world.flash),
            format!("{}", world.light_delta),
            format!(
                "{:?} {}",
                world.terrain.buckets(),
                world.terrain.plane_base()
            ),
            format!(
                "{:?} {:?}",
                world.view_focals,
                world.fade.retained_predraw_words()
            ),
            format!("{:?}", self.particles),
            format!(
                "{:?} {:?}",
                self.light_grid.anchors(),
                self.light_grid.cells()
            ),
            format!("{:?}", self.furniture.state),
            format!("{:?}", self.sounds),
            format!("{:?}", self.tables),
            format!("{:?}", self.map),
            // Its profiling's slots time the draw by the wall clock.
            format!(
                "{} {:?} {:?}",
                self.process.completion_53b890,
                self.process.shared_basis,
                self.process.pickup_basis
            ),
            format!("{:?}", self.audio.calls),
            format!("{:?}", scene.scratch),
            format!("{scratch:?}"),
        ];
        parts.extend(scene.globals_text());
        parts
            .into_iter()
            .map(|part| {
                let numbered = [
                    "identity: ",
                    "serial: ",
                    "arena: ",
                    "CreationListenerId { list: ",
                    "sound_process: ",
                ];
                let mut numbers: Vec<usize> = numbered
                    .iter()
                    .flat_map(|name| part.match_indices(name).map(|(at, _)| at + name.len()))
                    .collect();
                numbers.sort_unstable();
                let mut kept = String::with_capacity(part.len());
                let mut from = 0;
                for at in numbers {
                    kept.push_str(&part[from..at]);
                    from = at + part[at..].bytes().take_while(u8::is_ascii_digit).count();
                }
                kept.push_str(&part[from..]);
                if kept.len() <= 300 {
                    return kept;
                }
                use sha2::Digest;
                format!("{:x}", sha2::Sha256::digest(kept.as_bytes()))
            })
            .collect()
    }
}

/// The tracer's models outside its view and the craft round a first-person
/// eye, drawn for its feed alone on copies of the game, leave the game and
/// the picture as they were. Tabuchi twice, both collecting their feed as a
/// traced frame does ([`crate::software_scene::FEED_UNTRACED`]), one taking
/// nothing its view's draws left out, both from an eye just past the reach of
/// the first object and looking away from it, so it lies behind the eye and
/// near; on the third frame from 600 ahead of it, where it reaches into the
/// view, and the second game draws it there; on the fourth from 500 behind the
/// first player's craft, the buggy, and from the fifth with the craft in first
/// person, the eye in it. After every frame both games are the same, and both
/// pictures but the third's, though the second drew outside its view (the
/// craft too in first person): its feed holds their faces (the object's, then
/// the craft's, more of them than from behind), and none of their wheels or
/// exhausts. Between the frames the first alone draws two of the director's
/// frozen ones ([`crate::director`]), what lies outside the view too: one
/// picture, and the next frame, the same in both games, finds nothing left of
/// them. In the last two frames the first game draws as retail does, with no
/// feed, the object 600 ahead of the eye and in part past the view's edges,
/// where Vulkan draws its dropped parts too: the games stay the same.
#[test]
fn the_tracer_draws_outside_the_view_and_leaves_the_game_as_it_found_it() {
    let load = || {
        load_campaign_world(
            4,
            9,
            crate::terrain_runtime::TerrainSpacing::Units256,
            crate::world_backend::OfflineWorldLoadPolicy::RetainedManager { text_data: None },
        )
    };
    let (assets, resident_a, mut world_a, _maps_a) = load();
    let (_, resident_b, mut world_b, _maps_b) = load();
    let executable = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
    let tables = PrimitiveTables::from_executable(executable).unwrap();
    let basis = MenuBasis {
        words: [
            0, 3192831838, 0, 1065007702, 3198811349, 1064359848, 3180080004, 3211518361,
            3199045599, 3192031099,
        ],
    };
    let forward = [0, 1, 2].map(|axis| f32::from_bits(basis.words[7 + axis]));
    let first = world_a
        .arena
        .list(crate::object_runtime::ObjectList::Flag0Primary)[0]
        .object;
    let behind = world_a
        .arena
        .object(first)
        .unwrap()
        .base
        .position_words
        .unwrap();
    let ahead = |by: f32| {
        [0, 1, 2]
            .map(|axis| (f32::from(behind[axis] as i16) + by * forward[axis]).round() as i32 as u16)
    };
    let frame = crate::presentation::NativeFrame::original([1024, 768]);
    let resources_a = RenderResources::new(&resident_a);
    let resources_b = RenderResources::new(&resident_b);
    let slot = world_a.arena.model_slot_of(first).unwrap();
    let reach = world_a.model_reaches.of(resources_a, slot).farthest;
    assert!(reach > 600.0, "{reach}");
    let startup_a = frontend_startup(&resident_a, frame).unwrap();
    let startup_b = frontend_startup(&resident_b, frame).unwrap();
    let mut pixels_a = SoftwareFrame::new(1024, 768, [17, 23, 31, 255]);
    let mut pixels_b = SoftwareFrame::new(1024, 768, [17, 23, 31, 255]);
    let mut scene_a = SoftwareScene::new(SoftwareSceneRequest {
        model_process: crate::model_process::ModelProcessOwners::supplied_scene_fixture(
            crate::model_scratch::ProcessModelScratch::isolated_unknown_fixture(),
            startup_a.scene.environment,
        ),
        resources: resources_a,
        tables: &tables,
        frame: &mut pixels_a,
        config: startup_a.scene,
    })
    .unwrap();
    let mut scene_b = SoftwareScene::new(SoftwareSceneRequest {
        model_process: crate::model_process::ModelProcessOwners::supplied_scene_fixture(
            crate::model_scratch::ProcessModelScratch::isolated_unknown_fixture(),
            startup_b.scene.environment,
        ),
        resources: resources_b,
        tables: &tables,
        frame: &mut pixels_b,
        config: startup_b.scene,
    })
    .unwrap();
    scene_a.set_terrain(Some(world_a.terrain.clone()));
    scene_b.set_terrain(Some(world_b.terrain.clone()));
    let mut owners_a = Owners::new(&assets, &world_a);
    let mut owners_b = Owners::new(&assets, &world_b);
    let template = startup_a.projection.focal;
    let inputs = WorldFrameInputs {
        focal_src: template,
        focal_kick: 1.0,
        scale_5c0: 0,
        special_view_active: false,
        surface: [1024, 768],
        z_buffering: true,
        dynamic_lighting: false,
        arena_bytes: RETAIL_ARENA_BYTES,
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
    };
    let mut animation = AnimationClock::default();
    animation.advance(256 * 20_000);
    let mut drawn = Vec::new();
    let mut faces = Vec::new();
    let mut eye = ahead(reach + 100.0);
    for frame in 0..8 {
        let craft_at = |world: &WorldSession| {
            let craft = world.arena.first_player_drive().unwrap().0;
            let at = world
                .arena
                .object(craft)
                .unwrap()
                .base
                .position_words
                .unwrap();
            at.map(|word| f32::from(word as i16))
        };
        if frame == 2 {
            eye = ahead(600.0);
        }
        if frame == 3 {
            // The craft as the buggy (a loaded world's craft has no form
            // yet, and draws nothing), the eye 500 behind it.
            for world in [&mut world_a, &mut world_b] {
                let craft = world.arena.first_player_drive().unwrap().0;
                let state = world.arena.acam_vehicle_actor_mut_for_tests(craft).unwrap();
                state.mode_words[0] = 1;
            }
            let at = craft_at(&world_a);
            eye = [0, 1, 2].map(|axis| (at[axis] - 500.0 * forward[axis]).round() as i32 as u16);
        }
        if frame == 4 {
            for world in [&mut world_a, &mut world_b] {
                let craft = world.arena.first_player_drive().unwrap().0;
                assert!(world.arena.apply_actor_view_mode(craft, 1).unwrap());
                assert_eq!(world.arena.first_person_craft(), Some(craft));
            }
            // The eye in the craft, as a first-person eye is.
            eye = craft_at(&world_a).map(|v| v as i32 as u16);
        }
        let retail = frame >= 6;
        if retail {
            eye = ahead(-600.0);
        }
        supply_native_camera(&mut world_a, eye, basis);
        supply_native_camera(&mut world_b, eye, basis);
        crate::software_scene::FEED_UNTRACED.set(!retail);
        NOTHING_OUTSIDE.set(true);
        let inside = owners_a.draw(
            &mut world_a,
            &resident_a,
            executable,
            &animation,
            inputs,
            &mut ResidentSceneHost {
                resources: resources_a,
                backend: &mut scene_a,
            },
        );
        NOTHING_OUTSIDE.set(false);
        crate::software_scene::FEED_UNTRACED.set(true);
        let (_, [none, wheels, exhausts]) = crate::software_scene::FEED_ENDED.take();
        assert_eq!(none, 0, "frame {frame}: nothing outside the view");
        let outside = owners_b
            .draw(
                &mut world_b,
                &resident_b,
                executable,
                &animation,
                inputs,
                &mut ResidentSceneHost {
                    resources: resources_b,
                    backend: &mut scene_b,
                },
            )
            .unwrap();
        let inside = inside.unwrap();
        assert_eq!(inside.outside, 0);
        assert_eq!(outside.submitted_models, inside.submitted_models);
        drawn.push(outside.outside);
        let (objects, [culled, wheels_b, exhausts_b]) = crate::software_scene::FEED_ENDED.take();
        faces.push(culled);
        // World b's own ids, its arena numbered apart from world a's: the
        // object behind the eye, then the craft, in view from behind, and
        // round the eye in first person.
        let object = world_b
            .arena
            .list(crate::object_runtime::ObjectList::Flag0Primary)[0]
            .object;
        let craft = world_b.arena.first_player_drive().unwrap().0;
        assert!(frame != 2 || outside.late > 0, "{outside:?}");
        // Under the view's fade, not the one the terrain left.
        let view = world_b.last_draw.unwrap().projection.fade;
        assert_ne!(view, scene_b.environment.projection.fade, "frame {frame}");
        assert_eq!(
            crate::software_scene::LATE_FADE.get(),
            view,
            "frame {frame}"
        );
        match frame {
            0..2 => assert!(objects.contains(&object), "frame {frame}: {objects:?}"),
            2 => assert!(!objects.contains(&object), "frame {frame}: {objects:?}"),
            3 => assert!(!objects.contains(&craft), "frame {frame}: {objects:?}"),
            4..6 => assert!(objects.contains(&craft), "frame {frame}: {objects:?}"),
            _ => {}
        }
        // The wheels and exhausts the view laid alone (the craft's wakes and
        // trails as retail's draw leaves them, none of the hull's).
        if !retail {
            assert_eq!(
                [wheels_b, exhausts_b],
                [wheels, exhausts],
                "frame {frame}: the wheels and exhausts"
            );
        }
        let [a, b] = [
            owners_a.game_state(&world_a, &scene_a),
            owners_b.game_state(&world_b, &scene_b),
        ];
        let changed: Vec<_> = a
            .iter()
            .zip(&b)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(item, (_, b))| (item, &b[..b.len().min(300)]))
            .collect();
        assert!(changed.is_empty(), "frame {frame} changed: {changed:?}");
        assert!(
            retail || frame == 2 || scene_a.pixels.frame.rgba() == scene_b.pixels.frame.rgba(),
            "frame {frame}'s picture"
        );
        let played = owners_a.audio.calls.len();
        let frozen = [(); 2].map(|()| {
            let globals = scene_a.save_globals().unwrap();
            let kept = GameAsDrawn::set_aside(&mut owners_a.game(&mut world_a));
            owners_a
                .draw(
                    &mut world_a,
                    &resident_a,
                    executable,
                    &animation,
                    inputs,
                    &mut ResidentSceneHost {
                        resources: resources_a,
                        backend: &mut scene_a,
                    },
                )
                .unwrap();
            kept.put_back(&mut owners_a.game(&mut world_a));
            scene_a.restore_globals(globals).unwrap();
            scene_a.pixels.frame.rgba().to_vec()
        });
        assert!(frozen[0] == frozen[1], "frame {frame}'s frozen pictures");
        owners_a.audio.calls.truncate(played);
        crate::software_scene::FEED_ENDED.take();
        animation.advance(33_000);
    }
    crate::software_scene::FEED_UNTRACED.set(false);
    // The object behind the eye, and in first person the craft too, drawn
    // and their faces in the feed (a stalled draw lays none): more of them
    // in first person than from behind the craft.
    assert!(drawn[..2].iter().all(|&count| count > 0), "{drawn:?}");
    assert!(
        drawn[4..6].iter().all(|&count| count > drawn[3]),
        "{drawn:?}"
    );
    assert!(faces[..2].iter().all(|&count| count > 0), "{faces:?}");
    assert!(
        faces[4..6].iter().all(|&count| count > faces[3]),
        "{faces:?}"
    );
}

/// What outside the view the tracer keeps ([`ViewReach`]), the ground 200
/// under the eye: what is near the eye whatever the sun; behind it beyond
/// that, only where a low sun behind the eye throws its shadow ahead into
/// the view; beside the view, only where a low sun beyond it throws its
/// shadow in, or where its light reaches in; above the view, only where the
/// water's mirror shows it.
#[test]
fn the_tracer_keeps_the_models_outside_the_view_that_reach_it() {
    let camera = crate::scene_feed::SceneCamera {
        eye: [0.0; 3],
        basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        focal: [512.0, 512.0],
        // A view looking down: most of the frame below the horizon.
        centre: [512.0, 100.0],
        native: [1024, 768],
        near: 64.0,
        far: 8000.0,
        cut: false,
    };
    let frustum = ViewFrustum::of(&camera);
    let lit = |at: [f32; 3], sun: [f32; 3], water: Option<f32>, light: f32| {
        let length = sun.iter().map(|axis| axis * axis).sum::<f32>().sqrt();
        ViewReach {
            frustum: &frustum,
            far: camera.far,
            sun: sun.map(|axis| axis / length),
            water,
            ground: |_: [f32; 3]| -200.0,
        }
        .admits(at, 100.0, light)
    };
    let kept = |at, sun, water| lit(at, sun, water, 0.0);
    let night = [0.0, -1.0, 0.0];
    assert!(kept([0.0, 0.0, -500.0], night, None));
    let behind = [0.0, -150.0, -1300.0];
    assert!(kept(behind, [0.0, 0.1, -1.0], None));
    assert!(!kept(behind, [0.0, 1.0, 1.0], None));
    let beside = [2500.0, -150.0, 1500.0];
    assert!(kept(beside, [1.0, 0.1, 0.0], None));
    assert!(!kept(beside, [-1.0, 0.1, 0.0], None));
    assert!(lit(beside, night, None, 700.0));
    assert!(!lit(beside, night, None, 400.0));
    let above = [0.0, 1000.0, 3000.0];
    assert!(kept(above, night, Some(-200.0)));
    assert!(!kept(above, night, None));
}
