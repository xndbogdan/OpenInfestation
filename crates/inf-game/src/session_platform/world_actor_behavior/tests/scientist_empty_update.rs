//! The actual class guards select the native RET4 leaf. These supplied
//! callback/dispatcher fixtures do not claim a complete loaded actor+24.
use super::*;
use crate::object_runtime::{
    ActorExtension, DerivedActorClass, DerivedActorError, DerivedActorState,
    FamilyBehaviorDispatchRequest, FamilyBehaviorError, ScientistGrantContext,
};

fn construction<'a>(
    host: &'a WorldFamilyBehaviorHost<'_, '_>,
) -> DerivedActorConstructionRequest<'a> {
    DerivedActorConstructionRequest {
        actor: ActorConstructionRequest {
            constructor_null:
                crate::object_runtime::ActorConstructorNull::RegistrySnapshotApproximation,
            allocation_position: Some([1200, 200, 1400]),
            owner: 1,
            terrain: ActorTerrainInputs {
                terrain: None,
                coordinate_shift: 8,
                clock: 0,
                world_flags: None,
                sine_quarter: host.sine_quarter,
            },
        },
        world_mask_limits: [3, 3],
    }
}

fn scientist(arena: &mut ObjectArena, host: &WorldFamilyBehaviorHost<'_, '_>) -> ObjectId {
    let grants = inf_formats::parse_grant_table(host.executable).unwrap();
    let mut constructor_rng = 0x8765_4321;
    let mut request = construction(host);
    request.actor.allocation_position = None; //Explicit unknown XYZ fixture domain.
    arena
        .allocate_scientist_actor(
            request,
            &mut constructor_rng,
            ScientistGrantContext {
                table: &grants,
                first_player_grants: None,
            },
        )
        .unwrap()
}

fn process_snapshot(host: &WorldFamilyBehaviorHost<'_, '_>) -> String {
    format!(
        "{:?}",
        (
            &*host.factory_process,
            &*host.behavior_tables,
            &*host.tasks,
            &*host.particles,
            &*host.sounds,
            &*host.session,
            *host.process_rng,
        )
    )
}

fn supplied_derived(
    arena: &mut ObjectArena,
    actor: ObjectId,
    mutate: impl FnOnce(&mut DerivedActorState),
) {
    arena
        .with_supplied_family_dispatch_actor(actor, |state| {
            let ActorExtension::Derived(derived) = &mut state.extension else {
                panic!("derived")
            };
            mutate(derived);
        })
        .unwrap();
}

fn retained_current(arena: &mut ObjectArena, actor: ObjectId, index: i32, elapsed: Option<u32>) {
    //Explicit supplied scheduler state: signed C4>1 and native bit1 keep the
    //existing index. No score/periodic/duration phase is invented or retried.
    arena
        .with_supplied_family_dispatch_actor(actor, |actor| {
            actor.life_state = 3;
            let ActorExtension::Derived(derived) = &mut actor.extension else {
                panic!("derived")
            };
            let DerivedActorClass::AiUnit(state) = &mut derived.class else {
                panic!("family")
            };
            state.behavior_index = index;
            state.change_flags = 2;
            state.descriptor_words[0] = elapsed;
        })
        .unwrap();
}

#[test]
fn family_evade_alien_ship_production_entry_reaches_its_distinct_update() {
    with_host(|arena, host| {
        let actor = arena
            .allocate_alien_ship_actor(construction(host), &mut 7)
            .unwrap();
        let profile = FamilyBehaviorProfile::AlienShip;
        assert_eq!(profile.descriptor(3).unwrap().change_address, 0x0043_5150);
        let null = crate::object_runtime::ActorHandle::from_raw(0x7654_3210);
        host.factory_process.process_null_handle = Some(null);
        assert_ne!(arena.actor_handles().unwrap().null_handle(), null);
        //Nondefault fixture values make the class-specific suffix observable.
        let state = arena.alien_ship_actor_mut(actor).unwrap();
        state.word_230 = 17;
        state.word_234 = 23;
        let mut expected_rng = *host.process_rng;
        crate::name_entry::name_entry_rng_next(&mut expected_rng);
        FamilyBehaviorHost::change(host, arena, actor, profile, 3, true).unwrap();
        let current = arena.derived_actor(actor).unwrap().target.unwrap();
        assert_eq!(arena.native_target(current).unwrap().handle_04(), null);
        let state = arena.alien_ship_actor(actor).unwrap();
        assert_eq!((state.word_234, state.word_230), (500, 500));
        assert_eq!(*host.process_rng, expected_rng);
        supplied_derived(arena, actor, |state| state.target_status = None);
        retained_current(arena, actor, 3, Some(21));
        let random = crate::name_entry::name_entry_rng_next(&mut expected_rng);
        arena
            .dispatch_family_behavior(
                actor,
                FamilyBehaviorDispatchRequest {
                    microseconds: 7,
                    profile: Some(profile),
                    periodic_scan: true,
                },
                host,
            )
            .unwrap();
        assert_eq!(*host.process_rng, expected_rng);
        let family = arena.ai_unit_actor(actor).unwrap();
        assert_eq!(family.descriptor_words[0], Some(28));
        assert_eq!(
            family.descriptor_words[1],
            Some(2_000_000 + ((random & 0xffff) << 4))
        );
        assert_ne!(family.change_flags & 1, 0);
        assert_eq!(arena.derived_actor(actor).unwrap().target, Some(current));
        assert_eq!(arena.derived_actor(actor).unwrap().target_status, None);
    });
}

#[test]
fn family_evade_production_change_uses_live_null_and_continues_the_real_timed_update() {
    with_host(|arena, host| {
        let actor = constructor_actor(arena, host);
        let profile = FamilyBehaviorProfile::GroundUnit { mode: 1 };
        assert_eq!(profile.descriptor(3).unwrap().change_address, 0x0043_5150);
        let null = crate::object_runtime::ActorHandle::from_raw(0x7654_3210);
        host.factory_process.process_null_handle = Some(null);
        assert_ne!(arena.actor_handles().unwrap().null_handle(), null);
        let mut expected_rng = *host.process_rng;
        let change_random = crate::name_entry::name_entry_rng_next(&mut expected_rng);
        FamilyBehaviorHost::change(host, arena, actor, profile, 3, true).unwrap();
        assert_eq!(*host.process_rng, expected_rng);
        let current = arena.derived_actor(actor).unwrap().target.unwrap();
        let target = arena.native_target(current).unwrap();
        assert_eq!(target.handle_04(), null);
        assert_eq!(
            target.raw_focus_08_words(),
            arena.object(actor).unwrap().base.position_words
        );
        let family = arena.ai_unit_actor(actor).unwrap();
        assert_eq!(family.status, 0x0053_0d30);
        assert_eq!(family.descriptor_words[1], Some(0));
        assert_eq!(family.descriptor_words[2], Some(0));
        assert_eq!(
            family.descriptor_words[3],
            Some(2000 + ((change_random & 0xffff) >> 5))
        );
        assert_eq!(family.target_is_actor, 0);
        assert_eq!(family.words_204_208[1], Some(0));
        // The same native dispatcher now enters423BD0. Timer0 bypasses150;
        // no early movement-status writer or heap carry is supplied here.
        supplied_derived(arena, actor, |state| state.target_status = None);
        retained_current(arena, actor, 3, Some(21));
        let update_random = crate::name_entry::name_entry_rng_next(&mut expected_rng);
        arena
            .dispatch_family_behavior(
                actor,
                FamilyBehaviorDispatchRequest {
                    microseconds: 7,
                    profile: Some(profile),
                    periodic_scan: true,
                },
                host,
            )
            .unwrap();
        assert_eq!(*host.process_rng, expected_rng);
        let family = arena.ai_unit_actor(actor).unwrap();
        assert_eq!(family.descriptor_words[0], Some(28));
        assert_eq!(
            family.descriptor_words[1],
            Some(2_000_000 + ((update_random & 0xffff) << 4))
        );
        assert_ne!(family.change_flags & 1, 0);
        assert_eq!(arena.derived_actor(actor).unwrap().target_status, None);
        assert_eq!(arena.derived_actor(actor).unwrap().target, Some(current));
    });
}

#[test]
fn both_descriptor_tables_ret4_without_xyz_carries_or_process_reads() {
    with_host(|arena, host| {
        let actor = scientist(arena, host);
        host.factory_process.process_null_handle = None;
        for carry in [None, Some(0xa1b2_c3d4)] {
            //Explicit typed fixture value, never an allocation default.
            supplied_derived(arena, actor, |state| state.target_distance = carry);
            for behavior_present in [false, true] {
                //Both actual pointer tables share index2. Supplying the table
                //mode here does not fabricate a behavior+140 allocation.
                let profile = FamilyBehaviorProfile::Scientist { behavior_present };
                let descriptor = profile.descriptor(2).unwrap();
                assert_eq!(descriptor.object_address, 0x0054_ecc0);
                assert_eq!(descriptor.update_address, 0x0043_5170);
                for delta in [0, 125_000, u32::MAX] {
                    let before = format!("{arena:?}");
                    let process = process_snapshot(host);
                    FamilyBehaviorHost::update(host, arena, actor, profile, 2, delta).unwrap();
                    assert_eq!(format!("{arena:?}"), before);
                    assert_eq!(process_snapshot(host), process);
                    assert_eq!(arena.derived_actor(actor).unwrap().target_distance, carry);
                }
            }
        }
    });
}

#[test]
fn matching_descriptor_does_not_admit_wrong_class_or_invalid_index() {
    with_host(|arena, host| {
        let actor = constructor_actor(arena, host);
        let profile = FamilyBehaviorProfile::Scientist {
            behavior_present: false,
        };
        let before = format!("{arena:?}");
        let process = process_snapshot(host);
        let error = FamilyBehaviorHost::update(host, arena, actor, profile, 2, 7).unwrap_err();
        let WorldFamilyBehaviorError::Owner { phase, source } = error else {
            panic!("actual class custody must fail");
        };
        assert_eq!(phase, "actual Scientist+124 RET4 update");
        assert!(source.downcast_ref::<DerivedActorError>().is_some());
        assert!(matches!(
            FamilyBehaviorHost::update(host, arena, actor, profile, -1, 7),
            Err(WorldFamilyBehaviorError::DescriptorIndex { index: -1, .. })
        ));
        assert_eq!(format!("{arena:?}"), before);
        assert_eq!(process_snapshot(host), process);
    });
}

#[test]
fn common_parent10_36_and_alien_ship_wrappers_reach_their_distinct_timer_owners() {
    #[derive(Clone, Copy)]
    enum Class {
        Parent,
        Walker,
        TrackedTank,
        AlienShip,
    }
    with_host(|arena, host| {
        for class in [
            Class::Parent,
            Class::Walker,
            Class::TrackedTank,
            Class::AlienShip,
        ] {
            let mut constructor_rng = 0x8765_4321;
            let actor = match class {
                Class::Parent => {
                    arena.allocate_ground_unit_actor(construction(host), &mut constructor_rng)
                }
                Class::Walker => {
                    arena.allocate_walker_actor(construction(host), &mut constructor_rng)
                }
                Class::TrackedTank => {
                    arena.allocate_tracked_tank_actor(construction(host), &mut constructor_rng)
                }
                Class::AlienShip => {
                    arena.allocate_alien_ship_actor(construction(host), &mut constructor_rng)
                }
            }
            .unwrap();
            // Drop the extended +18C carry so each owner's first required
            // read identifies it.
            arena.forget_family_period_18c(actor).unwrap();
            let profile = if matches!(class, Class::AlienShip) {
                FamilyBehaviorProfile::AlienShip
            } else {
                FamilyBehaviorProfile::GroundUnit { mode: 1 }
            };
            assert_eq!(profile.descriptor(3).unwrap().update_address, 0x0043_5170);
            let before = format!("{arena:?}");
            let process = process_snapshot(host);
            let error =
                FamilyBehaviorHost::update(host, arena, actor, profile, 3, u32::MAX).unwrap_err();
            let WorldFamilyBehaviorError::Owner { phase, source } = error else {
                panic!("wrapper must reach its owned virtual");
            };
            if matches!(class, Class::AlienShip) {
                assert_eq!(phase, "Selector35 descriptor");
                assert!(
                    matches!(source.downcast_ref::<crate::object_runtime::AlienShipDescriptorError<WorldActorTerrainError>>(),
                    Some(crate::object_runtime::AlienShipDescriptorError::RequiredField {
                        actor: failed, offset: 0x18c, address: 0x0043_db9a,
                    }) if *failed == actor)
                );
            } else {
                assert_eq!(phase, "common timed descriptor update");
                assert!(
                    matches!(source.downcast_ref::<crate::object_runtime::FamilyTimedDescriptorError>(),
                    Some(crate::object_runtime::FamilyTimedDescriptorError::MissingField {
                        actor: failed, offset: 0x18c,
                    }) if *failed == actor)
                );
            }
            assert_eq!(format!("{arena:?}"), before);
            assert_eq!(process_snapshot(host), process);
        }
    });
}

#[test]
fn captured26c_change_then_retained_dispatch_only_adds_elapsed_after_ret4() {
    with_host(|arena, host| {
        let actor = scientist(arena, host);
        let profile = FamilyBehaviorProfile::Scientist {
            behavior_present: false,
        };
        assert_eq!(
            arena.scientist_actor(actor).unwrap().targets_26c_284[0],
            None
        );
        supplied_derived(arena, actor, |state| state.target_distance = None);
        FamilyBehaviorHost::change(host, arena, actor, profile, 2, true).unwrap();
        assert_eq!(arena.ai_unit_actor(actor).unwrap().status, 0x0053_a12c);
        assert_eq!(
            arena.ai_unit_actor(actor).unwrap().words_204_208[1],
            Some(256)
        );
        assert_eq!(arena.derived_actor(actor).unwrap().target, None);
        retained_current(arena, actor, 2, Some(u32::MAX - 2));
        let base = arena.object(actor).unwrap().base.clone();
        let mut expected = arena.derived_actor(actor).unwrap().clone();
        let DerivedActorClass::AiUnit(state) = &mut expected.class else {
            panic!("family")
        };
        state.change_flags = 0;
        state.descriptor_words[0] = Some(4);
        let process = process_snapshot(host);
        arena
            .dispatch_family_behavior(
                actor,
                FamilyBehaviorDispatchRequest {
                    microseconds: 7,
                    profile: Some(profile),
                    periodic_scan: true,
                },
                host,
            )
            .unwrap();
        assert_eq!(arena.derived_actor(actor).unwrap(), &expected);
        assert_eq!(arena.object(actor).unwrap().base, base);
        assert_eq!(process_snapshot(host), process);
        assert_eq!(arena.derived_actor(actor).unwrap().target_distance, None);
    });
}

#[test]
fn normal_ret4_does_not_supply_unknown_following_elapsed_word() {
    with_host(|arena, host| {
        let actor = scientist(arena, host);
        let profile = FamilyBehaviorProfile::Scientist {
            behavior_present: false,
        };
        retained_current(arena, actor, 2, None);
        supplied_derived(arena, actor, |state| state.target_distance = None);
        let mut expected = arena.derived_actor(actor).unwrap().clone();
        let DerivedActorClass::AiUnit(state) = &mut expected.class else {
            panic!("family")
        };
        state.change_flags = 0;
        let process = process_snapshot(host);
        assert!(matches!(
            arena.dispatch_family_behavior(actor, FamilyBehaviorDispatchRequest {
                microseconds: 7, profile: Some(profile), periodic_scan: true,
            }, host),
            Err(FamilyBehaviorError::Uninitialized { actor: failed, offset: 0x188 }) if failed == actor
        ));
        assert_eq!(arena.derived_actor(actor).unwrap(), &expected);
        assert_eq!(process_snapshot(host), process);
    });
}

#[test]
fn other_class_update_error_retains_prefix_and_blocks_elapsed_suffix() {
    with_host(|arena, host| {
        let actor = constructor_actor(arena, host);
        // Without the extended +18C carry the owned timer read fails first.
        arena.forget_family_period_18c(actor).unwrap();
        let profile = FamilyBehaviorProfile::GroundUnit { mode: 1 };
        retained_current(arena, actor, 3, Some(21));
        let mut expected = arena.derived_actor(actor).unwrap().clone();
        let DerivedActorClass::AiUnit(state) = &mut expected.class else {
            panic!("family")
        };
        state.change_flags = 0;
        let process = process_snapshot(host);
        let error = arena
            .dispatch_family_behavior(
                actor,
                FamilyBehaviorDispatchRequest {
                    microseconds: 7,
                    profile: Some(profile),
                    periodic_scan: true,
                },
                host,
            )
            .unwrap_err();
        let FamilyBehaviorError::Host {
            effect: "behavior update",
            error: WorldFamilyBehaviorError::Owner { phase, source },
        } = error
        else {
            panic!("owned timer read must fail before the elapsed suffix");
        };
        assert_eq!(phase, "common timed descriptor update");
        assert!(
            matches!(source.downcast_ref::<crate::object_runtime::FamilyTimedDescriptorError>(),
            Some(crate::object_runtime::FamilyTimedDescriptorError::MissingField {
                actor: failed, offset: 0x18c,
            }) if *failed == actor)
        );
        assert_eq!(arena.derived_actor(actor).unwrap(), &expected);
        assert_eq!(
            arena.ai_unit_actor(actor).unwrap().descriptor_words[0],
            Some(21)
        );
        assert_eq!(process_snapshot(host), process);
    });
}
