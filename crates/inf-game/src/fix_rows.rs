//! The Options rows for the port's fixes, shared by the desktop and Android
//! pre-game launchers: their labels, order and [`PortFixes`] conversion.

use crate::frontend_settings::PortFixes;

/// The Options' fix rows, in [`PortFixes`]' field order: the retail bug
/// fixes, then the Cheats and extras group's rows.
pub const FIX_LABELS: [&str; FIXES] = [
    "The ACAM keeps to the ground at high frame rates",
    "No black band crosses the ACAM's roof as the hovercraft morphs",
    "The hovercraft's rear fans are not drawn inside out (black)",
    "The world keeps its speed at high frame rates",
    "The database draws every entry's model",
    "Name entry and language animations keep their speed",
    "The guided missiles' launchers fold away between forms",
    "A finished campaign in the saves gives every game its bonus",
    "Scientists, alien ships and creatures move as at 30 fps",
    "A doomed planet's explosions keep their 30 fps rate",
    "Water splashes take at most 12 of the 24 sounds",
    "A rescue completes when its last scientist boards",
    "A factory's dock or a new world releases the pad's controls",
    "Long edges close to the camera do not wrap into stray streaks",
    "The laser mine's HUD icon shows its grey top, not a black patch",
    "The computer's Cheats Menu shows every cheat",
    "Pelagia: a scientist wakes the Command Centre's dead warpgate",
    "Pelagia rework: the lagoon, crystals, return gate and factories reshape world 1",
    "L cycles infrared and headlights",
    "Path tracing: particles behind the camera still light and reflect",
    "Vulkan: a warpgate opening, crossed or closing in view jolts the view",
];
/// The number of fix rows.
pub const FIXES: usize = 21;
/// The rows of the retail bug fixes' group; the rest are the Cheats and
/// extras group's.
pub const BUG_FIX_ROWS: usize = 15;
/// The Cheats and extras rows for Pelagia and its rework: the rework needs
/// the gate, so it goes dark and off while the gate is off.
pub const FIX_PROTOTYPE_WORLD: usize = 16;
pub const FIX_PELAGIA_REWORK: usize = 17;

/// The checkbox values for `fixes`, in [`FIX_LABELS`]' order.
pub fn fix_values(fixes: PortFixes) -> [bool; FIXES] {
    [
        fixes.vehicle_position_carry,
        fixes.vehicle_gun_mounts,
        fixes.hovercraft_fans,
        fixes.exact_world_ticks,
        fixes.database_models,
        fixes.exact_frontend_ticks,
        fixes.guided_mounts,
        fixes.completion_bonus,
        fixes.paced_actors,
        fixes.paced_doom,
        fixes.splash_voice_cap,
        fixes.mission_completion,
        fixes.factory_dock_releases_pad,
        fixes.edge_wide_spans,
        fixes.hud_laser_top,
        fixes.all_cheats,
        fixes.prototype_world,
        fixes.pelagia_rework,
        fixes.lamps_cycle,
        fixes.traced_particles,
        fixes.gate_bend,
    ]
}

/// The [`PortFixes`] for `values` in [`FIX_LABELS`]' order.
pub fn fixes_from(values: [bool; FIXES]) -> PortFixes {
    let [vehicle_position_carry, vehicle_gun_mounts, hovercraft_fans, exact_world_ticks, database_models, exact_frontend_ticks, guided_mounts, completion_bonus, paced_actors, paced_doom, splash_voice_cap, mission_completion, factory_dock_releases_pad, edge_wide_spans, hud_laser_top, all_cheats, prototype_world, pelagia_rework, lamps_cycle, traced_particles, gate_bend] =
        values;
    PortFixes {
        vehicle_position_carry,
        vehicle_gun_mounts,
        hovercraft_fans,
        exact_world_ticks,
        database_models,
        exact_frontend_ticks,
        guided_mounts,
        completion_bonus,
        paced_actors,
        paced_doom,
        splash_voice_cap,
        mission_completion,
        factory_dock_releases_pad,
        edge_wide_spans,
        hud_laser_top,
        all_cheats,
        prototype_world,
        pelagia_rework,
        lamps_cycle,
        traced_particles,
        gate_bend,
        ..PortFixes::default()
    }
}
