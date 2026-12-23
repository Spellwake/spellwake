//! Project engine-owned `EffectiveAbilityInput` into the wire `PlayerAbilityInput`.
use super::*;
use spellwake_engine::characteristics::{EffectiveAbilityInput, EffectiveAbilityZone};

pub(super) fn from_effective(input: &EffectiveAbilityInput) -> PlayerAbilityInput {
    let zones = input
        .zones
        .iter()
        .copied()
        .map(|zone| match zone {
            EffectiveAbilityZone::Battlefield => PlayerZoneKind::Battlefield,
            EffectiveAbilityZone::Hand => PlayerZoneKind::Hand,
            EffectiveAbilityZone::Graveyard => PlayerZoneKind::Graveyard,
            EffectiveAbilityZone::Exile => PlayerZoneKind::Exile,
            EffectiveAbilityZone::Command => PlayerZoneKind::Command,
            EffectiveAbilityZone::Stack => PlayerZoneKind::Stack,
        })
        .collect();
    PlayerAbilityInput {
        zones,
        taps_source: input.taps_source,
        chosen_x: input.chosen_x,
        loyalty_x: input.loyalty_x,
        needs_target: input.needs_target,
        multiple_targets: input.multiple_targets,
        selected_cost: input.selected_cost,
    }
}
