//! The plain actors that only forward a list and run a shared timer.
//!
//! List forwarding (`00405140`) and the shared timer (`0047AD30`) for the plain
//! actor (class 6) and the world camera (class 16). Only actors whose final class
//! is proven are admitted, never one guessed from its shape.
use crate::object_runtime::{ActorExtension, ObjectArena, ObjectClass, ObjectError, ObjectId};

pub(crate) fn tick_simple_object_callback(
    arena: &mut ObjectArena,
    object: ObjectId,
    alternate_3c: bool,
    microseconds: u32,
) -> Result<bool, ObjectError> {
    let forwarding = match &arena.object(object)?.class {
        ObjectClass::Base
        | ObjectClass::FurnitureMarker(_)
        | ObjectClass::Visual(_)
        | ObjectClass::RotatingVisual(_)
        | ObjectClass::SpawnMarker(_)
        | ObjectClass::TerrainLight { .. }
        | ObjectClass::RotatingTerrainLight { .. }
        | ObjectClass::RouteNode { .. }
        | ObjectClass::MapAnnotation(_) => true,
        // Their +3C is still 00405140.
        ObjectClass::ParticleEmitter(_)
        | ObjectClass::TimedPickup(_)
        | ObjectClass::FadingVisual(_)
        | ObjectClass::WaterSplash(_)
        | ObjectClass::HintTrigger(_)
        | ObjectClass::AltitudeCeiling(_)
        | ObjectClass::TimedSpawner(_)
        | ObjectClass::SlowPlayerSpawner(_)
        | ObjectClass::BannerLauncher(_)
        | ObjectClass::WakeTrigger(_)
        | ObjectClass::CourseGate(_)
        | ObjectClass::SavePad(_)
        | ObjectClass::SinkingGround(_)
        | ObjectClass::EngineTrail(_) => alternate_3c,
        // 72's +24 and +3C are 00405140; 70's and 71's +3C.
        ObjectClass::Race(race) => {
            alternate_3c || matches!(race.part, crate::object_runtime::RacePart::Gate(_))
        }
        ObjectClass::Actor(_) | ObjectClass::Flamethrower(_) | ObjectClass::ArenaTerritory(_) => {
            false
        }
    };
    if forwarding {
        //405140 does not require the emitter/pickup's normal+24 policy.
        //479F20(false) owns dirty bits and reappend, even when already false.
        arena.set_flag1(object, false)?;
        return Ok(true);
    }
    // 004011F0, the selector-42 wake trigger's own +24.
    if !alternate_3c && arena.wake_trigger(object).is_ok() {
        arena.tick_wake_trigger(object)?;
        return Ok(true);
    }
    if !alternate_3c && arena.fading_visual(object).is_ok() {
        arena.tick_fading_visual(object, microseconds)?;
        return Ok(true);
    }
    // 0047AD30 is the +24 of the shared table 00527C00, which the plain actor's (class 6)
    // plain actors and the Remote Beamer's receiver (00526530) keep, and of
    // world_camera, which inherits it. After construction only class 6 (plain actor)
    // keeps the shared extension.
    let shared = arena.actor(object).is_ok_and(|actor| {
        matches!(
            actor.extension,
            ActorExtension::Shared | ActorExtension::Receiver
        )
    });
    if !alternate_3c && (shared || arena.world_camera_state(object).is_ok()) {
        arena.tick_actor_common_timer(object, microseconds)?;
        return Ok(true);
    }
    Ok(false)
}
