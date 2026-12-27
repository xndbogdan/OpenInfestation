//! The dome against `check_force_field_draw.py`'s receipts: the unchanged
//! 00477370 over supplied fields, ground and views.

use serde::Deserialize;

use super::*;
use crate::frontend_scene::SceneView;
use crate::menu::MenuBasis;
use crate::model_context::{ModelContext, ModelDispatch, ModelProjection};
use crate::model_primitives::TextureSortIdentity;
use crate::model_projection::ModelProjectionBackend;
use crate::model_vertices::{ModelVertexInput, ModelVertexProjection, ModelVertexProjector};
use crate::object_runtime::ribbon_sort_word;

#[derive(Deserialize)]
struct Receipt {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Terrain {
    base: i32,
    slope_x: i32,
    slope_z: i32,
}

#[derive(Deserialize)]
struct Globals {
    direction: [f32; 3],
    half: u32,
    full: u32,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    eye: [i32; 3],
    view_basis: [f32; 9],
    focal: [i32; 2],
    viewport: [i32; 2],
    center: [i32; 2],
    fog_factor: i32,
    fade: [i32; 2],
    coordinate_shift: u8,
    far_color: u32,
    sorting: bool,
    selector: u8,
    texture_flags: u16,
    light: [i32; 3],
    world_flags: u32,
    detail: u32,
    ambient: u32,
    clock: u32,
    position: [i32; 3],
    radius: u32,
    height: u32,
    on: bool,
    field_fade: i32,
    terrain: Terrain,
    water: Option<i32>,
    packets: Vec<Packet>,
    heights: Vec<[u16; 2]>,
    waters: Vec<[i32; 4]>,
    light_globals: Globals,
    sort_queries: usize,
}

#[derive(Deserialize)]
struct Packet {
    key: u32,
    callback: u32,
    texture_slot: i32,
    payload: String,
}

fn basis(values: [f32; 9]) -> MenuBasis {
    let mut result = MenuBasis::INITIAL;
    result.words[1..].copy_from_slice(&values.map(f32::to_bits));
    result
}

/// check_force_field_draw.py's distinct descriptor per sprite.
fn descriptor_address(slot: i32) -> u32 {
    match slot {
        FORCE_FIELD_DECAL_SPRITE => 0x0075_6000,
        FORCE_FIELD_BAND_SPRITE => 0x0075_7000,
        FORCE_FIELD_BOTTOM_SPRITE => 0x0075_8000,
        other => panic!("{other:X}"),
    }
}

/// ribbon_sort_word over the supplied descriptor's selector and flags.
fn sorted(case: &Case, depth: u32, slot: i32) -> u32 {
    if !case.sorting {
        return depth;
    }
    ribbon_sort_word::<std::convert::Infallible>(
        depth,
        case.selector,
        |_| Ok(case.texture_flags),
        || {
            Ok(TextureSortIdentity::NativeEntryAddress(descriptor_address(
                slot,
            )))
        },
    )
    .unwrap()
}

/// 00490030 over the case's ambient: + grey / 2 at 0055F268, + grey at
/// 0055F26C, each channel saturating, the fourth bytes unwritten (zero).
fn light_words(ambient: u32) -> (u32, u32) {
    let bytes = ambient.to_le_bytes();
    let sum = |shift: u8| {
        u32::from_le_bytes([
            bytes[0].saturating_add(FORCE_FIELD_LIGHT_GREY >> shift),
            bytes[1].saturating_add(FORCE_FIELD_LIGHT_GREY >> shift),
            bytes[2].saturating_add(FORCE_FIELD_LIGHT_GREY >> shift),
            0,
        ])
    };
    (sum(1), sum(0))
}

/// 00477370 against the unchanged executable: its light, and the dome's
/// every packet kind, sort key, sprite and payload byte, with the ground
/// samples in order, over front, faded, coarse and fine, cut by sloped
/// ground or water, inside, fogged, sorted and yawed fields, and one faded
/// far past its cap, whose pulse needs the exact magic division.
#[test]
fn force_field_draw_matches_native_dome_packets() {
    let receipt: Receipt = serde_json::from_str(include_str!(
        "../../../tests/fixtures/selector18_draw_native.json"
    ))
    .unwrap();
    let sine = crate::frontend_assets::FrontendAssets::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail"),
    )
    .unwrap()
    .sine_table()
    .values;
    let mut packets = 0;
    let mut past_the_eye = 0;
    for case in &receipt.cases {
        let [x, y, z] = case.light;
        assert_eq!(
            crate::terrain_runtime::normalize_terrain_light([x / 4, y, z / 4]),
            case.light_globals.direction,
            "{} light",
            case.name
        );
        let (half, full) = light_words(case.ambient);
        assert_eq!(
            (half, full),
            (case.light_globals.half, case.light_globals.full)
        );
        let position = case.position.map(|value| value as u16);
        let (segments, meridians) = ForceFieldDome::rings(case.detail);
        let dome = ForceFieldDome {
            position,
            radius: case.radius,
            height: case.height,
            fade: case.field_fade,
            segments,
            meridians,
            clock: case.clock,
            light: full,
        };
        let view = SceneView {
            eye: case.eye,
            basis: basis(case.view_basis),
        };
        // 0048FE60 receives the field's sign-extended WORDs.
        let mut projector = ModelProjectionBackend {
            transform: ModelContext::new(
                position.map(|value| i32::from(value as i16)),
                MenuBasis::INITIAL,
            )
            .publish(view, case.coordinate_shift),
            view,
            projection: ModelProjection {
                focal: case.focal,
                viewport: case.viewport,
                center: case.center,
                fade: case.fade,
            },
            dispatch: ModelDispatch::Far,
            coordinate_shift: case.coordinate_shift,
            fog_factor: case.fog_factor,
        };
        let mut draw = |vulkan: bool| {
            let mut heights = Vec::new();
            let mut waters = Vec::new();
            let mut quads = Vec::new();
            if !case.on {
                return (heights, waters, quads);
            }
            force_field_dome::<std::convert::Infallible>(
                &dome,
                &sine,
                |x, z| {
                    heights.push([x, z]);
                    let terrain = case.terrain.base
                        + ((i32::from(x as i16) * case.terrain.slope_x
                            + i32::from(z as i16) * case.terrain.slope_z)
                            >> 8);
                    let terrain = terrain as i16;
                    waters.push([
                        i32::from(x),
                        i32::from(z),
                        (case.world_flags & 0x40) as i32,
                        i32::from(terrain),
                    ]);
                    let water = case.water.map_or(terrain, |water| water as i16);
                    Ok(terrain.max(water))
                },
                |local| {
                    let mut output = ModelVertexProjection::default();
                    let depth = match projector.project(ModelVertexInput::Local(local), &mut output)
                    {
                        Ok(depth) => depth,
                        Err(error) => match error {},
                    };
                    Ok(DomePoint {
                        xy: output.read_u32(0).unwrap(),
                        depth,
                        clip: output.bytes[8].unwrap(),
                        fog: output.bytes[9],
                        view: vulkan
                            .then(|| {
                                let centre = case.position.map(f64::from);
                                projector.exact_view_point(ModelVertexInput::Local(local), centre)
                            })
                            .flatten(),
                    })
                },
                |quad| {
                    quads.push(quad);
                    Ok(())
                },
            )
            .unwrap();
            (heights, waters, quads)
        };
        let (heights, waters, quads) = draw(false);
        // Under Vulkan (port option): the same, and between them the quads
        // that pass the eye, which retail leaves out.
        let (_, _, mut vulkan) = draw(true);
        let all = vulkan.len();
        vulkan.retain(|quad| !quad.passes_eye());
        past_the_eye += all - vulkan.len();
        for corner in vulkan.iter_mut().flat_map(|quad| &mut quad.corners) {
            corner.view = None;
        }
        assert_eq!(vulkan, quads, "{} under Vulkan", case.name);
        assert_eq!(heights, case.heights, "{} heights", case.name);
        assert_eq!(waters, case.waters, "{} waters", case.name);
        assert_eq!(quads.len(), case.packets.len(), "{} packets", case.name);
        assert_eq!(quads.len(), case.sort_queries, "{} sort queries", case.name);
        for (index, (quad, native)) in quads.iter().zip(&case.packets).enumerate() {
            let label = format!("{} packet {index}", case.name);
            let command = quad.command(
                sorted(case, quad.depth, quad.sprite),
                None,
                full,
                case.far_color,
            );
            assert_eq!(
                command.callback.native_address(),
                native.callback,
                "{label}"
            );
            assert_eq!(command.depth, native.key, "{label} key");
            assert_eq!(quad.sprite, native.texture_slot, "{label} sprite");
            assert_eq!(command.payload_blocks, 4, "{label}");
            for offset in 0..64 {
                let text = &native.payload[offset * 2..offset * 2 + 2];
                if (0x24..0x28).contains(&offset) {
                    continue;
                }
                let expected = match (text, offset) {
                    ("??", _) => None,
                    // The draw never stores the colours' fourth bytes.
                    (_, 0x2f | 0x33 | 0x37) => {
                        assert_eq!(text, "a5", "{label} +{offset:02X}");
                        None
                    }
                    (text, _) => Some(u8::from_str_radix(text, 16).unwrap()),
                };
                assert_eq!(command.payload.byte(offset), expected, "{label} +{offset:02X}");
            }
            packets += 1;
        }
    }
    assert_eq!((receipt.cases.len(), packets), (18, 2702));
    assert!(past_the_eye > 0);
}

/// Port option, under Vulkan: a quad that passes the eye shows up to the near
/// clip. Of one with two corners 200 before the eye and two 200 behind it, what
/// its triangles lay lies no nearer than 64, and is that share of its sprite:
/// (200 - 64) / 400.
#[test]
fn a_quad_past_the_eye_shows_up_to_the_near_clip() {
    let projection = ModelProjection {
        focal: [512, 512],
        viewport: [1024, 768],
        center: [512, 384],
        fade: [4000, 8000],
    };
    let corner = |x: f64, depth: f64| {
        let (words, _) = placed([x, -50.0, depth], &projection, 0);
        DomePoint {
            xy: words[0],
            depth: depth as i32 as u32,
            clip: if depth < NEAREST { 0x40 } else { 0x12 },
            fog: (depth >= NEAREST).then_some(0),
            view: Some([x, -50.0, depth]),
        }
    };
    let corners = [
        corner(-100.0, 200.0),
        corner(-100.0, -200.0),
        corner(100.0, -200.0),
        corner(100.0, 200.0),
    ];
    let quad = DomeQuad {
        far: false,
        depth: 200,
        sprite: FORCE_FIELD_BAND_SPRITE,
        corners,
        colors: [[90; 3]; 4],
        fog: [0; 4],
    };
    assert!(quad.passes_eye());
    let mut share = 0.0;
    for command in quad.pieces(1, None, 0, &projection) {
        let word = |at: usize| {
            u32::from_le_bytes(std::array::from_fn(|byte| {
                command.payload.byte(at + byte).unwrap()
            }))
        };
        let [a, b, c] = [0, 1, 2].map(|index| {
            assert!(word(index * 8 + 4) >= 64);
            [0x2c, 0x30].map(|at| f64::from(word(at + index * 8)) / 65536.0)
        });
        assert!(command
            .exact_corners
            .iter()
            .all(|(_, exact)| exact[2] >= NEAREST));
        share += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0;
    }
    assert!((share - 0.34).abs() < 1e-4, "{share}");
}

/// The tracer's whole dome (port option) is retail's: over sloped ground,
/// coarse and fine, it samples the ground as 004777A0 does, point for
/// point, and with every quad admitted unfogged (a projection that numbers
/// each point it is given) its segments are 004777A0's quads in order,
/// corner for corner, in the same sprites.
#[test]
fn the_whole_dome_is_retails() {
    let sine = crate::frontend_assets::FrontendAssets::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail"),
    )
    .unwrap()
    .sine_table()
    .values;
    for detail in [0, 1] {
        let (segments, meridians) = ForceFieldDome::rings(detail);
        let dome = ForceFieldDome {
            position: [0x1234, 0xffc0, 0x8000],
            radius: 0x5dc,
            height: 0x2ee,
            fade: 400_000,
            segments,
            meridians,
            clock: 0x1357,
            light: 0x0040_6040,
        };
        let ground = |samples: &mut Vec<[u16; 2]>, x: u16, z: u16| {
            samples.push([x, z]);
            Ok::<i16, std::convert::Infallible>(
                -0x80 + ((i32::from(x as i16) - 0x1234 + i32::from(z as i16)) >> 3) as i16,
            )
        };
        let mut points = Vec::new();
        let mut quads = Vec::new();
        let mut retail_samples = Vec::new();
        force_field_dome(
            &dome,
            &sine,
            |x, z| ground(&mut retail_samples, x, z),
            |local| {
                points.push(local);
                Ok(DomePoint {
                    xy: (points.len() - 1) as u32,
                    depth: 1000,
                    clip: 0x12,
                    fog: Some(0),
                    view: None,
                })
            },
            |quad| {
                quads.push(quad);
                Ok(())
            },
        )
        .unwrap();
        let mut faces = Vec::new();
        let mut shell_samples = Vec::new();
        force_field_shell(
            &dome,
            &sine,
            |x, z| ground(&mut shell_samples, x, z),
            |face| {
                faces.push(face);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(shell_samples, retail_samples, "detail {detail}");
        assert_eq!(
            faces.len(),
            (segments * meridians) as usize,
            "detail {detail}"
        );
        assert_eq!(quads.len(), faces.len(), "detail {detail}");
        for (index, (quad, face)) in quads.iter().zip(&faces).enumerate() {
            let corners = quad.corners.map(|corner| points[corner.xy as usize]);
            assert_eq!(corners, face.corners, "detail {detail} quad {index}");
            assert_eq!(quad.sprite, face.sprite, "detail {detail} quad {index}");
        }
        assert_eq!(
            faces
                .iter()
                .filter(|face| face.sprite == FORCE_FIELD_DECAL_SPRITE)
                .count(),
            1
        );
    }
}
