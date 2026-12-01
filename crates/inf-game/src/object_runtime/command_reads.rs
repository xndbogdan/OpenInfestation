//! Validate scalar reads against the mutable allocation's typed pointer slots.
//! The decoder sees the byte projection; a native heap pointer must never be
//! mistaken for the zero bytes used to represent its separate host identity.

use inf_formats::{
    ByteSpan, ConditionalInstanceDword, ConditionalInstanceWord, InstanceCommandPayload,
    InstanceCommandView,
};

use super::{CommandPolicy, ObjectConstructionError};
use crate::object_runtime::{ObjectArena, ObjectId, RuntimeAllocation};

pub(super) fn validate(
    arena: &ObjectArena,
    object: ObjectId,
    policy: CommandPolicy<'_>,
    allocation: &RuntimeAllocation,
    main_payload: ByteSpan,
    command: &InstanceCommandView,
) -> Result<(), ObjectConstructionError> {
    use InstanceCommandPayload::*;
    let span = match &command.payload {
        Opaque | NoPayloadRead | RetainedPayloadPointer { .. } | RouteNodeFlagOr { .. } => None,
        ModelSlot(value) => Some(value.raw.span),
        ParticleEmitterData { rate, .. } => Some(rate.span),
        TerrainLightChannel { value, .. } => Some(value.span),
        MapAnnotationColor { value, .. } => Some(value.span),
        TerrainLightDrawGate(value)
        | Actor40d800Flag14e(value)
        | Actor40d800Refill(value)
        | WarpgateByte15c(value)
        | WarpgateByte160(value)
        | WarpgateByte164(value)
        | WarpgateByte18f(value)
        | WarpgateByte167(value)
        | WarpgateFlag18e(value)
        | WarpgateFlag166(value)
        | WarpgateFlag190(value)
        | WarpgateFlag191(value)
        | WarpgateFlag192(value)
        | TerrainBridgeSeconds164(value)
        | TerrainBridgeFlag166(value)
        | TerrainBridgeByte165(value)
        | CourseTargetByte160(value)
        | CourseTargetFlag(value)
        | PickupSpawnerKind138(value)
        | PickupSpawnerCount139(value)
        | PickupSpawnerSeconds13a(value)
        | PickupSpawnerRepeat13b(value)
        | MiningRigStopped(value)
        | BouldersWake(value)
        | BouldersCrushes144(value)
        | BouldersCrushesAny145(value)
        | BouldersSmokes146(value)
        | ForceFieldTeamPasses(value)
        | SirenSeconds16c(value)
        | WakeTriggerOnDraw(value)
        | WakeTriggerDisabled(value)
        | AltitudeCeilingRelative(value)
        | TimedSpawnerRing(value) => Some(value.span),
        Actor40d800Maximum(value) => Some(value.span),
        FactoryDword15c(value) => Some(value.span),
        SirenRadius164(value) => Some(value.span),
        FactoryGrantWord(value) => Some(value.span),
        TerrainLightRadius(value)
        | PickupKind(value)
        | PickupValue(value)
        | MapAnnotationLabel(value)
        | MapAnnotationRadius(value)
        | RouteNodePlacementReference(value)
        | ActorWord8c(value)
        | ActorMaximumHealth(value)
        | ActorCurrentHealth(value)
        | ActorWord7a(value)
        | ActorWord76(value)
        | ActorWord164(value)
        | TurretFlag04(value)
        | TurretFlag10(value)
        | Actor40d800Word144(value)
        | WarpgatePlacement180(value)
        | WarpgateWord18c(value)
        | TerrainBridgeWord158(value)
        | TerrainBridgeWord15c(value)
        | TerrainBridgeWord17c(value)
        | TerrainBridgeWord17e(value)
        | WakeTriggerRadius(value)
        | WakeTriggerWakeRadius(value)
        | TimedSpawnerOnSeconds(value)
        | TimedSpawnerOffSeconds(value)
        | TimedSpawnerSpread(value)
        | AltitudeCeilingCeiling(value)
        | AltitudeCeilingRadius(value)
        | AltitudeCeilingGrant(value)
        | HintTriggerRadius(value)
        | HintTriggerSeconds(value)
        | ForceFieldRadius(value)
        | ForceFieldHeight(value)
        | ForceFieldKeyGrant(value) => Some(value.span),
        TerrainBridgeSignedWord160(value) => Some(value.span),
        RouteNodeMode(value)
        | ActorNegatedDword144(value)
        | TurretFlag02(value)
        | FamilyPlacementReference(value)
        | AlienShipPacked240(value)
        | CourseTargetDword15c(value)
        | HintTriggerCommand(value)
        | HintTriggerSilent(value)
        | TimedSpawnerByte51(value)
        | BombFuse(value)
        | ForceFieldHint(value) => Some(value.span),
        HelniazineZoneWidth(value)
        | HelniazineZoneDepth(value)
        | HelniazineZoneHeight(value)
        | HelniazineZoneRefused(value) => Some(value.span),
        CaptureNodeLink(value)
        | LinkedEyeLink(value)
        | SlowPlayerSpawnerCount44(value)
        | SlowPlayerSpawnerDistance48(value) => Some(value.span),
        ActorWords8e(value) | FamilyHomeTerrainXYZ(value) | Actor40d800Words146(value) => {
            Some(value.span)
        }
        SpawnMarkerTeam(value)
        | ArenaTerritoryScore(value)
        | ArenaTerritorySeconds(value)
        | RaceDword(value) => Some(value.span),
        SpawnMarkerOffset { words, .. } => Some(words.span),
        FamilyHomeTerrainXZ(value) => Some(value.span),
        ActorSelectorB4(value)
        | ActorShiftedByte7c(value)
        | ActorShiftedByte7d(value)
        | ActorStateC4(value)
        | BarrierDoubledDword14c(value)
        | BarrierDword144(value) => Some(value.span),
        SeismicStabiliserWord158(value) | SeismicStabiliserWord15a(value) => Some(value.span),
        SeismicStabiliserSeconds15c(value) | SeismicStabiliserReference16c(value) => {
            Some(value.span)
        }
        ActorDisableUnlessBit(value) | ActorDisableIfBit(value) => {
            let player = match policy {
                CommandPolicy::SharedActor {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::IntroStage {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::EndingDirector {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::DerivedActor {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::Warpgate {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::PickupSpawner {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::MiningRig {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::Bomb {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::HelniazineZone {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::CaptureNode {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::Boulders {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::ForceField {
                    first_player_grants,
                    ..
                }
                | CommandPolicy::Barrier {
                    first_player_grants,
                    ..
                } => first_player_grants,
                _ => None,
            };
            match (player, value) {
                (Some(_), ConditionalInstanceWord::Available(field)) => Some(field.span),
                _ => None,
            }
        }
        TurretBlock1a0(value) => Some(value.span),
        TurretBehaviorWord04(value) => {
            if arena.derived_actor(object)?.behavior.is_some() {
                match value {
                    ConditionalInstanceDword::Available(field) => Some(field.span),
                    ConditionalInstanceDword::OutsideAllocation { .. } => None,
                }
            } else {
                None
            }
        }
        // Dispatch retains the selector-60 operand, then its real handler
        // reads each current count, pointer and row field through this owner.
        PlacementSpawnList(_) => unreachable!("inspection-only spawn table in runtime dispatch"),
    };
    if let Some(span) = span {
        let offset = u32::try_from(span.start - main_payload.start)
            .expect("decoded instance field has a u32 allocation offset");
        allocation.validate_scalar_read(offset, span.end - span.start)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "command_reads_tests.rs"]
mod tests;
