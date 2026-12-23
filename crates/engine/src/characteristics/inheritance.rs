//! Layer-six grants of abilities on other creatures. Capture the donor's evaluated
//! ability and its restrictions together so activation always uses the recipient.
use super::*;
use crate::{
    activated::{ActivatedAbility, ActivatedAbilityId, ActivationRestriction},
    mana::{ManaAbilityRef, ManaOutput, ManaType},
};

/// Stable history for one ability, including intervening grants when multiple
/// permanents inherit from one another. Handles are scoped to the evaluated cut.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ActivationOriginPath {
    via: Vec<(ObjectId, StaticAbilityId)>,
    origin: Option<EffectInstanceKey>,
    original_id: ActivatedAbilityId,
}

impl ActivationOriginPath {
    pub(crate) fn direct(
        original_id: ActivatedAbilityId,
        origin: Option<EffectInstanceKey>,
    ) -> Self {
        Self {
            via: Vec::new(),
            original_id,
            origin,
        }
    }

    /// Return the original `ActivatedAbilityId` for this activation path.
    pub(crate) fn original_id(&self) -> ActivatedAbilityId {
        self.original_id
    }

    /// Return the static granting permanent (e.g. an Equipment or Aura) that granted this
    /// activated ability, if any.
    pub(crate) fn granting_object(&self) -> Option<ObjectId> {
        match self.origin {
            Some(EffectInstanceKey::Static { source, .. }) => Some(source),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivationTerms {
    pub oracle_text: Option<std::sync::Arc<str>>,
    pub restriction: Option<ActivationRestriction>,
    pub loyalty: Option<i32>,
    pub variable_loyalty: bool,
    pub extra_costs: Vec<crate::activated::ExtraActivationCost>,
    pub hybrid_symbols: Vec<crate::mana::HybridSymbol>,
    pub cost_reduction: Option<crate::program::ValueExpr>,
    pub x_mana_symbols: u8,
    pub(crate) details: ActivationDetails,
    pub(crate) origin: ActivationOriginPath,
}

/// Only the selected definition travels with a grant. Its recipient may
/// have unrelated printed tables under the very same local ability ID.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct ActivationDetails {
    pub modes: Option<Box<crate::program::SpellModes>>,
    pub put_zone_costs: Vec<crate::activated::PutZoneActivationCost>,
    pub target_discount: Option<Box<crate::program::ActivationTargetCostReduction>>,
    pub object_price: Option<crate::activated::ObjectManaCostSource>,
    pub mana_discount: Option<
        Box<(
            crate::mana::ManaCost,
            Option<crate::program::ResolutionCondition>,
        )>,
    >,
    pub increase: Option<Box<crate::program::ValueExpr>>,
}

impl ActivationTerms {
    #[must_use]
    pub fn modes(&self) -> Option<&crate::program::SpellModes> {
        self.details.modes.as_deref()
    }
}

/// Independent abilities captured during a layer-six dependency probe.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct InheritedAbilities {
    pub activated: BTreeMap<EffectInstanceKey, (ActivatedAbility, ActivationTerms)>,
    pub mana: BTreeMap<EffectInstanceKey, ManaOutput>,
    pub triggered: Vec<crate::program::TriggeredAbility>,
    pub keywords: BTreeSet<KeywordAbility>,
}

pub(super) fn countered_creature_abilities(
    source: ObjectId,
    ability: StaticAbilityId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
) -> InheritedAbilities {
    inherit_activated_abilities(
        source,
        ability,
        battlefield
            .iter()
            .copied()
            .filter(|id| *id != source)
            .map(|id| &objects[&id])
            .filter(|donor| donor.is_creature() && donor.has_plus_one_counter),
    )
}

pub(crate) fn inherit_activated_abilities<'a>(
    source: ObjectId,
    ability: StaticAbilityId,
    donors: impl IntoIterator<Item = &'a ObjectCharacteristics>,
) -> InheritedAbilities {
    let mut result = InheritedAbilities::default();
    for other in donors {
        let donor = other.object;
        let key = |ordinal| EffectInstanceKey::Inherited {
            source,
            ability,
            donor,
            ordinal,
        };
        let printed = other
            .printed_text
            .activated
            .iter()
            .filter(|a| other.abilities.activated.contains(&a.id))
            .map(|a| (a, other.activation_terms(a.id, None)));
        let granted = other
            .granted_activated
            .iter()
            .map(|(effect, a)| (a, other.activation_terms(a.id, Some(*effect))));
        for (ordinal, (definition, mut terms)) in printed.chain(granted).enumerate() {
            terms.origin.via.push((donor, ability));
            let mut granted = definition.clone();
            granted.id = ActivatedAbilityId(0);
            // CR 607.1 / 607.2a / 607.5: An individually borrowed Layer 6 activated ability is
            // not linked to the recipient permanent's printed linked abilities, so cards it exiles
            // must not be recorded into the recipient's `linked_exiles`.
            strip_linked_exile_on_borrowed_body(&mut granted.body);
            result.activated.insert(key(ordinal), (granted, terms));
        }
        for (ordinal, reference) in other.mana_abilities().into_iter().enumerate() {
            if let Some(output) = other.mana_output(reference) {
                result.mana.insert(key(ordinal), output.into_owned());
            }
        }
    }
    result
}

impl ObjectCharacteristics {
    /// Resolve payment and restriction terms for an ability on this object.
    /// A grant's local ID can also identify an unrelated printed ability.
    #[must_use]
    pub fn activation_terms(
        &self,
        id: ActivatedAbilityId,
        grant: Option<EffectInstanceKey>,
    ) -> ActivationTerms {
        if let Some(key) = grant {
            if let Some(terms) = self.inherited_activation_terms.get(&key) {
                return terms.clone();
            }
            let restriction = self
                .granted_activated
                .get(&key)
                .filter(|a| {
                    matches!(
                        a.body.instructions.as_slice(),
                        [crate::program::Instruction::StackOp(spec)]
                            if matches!(spec.op, crate::toolbox::StackOpKind::Encore)
                    )
                })
                .map(|_| ActivationRestriction::Sorcery);
            return ActivationTerms {
                oracle_text: None,
                restriction,
                loyalty: None,
                variable_loyalty: false,
                extra_costs: Vec::new(),
                hybrid_symbols: Vec::new(),
                cost_reduction: None,
                x_mana_symbols: 0,
                details: Default::default(),
                origin: ActivationOriginPath::direct(id, grant),
            };
        }
        let table = &self.printed_text.activation_tables;
        ActivationTerms {
            x_mana_symbols: table.x_mana_symbols.get(&id).copied().unwrap_or_default(),
            details: ActivationDetails {
                modes: table.modes.get(&id).cloned().map(Box::new),
                put_zone_costs: table.put_zone_costs.get(&id).cloned().unwrap_or_default(),
                target_discount: table.target_cost_reductions.get(&id).cloned().map(Box::new),
                object_price: table.pay_object_mana_cost.get(&id).cloned(),
                mana_discount: table.mana_cost_reductions.get(&id).cloned().map(Box::new),
                increase: table.cost_increases.get(&id).cloned().map(Box::new),
            },
            oracle_text: table
                .oracle_text
                .get(&super::PrintedAbilityKind::Activated(id))
                .cloned(),
            restriction: table.restrictions.get(&id).cloned(),
            loyalty: table.loyalty_costs.get(&id).copied(),
            variable_loyalty: table.variable_loyalty_costs.contains(&id),
            extra_costs: table.extra_costs.get(&id).cloned().unwrap_or_default(),
            hybrid_symbols: table.hybrid_symbols.get(&id).cloned().unwrap_or_default(),
            cost_reduction: table.cost_reductions.get(&id).cloned(),
            origin: ActivationOriginPath::direct(id, None),
        }
    }

    /// Output associated with a currently available activated or triggered mana ability.
    pub fn mana_output(
        &self,
        reference: ManaAbilityRef,
    ) -> Option<std::borrow::Cow<'_, ManaOutput>> {
        use std::borrow::Cow;
        match reference {
            ManaAbilityRef::Printed(id) => self
                .printed_text
                .mana
                .iter()
                .find(|a| a.id == id && self.abilities.mana.contains(&id))
                .map(|a| Cow::Borrowed(&a.output)),
            ManaAbilityRef::BasicLand(kind) if self.intrinsic_mana.contains(&kind) => Some(
                Cow::Owned(ManaOutput::Fixed([(kind.mana_type(), 1.into())].into())),
            ),
            ManaAbilityRef::GrantedFixedColor(key, color)
                if self.granted_fixed_mana.get(&key) == Some(&color) =>
            {
                Some(Cow::Owned(ManaOutput::Fixed([(color, 1.into())].into())))
            }
            ManaAbilityRef::GrantedAnyColor(key) if self.granted_any_color_mana.contains(&key) => {
                Some(Cow::Owned(ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors: ManaType::ALL
                        .into_iter()
                        .filter(|c| *c != ManaType::Colourless)
                        .collect(),
                }))
            }
            ManaAbilityRef::Inherited(key) => self.inherited_mana.get(&key).map(Cow::Borrowed),
            ManaAbilityRef::PayLifeRule(_) | ManaAbilityRef::Emblem(_, _) => None,
            _ => None,
        }
    }
}

/// CR 607.1 / 607.2a / 607.5: Clear `link_to_source` on exile instructions inside an
/// individually borrowed Layer 6 activated ability so cards exiled by it are not linked to
/// the recipient permanent's own printed linked abilities.
fn strip_linked_exile_on_borrowed_body(body: &mut crate::program::ExecutableBody) {
    for ins in &mut body.instructions {
        match ins {
            crate::program::Instruction::ZoneOp(spec) => {
                if let crate::toolbox::ZoneDest::Exile { link_to_source, .. } =
                    &mut spec.destination
                {
                    *link_to_source = false;
                }
            }
            crate::program::Instruction::ForEach { body, .. }
            | crate::program::Instruction::ForEachPlayerQuery { body, .. }
            | crate::program::Instruction::EmitReflexiveTrigger { body } => {
                strip_linked_exile_on_borrowed_body(body);
            }
            crate::program::Instruction::RepeatLoop(spec) => {
                strip_linked_exile_on_borrowed_body(&mut spec.body);
            }
            _ => {}
        }
    }
}
