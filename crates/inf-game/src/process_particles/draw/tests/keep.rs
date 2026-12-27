//! The traced remaster's sphere (port option,
//! [`ParticleDrawRequest::keep_within`]).

use super::*;

/// Records what a draw hands the host.
struct Keeper<'r> {
    resource: RenderResource<'r>,
    packets: usize,
    lights: usize,
    sprites: Vec<[f32; 3]>,
}
impl ParticleDrawLighting for Keeper<'_> {
    type Error = &'static str;
    fn terrain_light(&mut self, _: TerrainLightRequest, _: [i32; 3]) -> Result<(), Self::Error> {
        self.lights += 1;
        Ok(())
    }
}
impl<'r> ParticleDrawHost<'r> for Keeper<'r> {
    fn sprite(&mut self, slot: i16) -> Result<Option<RenderResource<'r>>, Self::Error> {
        Ok(Some(RenderResource {
            request: RenderResourceRequest {
                kind: RenderResourceKind::Sprite,
                argument: i32::from(slot),
            },
            ..self.resource
        }))
    }
    fn material_sorting(&mut self) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn texture_sort_identity(
        &mut self,
        _: RenderResource<'r>,
    ) -> Result<TextureSortIdentity, Self::Error> {
        Ok(TextureSortIdentity::NativeEntryAddress(0x750000))
    }
    fn submit(&mut self, _: PrimitiveCommand<'r>) -> Result<(), Self::Error> {
        self.packets += 1;
        Ok(())
    }
    fn tracer_sprite(&mut self, sprite: TracerSprite<'r>) -> Result<(), Self::Error> {
        self.sprites.push(sprite.position);
        Ok(())
    }
}

/// A cannon spark (the central class over table `0053D2B0`) at `at`, active.
fn spark(pool: &mut ProcessParticleRuntime, at: [u16; 3]) -> ParticleId {
    let id = pool
        .allocate(ParticleAllocationRequest {
            payload_bytes: 0x34,
            last_reclaim_category: 1,
            network_active: false,
            phase: Some(4),
        })
        .unwrap();
    pool.construct(
        id,
        ParticleConstruction {
            category: 1,
            position: at.into(),
            velocity: Some([0; 3].into()),
            source_handle: 0,
            flags: 0,
        },
    )
    .unwrap();
    let record = pool.record_mut(id).unwrap();
    for (off, value) in [(0, 0x528914), (0x28, 0x53d2b0), (0x2c, 256), (0x30, 0)] {
        record.write_dword(off, value).unwrap();
    }
    let flags = record.read_word(0x12).unwrap();
    record.write_word(0x12, flags | 0x20).unwrap();
    record.write_word(0x24, 0).unwrap();
    id
}

/// From an eye at the origin looking along +Z: a spark 500 behind the eye,
/// one 3,000 behind it and one 500 ahead. Retail's draw marks the two
/// behind for deletion and draws the one ahead; inside the sphere the one
/// 500 behind lives on and gives the tracer its sprite, raised to stand on
/// its place as the quad does, and nothing for the screen; the one past the
/// sphere is marked as retail marks it.
#[test]
fn the_sphere_keeps_what_lies_behind_the_eye_for_the_tracer() {
    let (runtime, assets) = setup();
    let exe = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
    let resource = RenderResources::new(&runtime)
        .resolve(RenderResourceRequest {
            kind: RenderResourceKind::Sprite,
            argument: 1805,
        })
        .unwrap();
    let draw = |keep_within: Option<u32>| {
        let mut pool = ProcessParticleRuntime::default();
        let near = spark(&mut pool, [0, 0, (-500_i16) as u16]);
        let far = spark(&mut pool, [0, 0, (-3000_i16) as u16]);
        let ahead = spark(&mut pool, [0, 0, 500]);
        pool.transfer_pending();
        let mut host = Keeper {
            resource,
            packets: 0,
            lights: 0,
            sprites: Vec::new(),
        };
        let request = ParticleDrawRequest {
            bank: ParticleDrawBank::Active,
            context: ParticleDrawContext {
                position: [0; 3],
                basis: MenuBasis::INITIAL,
                view: SceneView {
                    eye: [0; 3],
                    basis: MenuBasis::INITIAL,
                },
                projection: ModelProjection {
                    focal: [512, 512],
                    viewport: [1024, 768],
                    center: [512, 384],
                    fade: [4000, 8000],
                },
                coordinate_shift: 0,
                fog_factor: 0,
                projection_dispatch: ModelDispatch::Far,
                far_color: 0,
            },
            terrain: None,
            keep_within,
            whole: false,
        };
        let report = pool.draw_particles(request, exe, &mut host);
        assert!(report.omissions.is_empty(), "{:?}", report.omissions.len());
        let marked = [near, far, ahead]
            .map(|id| pool.record(id).unwrap().read_word(0x12).unwrap() & 0x40 != 0);
        (marked, host)
    };
    let (retail, retail_host) = draw(None);
    assert_eq!(retail, [true, true, false]);
    assert!(retail_host.sprites.is_empty());
    let (kept, kept_host) = draw(Some(2048));
    assert_eq!(kept, [false, true, false]);
    assert_eq!(kept_host.packets, retail_host.packets, "the screen's quads");
    assert_eq!(kept_host.sprites.len(), 1);
    let [x, y, z] = kept_host.sprites[0];
    assert_eq!((x, z), (0.0, -500.0));
    assert!(y >= 0.0, "{y}");
    assert!(kept_host.lights >= retail_host.lights);
}

/// Port option, under Vulkan: a flame (table `0053D4E0`), which stands on its
/// place, shows until all of it has sunk past the view's lower edge, where
/// retail drops it half as far down; and its record is then as retail's draw
/// leaves it.
#[test]
fn a_standing_sprite_shows_until_its_top_has_left_the_view() {
    let (runtime, assets) = setup();
    let exe = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
    let resource = RenderResources::new(&runtime)
        .resolve(RenderResourceRequest {
            kind: RenderResourceKind::Sprite,
            argument: 1805,
        })
        .unwrap();
    // The record a flame `down` under the eye, 500 ahead, is left with, and
    // whether it drew.
    let draw = |down: i16, whole: bool| {
        let mut pool = ProcessParticleRuntime::default();
        let id = spark(&mut pool, [0, -down as u16, 500]);
        pool.record_mut(id)
            .unwrap()
            .write_dword(0x28, 0x53d4e0)
            .unwrap();
        pool.transfer_pending();
        let mut host = Keeper {
            resource,
            packets: 0,
            lights: 0,
            sprites: Vec::new(),
        };
        let request = ParticleDrawRequest {
            bank: ParticleDrawBank::Active,
            context: ParticleDrawContext {
                position: [0; 3],
                basis: MenuBasis::INITIAL,
                view: SceneView {
                    eye: [0; 3],
                    basis: MenuBasis::INITIAL,
                },
                projection: ModelProjection {
                    focal: [512, 512],
                    viewport: [1024, 768],
                    center: [512, 384],
                    fade: [4000, 8000],
                },
                coordinate_shift: 0,
                fog_factor: 0,
                projection_dispatch: ModelDispatch::Far,
                far_color: 0,
            },
            terrain: None,
            keep_within: None,
            whole,
        };
        let report = pool.draw_particles(request, exe, &mut host);
        assert!(report.omissions.is_empty(), "{:?}", report.omissions.len());
        let bytes: Vec<_> = (0..0x34)
            .map(|at| pool.record(id).unwrap().read_byte(at).ok())
            .collect();
        (bytes, host.packets > 0)
    };
    // The view's lower edge lies 375 down at that depth.
    let lowest = |whole| (375..750).rev().find(|&down| draw(down, whole).1).unwrap() - 375;
    let (retail, vulkan) = (lowest(false), lowest(true));
    assert!(
        retail > 5 && (vulkan - 2 * retail).abs() <= 3,
        "{retail} {vulkan}"
    );
    let between = 375 + (retail + vulkan) / 2;
    assert_eq!(draw(between, true).0, draw(between, false).0);
}

/// The traced remaster's pool grows to its cells under retail's: births
/// take retail's cells in retail's order first, then the new ones.
#[test]
fn the_grown_pool_takes_retails_cells_first() {
    let mut retail = ProcessParticleRuntime::default();
    let mut grown = ProcessParticleRuntime::default();
    grown.grow_to(crate::process_particles::TRACED_PARTICLE_POOL_SIZE);
    assert_eq!(
        grown.capacity(),
        crate::process_particles::TRACED_PARTICLE_POOL_SIZE
    );
    let birth = |pool: &mut ProcessParticleRuntime| {
        pool.allocate(ParticleAllocationRequest {
            payload_bytes: 0x34,
            last_reclaim_category: -1,
            network_active: false,
            phase: Some(4),
        })
        .unwrap()
    };
    for _ in 0..crate::process_particles::PARTICLE_POOL_SIZE {
        assert_eq!(birth(&mut retail), birth(&mut grown));
    }
    assert_eq!(birth(&mut retail), ParticleId::Scratch);
    let ParticleId::Pool(next) = birth(&mut grown) else {
        panic!("the grown pool's next cell");
    };
    assert!(usize::from(next) >= crate::process_particles::PARTICLE_POOL_SIZE);
}
