//! Pair source-local definition IDs with text before issuing opaque player handles.
use super::*;
use spellwake_engine::{
    activated::{ActivatedAbility, ActivationRestriction, SourceCost},
    characteristics::PrintedAbilityKind as Id,
    program::BodyTarget,
};

pub(super) fn printed(
    current: &ObjectCharacteristics,
    ability: NativeAbilityReference,
    visible: bool,
) -> (Option<String>, Option<PlayerAbilityInput>) {
    // Deployment is a visible rules ability even on a face-down creature.
    // Its single filtered player slot uses the ordinary targeted command.
    if matches!(
        ability,
        NativeAbilityReference::Activated(spellwake_engine::variants::DEPLOY_CREATURE)
    ) {
        return (
            None,
            Some(PlayerAbilityInput {
                zones: vec![PlayerZoneKind::Battlefield],
                taps_source: true,
                chosen_x: false,
                loyalty_x: false,
                needs_target: true,
                multiple_targets: false,
                selected_cost: false,
            }),
        );
    }
    if !visible {
        return (None, None);
    }
    let printed = &current.printed_text;
    let table = &printed.activation_tables;
    let text = |id| table.oracle_text.get(&id).map(ToString::to_string);
    match ability {
        NativeAbilityReference::Triggered(id) => (text(Id::Triggered(id)), None),
        NativeAbilityReference::Continuous(id) => (text(Id::Continuous(id)), None),
        NativeAbilityReference::Activated(id) => {
            let terms = current.activation_terms(id, None);
            let input = printed
                .activated
                .iter()
                .find(|a| a.id == id)
                .map(|a| activation(a, &terms));
            (terms.oracle_text.as_deref().map(str::to_owned), input)
        }
        NativeAbilityReference::Mana(reference) => {
            let wording = match reference {
                ManaAbilityRef::Printed(id) => text(Id::Mana(id)),
                ManaAbilityRef::PayLifeRule(id) => text(Id::Continuous(id)),
                _ => None,
            };
            let input = current
                .mana_output(reference)
                .map(|output| PlayerAbilityInput {
                    zones: vec![PlayerZoneKind::Battlefield],
                    taps_source: output.taps_source(),
                    chosen_x: false,
                    loyalty_x: false,
                    needs_target: false,
                    multiple_targets: false,
                    selected_cost: false,
                });
            (wording, input)
        }
    }
}

pub(super) fn activation(
    a: &ActivatedAbility,
    terms: &spellwake_engine::characteristics::ActivationTerms,
) -> PlayerAbilityInput {
    let restriction = terms.restriction.as_ref();
    use PlayerZoneKind as Zone;
    let cost = a.source_cost;
    let zones = if restriction.is_some_and(ActivationRestriction::is_any_zone) {
        Vec::new()
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_command_zone) {
        vec![Zone::Command]
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_exile) {
        vec![Zone::Exile]
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_stack) {
        vec![Zone::Stack]
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_hand) {
        vec![Zone::Hand]
    } else if cost.is_from_graveyard() {
        vec![Zone::Graveyard]
    } else {
        match cost {
            SourceCost::Ninjutsu { from_command: true } => vec![Zone::Hand, Zone::Command],
            SourceCost::HandDiscardSelf(_) | SourceCost::Ninjutsu { .. } => vec![Zone::Hand],
            _ => vec![Zone::Battlefield],
        }
    };
    PlayerAbilityInput {
        zones,
        taps_source: cost.taps_source(),
        chosen_x: terms.x_mana_symbols > 0
            || cost.uses_chosen_x()
            || terms.extra_costs.iter().any(|cost| cost.uses_chosen_x()),
        loyalty_x: terms.variable_loyalty,
        needs_target: !matches!(a.body.target, BodyTarget::None),
        multiple_targets: matches!(a.body.target, BodyTarget::MultiTarget(_))
            || a.body.permanent_target_bounds().is_some()
            || a.body.graveyard_target_bounds().is_some(),
        selected_cost: cost.uses_selected_cost_origin()
            || terms.extra_costs.iter().any(|c| c.uses_selected_objects()),
    }
}
