//! Explicit mana announcements. Never include these choices in automatic taps.
use super::*;
use spellwake_engine::mana::{
    CounterManaYield, ManaAbilityRef, ManaOutput, ManaOutputModifier, ManaSacrificeCost,
    SpecialColorYield,
};

const LIMIT: usize = 128;

// Enumerate multisets, not permutations. Stop at the probe budget even when
// a large number of mana units or permanents are available.
fn combinations<T: Clone>(items: &[T], count: usize, repeat: bool) -> Vec<Vec<T>> {
    if count == 0 || count > 32 || (!repeat && items.len() < count) {
        return vec![];
    }
    fn visit<T: Clone>(
        items: &[T],
        repeat: bool,
        remaining: usize,
        prefix: &mut Vec<T>,
        out: &mut Vec<Vec<T>>,
    ) {
        if remaining == 0 {
            out.push(prefix.clone());
            return;
        }
        for (index, item) in items.iter().enumerate() {
            if out.len() == LIMIT || (!repeat && items.len() - index < remaining) {
                break;
            }
            prefix.push(item.clone());
            visit(
                &items[index + usize::from(!repeat)..],
                repeat,
                remaining - 1,
                prefix,
                out,
            );
            prefix.pop();
        }
    }
    let mut out = vec![];
    visit(items, repeat, count, &mut vec![], &mut out);
    out
}

fn quantity(colors: &[ManaColor]) -> PlayerPayment {
    let mut counts = BTreeMap::new();
    for &color in colors {
        *counts.entry(color).or_default() += 1;
    }
    PlayerPayment {
        spend: build_spend_vec(counts).unwrap_or_default(),
        ..empty_payment()
    }
}

fn costs(cost: &ManaCost, pool: &BTreeMap<ManaColor, u32>) -> Vec<PlayerPayment> {
    let mut required = BTreeMap::new();
    for (&kind, count) in &cost.required {
        let color = wire_mana_color(kind);
        let n = rules_int_to_u32(count);
        if pool.get(&color).copied().unwrap_or_default() < n {
            return vec![];
        }
        required.insert(color, n);
    }
    let mut payments = Vec::new();
    fn allocate(
        pool: &[(ManaColor, u32)],
        need: u32,
        counts: &mut BTreeMap<ManaColor, u32>,
        out: &mut Vec<PlayerPayment>,
    ) {
        if need == 0 {
            if let Some(spend) = build_spend_vec(counts.clone()) {
                out.push(PlayerPayment {
                    spend,
                    ..empty_payment()
                });
            }
            return;
        }
        let Some((&(color, n), rest)) = pool.split_first() else {
            return;
        };
        let required = counts.get(&color).copied().unwrap_or_default();
        let other: u32 = rest
            .iter()
            .map(|(c, n)| n.saturating_sub(counts.get(c).copied().unwrap_or_default()))
            .fold(0, u32::saturating_add);
        for use_now in need.saturating_sub(other)..=need.min(n - required) {
            if out.len() >= LIMIT {
                break;
            }
            counts.insert(color, required + use_now);
            allocate(rest, need - use_now, counts, out);
        }
        counts.insert(color, required);
    }
    let pool: Vec<_> = pool.iter().map(|(&c, &n)| (c, n)).collect();
    allocate(
        &pool,
        rules_int_to_u32(&cost.generic),
        &mut required,
        &mut payments,
    );
    payments
}

pub(super) fn probe(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    ability: &PlayerHandle,
    current: &ObjectCharacteristics,
    out: &mut LegalActionSurface,
) {
    let Ok(NativeReference::ManaAbility { ability: id, .. }) = scope.reference(ability) else {
        return;
    };
    let Some(mut output) = (match id {
        ManaAbilityRef::Printed(id) => current
            .printed_text
            .mana
            .iter()
            .find(|a| a.id == id)
            .map(|a| &a.output),
        ManaAbilityRef::Inherited(key) => current.inherited_mana.get(&key),
        _ => None,
    }) else {
        return;
    };
    let mut selected = 0;
    let mut cost = None;
    while let ManaOutput::Modified {
        modifier,
        output: inner,
    } = output
    {
        match modifier {
            ManaOutputModifier::PayMana(value) => cost = Some(value),
            ManaOutputModifier::TapControlledArtifact => selected += 1,
            ManaOutputModifier::TapControlledPermanents { count, .. } => {
                selected += usize::from(*count)
            }
            ManaOutputModifier::Sacrifice(value)
                if !matches!(value, ManaSacrificeCost::Source { .. }) =>
            {
                selected += 1
            }
            _ => {}
        }
        output = inner;
    }
    let source = &object.handle;
    let mut proposals = vec![];
    if selected > 0 {
        let own: Vec<_> = snapshot
            .visible_objects
            .iter()
            .filter(|o| {
                o.controller_seat_id == Some(snapshot.viewer_seat_id)
                    && snapshot.zones.iter().any(|z| {
                        z.handle() == &o.zone && z.zone_type() == PlayerZoneKind::Battlefield
                    })
            })
            .map(|o| o.handle.clone())
            .collect();
        for objects in combinations(&own, selected, false) {
            proposals.push(PlayerAction::ActivateManaWithCostObjects {
                source: source.clone(),
                ability: ability.clone(),
                objects,
            });
        }
    } else if matches!(
        output,
        ManaOutput::SpecialColor(SpecialColorYield::ChosenPlayerColor)
    ) {
        for player in &snapshot.players {
            proposals.push(PlayerAction::ActivateManaForPlayer {
                source: source.clone(),
                ability: ability.clone(),
                recipient_seat_id: player.seat_id,
            });
        }
    } else {
        let pool = current_mana_pool(snapshot);
        let mut payments = cost.map(|c| costs(c, &pool)).unwrap_or_default();
        let bundles = match output {
            ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { colors }) => {
                let colors = colors.map(wire_mana_color);
                payments = colors
                    .iter()
                    .filter(|c| pool.get(c).is_some_and(|n| *n > 0))
                    .map(|c| quantity(&[*c]))
                    .collect();
                combinations(&colors, 2, true)
            }
            ManaOutput::SpecialColor(SpecialColorYield::ColorCombination { amount, colors }) => {
                combinations(
                    &colors
                        .iter()
                        .copied()
                        .map(wire_mana_color)
                        .collect::<Vec<_>>(),
                    usize::from(*amount),
                    true,
                )
            }
            ManaOutput::TwoColors { distinct } => combinations(
                &ManaOutput::all_colors()
                    .into_iter()
                    .map(wire_mana_color)
                    .collect::<Vec<_>>(),
                2,
                !distinct,
            ),
            ManaOutput::CounterBased(CounterManaYield::RemoveStorageCounters) => {
                let max = object
                    .counters
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case("storage"))
                    .and_then(|c| String::from(c.count.clone()).parse::<usize>().ok())
                    .unwrap_or(0);
                (1..=max.min(LIMIT))
                    .map(|n| vec![ManaColor::Colourless; n])
                    .collect()
            }
            _ => vec![],
        };
        if bundles.is_empty() {
            for payment in payments {
                proposals.push(PlayerAction::ActivateManaWithPayment {
                    source: source.clone(),
                    ability: ability.clone(),
                    payment,
                });
            }
        } else {
            'outer: for colors in bundles {
                let bundle = quantity(&colors);
                if payments.is_empty() {
                    proposals.push(PlayerAction::ActivateManaWithBundle {
                        source: source.clone(),
                        ability: ability.clone(),
                        bundle,
                    });
                } else {
                    for payment in &payments {
                        proposals.push(PlayerAction::ActivateHybridMana {
                            source: source.clone(),
                            ability: ability.clone(),
                            payment: payment.clone(),
                            bundle: bundle.clone(),
                        });
                        if proposals.len() >= LIMIT {
                            break 'outer;
                        }
                    }
                }
            }
        }
    }
    for action in proposals {
        if propose_single(scope, &action).is_ok() {
            offer_special(
                &mut out.action_offers,
                &mut out.special_actions,
                action,
                vec![],
            );
        }
    }
}
