//! Unit tests for the `motion` module.

use super::*;
use crate::object_runtime::{
    ActorConstructionRequest, ActorConstructorNull, ActorHandle, ActorRegistryConfig,
    ActorTerrainInputs, DerivedActorConstructionRequest,
};
use inf_formats::native_basis::NativeBasis;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
const SINE: [u16; 4096] = [0; 4096];
fn u(v: &Value) -> u32 {
    v.as_u64().unwrap() as u32
}
fn i(v: &Value) -> i32 {
    v.as_i64().unwrap() as i32
}
fn fixture() -> (ObjectArena, ObjectId) {
    let mut arena = ObjectArena::with_actor_registry(ActorRegistryConfig {
        owner_count: 2,
        initial_capacity: 8,
        null_handle: ActorHandle::from_raw(0),
    })
    .unwrap();
    let actor = arena
        .allocate_alien_ship_actor(
            DerivedActorConstructionRequest {
                actor: ActorConstructionRequest {
                    constructor_null: ActorConstructorNull::RegistrySnapshotApproximation,
                    allocation_position: Some([0; 3]),
                    owner: 1,
                    terrain: ActorTerrainInputs {
                        terrain: None,
                        coordinate_shift: 8,
                        clock: 0,
                        world_flags: None,
                        sine_quarter: &SINE,
                    },
                },
                world_mask_limits: [3; 2],
            },
            &mut 0,
        )
        .unwrap();
    (arena, actor)
}
#[test]
fn alien_ship_motion_forces_match_original_body_and_shared_owners() {
    let fixtures: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/selector35_motion_native.json"
    )))
    .unwrap();
    let assets = crate::frontend_assets::FrontendAssets::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail"),
    )
    .unwrap();
    let bytes = assets.executable_bytes();
    let exe = FrontendExecutable::parse(bytes).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(bytes)),
        fixtures["provenance"]["exe_sha256"].as_str().unwrap()
    );
    let guard = &fixtures["guard"];
    let at = (u(&guard["address"]) - 0x400000) as usize;
    assert_eq!(
        format!(
            "{:x}",
            Sha256::digest(&bytes[at..at + u(&guard["size"]) as usize])
        ),
        guard["sha256"].as_str().unwrap()
    );
    for (index, case) in fixtures["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let (mut arena, actor) = fixture();
        arena.owned_mut(actor).unwrap().state.base.flags = u(&input["flags"]);
        let state = arena.actor_mut(actor).unwrap();
        state.life_state = u(&input["state"]);
        state.velocity = std::array::from_fn(|a| u(&input["velocity"][a]) as u16);
        state.spin = std::array::from_fn(|a| u(&input["angular"][a]));
        state.rotating.basis = NativeBasis {
            words: std::array::from_fn(|a| u(&input["basis"][a])),
        };
        let class = arena.alien_ship_actor_mut(actor).unwrap();
        class.word_258 = Some(u(&input["limit"]));
        class.word_25c = Some(u(&input["budget"]));
        class.word_264 = u(&input["drift"]);
        class.byte_251 = Some(u(&input["alternate"]) as u8);
        class.table_270 = Some(if u(&input["alternate"]) == 0 {
            0x533d68
        } else {
            0x533d70
        });
        let controls = &input["controls"];
        let mut controls = AlienShipMotionControls {
            yaw: i(&controls[0]),
            vertical: i(&controls[1]),
            horizontal: i(&controls[2]),
            direction_x: i(&controls[3]),
            direction_z: i(&controls[4]),
        };
        arena
            .alien_ship_motion_forces(actor, u(&input["delta"]), &mut controls, exe)
            .unwrap_or_else(|e| panic!("case{index}: {e:?}"));
        let state = arena.actor(actor).unwrap();
        assert_eq!(
            json!({"velocity":state.velocity,"angular":state.spin,"basis":state.rotating.basis.words,"controls":[controls.yaw as u32,controls.vertical as u32,controls.horizontal as u32,controls.direction_x as u32,controls.direction_z as u32],"physics_args":[u(&input["delta"]),31]}),
            case["output"],
            "case{index}"
        );
    }
}
#[test]
fn alien_ship_motion_runs_real_physics_before_clearing_override_byte() {
    let (mut arena, actor) = fixture();
    arena.actor_mut(actor).unwrap().life_state = 2;
    arena.alien_ship_actor_mut(actor).unwrap().byte_251 = Some(0);
    arena.alien_ship_actor_mut(actor).unwrap().byte_250 = 1;
    let assets = crate::frontend_assets::FrontendAssets::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail"),
    )
    .unwrap();
    arena
        .tick_alien_ship_motion(
            actor,
            AlienShipMotionRequest {
                microseconds: 1024,
                controls: &mut AlienShipMotionControls::default(),
                executable: FrontendExecutable::parse(assets.executable_bytes()).unwrap(),
                sine_quarter: &SINE,
            },
        )
        .unwrap();
    //47B1E0 applies gravity first, then real linear drag clears the unit
    //velocity. The test must observe the complete physics phase, not gravity.
    assert_eq!(arena.actor(actor).unwrap().velocity[1], 0);
    assert_eq!(arena.alien_ship_actor(actor).unwrap().byte_250, 0);
}
