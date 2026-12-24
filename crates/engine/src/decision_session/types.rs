//! Engine-owned types for `DecisionSession` / `LegalActionQuery` across all four
//! interactive decision domains (priority, resolution casting, combat, and
//! multi-step object/mana costs).
use crate::{
    activated::{ActivatedAbilityId, SourceCost},
    characteristics::{ActivatedAbilityKey, EffectiveAbilityId, ObjectCharacteristics},
    combat::{AttackCost, AttackDeclaration, BandQuality, BlockDeclaration, UnblockedAssignment},
    damage::DamageRecipient,
    effects::{EffectError, ExileCastOffer},
    face_down::FaceDownKind,
    game::{GameCommand, GameError},
    mana::{
        CastResource, HybridAlternative, HybridSide, HybridSymbol, ManaAbilityRef, ManaCost,
        ManaPayment, ManaType, RestrictedManaSpend,
    },
    object_identity::{ObjectId, ObjectZone},
    priority::SeatId,
    program::{CardType, SplitHalf},
    targets::TargetRef,
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum number of mana activations supported in an atomic cast batch / auto-tap plan.
pub const MAX_CAST_BATCH_TAPS: usize = 64;

/// Maximum wire-safe item count used for transport/offer capacity guards.
pub const MAX_DECISION_ITEMS: usize = 1024;

/// Maximum offered X value (0 is a separate offer, so 0..=1023 gives 1024 items).
pub const MAX_OFFERED_X: u32 = (MAX_DECISION_ITEMS - 1) as u32;

/// Typed error returned by `DecisionSession` queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionSessionError {
    /// Transport/search capacity limit reached (fail-closed rather than partial truth).
    CapacityExceeded,
    /// Characteristic evaluation or observation failure.
    Observation(EffectError),
    /// Host resource limit or native failure during engine validation.
    Native(Box<GameError>),
}

impl DecisionSessionError {
    #[must_use]
    pub fn is_resource_limit(&self) -> bool {
        matches!(self, Self::CapacityExceeded)
            || matches!(self, Self::Native(err) if is_probe_resource_failure(err))
    }
}

pub(crate) fn is_probe_resource_failure(cause: &GameError) -> bool {
    use crate::{
        object_identity::ObjectIdentityError, shuffle::EntropyError, stack_window::StackWindowError,
    };
    matches!(
        cause,
        GameError::Effect(EffectError::ReplacementWorkExceeded)
            | GameError::Entropy(EntropyError::Capacity | EntropyError::Exhausted)
            | GameError::Effect(EffectError::Window(StackWindowError::Objects(
                ObjectIdentityError::Entropy(EntropyError::Capacity | EntropyError::Exhausted)
            )))
    )
}

#[must_use]
pub fn rules_int_to_u32(val: &RulesInteger) -> u32 {
    val.to_usize()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or_else(|| if val.is_positive() { u32::MAX } else { 0 })
}

/// How one verified legal mana ability produces mana when activated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaProduction {
    Fixed(BTreeMap<ManaType, u32>),
    ChooseColor {
        amount: u32,
        colors: BTreeSet<ManaType>,
    },
}

impl ManaProduction {
    #[must_use]
    pub fn total_amount(&self) -> u32 {
        match self {
            Self::Fixed(bundle) => bundle.values().copied().sum(),
            Self::ChooseColor { amount, .. } => *amount,
        }
    }

    #[must_use]
    pub fn amount_of(&self, color: ManaType) -> u32 {
        match self {
            Self::Fixed(bundle) => bundle.get(&color).copied().unwrap_or(0),
            Self::ChooseColor { amount, colors } => {
                if colors.contains(&color) {
                    *amount
                } else {
                    0
                }
            }
        }
    }

    #[must_use]
    pub fn flexibility(&self) -> usize {
        match self {
            Self::Fixed(bundle) => bundle.len(),
            Self::ChooseColor { colors, .. } => colors.len(),
        }
    }

    #[must_use]
    pub fn single_fixed_color(&self) -> Option<ManaType> {
        match self {
            Self::Fixed(bundle) if bundle.len() == 1 => bundle.keys().next().copied(),
            _ => None,
        }
    }
}

/// One verified legal untapped mana source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaSourceInfo {
    pub source: ObjectId,
    pub ability: ManaAbilityRef,
    pub color: Option<ManaType>,
    pub production: ManaProduction,
    pub is_creature: bool,
    pub is_snow: bool,
    pub needs_color_choice: bool,
}

impl ManaSourceInfo {
    #[must_use]
    pub fn fixed_one(
        source: ObjectId,
        ability: ManaAbilityRef,
        color: ManaType,
        is_creature: bool,
        is_snow: bool,
    ) -> Self {
        let mut bundle = BTreeMap::new();
        bundle.insert(color, 1);
        Self {
            source,
            ability,
            color: Some(color),
            production: ManaProduction::Fixed(bundle),
            is_creature,
            is_snow,
            needs_color_choice: false,
        }
    }

    #[must_use]
    pub fn fixed_bundle(
        source: ObjectId,
        ability: ManaAbilityRef,
        bundle: BTreeMap<ManaType, u32>,
        is_creature: bool,
        is_snow: bool,
    ) -> Self {
        let single = if bundle.len() == 1 {
            bundle.keys().next().copied()
        } else {
            None
        };
        Self {
            source,
            ability,
            color: single,
            production: ManaProduction::Fixed(bundle),
            is_creature,
            is_snow,
            needs_color_choice: false,
        }
    }

    #[must_use]
    pub fn choose_color(
        source: ObjectId,
        ability: ManaAbilityRef,
        amount: u32,
        colors: BTreeSet<ManaType>,
        is_creature: bool,
        is_snow: bool,
    ) -> Self {
        Self {
            source,
            ability,
            color: None,
            production: ManaProduction::ChooseColor { amount, colors },
            is_creature,
            is_snow,
            needs_color_choice: true,
        }
    }

    #[must_use]
    pub fn total_amount(&self) -> u32 {
        self.production.total_amount()
    }

    #[must_use]
    pub fn can_produce(&self, color: ManaType) -> u32 {
        self.production.amount_of(color)
    }
}

/// One hybrid, twobrid, or Phyrexian pip in a mana cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HybridPip {
    TwoColors(ManaType, ManaType),
    TwoGenericOrColor(ManaType),
    Phyrexian(ManaType),
    HybridPhyrexian(ManaType, ManaType),
}

/// Parsed mana cost supporting colored, colorless, generic, snow, hybrid, Phyrexian, and X pips.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParsedManaCost {
    pub colored: BTreeMap<ManaType, u32>,
    pub generic: u32,
    pub snow: u32,
    pub hybrid: Vec<HybridPip>,
    pub has_x: bool,
    pub x_count: u32,
}

impl ParsedManaCost {
    #[must_use]
    pub fn concrete_price(&self) -> ManaCost {
        ManaCost {
            generic: i64::from(self.generic).into(),
            required: self
                .colored
                .iter()
                .map(|(&color, &n)| (color, i64::from(n).into()))
                .collect(),
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut out = Self::default();
        let mut rest = raw;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                break;
            };
            let sym = after[..close].trim();
            match sym {
                "W" => *out.colored.entry(ManaType::White).or_insert(0) += 1,
                "U" => *out.colored.entry(ManaType::Blue).or_insert(0) += 1,
                "B" => *out.colored.entry(ManaType::Black).or_insert(0) += 1,
                "R" => *out.colored.entry(ManaType::Red).or_insert(0) += 1,
                "G" => *out.colored.entry(ManaType::Green).or_insert(0) += 1,
                "C" => *out.colored.entry(ManaType::Colourless).or_insert(0) += 1,
                "S" => out.snow = out.snow.saturating_add(1),
                "X" => {
                    out.has_x = true;
                    out.x_count = out.x_count.saturating_add(1);
                }
                other => {
                    if let Ok(n) = other.parse::<u32>() {
                        out.generic = out.generic.saturating_add(n);
                    } else if let Some(pip) = parse_hybrid_symbol(other) {
                        out.hybrid.push(pip);
                    }
                }
            }
            rest = &after[close + 1..];
        }
        out
    }

    #[must_use]
    pub fn from_native(cost: &ManaCost, hybrids: &[HybridSymbol], x_symbols: u8) -> Self {
        let mut out = Self {
            generic: rules_int_to_u32(&cost.generic),
            has_x: x_symbols > 0,
            x_count: u32::from(x_symbols),
            ..Self::default()
        };
        for (&mana_type, amt) in &cost.required {
            let n = rules_int_to_u32(amt);
            if n > 0 {
                *out.colored.entry(mana_type).or_insert(0) += n;
            }
        }
        for sym in hybrids {
            if let Some(entry) = out.colored.get_mut(&sym.first) {
                if *entry > 1 {
                    *entry -= 1;
                } else {
                    out.colored.remove(&sym.first);
                }
            }
            let pip = match sym.alternative {
                HybridAlternative::Mana(second) => HybridPip::TwoColors(sym.first, second),
                HybridAlternative::TwoGeneric => HybridPip::TwoGenericOrColor(sym.first),
                HybridAlternative::TwoLife => HybridPip::Phyrexian(sym.first),
                HybridAlternative::ManaOrTwoLife(second) => {
                    HybridPip::HybridPhyrexian(sym.first, second)
                }
            };
            out.hybrid.push(pip);
        }
        out
    }

    #[must_use]
    pub fn with_x(&self, chosen_x: u32) -> Self {
        let mut copy = self.clone();
        copy.generic = copy
            .generic
            .saturating_add(chosen_x.saturating_mul(copy.x_count));
        copy.has_x = false;
        copy.x_count = 0;
        copy
    }

    #[must_use]
    pub fn with_extra_generic(&self, extra: u32) -> Self {
        let mut copy = self.clone();
        copy.generic = copy.generic.saturating_add(extra);
        copy
    }

    #[must_use]
    pub fn with_extra_cost(&self, extra: &Self) -> Self {
        let mut copy = self.clone();
        copy.generic = copy.generic.saturating_add(extra.generic);
        copy.snow = copy.snow.saturating_add(extra.snow);
        for (&color, &amt) in &extra.colored {
            *copy.colored.entry(color).or_insert(0) += amt;
        }
        copy.hybrid.extend(extra.hybrid.iter().copied());
        copy
    }

    #[must_use]
    pub fn format_mana_text(&self) -> String {
        let mut out = String::new();
        for _ in 0..self.x_count {
            out.push_str("{X}");
        }
        if self.generic > 0 {
            out.push('{');
            out.push_str(&self.generic.to_string());
            out.push('}');
        }
        for (color, sym) in [
            (ManaType::White, "{W}"),
            (ManaType::Blue, "{U}"),
            (ManaType::Black, "{B}"),
            (ManaType::Red, "{R}"),
            (ManaType::Green, "{G}"),
            (ManaType::Colourless, "{C}"),
        ] {
            let count = self.colored.get(&color).copied().unwrap_or(0);
            for _ in 0..count {
                out.push_str(sym);
            }
        }
        for _ in 0..self.snow {
            out.push_str("{S}");
        }
        for pip in &self.hybrid {
            let sym = |c: ManaType| match c {
                ManaType::White => 'W',
                ManaType::Blue => 'U',
                ManaType::Black => 'B',
                ManaType::Red => 'R',
                ManaType::Green => 'G',
                ManaType::Colourless => 'C',
            };
            match *pip {
                HybridPip::TwoColors(a, b) => {
                    out.push_str(&format!("{{{}/{}}}", sym(a), sym(b)));
                }
                HybridPip::TwoGenericOrColor(c) => {
                    out.push_str(&format!("{{2/{}}}", sym(c)));
                }
                HybridPip::Phyrexian(c) => {
                    out.push_str(&format!("{{{}/P}}", sym(c)));
                }
                HybridPip::HybridPhyrexian(a, b) => {
                    out.push_str(&format!("{{{}/{}/P}}", sym(a), sym(b)));
                }
            }
        }
        if out.is_empty() {
            "{0}".to_owned()
        } else {
            out
        }
    }

    #[must_use]
    pub fn total(&self) -> u32 {
        let colored_sum: u32 = self.colored.values().copied().sum();
        let hybrid_min: u32 = self
            .hybrid
            .iter()
            .map(|p| match p {
                HybridPip::Phyrexian(_) | HybridPip::HybridPhyrexian(_, _) => 0,
                HybridPip::TwoColors(_, _) | HybridPip::TwoGenericOrColor(_) => 1,
            })
            .sum();
        colored_sum
            .saturating_add(self.generic)
            .saturating_add(self.snow)
            .saturating_add(hybrid_min)
    }
}

fn parse_single_color(s: &str) -> Option<ManaType> {
    match s {
        "W" => Some(ManaType::White),
        "U" => Some(ManaType::Blue),
        "B" => Some(ManaType::Black),
        "R" => Some(ManaType::Red),
        "G" => Some(ManaType::Green),
        "C" => Some(ManaType::Colourless),
        _ => None,
    }
}

fn parse_hybrid_symbol(sym: &str) -> Option<HybridPip> {
    let parts: Vec<&str> = sym.split('/').collect();
    match parts.as_slice() {
        ["2", c] | [c, "2"] => Some(HybridPip::TwoGenericOrColor(parse_single_color(c)?)),
        [c, "P"] => Some(HybridPip::Phyrexian(parse_single_color(c)?)),
        [a, b] => Some(HybridPip::TwoColors(
            parse_single_color(a)?,
            parse_single_color(b)?,
        )),
        [a, b, "P"] => Some(HybridPip::HybridPhyrexian(
            parse_single_color(a)?,
            parse_single_color(b)?,
        )),
        _ => None,
    }
}

/// One planned automatic mana activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlannedTap {
    pub source: ObjectId,
    pub ability: ManaAbilityRef,
    pub chosen_color: Option<ManaType>,
}

/// Complete engine-native payment details (mana spend, restricted lots, permission sources).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NativePayment {
    pub payment: ManaPayment,
    pub restricted_mana: Vec<RestrictedManaSpend>,
    pub exile_cast_type: Option<CardType>,
    pub graveyard_permission: Option<ObjectId>,
    pub alternative_cost_source: Option<ObjectId>,
    pub use_granted_flashback: bool,
}

impl NativePayment {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.payment.spend.is_empty()
            && self.payment.from_lots.is_empty()
            && self.restricted_mana.is_empty()
            && self.exile_cast_type.is_none()
            && self.graveyard_permission.is_none()
            && self.alternative_cost_source.is_none()
            && !self.use_granted_flashback
    }
}

/// Complete solved mana plan: ordered mana taps, exact `NativePayment`, and hybrid choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaPlan {
    pub taps: Vec<PlannedTap>,
    pub payment: NativePayment,
    pub hybrid_choices: Vec<HybridSide>,
    pub requires_color_choice: bool,
}

impl ManaPlan {
    #[must_use]
    pub fn free() -> Self {
        Self {
            taps: Vec::new(),
            payment: NativePayment::default(),
            hybrid_choices: Vec::new(),
            requires_color_choice: false,
        }
    }

    #[must_use]
    pub fn pay_sources(&self) -> Vec<ObjectId> {
        let mut seen = BTreeSet::new();
        self.taps
            .iter()
            .filter(|t| seen.insert(t.source))
            .map(|t| t.source)
            .collect()
    }
}

/// One verified legal land play in any zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalLandPlay {
    pub source: ObjectId,
    pub zone: ObjectZone,
    pub command: GameCommand,
}

/// Kind of object cost in a multi-step object payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectCostKind {
    Reveal,
    Sacrifice,
    Discard,
    Exile,
    Return,
    Tap,
    Untap,
}

/// One step in a multi-step object cost (`object_payment`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectCostStep {
    pub kind: ObjectCostKind,
    pub count: u16,
    pub candidates: Vec<ObjectId>,
}

/// Step-by-step evaluation of a multi-step object cost selection (Domain 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectPaymentStepQuery {
    pub complete: bool,
    pub can_submit: bool,
    pub current_step_index: Option<usize>,
    pub remaining_in_current_step: usize,
    pub total_remaining: usize,
    pub per_step_remaining: Vec<usize>,
    pub legal_next_candidates: Vec<ObjectId>,
}

/// Engine-native per-color mana input interval + lot availability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaInputRange {
    pub color: ManaType,
    pub minimum: RulesInteger,
    pub maximum: RulesInteger,
    pub unrestricted: RulesInteger,
    pub restricted: Vec<RestrictedManaSpend>,
}

/// Engine-native dynamic mana output bundle range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaBundleRange {
    pub colors: Vec<ManaType>,
    pub minimum: RulesInteger,
    pub maximum: RulesInteger,
}

/// Step-by-step evaluation of a mana-input & restricted-lot allocation (Domain 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaInputStepQuery {
    pub source: ObjectId,
    pub ability: ManaAbilityRef,
    pub total_required: RulesInteger,
    pub remaining_total: RulesInteger,
    pub can_submit: bool,
    pub inputs: Vec<ManaInputRange>,
    pub output_bundle: Option<ManaBundleRange>,
}

/// One creature/permanent that can contribute power or an alternative counter cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerContributor {
    pub source: ObjectId,
    pub power: Option<RulesInteger>,
    pub alternative: Option<(crate::effects::CounterKind, u32)>,
}

/// Power-threshold creature-tap cost offer (Crew / Saddle / Station).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerCostOffer {
    pub minimum_power: u32,
    pub contributors: Vec<PowerContributor>,
}

/// Selected alternate spell face when casting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastFace {
    SplitLeft,
    SplitRight,
    SplitExtra { index: u8 },
    SplitBoth,
    Disturb,
    ModalBack,
    Prototype,
    Prepare,
}

impl CastFace {
    pub fn apply_to_payment(self, payment: &mut crate::mana::CastingPayment) {
        payment.split_half = match self {
            Self::SplitLeft => Some(SplitHalf::Left),
            Self::SplitRight => Some(SplitHalf::Right),
            Self::SplitExtra { index } => Some(SplitHalf::Extra(index)),
            _ => None,
        };
        payment.fused = self == Self::SplitBoth;
        payment.disturb = self == Self::Disturb;
        payment.modal_back = self == Self::ModalBack;
        payment.prototype = self == Self::Prototype;
        payment.prepare = self == Self::Prepare;
    }
}

/// Static optional life/counter/assist/creature-type modifiers chosen when casting.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CastIntent {
    pub life_source: Option<ObjectId>,
    pub extra_life_sources: Vec<ObjectId>,
    pub counter_source: Option<ObjectId>,
    pub counter_mana: Option<u32>,
    pub extra_counter_payments: Vec<(ObjectId, u32)>,
    pub assistant_seat: Option<SeatId>,
    pub creature_type: Option<String>,
    pub open_mana_window: bool,
}

/// One additional-cost election (`index` + positive `times`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdditionalCostChoice {
    pub index: u16,
    pub times: u32,
}

/// Divided damage/counter distribution bounds on a target slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastDivision {
    pub total: RulesInteger,
    pub maximum: u16,
    pub require_one_of: Vec<TargetRef>,
}

/// One ordered target slot in a cast or activation offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastSlotOffer {
    pub ask: String,
    pub targets: Vec<TargetRef>,
    pub minimum: Option<u16>,
    pub maximum: Option<u16>,
    pub group: Option<u8>,
    pub division: Option<CastDivision>,
    pub distinct_slots: bool,
    pub require_each_of: Vec<Vec<TargetRef>>,
    pub tuples: Vec<Vec<TargetRef>>,
    pub second_target_masks: Vec<Vec<u32>>,
    pub third_target_masks: Vec<u32>,
}

/// One verified mode in a modal spell offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastModeOffer {
    pub mode: u8,
    pub allow_repeat: bool,
    pub label: String,
    pub targets: Option<Vec<TargetRef>>,
    pub unavailable_reason: Option<String>,
}

/// One verified X choice in an X-cost spell offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastXOffer {
    pub x: u32,
    pub cost: String,
    pub pay_sources: Vec<ObjectId>,
    pub taps: Vec<PlannedTap>,
    pub payment: Option<NativePayment>,
    pub hybrid_choices: Vec<HybridSide>,
    pub targets: Option<Vec<TargetRef>>,
    pub slots: Option<Vec<CastSlotOffer>>,
    pub use_slot_targets: bool,
    pub target_plans: Vec<Vec<Vec<TargetRef>>>,
    pub target_query: Option<u32>,
}

/// One verified kicker/multikicker variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastKickerOffer {
    pub index: u16,
    pub second_index: Option<u16>,
    pub times: u8,
    pub label: String,
    pub cost: String,
    pub pay_sources: Vec<ObjectId>,
    pub taps: Vec<PlannedTap>,
    pub payment: Option<NativePayment>,
    pub hybrid_choices: Vec<HybridSide>,
    pub targets: Option<Vec<TargetRef>>,
}

/// One casting resource (either `CastResource` or `SpliceChoice`) in a cast offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeCastResource {
    Resource(CastResource),
    Splice {
        card: ObjectId,
        target: Option<TargetRef>,
    },
}

impl NativeCastResource {
    #[must_use]
    pub fn source(self) -> ObjectId {
        match self {
            Self::Resource(r) => r.object(),
            Self::Splice { card, .. } => card,
        }
    }
}

/// One verified additional-cost / resource-backed / alternate-face cast variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastCostOption {
    pub id: String,
    pub label: String,
    pub cost: String,
    pub pay_sources: Vec<ObjectId>,
    pub taps: Vec<PlannedTap>,
    pub payment: Option<NativePayment>,
    pub hybrid_choices: Vec<HybridSide>,
    pub x: Option<u32>,
    pub face: Option<CastFace>,
    pub adventure: bool,
    pub use_alternative: bool,
    pub gift_recipient: Option<SeatId>,
    pub additional: Vec<AdditionalCostChoice>,
    pub intent: Option<CastIntent>,
    pub resources: Vec<NativeCastResource>,
    pub candidates: Vec<ObjectId>,
    pub targets: Option<Vec<TargetRef>>,
    pub slots: Option<Vec<CastSlotOffer>>,
    pub use_slot_targets: bool,
    pub target_plans: Vec<Vec<Vec<TargetRef>>>,
    pub target_query: Option<u32>,
    pub mode_slots: Vec<(u8, bool)>,
}

/// Verified cast-while-searching-library offer (e.g. Panglacial Wurm).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchCastOffer {
    pub source: ObjectId,
    pub payment: Option<NativePayment>,
}

/// One verified legal castable spell (or standard activation offer).
#[derive(Debug, Clone)]
pub struct CastOffer {
    pub target_query: Option<u32>,
    pub target_plans: Vec<Vec<Vec<TargetRef>>>,
    pub source: ObjectId,
    pub zone: ObjectZone,
    pub untargeted: bool,
    pub legal_targets: Vec<TargetRef>,
    pub cost_text: String,
    pub pay_sources: Vec<ObjectId>,
    pub taps: Vec<PlannedTap>,
    pub payment: Option<NativePayment>,
    pub hybrid_choices: Vec<HybridSide>,
    pub modes: Option<Vec<CastModeOffer>>,
    pub choose: Option<u8>,
    pub kicker_options: Option<Vec<CastKickerOffer>>,
    pub x_choices: Option<Vec<CastXOffer>>,
    pub slots: Option<Vec<CastSlotOffer>>,
    pub use_slot_targets: bool,
    pub cost_options: Option<Vec<CastCostOption>>,
    pub x_resources: Vec<NativeCastResource>,
    pub resources: Vec<NativeCastResource>,
    pub sample_command: Option<GameCommand>,
}

/// One verified non-spell action offer (mana with payment/objects, face-down, turn face-up, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionOffer {
    pub command: GameCommand,
    pub taps: Vec<PlannedTap>,
    pub quote_mana_output: bool,
    pub mana_inputs: Vec<ManaInputRange>,
    pub mana_bundle: Option<ManaBundleRange>,
    pub object_candidates: Vec<ObjectId>,
    pub object_cost_steps: Vec<ObjectCostStep>,
    pub sacrifice_to_turn_up: bool,
    /// When `command` is `CastFaceDown`, `TurnFaceUp`, etc., retain the exact `NativePayment`
    /// metadata (e.g. restricted lots) alongside the command.
    pub payment: Option<NativePayment>,
}

/// Object-cost offer for an activated ability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationObjectOffer {
    pub steps: Vec<ObjectCostStep>,
    pub on_target: bool,
}

/// Engine-owned priority & mana-decision surface (Domain 1).
#[derive(Default, Clone)]
pub struct PrioritySurface {
    pub target_queries: Vec<std::sync::Arc<super::target_search::NativeTargetQuery>>,
    pub price_queries: BTreeMap<ObjectId, std::sync::Arc<super::prices::NativePriceQuery>>,
    pub has_any_legal_non_pass: bool,
    pub basic_commands: Vec<GameCommand>,
    pub land_plays: Vec<LegalLandPlay>,
    pub mana_sources: Vec<ManaSourceInfo>,
    pub castable_hand: Vec<ObjectId>,
    pub castable_spells: Vec<CastOffer>,
    pub activatable_abilities: Vec<(ObjectId, ActivatedAbilityKey)>,
    pub activation_offers: Vec<((ObjectId, ActivatedAbilityKey), CastOffer)>,
    pub object_cost_offers: BTreeMap<(ObjectId, ActivatedAbilityKey), ActivationObjectOffer>,
    pub unfunded_activations: BTreeSet<(ObjectId, ActivatedAbilityKey)>,
    pub power_offers: Vec<((ObjectId, ActivatedAbilityKey), PowerCostOffer)>,
    pub special_commands: Vec<GameCommand>,
    pub action_offers: Vec<ActionOffer>,
}

/// One mana ability option previewed for an atomic resolution/mid-resolution cast (Domain 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionCastManaOption {
    pub source: ObjectId,
    pub ability: ManaAbilityRef,
    pub chosen_color: Option<ManaType>,
    pub produces: Vec<(ManaType, u32)>,
}

/// Unified resolution / mid-resolution casting query (Domain 2).
/// Covers Impulse, Madness, Suspend, Rebound, Cascade, Miracle, Siege, FoundSpell,
/// MatchingHand, Commander, RevealedLibrary, TargetedGraveyard, ImmediateCast,
/// WhileSearchingLibrary, Split, and Adventure under the same session contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionCastQuery {
    pub chooser: SeatId,
    pub offer: ExileCastOffer,
    pub mana_options: Vec<ResolutionCastManaOption>,
    pub mana_spend_policy: crate::mana::ManaSpendPolicy,
}

/// Draft combat declaration submitted to `DecisionSession::query_combat_declaration` (Domain 3).
#[derive(Debug, Clone)]
pub enum CombatDeclarationDraft<'a> {
    Attackers {
        assignments: &'a [AttackDeclaration],
        bands: &'a [Vec<ObjectId>],
    },
    Blockers {
        assignments: &'a [BlockDeclaration],
    },
}

/// Explicit structured reason why a combat declaration cannot currently be submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatDeclarationReason {
    DuplicateAttacker(ObjectId),
    IllegalAttacker(ObjectId),
    IllegalDefender {
        attacker: ObjectId,
        defender: TargetRef,
    },
    AttackerCapExceeded {
        assigned: usize,
        maximum: usize,
    },
    DefenderCapExceeded {
        defender: TargetRef,
        assigned: usize,
        maximum: usize,
    },
    ForbiddenAttackParity {
        forbid_odd: bool,
        assigned: usize,
    },
    AttackRequirementUnsatisfied,
    BandInvalid {
        band_index: usize,
    },
    UnpayableCombatTax,
    DuplicateBlocker {
        blocker: ObjectId,
    },
    IllegalBlocker(ObjectId),
    IllegalBlockTarget {
        blocker: ObjectId,
        attacker: ObjectId,
    },
    BlockerCapExceeded {
        assigned: usize,
        maximum: usize,
    },
    AttackerBlockerCapExceeded {
        attacker: ObjectId,
        assigned: usize,
        maximum: usize,
    },
    MenaceDeficit {
        attacker: ObjectId,
        required: usize,
        assigned: usize,
    },
    StagedMinimumUnsatisfied {
        attacker: ObjectId,
    },
    BlockRequirementUnsatisfied,
}

/// Menace / group-minimum deficit for a single blocked attacker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenaceDeficit {
    pub attacker: ObjectId,
    pub required: usize,
    pub assigned: usize,
    pub missing: usize,
}

/// Banding evaluation result for an attackers declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandingValidation {
    pub valid: bool,
    pub band_count: usize,
    pub invalid_bands: Vec<usize>,
}

/// Remaining attacker/blocker caps after applying team staging and current draft.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RemainingCombatCaps {
    pub max_attackers: Option<usize>,
    pub max_blockers: Option<usize>,
    pub defender_limits: BTreeMap<TargetRef, usize>,
    pub blocker_limits: BTreeMap<ObjectId, usize>,
}

/// Accumulated combat tax summary for the evaluated declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatTaxSummary {
    pub generic: RulesInteger,
    pub white_phyrexian: RulesInteger,
    pub life: RulesInteger,
    pub extra_cost_count: usize,
    pub payable: bool,
}

impl Default for CombatTaxSummary {
    fn default() -> Self {
        Self {
            generic: 0.into(),
            white_phyrexian: 0.into(),
            life: 0.into(),
            extra_cost_count: 0,
            payable: true,
        }
    }
}

/// One legal attacker option exposed by structured combat queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalAttackerOption {
    pub attacker: ObjectId,
    pub defenders: Vec<TargetRef>,
    pub banding: bool,
    pub band_qualities: Vec<BandQuality>,
    pub bands_with_other: Vec<BandQuality>,
    pub required: bool,
    pub costs: BTreeMap<TargetRef, AttackCost>,
}

/// One legal blocker option exposed by structured combat queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalBlockerOption {
    pub blocker: ObjectId,
    pub attackers: Vec<ObjectId>,
    pub maximum_blocks: usize,
    pub required: bool,
    pub free_single_block: Option<ObjectId>,
}

/// Kind of active combat declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatDeclarationKind {
    Attackers,
    Blockers,
}

/// Structured engine-owned combat declaration query result (Domain 3a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatDeclarationQuery {
    pub kind: CombatDeclarationKind,
    pub chooser: SeatId,
    pub can_submit: bool,
    pub requires_declaration: bool,
    pub reasons: Vec<CombatDeclarationReason>,
    pub menace_deficits: Vec<MenaceDeficit>,
    pub banding: Option<BandingValidation>,
    pub remaining_caps: RemainingCombatCaps,
    pub taxes: CombatTaxSummary,
    pub legal_attackers: Vec<LegalAttackerOption>,
    pub legal_blockers: Vec<LegalBlockerOption>,
}

/// Authoritative combat damage/trample constraint for a single damage source (Domain 3b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatDamageSourceConstraint {
    pub source: ObjectId,
    pub power: RulesInteger,
    pub recipients: Vec<DamageRecipient>,
    pub single_recipient_only: bool,
    pub alternative: Option<UnblockedAssignment>,
    pub trample_lethal: BTreeMap<ObjectId, RulesInteger>,
}

/// Missing lethal damage on a blocker before trample damage can spill over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrampleDeficit {
    pub source: ObjectId,
    pub blocker: ObjectId,
    pub required: RulesInteger,
    pub assigned: RulesInteger,
    pub missing: RulesInteger,
}

/// Structured reason why a combat damage assignment draft is not legal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatDamageReason {
    InvalidAmount(ObjectId),
    IllegalSource(ObjectId),
    IllegalRecipient {
        source: ObjectId,
        recipient: DamageRecipient,
    },
    DuplicateAssignment {
        source: ObjectId,
        recipient: DamageRecipient,
    },
    IncorrectTotal {
        source: ObjectId,
        expected: RulesInteger,
        assigned: RulesInteger,
    },
    SingleRecipientOnlyViolation(ObjectId),
    MixedUnblockedAndOrdinaryRoute(ObjectId),
    InsufficientTrample {
        source: ObjectId,
        blocker: ObjectId,
        required: RulesInteger,
        assigned: RulesInteger,
    },
}

/// Draft validation summary for combat damage allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatDamageDraftValidation {
    pub can_submit: bool,
    pub assigned_totals: BTreeMap<ObjectId, RulesInteger>,
    pub remaining_damage: BTreeMap<ObjectId, RulesInteger>,
    pub trample_deficits: Vec<TrampleDeficit>,
    pub reasons: Vec<CombatDamageReason>,
}

/// Step-by-step evaluation of constrained target slots (Domain 1 / 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSlotStepQuery {
    pub complete: bool,
    pub can_submit: bool,
    pub legal_next_targets: Vec<TargetRef>,
    pub remaining_min: usize,
    pub remaining_max: usize,
}

/// Authoritative combat damage & trample allocation query result (Domain 3b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatDamageQuery {
    pub chooser: SeatId,
    pub sources: Vec<CombatDamageSourceConstraint>,
    pub suggested_assignments: Vec<crate::combat::CombatDamageAssignment>,
    pub draft: Option<CombatDamageDraftValidation>,
}

/// Top-level unified decision query result across all domains.
#[derive(Clone)]
pub enum LegalActionQuery {
    Priority(Box<PrioritySurface>),
    ManaPayment(Box<PrioritySurface>),
    ResolutionCast(Box<ResolutionCastQuery>),
    CombatDeclaration(Box<CombatDeclarationQuery>),
    CombatDamage(Box<CombatDamageQuery>),
    OtherDecision,
    Inactive,
}

/// Helper alias used internally for activation lookup results.
#[allow(dead_code)]
pub(crate) type ActivationContext<'a> = (
    &'a ObjectCharacteristics,
    &'a crate::activated::ActivatedAbility,
    crate::characteristics::ActivationTerms,
    SourceCost,
    EffectiveAbilityId,
    ActivatedAbilityId,
    Option<crate::characteristics::EffectInstanceKey>,
);

/// Helper for formatting face-down kind display strings consistently.
#[must_use]
pub fn face_down_kind_label(kind: FaceDownKind) -> &'static str {
    match kind {
        FaceDownKind::Disguise => "Disguise",
        _ => "Morph",
    }
}
