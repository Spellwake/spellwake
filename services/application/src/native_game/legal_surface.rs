//! Authoritative, sound full-zone priority `LegalActionSurface` and upgraded mana solver.
//!
//! Shared by Frontend UI projection (`projection.rs::populate_cast_offers`), live controller
//! views (`source_reader/view_runtime/controller.rs`), and the native AI runtime
//! (`ai_runtime/affordances.rs`).
//!
//! Scope:
//! - Every surfaced action is verified against the native rules engine (`NativeScope::propose`).
//! - Probes lands, spells, activated abilities, and special actions across ALL legal zones
//!   (hand, battlefield, graveyard, exile, command, library, emblems).
//! - Probe budgets limit the combinations examined. Absence of a witness does not prove
//!   that passing is the only legal action.
//! - Upgraded mana solver supports dual/multi-color lands, any-color producers, multi-mana
//!   producers, hybrid pips, Phyrexian pips, snow mana, X-cost calculation, and up to
//!   `MAX_CAST_BATCH_TAPS` (64) mana activations without ever double-tapping a permanent.
use super::*;
use crate::player_wire::{
    ManaColor, ManaSpend, PlayerAbilityKind, PlayerAction, PlayerCardType, PlayerCastFace,
    PlayerCastMode, PlayerCastResource, PlayerCommand, PlayerFaceDownKind, PlayerHandle,
    PlayerHybridSide, PlayerObject, PlayerObjectIdentity, PlayerPayment, PlayerSnapshot,
    PlayerTarget, PlayerZoneKind, RulesCount,
};
use spellwake_engine::{
    actions::TimingError,
    characteristics::{EvaluatedCharacteristics, KeywordAbility, ObjectCharacteristics},
    game::{DecisionReply, GameCommand, GameInput, RuleFrame},
    mana::{HybridAlternative, HybridSymbol, ManaCost, ManaType},
    program::{CardType, ExileAction, Program, Supertype},
    turn::TurnError,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq, Hash)]
struct TapCacheKey {
    source: String,
    ability: String,
    chosen_color: Option<ManaColor>,
}

type PostTapCacheMap = HashMap<Vec<TapCacheKey>, Option<Arc<GameState>>>;

thread_local! {
    static POST_TAP_CACHE: RefCell<Option<PostTapCacheMap>> = const { RefCell::new(None) };
}

struct PostTapCacheGuard {
    previous: Option<PostTapCacheMap>,
}

impl PostTapCacheGuard {
    fn enter() -> Self {
        let previous = POST_TAP_CACHE.with(|cell| cell.borrow_mut().replace(HashMap::new()));
        Self { previous }
    }
}

impl Drop for PostTapCacheGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        POST_TAP_CACHE.with(|cell| {
            *cell.borrow_mut() = previous;
        });
    }
}

/// Maximum number of mana activations supported in an atomic cast batch / auto-tap plan.
pub const MAX_CAST_BATCH_TAPS: usize = 64;

/// How one verified legal mana ability produces mana when activated.
#[derive(Clone, PartialEq, Eq)]
pub enum ManaProduction {
    /// Fixed mana bundle added directly to pool (e.g. Forest `{G}`, Sol Ring `{C}{C}`,
    /// bounce lands `{W}{U}`).
    Fixed(BTreeMap<ManaColor, u32>),
    /// Suspends on a `ManaColor` decision for `amount` mana of one chosen color from `colors`
    /// (e.g. Birds of Paradise, Command Tower, Mana Confluence, Gilded Lotus, ChooseColor duals).
    ChooseColor {
        amount: u32,
        colors: BTreeSet<ManaColor>,
    },
}

impl ManaProduction {
    /// Total mana units produced by one activation of this ability.
    pub fn total_amount(&self) -> u32 {
        match self {
            Self::Fixed(bundle) => bundle.values().copied().sum(),
            Self::ChooseColor { amount, .. } => *amount,
        }
    }

    /// Amount of `color` this activation can produce (if chosen for `ChooseColor`).
    pub fn amount_of(&self, color: ManaColor) -> u32 {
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

    /// Number of distinct colors this ability can produce (flexibility metric).
    pub fn flexibility(&self) -> usize {
        match self {
            Self::Fixed(bundle) => bundle.len(),
            Self::ChooseColor { colors, .. } => colors.len(),
        }
    }

    /// Primary single fixed color, if this ability only produces one color directly.
    pub fn single_fixed_color(&self) -> Option<ManaColor> {
        match self {
            Self::Fixed(bundle) if bundle.len() == 1 => bundle.keys().next().copied(),
            _ => None,
        }
    }
}

/// One verified legal untapped mana source on the viewer's battlefield.
#[derive(Clone, PartialEq, Eq)]
pub struct ManaSourceInfo {
    pub source: PlayerHandle,
    pub ability: PlayerHandle,
    /// Primary produced color if single-color fixed, or `None` for any-color / multi-color / choice.
    pub color: Option<ManaColor>,
    /// Exact engine-derived production profile (fixed bundle or choose-color).
    pub production: ManaProduction,
    pub is_creature: bool,
    pub is_snow: bool,
    /// True when activating this mana ability suspends on a `ManaColor` decision.
    pub needs_color_choice: bool,
}

impl ManaSourceInfo {
    /// Construct a simple single-color fixed mana source (1 mana of `color`).
    pub fn fixed_one(
        source: PlayerHandle,
        ability: PlayerHandle,
        color: ManaColor,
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

    /// Construct a fixed multi-mana bundle source (e.g. Sol Ring `{C}{C}`, bounce land `{W}{U}`).
    pub fn fixed_bundle(
        source: PlayerHandle,
        ability: PlayerHandle,
        bundle: BTreeMap<ManaColor, u32>,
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

    /// Construct a choose-color mana source (e.g. Birds of Paradise, Command Tower, duals, Gilded Lotus).
    pub fn choose_color(
        source: PlayerHandle,
        ability: PlayerHandle,
        amount: u32,
        colors: BTreeSet<ManaColor>,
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

    /// Total mana units produced by one activation.
    pub fn total_amount(&self) -> u32 {
        self.production.total_amount()
    }

    /// Amount of `color` this ability can produce.
    pub fn can_produce(&self, color: ManaColor) -> u32 {
        self.production.amount_of(color)
    }
}

/// One hybrid, twobrid, or Phyrexian pip in a mana cost.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HybridPip {
    /// `{W/U}` or `{C/W}` â€” pay with `first` or `second`.
    TwoColors(ManaColor, ManaColor),
    /// `{2/W}` â€” pay with `color` (`First`) or `{2}` generic (`Second`).
    TwoGenericOrColor(ManaColor),
    /// `{R/P}` â€” pay with `color` (`First`) or 2 life (`Second`).
    Phyrexian(ManaColor),
    /// `{G/U/P}` â€” pay with `first` (`First`), `second` (`Second`), or 2 life (`Third`).
    HybridPhyrexian(ManaColor, ManaColor),
}

/// Parsed mana cost supporting colored, colorless, generic, snow, hybrid, Phyrexian, and X pips.
#[derive(Default, Clone, PartialEq, Eq)]
pub struct ParsedManaCost {
    pub colored: BTreeMap<ManaColor, u32>,
    pub generic: u32,
    pub snow: u32,
    pub hybrid: Vec<HybridPip>,
    pub has_x: bool,
    pub x_count: u32,
}

impl ParsedManaCost {
    fn concrete_price(&self) -> ManaCost {
        ManaCost {
            generic: i64::from(self.generic).into(),
            required: self
                .colored
                .iter()
                .map(|(&color, &n)| (native_mana_color(color), i64::from(n).into()))
                .collect(),
        }
    }

    /// Parse standard Scryfall/Oracle mana cost strings such as `"{1}{R}"`, `"{W/U}{R/P}{S}"`,
    /// `"{X}{X}{G}"`, `"{2/B}"`, `"{G/U/P}"`.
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
                "W" => *out.colored.entry(ManaColor::White).or_insert(0) += 1,
                "U" => *out.colored.entry(ManaColor::Blue).or_insert(0) += 1,
                "B" => *out.colored.entry(ManaColor::Black).or_insert(0) += 1,
                "R" => *out.colored.entry(ManaColor::Red).or_insert(0) += 1,
                "G" => *out.colored.entry(ManaColor::Green).or_insert(0) += 1,
                "C" => *out.colored.entry(ManaColor::Colourless).or_insert(0) += 1,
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

    /// Build a `ParsedManaCost` directly from native engine `ManaCost` + hybrid symbols + X count.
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
                *out.colored.entry(wire_mana_color(mana_type)).or_insert(0) += n;
            }
        }
        // In the native engine, `hybrid_symbols` have their `first` color already included
        // in `cost.required`. Extract them back into `out.hybrid` so the solver can choose
        // any legal side cleanly.
        for sym in hybrids {
            let first = wire_mana_color(sym.first);
            if let Some(entry) = out.colored.get_mut(&first) {
                if *entry > 1 {
                    *entry -= 1;
                } else {
                    out.colored.remove(&first);
                }
            }
            let pip = match sym.alternative {
                HybridAlternative::Mana(second) => {
                    HybridPip::TwoColors(first, wire_mana_color(second))
                }
                HybridAlternative::TwoGeneric => HybridPip::TwoGenericOrColor(first),
                HybridAlternative::TwoLife => HybridPip::Phyrexian(first),
                HybridAlternative::ManaOrTwoLife(second) => {
                    HybridPip::HybridPhyrexian(first, wire_mana_color(second))
                }
            };
            out.hybrid.push(pip);
        }
        out
    }

    /// Return a concrete cost with `X = chosen_x` substituted into `generic`.
    pub fn with_x(&self, chosen_x: u32) -> Self {
        let mut copy = self.clone();
        copy.generic = copy
            .generic
            .saturating_add(chosen_x.saturating_mul(copy.x_count));
        copy.has_x = false;
        copy.x_count = 0;
        copy
    }

    /// Return a copy with `extra` generic mana added (e.g. commander tax).
    pub fn with_extra_generic(&self, extra: u32) -> Self {
        let mut copy = self.clone();
        copy.generic = copy.generic.saturating_add(extra);
        copy
    }

    /// Return a copy with another concrete mana cost added (e.g. optional mana extra cast cost).
    pub fn with_extra_cost(&self, extra: &Self) -> Self {
        let mut copy = self.clone();
        copy.generic = copy.generic.saturating_add(extra.generic);
        copy.snow = copy.snow.saturating_add(extra.snow);
        for (&color, &amt) in &extra.colored {
            *copy.colored.entry(color).or_insert(0) += amt;
        }
        copy.hybrid.extend(extra.hybrid.iter().cloned());
        copy
    }

    /// Render this concrete mana cost as standard `{2}{R}{G}` mana symbol notation.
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
            (ManaColor::White, "{W}"),
            (ManaColor::Blue, "{U}"),
            (ManaColor::Black, "{B}"),
            (ManaColor::Red, "{R}"),
            (ManaColor::Green, "{G}"),
            (ManaColor::Colourless, "{C}"),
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
            let sym = |c: ManaColor| match c {
                ManaColor::White => 'W',
                ManaColor::Blue => 'U',
                ManaColor::Black => 'B',
                ManaColor::Red => 'R',
                ManaColor::Green => 'G',
                ManaColor::Colourless => 'C',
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

    /// Minimum total mana pips (counting Phyrexian pips as 0 mana minimum, others as 1).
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

fn parse_single_color(s: &str) -> Option<ManaColor> {
    match s {
        "W" => Some(ManaColor::White),
        "U" => Some(ManaColor::Blue),
        "B" => Some(ManaColor::Black),
        "R" => Some(ManaColor::Red),
        "G" => Some(ManaColor::Green),
        "C" => Some(ManaColor::Colourless),
        _ => None,
    }
}

fn parse_hybrid_symbol(sym: &str) -> Option<HybridPip> {
    let parts: Vec<&str> = sym.split('/').collect();
    match parts.as_slice() {
        ["2", c] => Some(HybridPip::TwoGenericOrColor(parse_single_color(c)?)),
        [c, "2"] => Some(HybridPip::TwoGenericOrColor(parse_single_color(c)?)),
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

pub use crate::player_wire::PlayerManaTap as PlannedTap;

/// Complete solved mana plan: ordered mana taps, exact `PlayerPayment`, and hybrid choices.
#[derive(Clone, PartialEq, Eq)]
pub struct ManaPlan {
    pub taps: Vec<PlannedTap>,
    pub payment: PlayerPayment,
    pub hybrid_choices: Vec<PlayerHybridSide>,
    pub requires_color_choice: bool,
}

impl ManaPlan {
    /// Empty zero-mana plan.
    pub fn free() -> Self {
        Self {
            taps: Vec::new(),
            payment: empty_payment(),
            hybrid_choices: Vec::new(),
            requires_color_choice: false,
        }
    }

    /// Plain `PlayerAction::ActivateMana` sequence for callers that emit cast batches.
    pub fn tap_actions(&self) -> Vec<PlayerAction> {
        self.taps
            .iter()
            .map(|t| PlayerAction::ActivateMana {
                source: t.source.clone(),
                ability: t.ability.clone(),
            })
            .collect()
    }

    /// Deduplicated permanent handles tapped by this plan.
    pub fn pay_source_handles(&self) -> Vec<PlayerHandle> {
        let mut seen = BTreeSet::new();
        self.taps
            .iter()
            .filter(|t| seen.insert(t.source.clone()))
            .map(|t| t.source.clone())
            .collect()
    }
}

/// One verified legal land play in any zone.
#[derive(Clone, PartialEq, Eq)]
pub struct LegalLandPlay {
    pub source: PlayerHandle,
    pub zone: PlayerZoneKind,
    pub action: PlayerAction,
}

/// One spell verified legal to cast right now (from any zone), with verified legal targets
/// and automatic payment plan.
#[derive(Clone)]
pub struct CastableSpell {
    pub target_query: Option<u32>,
    pub target_plans: Vec<TargetPlan>,
    pub source: PlayerHandle,
    pub zone: PlayerZoneKind,
    pub untargeted: bool,
    pub legal_targets: Vec<PlayerTarget>,
    /// Printed mana cost text, empty when free.
    pub cost_text: String,
    /// Mana-source object handles an automatic payment plan would tap.
    pub pay_sources: Vec<PlayerHandle>,
    /// Exact activation and optional color for each automatic tap.
    pub taps: Vec<PlannedTap>,
    /// Exact `PlayerPayment` required after tapping `pay_sources`.
    pub payment: Option<PlayerPayment>,
    /// Verified printed modes for modal spells.
    pub modes: Option<Vec<crate::player_wire::PlayerCastModeOffer>>,
    /// Number of modes that must be chosen (1 when `None`).
    pub choose: Option<u8>,
    /// Verified legal kicker / multikicker cast variants, when affordable.
    pub kicker_options: Option<Vec<crate::player_wire::PlayerCastKickerOffer>>,
    /// Verified legal X values for an X-cost spell, ordered ascending.
    pub x_choices: Option<Vec<crate::player_wire::PlayerCastXOffer>>,
    /// Ordered target slots for a multi-target spell (e.g. Bite Down, Searing Blaze).
    pub slots: Option<Vec<crate::player_wire::PlayerCastSlotOffer>>,
    /// True when `slots` submits `slotTargets`; false submits `fixedTargets`.
    pub use_slot_targets: bool,
    /// Verified legal additional-cost / resource-backed cast variants (sacrifice, discard, Delve).
    pub cost_options: Option<Vec<crate::player_wire::PlayerCastCostOption>>,
    /// Eligible resources for an additional cost of exactly X objects.
    pub x_resources: Vec<PlayerCastResource>,
    /// Verified default cast resources for single-variant resource casts.
    pub resources: Vec<PlayerCastResource>,
    /// Representative verified legal `PlayerAction` (useful for complex casts like X/modal/split/face-down).
    pub sample_action: Option<PlayerAction>,
}

/// An entire price remains tied to its target domains and the taps that
/// produced them. AI and client submissions both receive native validation.
pub(crate) struct OrderedPrice<'a> {
    pub action: PlayerAction,
    pub candidates: &'a [PlayerHandle],
    pub x_resources: &'a [PlayerCastResource],
    pub taps: &'a [PlannedTap],
    pub slots: &'a [crate::player_wire::PlayerCastSlotOffer],
}

pub(crate) struct ScalarXPrice<'a> {
    pub x: u32,
    pub cost: &'a str,
    pub targets: &'a [PlayerTarget],
    pub payment: &'a Option<PlayerPayment>,
    pub taps: &'a [PlannedTap],
}

impl CastableSpell {
    pub(crate) fn scalar_x_prices(&self) -> Option<Vec<ScalarXPrice<'_>>> {
        let choices = self.x_choices.as_ref()?;
        // A single, invariant recipient list uses the existing sample.
        if self.cost_options.is_none()
            && choices
                .windows(2)
                .all(|pair| pair[0].targets == pair[1].targets)
        {
            return None;
        }
        if !self.resources.is_empty()
            || !self.x_resources.is_empty()
            || !matches!(
                &self.sample_action,
                Some(PlayerAction::CastWithResources {
                    target: Some(_),
                    ..
                })
            )
            || choices.iter().any(|p| {
                !p.hybrid_choices.is_empty() || p.slots.is_some() || !p.target_plans.is_empty()
            })
        {
            return None;
        }
        let mut prices = Vec::new();
        for p in choices {
            prices.push(ScalarXPrice {
                x: p.x,
                cost: &p.cost,
                targets: p.targets.as_deref()?,
                payment: &p.payment,
                taps: &p.taps,
            });
        }
        for p in self.cost_options.iter().flatten() {
            if p.intent.is_some()
                || p.adventure
                || p.face.is_some()
                || p.use_alternative
                || p.gift_recipient_seat_id.is_some()
                || !p.resources.is_empty()
                || !p.additional.is_empty()
                || !p.hybrid_choices.is_empty()
                || p.slots.is_some()
                || !p.target_plans.is_empty()
                || !p.mode_slots.is_empty()
            {
                return None;
            }
            prices.push(ScalarXPrice {
                x: p.x?,
                cost: &p.cost,
                targets: p.targets.as_deref()?,
                payment: &p.payment,
                taps: &p.taps,
            });
        }
        Some(prices)
    }

    /// Scalar and flat target choices whose only announcement difference
    /// is the set of recipients and its resulting payment.
    pub(crate) fn target_prices(&self) -> Option<&[crate::player_wire::PlayerCastCostOption]> {
        let options = self.cost_options.as_deref()?;
        let scalar = matches!(self.sample_action, Some(PlayerAction::CastTargeted { .. }));
        (options.len() >= 2
            && options.iter().all(|option| {
                option.resources.is_empty()
                    && option.additional.is_empty()
                    && option.intent.is_none()
                    && option.hybrid_choices.is_empty()
                    && option.x.is_none()
                    && option.face.is_none()
                    && !option.adventure
                    && !option.use_alternative
                    && option.gift_recipient_seat_id.is_none()
                    && option.mode_slots.is_empty()
                    && !option.use_slot_targets
                    && option.target_query.is_none()
                    && option.target_plans.is_empty()
                    && if scalar {
                        option.targets.is_some() && option.slots.is_none()
                    } else {
                        option.slots.as_ref().is_some_and(|slots| {
                            !slots.is_empty()
                                && slots.iter().all(|slot| {
                                    slot.group == Some(0)
                                        && slot.division.is_none()
                                        && slot.tuples.is_empty()
                                        && slot.targets == slots[0].targets
                                })
                        })
                    }
            }))
        .then_some(options)
    }

    pub(crate) fn ordered_prices(&self) -> Vec<OrderedPrice<'_>> {
        let mut out = Vec::new();
        let Some(sample @ PlayerAction::CastWithResources { .. }) = self.sample_action.as_ref()
        else {
            return out;
        };
        let fixed = |slots: &[crate::player_wire::PlayerCastSlotOffer]| {
            slots.len() >= 2
                && slots.iter().enumerate().all(|(i, s)| {
                    s.group.map(usize::from) == Some(i)
                        && s.division.is_none()
                        && s.minimum.is_none()
                        && s.maximum.is_none()
                })
        };
        if let Some(prices) = &self.cost_options {
            for price in prices {
                let Some(slots) = price.slots.as_deref().filter(|s| fixed(s)) else {
                    continue;
                };
                if !price.use_slot_targets
                    || !price.mode_slots.is_empty()
                    || !price.target_plans.is_empty()
                {
                    continue;
                }
                let action = PlayerAction::CastWithResources {
                    adventure: price.adventure,
                    face: price.face,
                    hybrid_choices: price.hybrid_choices.clone(),
                    fixed_targets: vec![],
                    permanent_targets: vec![],
                    slot_targets: vec![],
                    target_division: vec![],
                    chosen_x: price
                        .x
                        .and_then(|x| RulesCount::try_from(x.to_string()).ok()),
                    modes: vec![],
                    use_alternative: price.use_alternative,
                    additional: price.additional.clone(),
                    intent: price.intent.clone(),
                    gift_recipient_seat_id: price.gift_recipient_seat_id,
                    sticker_kicker: false,
                    source: self.source.clone(),
                    target: None,
                    payment: price.payment.clone(),
                    resources: price.resources.clone(),
                };
                out.push(OrderedPrice {
                    action,
                    candidates: &price.candidates,
                    x_resources: &[],
                    taps: &price.taps,
                    slots,
                });
            }
        }
        // A paid option can coexist with ordinary X quotes. Both are
        // actionable and keep their own target rows and tap plans.
        if let Some(choices) = &self.x_choices {
            for price in choices {
                let Some(slots) = price.slots.as_deref().filter(|s| fixed(s)) else {
                    continue;
                };
                if !price.use_slot_targets || !price.target_plans.is_empty() {
                    continue;
                }
                let mut action = sample.clone();
                if let PlayerAction::CastWithResources {
                    chosen_x,
                    payment,
                    resources,
                    hybrid_choices,
                    ..
                } = &mut action
                {
                    *chosen_x = RulesCount::try_from(price.x.to_string()).ok();
                    payment.clone_from(&price.payment);
                    hybrid_choices.clone_from(&price.hybrid_choices);
                    if !self.x_resources.is_empty() {
                        *resources = self
                            .x_resources
                            .iter()
                            .take(price.x as usize)
                            .cloned()
                            .collect();
                    }
                }
                out.push(OrderedPrice {
                    action,
                    candidates: &[],
                    x_resources: &self.x_resources,
                    taps: &price.taps,
                    slots,
                });
            }
        } else if self.cost_options.is_none()
            && self.use_slot_targets
            && self.target_plans.is_empty()
            && let Some(slots) = self.slots.as_deref().filter(|s| fixed(s))
        {
            out.push(OrderedPrice {
                action: sample.clone(),
                candidates: &[],
                x_resources: &[],
                taps: &self.taps,
                slots,
            });
        }
        out
    }
}

#[derive(Clone)]
pub struct ActivationObjectOffer {
    pub steps: Vec<crate::player_wire::PlayerObjectCostStep>,
    pub on_target: bool,
}

/// Authoritative, sound full-zone legal priority action surface computed on one `NativeScope`.
#[derive(Default, Clone)]
pub struct LegalActionSurface {
    pub(crate) target_queries: Vec<std::sync::Arc<target_search::TargetQuery>>,
    pub(crate) price_queries: prices::Registry,
    /// True when a land, spell, non-mana activation or explicit special action was verified.
    pub has_any_legal_non_pass: bool,
    /// Legal land plays and `ActivateMana` basic actions (compatible with `compact_prompt`).
    pub basic_actions: Vec<PlayerAction>,
    /// All verified legal land plays across all zones (including entry-color and entry-reveal).
    pub land_plays: Vec<LegalLandPlay>,
    /// Verified untapped mana sources annotated with exact production, creature, and snow flags.
    pub mana_sources: Vec<ManaSourceInfo>,
    /// Hand object handles verified legal to cast right now.
    pub castable_hand: Vec<PlayerHandle>,
    /// Detailed castable spells across ALL legal zones (hand, graveyard, exile, command, library).
    pub castable_spells: Vec<CastableSpell>,
    /// Non-mana activated abilities `(source, ability)` across ALL zones verified legal right now.
    pub activatable_abilities: Vec<(PlayerHandle, PlayerHandle)>,
    /// Standard activation plans retained from the same successful probe.
    pub activation_offers: Vec<(PlayerHandle, crate::player_wire::PlayerCastOffer)>,
    pub object_cost_offers: BTreeMap<PlayerHandle, ActivationObjectOffer>,
    /// Every possible payment was explicitly rejected with no mana available.
    pub unfunded_activations: BTreeSet<PlayerHandle>,
    pub power_offers: Vec<(PlayerHandle, crate::player_wire::PlayerPowerCost)>,
    /// Verified legal special actions & complex activations (Foretell, Plot, Suspend, Cycle,
    /// Ninjutsu, Transmute, TurnFaceUp, CastFaceDown, Crew/Saddle/Station, CostObjects, Emblems).
    pub special_actions: Vec<PlayerAction>,
    pub action_offers: Vec<crate::player_wire::PlayerActionOffer>,
}

impl LegalActionSurface {
    /// Aggregate currently available mana (pool + verified untapped mana sources) by color.
    /// Counts each permanent at most once (using its highest-yield ability if it has multiple).
    pub fn available_mana_counts(&self, snapshot: &PlayerSnapshot) -> BTreeMap<&'static str, u32> {
        let mut counts = BTreeMap::new();
        for (color, amt) in current_mana_pool(snapshot) {
            if amt > 0 {
                *counts.entry(mana_color_name(color)).or_insert(0) += amt;
            }
        }
        // Group abilities by permanent so dual lands with two abilities aren't double-counted.
        let mut per_permanent: HashMap<&str, Vec<&ManaSourceInfo>> = HashMap::new();
        for src in &self.mana_sources {
            per_permanent
                .entry(src.source.as_str())
                .or_default()
                .push(src);
        }
        for abilities in per_permanent.values() {
            if abilities.len() == 1 {
                let src = abilities[0];
                match &src.production {
                    ManaProduction::Fixed(bundle) => {
                        for (&c, &amt) in bundle {
                            if amt > 0 {
                                *counts.entry(mana_color_name(c)).or_insert(0) += amt;
                            }
                        }
                    }
                    ManaProduction::ChooseColor { amount, .. } => {
                        if *amount > 0 {
                            *counts.entry("any").or_insert(0) += *amount;
                        }
                    }
                }
            } else {
                let best_yield = abilities
                    .iter()
                    .map(|a| a.total_amount())
                    .max()
                    .unwrap_or(1);
                if best_yield > 0 {
                    *counts.entry("any").or_insert(0) += best_yield;
                }
            }
        }
        counts
    }
}

/// Extract viewer's current mana pool from a `PlayerSnapshot`.
pub fn current_mana_pool(snapshot: &PlayerSnapshot) -> BTreeMap<ManaColor, u32> {
    let mut pool = BTreeMap::new();
    if let Some(me) = snapshot
        .players
        .iter()
        .find(|p| p.seat_id == snapshot.viewer_seat_id)
    {
        for entry in &me.mana_pool {
            let amt: u32 = String::from(entry.amount.clone()).parse().unwrap_or(0);
            if amt > 0 {
                *pool.entry(entry.color).or_insert(0) += amt;
            }
        }
    }
    pool
}

/// Human-readable lowercase color name for compact AI summaries.
pub const fn mana_color_name(color: ManaColor) -> &'static str {
    match color {
        ManaColor::White => "white",
        ManaColor::Blue => "blue",
        ManaColor::Black => "black",
        ManaColor::Red => "red",
        ManaColor::Green => "green",
        ManaColor::Colourless => "colourless",
    }
}

pub(super) fn wire_mana_color(color: ManaType) -> ManaColor {
    match color {
        ManaType::White => ManaColor::White,
        ManaType::Blue => ManaColor::Blue,
        ManaType::Black => ManaColor::Black,
        ManaType::Red => ManaColor::Red,
        ManaType::Green => ManaColor::Green,
        ManaType::Colourless => ManaColor::Colourless,
    }
}

fn native_mana_color(color: ManaColor) -> ManaType {
    match color {
        ManaColor::White => ManaType::White,
        ManaColor::Blue => ManaType::Blue,
        ManaColor::Black => ManaType::Black,
        ManaColor::Red => ManaType::Red,
        ManaColor::Green => ManaType::Green,
        ManaColor::Colourless => ManaType::Colourless,
    }
}

pub(super) fn rules_int_to_u32(val: &spellwake_contracts::RulesInteger) -> u32 {
    String::from(val.clone()).parse::<u32>().unwrap_or(0)
}

fn empty_payment() -> PlayerPayment {
    PlayerPayment {
        from_lots: BTreeMap::new(),
        graveyard_permission: None,
        use_granted_flashback: false,
        exile_cast_type: None,
        alternative_cost_source: None,
        spend: Vec::new(),
        restricted_mana: Vec::new(),
    }
}

fn build_spend_vec(spend: BTreeMap<ManaColor, u32>) -> Option<Vec<ManaSpend>> {
    spend
        .into_iter()
        .filter(|(_, amt)| *amt > 0)
        .map(|(color, amt)| {
            Some(ManaSpend {
                color,
                amount: RulesCount::try_from(amt.to_string()).ok()?,
            })
        })
        .collect()
}

/// Build a `PlayerPayment` from an already-floating mana pool for a concrete or hybrid `cost`.
pub fn build_payment_from_pool(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaColor, u32>,
) -> Option<PlayerPayment> {
    let mut concrete = cost.clone();
    // Floating pool does not track snow provenance; treat `{S}` as generic from pool.
    concrete.generic = concrete.generic.saturating_add(concrete.snow);
    concrete.snow = 0;
    solve_mana_plan_from_pool(&concrete, pool, &[]).map(|plan| plan.payment)
}

/// Solve an optimal `ManaPlan` (lands before mana creatures, least-flexible sources first,
/// non-snow before snow for non-snow costs, fixed before color-choice, never double-tapping a
/// permanent) to pay `cost` from `snapshot`'s current mana pool and `mana_sources`.
///
/// Supports dual/multi-color lands, any-color producers, multi-mana producers, hybrid pips,
/// Phyrexian pips, snow pips, and up to `MAX_CAST_BATCH_TAPS` (64) taps.
fn allowed_wire_payers(
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    pip: ManaColor,
) -> Vec<ManaColor> {
    if policy.is_default() {
        return vec![pip];
    }
    policy
        .allowed_payers(native_mana_color(pip))
        .into_iter()
        .map(wire_mana_color)
        .collect()
}

pub fn solve_mana_plan(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    mana_plans(cost, snapshot, mana_sources).into_iter().next()
}

fn solve_mana_plan_checked_with_policy(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    mana_plans_checked_with_policy(cost, snapshot, mana_sources, policy, overflow)
        .into_iter()
        .next()
}

fn solve_mana_plan_scoped(
    scope: &NativeScope<'_>,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    let policy = scope
        .source
        .execution()
        .general_mana_spend_policy(scope.binding.actor);
    solve_mana_plan_scoped_with_policy(scope, cost, snapshot, mana_sources, &policy)
}

fn solve_mana_plan_scoped_with_policy(
    scope: &NativeScope<'_>,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> Option<ManaPlan> {
    let mut overflow = false;
    let plan =
        solve_mana_plan_checked_with_policy(cost, snapshot, mana_sources, policy, &mut overflow);
    if overflow && let Some(error) = &scope.probe_error {
        error.get_or_init(|| NativeBridgeError::TargetCapacity);
    }
    plan
}

/// The pool includes restricted amounts. Reserve exact rows in the proposed
/// payment and let the engine check them against the announced spell/ability.
/// A rejected row must never shadow a legal alternative of the same colour.
fn mana_plans_checked(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
    overflow: &mut bool,
) -> Vec<ManaPlan> {
    mana_plans_checked_with_policy(
        cost,
        snapshot,
        sources,
        &spellwake_engine::mana::ManaSpendPolicy::default(),
        overflow,
    )
}

fn mana_plans_checked_with_policy(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Vec<ManaPlan> {
    let free = current_mana_pool(snapshot);
    let rows = snapshot
        .players
        .iter()
        .find(|p| p.seat_id == snapshot.viewer_seat_id)
        .map(|p| p.restricted_mana.as_slice())
        .unwrap_or_default();
    plans_from_lots_checked_with_policy(cost, free, rows, sources, policy, overflow)
}

fn mana_plans(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    let mut ignored = false;
    mana_plans_checked(cost, snapshot, sources, &mut ignored)
}

/// The tap preview is already cached for validating the action. Reuse its
/// actual restricted lots instead of assuming all tapped mana is fungible.
enum PlanRestrictedTarget<'a> {
    Spell {
        object: spellwake_engine::object_identity::ObjectId,
        flags: spellwake_engine::effects::SpellRestrictedSpendFlags,
    },
    Activation {
        current: &'a spellwake_engine::characteristics::ObjectCharacteristics,
        selected: &'a spellwake_engine::activated::ActivatedAbility,
        terms: &'a spellwake_engine::characteristics::ActivationTerms,
        has_x: bool,
    },
    General,
}

fn action_mana_plans_checked(
    scope: &NativeScope<'_>,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> (Vec<ManaPlan>, bool) {
    let policy = scope
        .source
        .execution()
        .general_mana_spend_policy(scope.binding.actor);
    action_mana_plans_inner(
        scope,
        PlanRestrictedTarget::General,
        &policy,
        cost,
        snapshot,
        sources,
    )
}

#[allow(clippy::too_many_arguments)]
fn activation_mana_plans_checked<'a>(
    scope: &NativeScope<'_>,
    source_handle: &PlayerHandle,
    activation_data: Option<&'a (
        &'a spellwake_engine::characteristics::ObjectCharacteristics,
        &'a spellwake_engine::activated::ActivatedAbility,
        spellwake_engine::characteristics::ActivationTerms,
    )>,
    has_x: bool,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> (Vec<ManaPlan>, bool) {
    let game = scope.source.execution();
    let policy = scope
        .object(source_handle)
        .ok()
        .map(|id| game.activation_mana_spend_policy(scope.binding.actor, id))
        .unwrap_or_else(|| game.general_mana_spend_policy(scope.binding.actor));
    let target = activation_data
        .map(
            |(current, selected, terms)| PlanRestrictedTarget::Activation {
                current,
                selected,
                terms,
                has_x,
            },
        )
        .unwrap_or(PlanRestrictedTarget::General);
    action_mana_plans_inner(scope, target, &policy, cost, snapshot, sources)
}

pub(super) fn additional_cost_is_kicked(program: &Program, index: usize) -> bool {
    use spellwake_engine::program::AdditionalCastCost;
    program
        .additional_cast_costs
        .get(index)
        .is_some_and(|ability| {
            !matches!(
                ability,
                AdditionalCastCost::Buyback(_)
                    | AdditionalCastCost::BuybackExtra { .. }
                    | AdditionalCastCost::Replicate(_)
                    | AdditionalCastCost::ReplicateExtra { .. }
                    | AdditionalCastCost::Entwine(_)
                    | AdditionalCastCost::EntwineExtra { .. }
            )
        })
}

fn spell_mana_plans(
    scope: &NativeScope<'_>,
    object: &PlayerHandle,
    cast_with_flashback: bool,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    spell_mana_plans_with_flags(
        scope,
        object,
        spellwake_engine::effects::SpellRestrictedSpendFlags {
            flashback: cast_with_flashback,
            ..Default::default()
        },
        cost,
        snapshot,
        sources,
    )
}

fn spell_mana_plans_with_flags(
    scope: &NativeScope<'_>,
    object: &PlayerHandle,
    flags: spellwake_engine::effects::SpellRestrictedSpendFlags,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    let game = scope.source.execution();
    let spell = scope.object(object).ok();
    let policy = spell
        .map(|id| game.cast_mana_spend_policy(scope.binding.actor, id))
        .unwrap_or_else(|| game.general_mana_spend_policy(scope.binding.actor));
    let target = spell
        .map(|object| PlanRestrictedTarget::Spell { object, flags })
        .unwrap_or(PlanRestrictedTarget::General);
    let (out, overflow) = action_mana_plans_inner(scope, target, &policy, cost, snapshot, sources);
    if out.is_empty()
        && overflow
        && let Some(error) = &scope.probe_error
    {
        error.get_or_init(|| NativeBridgeError::TargetCapacity);
    }
    out
}

fn project_restricted_lots(
    scope: &NativeScope<'_>,
    game: &spellwake_engine::effects::EffectWindow,
    lots: &[spellwake_engine::mana::RestrictedManaSpend],
) -> Option<Vec<crate::player_wire::PlayerRestrictedManaSpend>> {
    lots.iter()
        .map(|lot| {
            super::projection::project_restricted_mana_spend(
                lot.mana_type,
                &lot.restriction,
                &lot.amount,
                game.creature_vocabulary(),
                |seat| {
                    scope
                        .binding
                        .seats
                        .iter()
                        .find(|entry| entry.native_seat == seat)
                        .map(|entry| entry.seat_id)
                        .ok_or(super::projection::NativeProjectionError::MissingNativeValue)
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .ok()
}

fn action_mana_plans_inner(
    scope: &NativeScope<'_>,
    target: PlanRestrictedTarget<'_>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> (Vec<ManaPlan>, bool) {
    let mut out = Vec::new();
    let mut overflow = false;
    let mut alternatives: BTreeSet<BTreeSet<(PlayerHandle, PlayerHandle)>> = BTreeSet::new();
    let mut known_incompatible: BTreeSet<(PlayerHandle, PlayerHandle)> = BTreeSet::new();
    let actor = scope.binding.actor;
    let concrete = cost.concrete_price();
    let compatible_for = |game: &spellwake_engine::effects::EffectWindow| match target {
        PlanRestrictedTarget::Spell { object, flags } => game
            .spell_compatible_restricted_lots(actor, object, &concrete, flags)
            .ok()
            .and_then(|lots| project_restricted_lots(scope, game, &lots)),
        PlanRestrictedTarget::Activation {
            current,
            selected,
            terms,
            has_x,
        } => {
            let lots = game.activation_compatible_restricted_lots(
                actor, current, selected, terms, &concrete, has_x,
            );
            project_restricted_lots(scope, game, &lots)
        }
        PlanRestrictedTarget::General => None,
    };
    let base_game = scope.source.execution();
    let base_unrestricted: [spellwake_contracts::RulesInteger; 6] = std::array::from_fn(|i| {
        base_game.unrestricted_mana(actor, spellwake_engine::mana::ManaType::ALL[i])
    });
    let compatible_initial = compatible_for(base_game);
    // Every fallback has to pass through the same post-tap pricing step.
    // A second restrictive land may replace the first one, even with the
    // same colour and amount. Permanently eliminate individual `(source, ability)`
    // mana abilities proven to emit only incompatible restricted mana so O(N)
    // incompatible rocks never trigger 2^N BFS blowup while preserving
    // unrestricted abilities on multi-ability lands (e.g. Cavern of Souls,
    // Delighted Halfling, or Chromatic Lantern grants).
    let mut queue: std::collections::VecDeque<BTreeSet<(PlayerHandle, PlayerHandle)>> =
        std::collections::VecDeque::from([BTreeSet::new()]);
    while let Some(excluded) = queue.pop_front() {
        let remaining = sources
            .iter()
            .filter(|s| {
                let key = (s.source.clone(), s.ability.clone());
                !excluded.contains(&key) && !known_incompatible.contains(&key)
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut candidate_plans = Vec::new();
        if let Some(compat) = &compatible_initial {
            let mut free = current_mana_pool(snapshot);
            if let Some(player) = snapshot
                .players
                .iter()
                .find(|p| p.seat_id == snapshot.viewer_seat_id)
            {
                for row in &player.restricted_mana {
                    let amt = String::from(row.amount.clone())
                        .parse::<u32>()
                        .unwrap_or(u32::MAX);
                    let entry = free.entry(row.color).or_default();
                    *entry = entry.saturating_sub(amt);
                }
            }
            for row in compat {
                let amt = String::from(row.amount.clone())
                    .parse::<u32>()
                    .unwrap_or(u32::MAX);
                let entry = free.entry(row.color).or_default();
                *entry = entry.saturating_add(amt);
            }
            candidate_plans.extend(plans_from_lots_checked_with_policy(
                cost,
                free,
                compat,
                &remaining,
                policy,
                &mut overflow,
            ));
        } else {
            candidate_plans.extend(mana_plans_checked_with_policy(
                cost,
                snapshot,
                &remaining,
                policy,
                &mut overflow,
            ));
        }
        for plan in candidate_plans {
            if out.contains(&plan) {
                continue;
            }
            if plan.taps.is_empty() {
                out.push(plan);
                continue;
            }
            let mut newly_incompatible = false;
            if let Some(post) = resolve_post_tap_state(scope, &plan.taps) {
                let game = post.execution();
                if game.restricted_mana() == base_game.restricted_mana() {
                    out.push(plan);
                    continue;
                }
                if let Some(compat) = compatible_for(game) {
                    let mut post_pool = native_actor_pool(&post, actor);
                    for ((seat, color, _), n) in game.restricted_mana() {
                        if *seat == actor && n.is_positive() {
                            let amt = String::from(n.clone()).parse::<u32>().unwrap_or(u32::MAX);
                            let entry = post_pool.entry(wire_mana_color(*color)).or_default();
                            *entry = entry.saturating_sub(amt);
                        }
                    }
                    for row in &compat {
                        let amt = String::from(row.amount.clone())
                            .parse::<u32>()
                            .unwrap_or(u32::MAX);
                        let entry = post_pool.entry(row.color).or_default();
                        *entry = entry.saturating_add(amt);
                    }
                    let mut added_plan = false;
                    for mut priced in
                        plans_from_lots_with_policy(cost, post_pool, &compat, &[], policy)
                    {
                        priced.taps.clone_from(&plan.taps);
                        priced.requires_color_choice = plan.requires_color_choice;
                        if !out.contains(&priced) {
                            out.push(priced);
                            added_plan = true;
                        }
                    }
                    if !added_plan {
                        for tap in &plan.taps {
                            let tap_key = (tap.source.clone(), tap.ability.clone());
                            if known_incompatible.contains(&tap_key) {
                                continue;
                            }
                            if let Some(single) =
                                resolve_post_tap_state(scope, std::slice::from_ref(tap))
                            {
                                let sg = single.execution();
                                let same_unrestricted = (0..6).all(|i| {
                                    sg.unrestricted_mana(
                                        actor,
                                        spellwake_engine::mana::ManaType::ALL[i],
                                    ) == base_unrestricted[i]
                                });
                                if same_unrestricted
                                    && sg.restricted_mana() != base_game.restricted_mana()
                                    && compatible_for(sg) == compatible_initial
                                {
                                    known_incompatible.insert(tap_key);
                                    newly_incompatible = true;
                                }
                            }
                        }
                    }
                } else if matches!(target, PlanRestrictedTarget::General) {
                    let rows = game
                        .restricted_mana()
                        .iter()
                        .filter(|((seat, _, _), n)| *seat == actor && n.is_positive())
                        .map(|((_, kind, rule), n)| {
                            super::projection::project_restricted_mana_spend(
                                *kind,
                                rule,
                                n,
                                game.creature_vocabulary(),
                                |seat| {
                                    scope
                                        .binding
                                        .seats
                                        .iter()
                                        .find(|entry| entry.native_seat == seat)
                                        .map(|entry| entry.seat_id)
                                        .ok_or(
                                            super::projection::NativeProjectionError::MissingNativeValue,
                                        )
                                },
                            )
                        })
                        .collect::<Result<Vec<_>, _>>();
                    if let Ok(rows) = rows {
                        for mut priced in plans_from_lots_with_policy(
                            cost,
                            native_actor_pool(&post, actor),
                            &rows,
                            &[],
                            policy,
                        ) {
                            priced.taps.clone_from(&plan.taps);
                            priced.requires_color_choice = plan.requires_color_choice;
                            if !out.contains(&priced) {
                                out.push(priced);
                            }
                        }
                    }
                }
            }
            if newly_incompatible {
                queue.push_front(excluded.clone());
                break;
            }
            for tap in &plan.taps {
                let tap_key = (tap.source.clone(), tap.ability.clone());
                if known_incompatible.contains(&tap_key) {
                    continue;
                }
                let mut next = excluded.clone();
                next.insert(tap_key);
                if alternatives.contains(&next) {
                    continue;
                }
                if alternatives.len() >= 16 {
                    overflow = true;
                    break;
                }
                alternatives.insert(next.clone());
                queue.push_back(next);
            }
        }
    }
    (out, overflow)
}

fn plans_from_lots_with_policy(
    cost: &ParsedManaCost,
    free: BTreeMap<ManaColor, u32>,
    rows: &[crate::player_wire::PlayerRestrictedManaSpend],
    sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> Vec<ManaPlan> {
    let mut ignored = false;
    plans_from_lots_checked_with_policy(cost, free, rows, sources, policy, &mut ignored)
}

fn plans_from_lots_checked_with_policy(
    cost: &ParsedManaCost,
    mut free: BTreeMap<ManaColor, u32>,
    rows: &[crate::player_wire::PlayerRestrictedManaSpend],
    sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Vec<ManaPlan> {
    if !cost.hybrid.is_empty() && !rows.is_empty() {
        let mut plans = Vec::new();
        for (concrete, sides, _) in hybrid_costs(cost) {
            for mut plan in plans_from_lots_checked_with_policy(
                &concrete,
                free.clone(),
                rows,
                sources,
                policy,
                overflow,
            ) {
                plan.hybrid_choices.clone_from(&sides);
                plans.push(plan);
            }
        }
        return plans;
    }
    if rows.is_empty() || cost.total() == 0 {
        return solve_mana_plan_from_pool_checked_with_policy(
            cost, &free, sources, policy, overflow,
        )
        .into_iter()
        .collect();
    }
    let amount = |n: &RulesCount| String::from(n.clone()).parse::<u32>().unwrap_or(u32::MAX);
    for row in rows {
        let available = free.entry(row.color).or_default();
        *available = available.saturating_sub(amount(&row.amount));
    }
    let mut plans = Vec::new();
    // Try all lots together, then alternatives. Bound the work independently
    // of the amount stored in a lot and always try the unrestricted pool.
    let mut sets: Vec<Vec<usize>> = vec![(0..rows.len()).collect()];
    for i in 0..rows.len().min(32) {
        if rows.len() > 1 {
            sets.push(vec![i]);
        }
    }
    if rows.len() <= 6 {
        for mask in 1usize..(1 << rows.len()) - 1 {
            if mask.count_ones() > 1 {
                sets.push((0..rows.len()).filter(|i| mask & (1 << i) != 0).collect());
            }
        }
    }
    sets.push(vec![]);
    for indices in sets {
        let mut pool = free.clone();
        let mut allowed = Vec::new();
        // Exact 14-node max-flow for `disallow_generic` restricted lots so color-order
        // iteration never starves a legal matching under non-default ManaSpendPolicy.
        const ALL: [ManaColor; 6] = [
            ManaColor::White,
            ManaColor::Blue,
            ManaColor::Black,
            ManaColor::Red,
            ManaColor::Green,
            ManaColor::Colourless,
        ];
        let mut no_generic_supply = [0u32; 6];
        let is_no_generic = |row: &crate::player_wire::PlayerRestrictedManaSpend| {
            row.predicate
                .iter()
                .chain(
                    row.additional_restriction
                        .iter()
                        .flat_map(|limit| &limit.predicate),
                )
                .any(|p| p.disallow_generic)
        };
        for &i in &indices {
            let row = &rows[i];
            if is_no_generic(row) {
                let ci = ALL.iter().position(|&c| c == row.color).unwrap();
                no_generic_supply[ci] = no_generic_supply[ci].saturating_add(amount(&row.amount));
            }
        }
        let mut usable_no_generic = [0u32; 6];
        if no_generic_supply.iter().any(|&v| v > 0) {
            const N: usize = 14;
            const SRC: usize = 0;
            const SINK: usize = 13;
            let demand: [u32; 6] =
                std::array::from_fn(|i| cost.colored.get(&ALL[i]).copied().unwrap_or(0));
            let mut cap = [[0i64; N]; N];
            let mut flow = [[0i64; N]; N];
            for i in 0..6 {
                cap[SRC][1 + i] = i64::from(no_generic_supply[i]);
                cap[7 + i][SINK] = i64::from(demand[i]);
                for j in 0..6 {
                    if policy.can_pay_pip(
                        spellwake_engine::mana::ManaType::ALL[i],
                        spellwake_engine::mana::ManaType::ALL[j],
                    ) {
                        cap[1 + i][7 + j] = i64::from(no_generic_supply[i].min(demand[j]));
                    }
                }
            }
            for i in 0..6 {
                if policy.can_pay_pip(
                    spellwake_engine::mana::ManaType::ALL[i],
                    spellwake_engine::mana::ManaType::ALL[i],
                ) && no_generic_supply[i] > 0
                    && demand[i] > 0
                {
                    let take = i64::from(no_generic_supply[i].min(demand[i]));
                    flow[SRC][1 + i] = take;
                    flow[1 + i][SRC] = -take;
                    flow[1 + i][7 + i] = take;
                    flow[7 + i][1 + i] = -take;
                    flow[7 + i][SINK] = take;
                    flow[SINK][7 + i] = -take;
                }
            }
            loop {
                let mut parent = [None; N];
                let mut queue = std::collections::VecDeque::new();
                parent[SRC] = Some(SRC);
                queue.push_back(SRC);
                while let Some(u) = queue.pop_front() {
                    if u == SINK {
                        break;
                    }
                    for v in 0..N {
                        if parent[v].is_none() && cap[u][v] > flow[u][v] {
                            parent[v] = Some(u);
                            queue.push_back(v);
                        }
                    }
                }
                if parent[SINK].is_none() {
                    break;
                }
                let mut aug = i64::MAX;
                let mut v = SINK;
                while v != SRC {
                    let u = parent[v].unwrap();
                    aug = aug.min(cap[u][v] - flow[u][v]);
                    v = u;
                }
                let mut v = SINK;
                while v != SRC {
                    let u = parent[v].unwrap();
                    flow[u][v] += aug;
                    flow[v][u] -= aug;
                    v = u;
                }
            }
            for i in 0..6 {
                usable_no_generic[i] = flow[SRC][1 + i].max(0) as u32;
            }
        }
        for i in indices {
            let row = &rows[i];
            let mut n = amount(&row.amount);
            if is_no_generic(row) {
                let ci = ALL.iter().position(|&c| c == row.color).unwrap();
                let take = n.min(usable_no_generic[ci]);
                usable_no_generic[ci] -= take;
                n = take;
            }
            let total = pool.entry(row.color).or_default();
            *total = total.saturating_add(n);
            allowed.push((row, n));
        }
        let mut preferred = BTreeMap::<ManaColor, u32>::new();
        for (row, n) in &allowed {
            let total = preferred.entry(row.color).or_default();
            *total = total.saturating_add(*n);
        }
        let Some(mut plan) = solve_concrete_cost_checked(
            cost,
            &pool,
            sources,
            Vec::new(),
            &preferred,
            policy,
            overflow,
        ) else {
            continue;
        };
        for spend in &plan.payment.spend {
            let mut left = amount(&spend.amount);
            for (row, n) in &allowed {
                if row.color != spend.color || left == 0 {
                    continue;
                }
                let used = left.min(*n);
                if used == 0 {
                    continue;
                }
                let mut exact = (*row).clone();
                exact.amount = RulesCount::try_from(used.to_string()).expect("positive mana");
                plan.payment.restricted_mana.push(exact);
                left -= used;
            }
        }
        if !plans.contains(&plan) {
            plans.push(plan);
        }
    }
    plans.sort_by_key(|p| p.taps.len());
    plans
}

/// Backward-compatible wrapper returning `(Vec<PlayerAction>, PlayerPayment)`.
pub fn solve_mana_for_cost(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Option<(Vec<PlayerAction>, PlayerPayment)> {
    let plan = solve_mana_plan(cost, snapshot, mana_sources)?;
    Some((plan.tap_actions(), plan.payment))
}

/// Compute the maximum `X` value affordable for an X-cost (`cost.x_count >= 1`).
pub fn max_affordable_x(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> u32 {
    max_affordable_x_checked(cost, snapshot, mana_sources).0
}

fn max_affordable_x_checked(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> (u32, bool) {
    max_affordable_x_checked_with_policy(
        cost,
        snapshot,
        mana_sources,
        &spellwake_engine::mana::ManaSpendPolicy::default(),
    )
}

fn max_affordable_x_checked_with_policy(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> (u32, bool) {
    if cost.x_count == 0 {
        return (0, false);
    }
    let pool = current_mana_pool(snapshot);
    let pool_total: u32 = pool.values().copied().sum();
    // Upper bound on mana from sources (taking max yield per distinct permanent).
    let mut best_per_perm: HashMap<&str, u32> = HashMap::new();
    for src in mana_sources {
        let entry = best_per_perm.entry(src.source.as_str()).or_insert(0);
        *entry = (*entry).max(src.total_amount());
    }
    let source_total: u32 = best_per_perm.values().copied().sum();
    let max_possible = pool_total
        .saturating_add(source_total)
        .saturating_sub(cost.total())
        / cost.x_count;
    // Binary search for exact maximum solvable X (handles color constraints and tap-batch cap).
    let mut lo = 0u32;
    // Zero is a separate offer. Bound enumeration by the wire list capacity.
    let mut hi = max_possible.min(MAX_OFFERED_X);
    let mut overflow = false;
    if solve_mana_plan_from_pool_checked_with_policy(
        &cost.with_x(0),
        &pool,
        mana_sources,
        policy,
        &mut overflow,
    )
    .is_none()
    {
        return (0, overflow);
    }
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if solve_mana_plan_from_pool_checked_with_policy(
            &cost.with_x(mid),
            &pool,
            mana_sources,
            policy,
            &mut overflow,
        )
        .is_some()
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (lo, overflow)
}

const MAX_OFFERED_X: u32 = (crate::player_wire::MAX_PLAYER_ITEMS - 1) as u32;

fn solve_mana_plan_from_pool(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    let mut ignored = false;
    solve_mana_plan_from_pool_checked_with_policy(
        cost,
        base_pool,
        mana_sources,
        &spellwake_engine::mana::ManaSpendPolicy::default(),
        &mut ignored,
    )
}

fn solve_mana_plan_from_pool_checked_with_policy(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    if cost.hybrid.is_empty() {
        return solve_concrete_cost_checked(
            cost,
            base_pool,
            mana_sources,
            Vec::new(),
            &BTreeMap::new(),
            policy,
            overflow,
        );
    }

    hybrid_costs(cost)
        .into_iter()
        .find_map(|(concrete, sides, _)| {
            solve_concrete_cost_checked(
                &concrete,
                base_pool,
                mana_sources,
                sides,
                &BTreeMap::new(),
                policy,
                overflow,
            )
        })
}

fn hybrid_costs(cost: &ParsedManaCost) -> Vec<(ParsedManaCost, Vec<PlayerHybridSide>, usize)> {
    use spellwake_contracts::RulesInteger;
    use spellwake_engine::mana::{HybridAlternative as Alt, HybridSide, HybridSymbol};
    let mut price = cost.concrete_price();
    let symbols = cost
        .hybrid
        .iter()
        .map(|&pip| {
            let (color, alternative) = match pip {
                HybridPip::TwoColors(a, b) => (a, Alt::Mana(native_mana_color(b))),
                HybridPip::TwoGenericOrColor(a) => (a, Alt::TwoGeneric),
                HybridPip::Phyrexian(a) => (a, Alt::TwoLife),
                HybridPip::HybridPhyrexian(a, b) => (a, Alt::ManaOrTwoLife(native_mana_color(b))),
            };
            let first = native_mana_color(color);
            let n = price
                .required
                .entry(first)
                .or_insert_with(|| RulesInteger::from(0));
            *n = n.plus(&1.into());
            HybridSymbol { first, alternative }
        })
        .collect::<Vec<_>>();
    price
        .hybrid_announcements(&symbols)
        .into_iter()
        .filter_map(|(costed, life, sides)| {
            let concrete = ParsedManaCost {
                generic: u32::try_from(costed.generic.to_usize()?).ok()?,
                colored: costed
                    .required
                    .into_iter()
                    .map(|(kind, value)| {
                        Some((
                            wire_mana_color(kind),
                            u32::try_from(value.to_usize()?).ok()?,
                        ))
                    })
                    .collect::<Option<_>>()?,
                snow: cost.snow,
                ..Default::default()
            };
            let sides = sides
                .into_iter()
                .map(|s| match s {
                    HybridSide::First => PlayerHybridSide::First,
                    HybridSide::Second => PlayerHybridSide::Second,
                    HybridSide::Third => PlayerHybridSide::Third,
                })
                .collect();
            Some((concrete, sides, life.to_usize()?))
        })
        .collect()
}

fn hybrid_payment_text(concrete: &ParsedManaCost, life: usize) -> String {
    let mana = concrete.format_mana_text();
    if life == 0 {
        mana
    } else if mana == "{0}" {
        format!("{life} life")
    } else {
        format!("{mana} + {life} life")
    }
}

fn source_sort_key(src: &ManaSourceInfo, prefer_snow: bool) -> (bool, bool, bool, usize, u32) {
    (
        src.is_creature,
        if prefer_snow {
            !src.is_snow
        } else {
            src.is_snow
        },
        src.needs_color_choice,
        src.production.flexibility(),
        src.total_amount(),
    )
}

fn solve_concrete_cost_checked(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
    hybrid_choices: Vec<PlayerHybridSide>,
    preferred: &BTreeMap<ManaColor, u32>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let mut ordered_indices: Vec<usize> = (0..mana_sources.len()).collect();
    ordered_indices.sort_by_key(|&i| source_sort_key(&mana_sources[i], false));
    let perm_profiles = build_permanent_profiles(mana_sources);

    let mut pool = base_pool.clone();
    let mut spend: BTreeMap<ManaColor, u32> = BTreeMap::new();
    let mut used_permanents: BTreeSet<PlayerHandle> = BTreeSet::new();
    let mut taps: Vec<PlannedTap> = Vec::new();

    if cost.snow > 0 {
        let mut snow_indices: Vec<usize> = (0..mana_sources.len())
            .filter(|&i| mana_sources[i].is_snow && mana_sources[i].total_amount() > 0)
            .collect();
        snow_indices.sort_by_key(|&i| {
            let src = &mana_sources[i];
            let produces_needed = cost.colored.keys().any(|&c| {
                allowed_wire_payers(policy, c)
                    .iter()
                    .any(|&p| src.can_produce(p) > 0)
            });
            (produces_needed, source_sort_key(src, true))
        });
        let mut snow_budget = 64usize;
        return assign_snow_and_solve(
            cost.snow,
            0,
            &snow_indices,
            cost,
            &mut pool,
            &mut spend,
            &mut used_permanents,
            &mut taps,
            mana_sources,
            &ordered_indices,
            &perm_profiles,
            &hybrid_choices,
            preferred,
            policy,
            &mut snow_budget,
            overflow,
        );
    }

    solve_after_snow(
        cost,
        pool,
        spend,
        used_permanents,
        taps,
        mana_sources,
        &ordered_indices,
        &perm_profiles,
        &hybrid_choices,
        preferred,
        policy,
        overflow,
    )
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ManaProductionKey {
    Fixed(BTreeMap<ManaColor, u32>),
    ChooseColor {
        amount: u32,
        colors: BTreeSet<ManaColor>,
    },
}

type PermanentManaProfile = (bool, Vec<ManaProductionKey>);

fn production_key(prod: &ManaProduction) -> ManaProductionKey {
    match prod {
        ManaProduction::Fixed(map) => ManaProductionKey::Fixed(map.clone()),
        ManaProduction::ChooseColor { amount, colors } => ManaProductionKey::ChooseColor {
            amount: *amount,
            colors: colors.clone(),
        },
    }
}

/// Canonical per-permanent ability profile for symmetry breaking: two unused permanents with
/// identical `(is_snow, sorted abilities)` are interchangeable in backtracking search.
fn build_permanent_profiles(
    mana_sources: &[ManaSourceInfo],
) -> BTreeMap<&PlayerHandle, PermanentManaProfile> {
    let mut grouped: BTreeMap<&PlayerHandle, PermanentManaProfile> = BTreeMap::new();
    for src in mana_sources {
        let entry = grouped
            .entry(&src.source)
            .or_insert_with(|| (src.is_snow, Vec::new()));
        entry.0 |= src.is_snow;
        entry.1.push(production_key(&src.production));
    }
    for (_, abilities) in grouped.values_mut() {
        abilities.sort();
    }
    grouped
}

/// Maximum total mana producible by all distinct unused permanents (taking `max` across multiple
/// abilities on the same permanent so dual lands / Triomes are never double-counted).
fn unused_distinct_permanent_max(
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    used_permanents: &BTreeSet<PlayerHandle>,
    contrib: impl Fn(&ManaSourceInfo) -> u32,
) -> u32 {
    let mut per_perm: BTreeMap<&PlayerHandle, u32> = BTreeMap::new();
    for &idx in ordered_indices {
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) {
            continue;
        }
        let c = contrib(src);
        if c > 0 {
            let slot = per_perm.entry(&src.source).or_insert(0);
            *slot = (*slot).max(c);
        }
    }
    per_perm.values().copied().fold(0u32, u32::saturating_add)
}

#[allow(clippy::too_many_arguments)]
fn solve_after_snow(
    cost: &ParsedManaCost,
    mut pool: BTreeMap<ManaColor, u32>,
    mut spend: BTreeMap<ManaColor, u32>,
    mut used_permanents: BTreeSet<PlayerHandle>,
    mut taps: Vec<PlannedTap>,
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    perm_profiles: &BTreeMap<&PlayerHandle, PermanentManaProfile>,
    hybrid_choices: &[PlayerHybridSide],
    preferred: &BTreeMap<ManaColor, u32>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    // Step 1: satisfy colored / colorless required pips from pool first ONLY under the default
    // policy; under non-default ManaSpendPolicy (e.g. non-transitive W->R, R->U chains), defer
    // all colored pips to exact pool max-flow / single-pip MRV backtracking in Step 2.
    let mut remaining_colored: Vec<ManaColor> = Vec::new();
    for (&color, &needed) in &cost.colored {
        let mut rem = needed;
        if policy.is_default()
            && let Some(avail) = pool.get_mut(&color)
        {
            let take = (*avail).min(rem);
            *avail -= take;
            rem -= take;
            if take > 0 {
                *spend.entry(color).or_insert(0) += take;
            }
        }
        for _ in 0..rem {
            remaining_colored.push(color);
        }
    }

    // Upfront total-mana check using max-per-distinct-permanent totals so multi-ability lands
    // (dual lands / Triomes) are never double-counted and genuinely unaffordable spells never
    // consume search budget or trigger false-positive TargetCapacity.
    let pool_total: u32 = pool.values().copied().sum();
    let unused_source_total = unused_distinct_permanent_max(
        mana_sources,
        ordered_indices,
        &used_permanents,
        ManaSourceInfo::total_amount,
    );
    if pool_total.saturating_add(unused_source_total)
        < u32::try_from(remaining_colored.len())
            .unwrap_or(u32::MAX)
            .saturating_add(cost.generic)
    {
        return None;
    }

    // Step 2: assign remaining pool (under active ManaSpendPolicy) and unused permanents
    // to remaining required pips using exact pool max-flow + single-pip MRV backtracking.
    if !remaining_colored.is_empty() {
        let mut search_budget = 512usize;
        if !assign_colored_pips(
            &remaining_colored,
            mana_sources,
            ordered_indices,
            perm_profiles,
            &mut used_permanents,
            &mut pool,
            &mut spend,
            &mut taps,
            policy,
            &mut search_budget,
            overflow,
        ) {
            return None;
        }
    }

    // Step 3: satisfy generic requirement from remaining pool, then tapping remaining permanents.
    let mut generic_left = cost.generic;
    // Spend narrow lots first so a generic cost leaves flexible mana free.
    for (&color, &limit) in preferred {
        let Some(avail) = pool.get_mut(&color) else {
            continue;
        };
        let already = spend.get(&color).copied().unwrap_or(0);
        let take = generic_left.min(*avail).min(limit.saturating_sub(already));
        if take > 0 {
            *avail -= take;
            generic_left -= take;
            *spend.entry(color).or_default() += take;
        }
    }
    for (&color, avail) in &mut pool {
        if generic_left == 0 {
            break;
        }
        let take = (*avail).min(generic_left);
        *avail -= take;
        generic_left -= take;
        if take > 0 {
            *spend.entry(color).or_insert(0) += take;
        }
    }

    while generic_left > 0 {
        let idx = ordered_indices.iter().copied().find(|&i| {
            let src = &mana_sources[i];
            !used_permanents.contains(&src.source) && src.total_amount() > 0
        })?;
        let src = &mana_sources[idx];
        let chosen = match &src.production {
            ManaProduction::Fixed(_) => None,
            ManaProduction::ChooseColor { colors, .. } => colors.iter().next().copied(),
        };
        used_permanents.insert(src.source.clone());
        taps.push(PlannedTap {
            source: src.source.clone(),
            ability: src.ability.clone(),
            chosen_color: chosen,
        });
        for (c, amt) in produced_bundle(src, chosen) {
            let take = amt.min(generic_left);
            if take > 0 {
                *spend.entry(c).or_insert(0) += take;
                generic_left -= take;
            }
            let leftover = amt - take;
            if leftover > 0 {
                *pool.entry(c).or_insert(0) += leftover;
            }
        }
    }

    if taps.len() > MAX_CAST_BATCH_TAPS {
        *overflow = true;
        return None;
    }

    let requires_color_choice = taps.iter().any(|t| t.chosen_color.is_some());
    let spend_vec = build_spend_vec(spend)?;
    let payment = PlayerPayment {
        spend: spend_vec,
        ..empty_payment()
    };

    Some(ManaPlan {
        taps,
        payment,
        hybrid_choices: hybrid_choices.to_vec(),
        requires_color_choice,
    })
}

#[allow(clippy::too_many_arguments)]
fn assign_snow_and_solve(
    snow_left: u32,
    start_idx: usize,
    snow_indices: &[usize],
    cost: &ParsedManaCost,
    pool: &mut BTreeMap<ManaColor, u32>,
    spend: &mut BTreeMap<ManaColor, u32>,
    used_permanents: &mut BTreeSet<PlayerHandle>,
    taps: &mut Vec<PlannedTap>,
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    perm_profiles: &BTreeMap<&PlayerHandle, PermanentManaProfile>,
    hybrid_choices: &[PlayerHybridSide],
    preferred: &BTreeMap<ManaColor, u32>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    snow_budget: &mut usize,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    if snow_left == 0 {
        return solve_after_snow(
            cost,
            pool.clone(),
            spend.clone(),
            used_permanents.clone(),
            taps.clone(),
            mana_sources,
            ordered_indices,
            perm_profiles,
            hybrid_choices,
            preferred,
            policy,
            overflow,
        );
    }

    let remaining_snow_cap = unused_distinct_permanent_max(
        mana_sources,
        &snow_indices[start_idx..],
        used_permanents,
        ManaSourceInfo::total_amount,
    );
    if remaining_snow_cap < snow_left {
        return None;
    }

    if taps.len() >= MAX_CAST_BATCH_TAPS {
        *overflow = true;
        return None;
    }
    if *snow_budget == 0 {
        *overflow = true;
        return None;
    }
    *snow_budget -= 1;

    let mut tried_profiles: BTreeSet<(
        &PermanentManaProfile,
        ManaProductionKey,
        Option<ManaColor>,
    )> = BTreeSet::new();
    for pos in start_idx..snow_indices.len() {
        let idx = snow_indices[pos];
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) {
            continue;
        }
        let chosen = match &src.production {
            ManaProduction::Fixed(_) => None,
            ManaProduction::ChooseColor { colors, .. } => cost
                .colored
                .keys()
                .flat_map(|&c| allowed_wire_payers(policy, c))
                .find(|p| colors.contains(p))
                .or_else(|| colors.iter().next().copied()),
        };
        if let Some(profile) = perm_profiles.get(&src.source)
            && !tried_profiles.insert((profile, production_key(&src.production), chosen))
        {
            continue;
        }
        let saved_pool = pool.clone();
        let saved_spend = spend.clone();
        let mut next_snow_left = snow_left;

        used_permanents.insert(src.source.clone());
        taps.push(PlannedTap {
            source: src.source.clone(),
            ability: src.ability.clone(),
            chosen_color: chosen,
        });
        for (c, amt) in produced_bundle(src, chosen) {
            let take = amt.min(next_snow_left);
            if take > 0 {
                *spend.entry(c).or_insert(0) += take;
                next_snow_left -= take;
            }
            let leftover = amt - take;
            if leftover > 0 {
                *pool.entry(c).or_insert(0) += leftover;
            }
        }

        if let Some(plan) = assign_snow_and_solve(
            next_snow_left,
            pos + 1,
            snow_indices,
            cost,
            pool,
            spend,
            used_permanents,
            taps,
            mana_sources,
            ordered_indices,
            perm_profiles,
            hybrid_choices,
            preferred,
            policy,
            snow_budget,
            overflow,
        ) {
            return Some(plan);
        }

        taps.pop();
        used_permanents.remove(&src.source);
        *pool = saved_pool;
        *spend = saved_spend;
    }

    None
}

fn produced_bundle(src: &ManaSourceInfo, chosen: Option<ManaColor>) -> BTreeMap<ManaColor, u32> {
    match &src.production {
        ManaProduction::Fixed(map) => map.clone(),
        ManaProduction::ChooseColor { amount, colors } => {
            let mut map = BTreeMap::new();
            if let Some(c) = chosen.or_else(|| colors.iter().next().copied())
                && *amount > 0
            {
                map.insert(c, *amount);
            }
            map
        }
    }
}

const WIRE_MANA_COLORS: [ManaColor; 6] = [
    ManaColor::White,
    ManaColor::Blue,
    ManaColor::Black,
    ManaColor::Red,
    ManaColor::Green,
    ManaColor::Colourless,
];

fn wire_color_idx(color: ManaColor) -> usize {
    match color {
        ManaColor::White => 0,
        ManaColor::Blue => 1,
        ManaColor::Black => 2,
        ManaColor::Red => 3,
        ManaColor::Green => 4,
        ManaColor::Colourless => 5,
    }
}

/// Exact 14-node Edmonds-Karp check: can the current `pool` alone satisfy every pip in
/// `remaining` under `policy`? Returns the exact per-color pool spend when feasible.
fn solve_remaining_pips_from_pool(
    remaining: &[ManaColor],
    pool: &BTreeMap<ManaColor, u32>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> Option<BTreeMap<ManaColor, u32>> {
    let mut demand = [0u32; 6];
    let mut total_demand = 0u32;
    for &pip in remaining {
        demand[wire_color_idx(pip)] += 1;
        total_demand += 1;
    }
    let mut avail = [0u32; 6];
    let mut total_avail = 0u32;
    for (i, &c) in WIRE_MANA_COLORS.iter().enumerate() {
        let amt = pool.get(&c).copied().unwrap_or(0);
        avail[i] = amt;
        total_avail = total_avail.saturating_add(amt);
    }
    if total_avail < total_demand {
        return None;
    }

    // Nodes: 0 = source, 1..=6 = pool payers, 7..=12 = pip colors, 13 = sink.
    const SRC: usize = 0;
    const SINK: usize = 13;
    let mut cap = [[0u32; 14]; 14];
    for i in 0..6 {
        cap[SRC][1 + i] = avail[i];
        cap[7 + i][SINK] = demand[i];
    }
    for (j, &pip) in WIRE_MANA_COLORS.iter().enumerate() {
        if demand[j] == 0 {
            continue;
        }
        for payer in allowed_wire_payers(policy, pip) {
            let i = wire_color_idx(payer);
            cap[1 + i][7 + j] = avail[i].min(demand[j]);
        }
    }

    let mut flow = 0u32;
    loop {
        let mut parent = [usize::MAX; 14];
        parent[SRC] = SRC;
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(SRC);
        while let Some(u) = queue.pop_front() {
            if u == SINK {
                break;
            }
            for v in 0..14 {
                if parent[v] == usize::MAX && cap[u][v] > 0 {
                    parent[v] = u;
                    queue.push_back(v);
                }
            }
        }
        if parent[SINK] == usize::MAX {
            break;
        }
        let mut push = u32::MAX;
        let mut v = SINK;
        while v != SRC {
            let u = parent[v];
            push = push.min(cap[u][v]);
            v = u;
        }
        let mut v = SINK;
        while v != SRC {
            let u = parent[v];
            cap[u][v] -= push;
            cap[v][u] += push;
            v = u;
        }
        flow += push;
    }
    if flow != total_demand {
        return None;
    }
    let mut out = BTreeMap::new();
    for (i, &c) in WIRE_MANA_COLORS.iter().enumerate() {
        let spent = avail[i].saturating_sub(cap[SRC][1 + i]);
        if spent > 0 {
            out.insert(c, spent);
        }
    }
    Some(out)
}

/// Exact pool max-flow + single-pip MRV backtracking search assigning pool mana and unused
/// permanents to satisfy every required colored pip.
/// Any leftover mana produced by multi-mana sources (e.g. bounce lands or Gilded Lotus) is
/// deposited into `pool` and immediately available for subsequent colored pips and generic.
#[allow(clippy::too_many_arguments)]
fn assign_colored_pips(
    remaining: &[ManaColor],
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    perm_profiles: &BTreeMap<&PlayerHandle, PermanentManaProfile>,
    used_permanents: &mut BTreeSet<PlayerHandle>,
    pool: &mut BTreeMap<ManaColor, u32>,
    spend: &mut BTreeMap<ManaColor, u32>,
    taps: &mut Vec<PlannedTap>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    budget: &mut usize,
    overflow: &mut bool,
) -> bool {
    if remaining.is_empty() {
        return true;
    }

    // O(1) exact pool completion: any valid pool-only assignment of all remaining colored pips
    // consumes the exact same total mana (`remaining.len()`) and leaves all unused permanents
    // available for generic costs, so it is always optimal to complete directly from `pool`.
    if let Some(pool_spend) = solve_remaining_pips_from_pool(remaining, pool, policy) {
        for (color, amt) in pool_spend {
            *pool.get_mut(&color).unwrap() -= amt;
            *spend.entry(color).or_insert(0) += amt;
        }
        return true;
    }

    // Exact useful-mana capacity bound across pool + distinct unused permanents (taking `max`
    // across abilities of the same permanent so dual lands / Triomes are never double-counted),
    // PLUS per-pip-color supply bounds so genuinely unaffordable spells fail immediately without
    // consuming search budget or raising false-positive TargetCapacity.
    let mut all_allowed_payers = [false; 6];
    let mut pip_counts = [0u32; 6];
    for &pip in remaining {
        pip_counts[wire_color_idx(pip)] += 1;
        for payer in allowed_wire_payers(policy, pip) {
            all_allowed_payers[wire_color_idx(payer)] = true;
        }
    }
    let useful_pool: u32 = WIRE_MANA_COLORS
        .iter()
        .enumerate()
        .filter(|&(i, _)| all_allowed_payers[i])
        .map(|(_, c)| pool.get(c).copied().unwrap_or(0))
        .sum();
    let useful_sources_max =
        unused_distinct_permanent_max(mana_sources, ordered_indices, used_permanents, |s| match &s
            .production
        {
            ManaProduction::Fixed(map) => map
                .iter()
                .filter(|&(&c, _)| all_allowed_payers[wire_color_idx(c)])
                .map(|(_, &amt)| amt)
                .sum(),
            ManaProduction::ChooseColor { amount, colors } => {
                if colors
                    .iter()
                    .any(|&c| all_allowed_payers[wire_color_idx(c)])
                {
                    *amount
                } else {
                    0
                }
            }
        });
    if useful_sources_max == 0
        || useful_pool.saturating_add(useful_sources_max)
            < u32::try_from(remaining.len()).unwrap_or(u32::MAX)
    {
        return false;
    }

    // Single-pip MRV selection + per-pip-color supply bound BEFORE budget decrement so
    // genuinely unaffordable spells never consume search budget or trigger false TargetCapacity.
    let mut best_pos = 0usize;
    let mut best_key = (usize::MAX, usize::MAX);
    let mut seen_colors: BTreeSet<ManaColor> = BTreeSet::new();
    for (pos, &color) in remaining.iter().enumerate() {
        if !seen_colors.insert(color) {
            continue;
        }
        let payers = allowed_wire_payers(policy, color);
        let pool_supply: u32 = payers
            .iter()
            .map(|p| pool.get(p).copied().unwrap_or(0))
            .fold(0u32, u32::saturating_add);
        let source_supply =
            unused_distinct_permanent_max(mana_sources, ordered_indices, used_permanents, |s| {
                match &s.production {
                    ManaProduction::Fixed(map) => map
                        .iter()
                        .filter(|&(&c, _)| payers.contains(&c))
                        .map(|(_, &amt)| amt)
                        .sum(),
                    ManaProduction::ChooseColor { amount, colors } => {
                        if colors.iter().any(|c| payers.contains(c)) {
                            *amount
                        } else {
                            0
                        }
                    }
                }
            });
        if pool_supply.saturating_add(source_supply) < pip_counts[wire_color_idx(color)] {
            return false;
        }
        let pool_options = payers
            .iter()
            .filter(|&&p| pool.get(&p).copied().unwrap_or(0) > 0)
            .count();
        let source_options = ordered_indices
            .iter()
            .filter(|&&i| {
                let s = &mana_sources[i];
                !used_permanents.contains(&s.source)
                    && payers.iter().any(|&payer| s.can_produce(payer) > 0)
            })
            .count();
        let total_options = pool_options + source_options;
        if total_options == 0 {
            return false;
        }
        let key = (total_options, source_options);
        if key < best_key {
            best_key = key;
            best_pos = pos;
        }
    }

    if *budget == 0 {
        *overflow = true;
        return false;
    }
    *budget -= 1;

    let target_color = remaining[best_pos];
    let target_payers = allowed_wire_payers(policy, target_color);
    let mut next_rem = Vec::with_capacity(remaining.len() - 1);
    next_rem.extend_from_slice(&remaining[..best_pos]);
    next_rem.extend_from_slice(&remaining[best_pos + 1..]);

    // Branch 1: try paying `target_color` from already-floating pool mana.
    for &payer in &target_payers {
        if pool.get(&payer).copied().unwrap_or(0) > 0 {
            *pool.get_mut(&payer).unwrap() -= 1;
            *spend.entry(payer).or_insert(0) += 1;
            if assign_colored_pips(
                &next_rem,
                mana_sources,
                ordered_indices,
                perm_profiles,
                used_permanents,
                pool,
                spend,
                taps,
                policy,
                budget,
                overflow,
            ) {
                return true;
            }
            *pool.entry(payer).or_insert(0) += 1;
            let s = spend.get_mut(&payer).unwrap();
            *s -= 1;
            if *s == 0 {
                spend.remove(&payer);
            }
            if policy.is_default() {
                return false;
            }
        }
    }

    let has_matching_source = ordered_indices.iter().any(|&i| {
        let s = &mana_sources[i];
        !used_permanents.contains(&s.source)
            && target_payers.iter().any(|&payer| s.can_produce(payer) > 0)
    });
    if !has_matching_source {
        return false;
    }

    if taps.len() >= MAX_CAST_BATCH_TAPS {
        *overflow = true;
        return false;
    }

    // Branch 2: try candidate abilities in optimal preference order, backtracking across ALL
    // allowed payers for multi-color/ChooseColor sources, while breaking symmetry across
    // unused permanents with identical full ability profiles (`(profile, chosen_payer)`) so
    // `k` identical basics / City of Brass never explore `k!` equivalent permutations.
    let mut tried_profiles: BTreeSet<(&PermanentManaProfile, ManaProductionKey, ManaColor)> =
        BTreeSet::new();
    for &idx in ordered_indices {
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) {
            continue;
        }
        let candidate_payers: Vec<ManaColor> = target_payers
            .iter()
            .copied()
            .filter(|&p| src.can_produce(p) > 0)
            .collect();
        for chosen_payer in candidate_payers {
            if let Some(profile) = perm_profiles.get(&src.source)
                && !tried_profiles.insert((profile, production_key(&src.production), chosen_payer))
            {
                continue;
            }
            let chosen = match &src.production {
                ManaProduction::Fixed(_) => None,
                ManaProduction::ChooseColor { .. } => Some(chosen_payer),
            };
            let bundle = produced_bundle(src, chosen);
            let saved_pool = pool.clone();
            let saved_spend = spend.clone();

            used_permanents.insert(src.source.clone());
            taps.push(PlannedTap {
                source: src.source.clone(),
                ability: src.ability.clone(),
                chosen_color: chosen,
            });
            for (c, amt) in bundle {
                if c == chosen_payer {
                    *spend.entry(c).or_insert(0) += 1;
                    if amt > 1 {
                        *pool.entry(c).or_insert(0) += amt - 1;
                    }
                } else if amt > 0 {
                    *pool.entry(c).or_insert(0) += amt;
                }
            }

            if assign_colored_pips(
                &next_rem,
                mana_sources,
                ordered_indices,
                perm_profiles,
                used_permanents,
                pool,
                spend,
                taps,
                policy,
                budget,
                overflow,
            ) {
                return true;
            }

            // Backtrack
            taps.pop();
            used_permanents.remove(&src.source);
            *pool = saved_pool;
            *spend = saved_spend;
        }
    }

    false
}

/// Some decisions permit mana activations while priority is suspended. The
/// engine still probes each command for the actual chooser and payment frame.
pub(crate) fn is_mana_decision(snapshot: &PlayerSnapshot) -> bool {
    use crate::player_wire::PlayerDomain;
    snapshot.decisions.iter().any(|decision| {
        matches!(
            decision.domain,
            PlayerDomain::Payment { .. } | PlayerDomain::AttackCost { .. }
        )
    })
}

/// Probe legal priority actions, or only mana abilities during a payment.
/// # Errors
/// Propagates unavailable host resources instead of returning a partial surface.
pub fn probe_legal_surface(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
) -> Result<LegalActionSurface, NativeBridgeError> {
    let mut query_scope = scope.staged_probe();
    let mut out = probe_with_registry(&query_scope, snapshot);
    query_scope.checked_probe()?;
    out.price_queries =
        std::mem::take(query_scope.price_queries.get_mut().expect("local registry"));
    out.target_queries = std::mem::take(
        query_scope
            .target_queries
            .get_mut()
            .expect("local registry"),
    );
    Ok(out)
}

fn probe_with_registry(scope: &NativeScope<'_>, snapshot: &PlayerSnapshot) -> LegalActionSurface {
    let mut out = LegalActionSurface::default();
    let mana_only = is_mana_decision(snapshot);
    if scope.source.outcome().is_some()
        || !mana_only
            && (!snapshot.decisions.is_empty()
                || !scope
                    .source
                    .execution()
                    .window()
                    .has_priority(scope.binding.actor))
    {
        return out;
    }

    let _post_tap_cache = PostTapCacheGuard::enter();
    let evaluated = scope
        .source
        .execution()
        .evaluated_characteristics_shared()
        .ok();
    let zone_kinds: HashMap<&str, PlayerZoneKind> = snapshot
        .zones
        .iter()
        .map(|z| (z.handle().as_str(), z.zone_type()))
        .collect();
    let mana_actor = match scope.source.mana_activation_actor(scope.binding.actor) {
        Ok(actor) => actor,
        Err(_) if mana_only => return out,
        Err(_) => scope.binding.actor,
    };
    let before_pool = native_actor_pool(scope.source, mana_actor);
    let external_mana = evaluated
        .as_deref()
        .map(|current| {
            scope
                .source
                .execution()
                .external_mana_tap_candidates(mana_actor, current)
        })
        .unwrap_or_default();
    let own_hand_handles: Vec<PlayerHandle> = snapshot
        .visible_objects
        .iter()
        .filter(|o| {
            o.owner_seat_id == snapshot.viewer_seat_id
                && zone_kinds.get(o.zone.as_str()).copied() == Some(PlayerZoneKind::Hand)
        })
        .map(|o| o.handle.clone())
        .collect();

    // =========================================================================
    // Pass 1: Lands (ALL zones) and Mana Abilities (ALL zones)
    // =========================================================================
    for object in &snapshot.visible_objects {
        let zone = zone_kinds
            .get(object.zone.as_str())
            .copied()
            .unwrap_or(PlayerZoneKind::Hand);
        let native_char = native_characteristics(scope, evaluated.as_deref(), &object.handle);

        let native_prog = native_program(scope, &object.handle);

        // CR 305.3 applies even to flash lands and lands played from other zones.
        // Leave the separate mana and spell probes available on opponents' turns.
        if !mana_only
            && scope.source.execution().is_active_seat(scope.binding.actor)
            && zone != PlayerZoneKind::Battlefield
            && zone != PlayerZoneKind::Stack
            && is_potential_land(object, native_char, native_prog)
            && let Some(land_act) = probe_land_play(scope, object, &own_hand_handles)
        {
            out.basic_actions.push(land_act.clone());
            out.land_plays.push(LegalLandPlay {
                source: object.handle.clone(),
                zone,
                action: land_act,
            });
        }

        // External tap permissions only widen the set to probe. They never
        // create a handle or expose a card not already in this viewer's cut.
        if object.owner_seat_id == snapshot.viewer_seat_id
            || object.controller_seat_id == Some(snapshot.viewer_seat_id)
            || native_char.is_some_and(|current| {
                current.controller == Some(mana_actor) || external_mana.contains(&current.object)
            })
        {
            let is_creature = object
                .public_properties
                .as_ref()
                .is_some_and(|p| p.card_types.contains(&PlayerCardType::Creature))
                || native_char.is_some_and(|c| c.current_types.contains(&CardType::Creature));
            let is_snow = is_snow_object(object, native_char);

            for ability in &object.abilities {
                if ability.kind != PlayerAbilityKind::Mana {
                    continue;
                }
                let act = PlayerAction::ActivateMana {
                    source: object.handle.clone(),
                    ability: ability.handle.clone(),
                };
                let cmd = PlayerCommand {
                    request_id: Uuid::new_v4(),
                    basis: scope.basis().clone(),
                    action: act.clone(),
                };
                if let Ok(prepared) = scope.propose(&cmd) {
                    let after_state = prepared.candidate().state();
                    let info = classify_mana_source(
                        object,
                        &ability.handle,
                        &before_pool,
                        after_state,
                        mana_actor,
                        is_creature,
                        is_snow,
                    );
                    out.basic_actions.push(act);
                    out.mana_sources.push(info);
                } else if let Some(current) = native_char {
                    mana_choices::probe(
                        scope,
                        snapshot,
                        object,
                        &ability.handle,
                        current,
                        &mut out,
                    );
                }
            }
        }
    }

    if mana_only {
        return out;
    }

    // Collect candidate targets and zone handle slices once for spell/ability probing.
    let candidate_targets = collect_candidate_targets(snapshot, &zone_kinds);
    let own_battlefield_objects: Vec<&PlayerObject> = snapshot
        .visible_objects
        .iter()
        .filter(|o| {
            o.controller_seat_id == Some(snapshot.viewer_seat_id)
                && zone_kinds.get(o.zone.as_str()).copied() == Some(PlayerZoneKind::Battlefield)
        })
        .collect();
    let own_graveyard_handles: Vec<PlayerHandle> = snapshot
        .visible_objects
        .iter()
        .filter(|o| {
            o.owner_seat_id == snapshot.viewer_seat_id
                && zone_kinds.get(o.zone.as_str()).copied() == Some(PlayerZoneKind::Graveyard)
        })
        .map(|o| o.handle.clone())
        .collect();

    // =========================================================================
    // Pass 2: Spells across ALL legal zones (Hand, Graveyard, Exile, Command, Library)
    // =========================================================================
    for object in &snapshot.visible_objects {
        let Some(zone) = zone_kinds.get(object.zone.as_str()).copied() else {
            continue;
        };
        if zone == PlayerZoneKind::Battlefield {
            if object.controller_seat_id == Some(snapshot.viewer_seat_id)
                && let Some(prepared) =
                    native_program(scope, &object.handle).and_then(|p| p.prepare_spell.as_deref())
                && let Some(spell) = cast_variants::probe_prepared(
                    scope,
                    snapshot,
                    object,
                    prepared,
                    &out.mana_sources,
                    &candidate_targets,
                )
            {
                out.castable_spells.push(spell);
            }
            continue;
        }
        if !is_castable_zone(zone, object, snapshot.viewer_seat_id) {
            continue;
        }
        let native_char = native_characteristics(scope, evaluated.as_deref(), &object.handle);
        let native_prog = native_program(scope, &object.handle);

        // Face-down casting (Morph / Disguise) from hand, command zone, or warped exile.
        // Run BEFORE the pure-land filter so lands with Morph/Disguise (e.g. Zoetic Cavern,
        // CR 702.37a) remain castable face down.
        if object.owner_seat_id == snapshot.viewer_seat_id
            && (zone == PlayerZoneKind::Hand
                || zone == PlayerZoneKind::Command
                || (zone == PlayerZoneKind::Exile && object.warped_on_turn.is_some()))
        {
            probe_cast_face_down(
                scope,
                snapshot,
                object,
                native_char,
                &out.mana_sources,
                &mut out.action_offers,
                &mut out.special_actions,
            );
        }

        // Pure lands without non-land faces/adventures cannot be cast as spells.
        if is_pure_land_without_spell_face(object, native_char, native_prog) {
            continue;
        }

        if let Some(spell) = probe_spell_object(
            scope,
            snapshot,
            object,
            zone,
            native_prog,
            evaluated.as_deref(),
            &out.mana_sources,
            &candidate_targets,
            &own_hand_handles,
            &own_graveyard_handles,
            &own_battlefield_objects,
        ) {
            if zone == PlayerZoneKind::Hand {
                out.castable_hand.push(object.handle.clone());
            }
            out.castable_spells.push(spell);
        }
    }

    // =========================================================================
    // Pass 3: Activated Abilities across ALL zones (Battlefield, Hand, Graveyard, Exile, Command)
    // =========================================================================
    let own_untapped_creatures: Vec<PlayerHandle> = own_battlefield_objects
        .iter()
        .filter(|o| {
            !o.tapped
                && o.public_properties
                    .as_ref()
                    .is_some_and(|p| p.card_types.contains(&PlayerCardType::Creature))
        })
        .map(|o| o.handle.clone())
        .collect();
    let own_battlefield_creatures: Vec<PlayerHandle> = own_battlefield_objects
        .iter()
        .filter(|o| {
            o.public_properties
                .as_ref()
                .is_some_and(|p| p.card_types.contains(&PlayerCardType::Creature))
        })
        .map(|o| o.handle.clone())
        .collect();

    for object in &snapshot.visible_objects {
        let Some(zone) = zone_kinds.get(object.zone.as_str()).copied() else {
            continue;
        };
        if zone == PlayerZoneKind::Stack {
            continue;
        }
        // Sound zone-ownership pre-filter: skip opponent graveyard/hand/exile/command
        // cards outright. On another player's battlefield, probe permissions
        // to activate across controllers and leave the seat check to the engine.
        let is_own_battlefield = zone == PlayerZoneKind::Battlefield
            && object.controller_seat_id == Some(snapshot.viewer_seat_id);
        let is_opponent_battlefield = zone == PlayerZoneKind::Battlefield && !is_own_battlefield;
        if zone != PlayerZoneKind::Battlefield && object.owner_seat_id != snapshot.viewer_seat_id {
            continue;
        }
        let native_char = native_characteristics(scope, evaluated.as_deref(), &object.handle);

        for ability in &object.abilities {
            if ability.exhausted
                || matches!(
                    ability.kind,
                    PlayerAbilityKind::Mana
                        | PlayerAbilityKind::Triggered
                        | PlayerAbilityKind::Continuous
                )
            {
                continue;
            }
            if is_opponent_battlefield {
                let allow_opponent = scope
                    .reference(&ability.handle)
                    .ok()
                    .and_then(|r| match r {
                        NativeReference::ActivatedAbility { ability: id, .. } => native_char
                            .and_then(|c| c.printed_text.activation_tables.restrictions.get(&id)),
                        NativeReference::GrantedAbility { effect, .. } => native_char
                            .and_then(|c| c.inherited_activation_terms.get(&effect))
                            .and_then(|terms| terms.restriction.as_ref()),
                        _ => None,
                    })
                    .is_some_and(|restriction| {
                        restriction.is_any_player()
                            || restriction.is_only_opponents()
                            || restriction.only_player().is_some()
                    });
                if !allow_opponent {
                    continue;
                }
            }
            probe_activated_ability(
                scope,
                snapshot,
                object,
                ability,
                native_char,
                &out.mana_sources,
                &candidate_targets,
                &own_untapped_creatures,
                &own_battlefield_creatures,
                &mut out.activatable_abilities,
                &mut out.activation_offers,
                &mut out.object_cost_offers,
                &mut out.unfunded_activations,
                &mut out.power_offers,
                &mut out.action_offers,
                &mut out.special_actions,
            );
        }
    }

    // =========================================================================
    // Pass 4: Special Actions (Foretell, Plot, Suspend, TurnFaceUp, Emblems)
    // =========================================================================
    for object in &snapshot.visible_objects {
        let Some(zone) = zone_kinds.get(object.zone.as_str()).copied() else {
            continue;
        };
        let native_char = native_characteristics(scope, evaluated.as_deref(), &object.handle);
        let native_prog = native_program(scope, &object.handle);

        // Hand special actions: Foretell, Plot, Suspend, DiscardSpecialAction, Augment
        if zone == PlayerZoneKind::Hand && object.owner_seat_id == snapshot.viewer_seat_id {
            probe_hand_special_actions(
                scope,
                snapshot,
                object,
                native_prog,
                &own_battlefield_creatures,
                &out.mana_sources,
                &mut out.action_offers,
                &mut out.special_actions,
            );
        }

        // Outside-the-game / Command-zone companion special actions (CR 103.2b / 116.2g / 702.139a)
        if matches!(
            zone,
            PlayerZoneKind::OutsideTheGame | PlayerZoneKind::Command
        ) && object.owner_seat_id == snapshot.viewer_seat_id
        {
            probe_companion_special_actions(
                scope,
                snapshot,
                object,
                native_prog,
                &out.mana_sources,
                &mut out.action_offers,
                &mut out.special_actions,
            );
        }

        // Battlefield ignorable static abilities (CR 116.2e, e.g. Leonin Arbiter `{2}`)
        if zone == PlayerZoneKind::Battlefield {
            probe_pay_to_ignore_static(
                scope,
                snapshot,
                object,
                native_char,
                &out.mana_sources,
                &mut out.action_offers,
                &mut out.special_actions,
            );
        }

        // TurnFaceUp on face-down battlefield permanents
        if zone == PlayerZoneKind::Battlefield
            && object.controller_seat_id == Some(snapshot.viewer_seat_id)
            && (object.face_down.is_some() || !object.face_up_options.is_empty())
        {
            probe_turn_face_up(
                scope,
                snapshot,
                object,
                &out.mana_sources,
                &mut out.action_offers,
                &mut out.special_actions,
            );
        }
    }

    if scope.source.planechase().is_some()
        && propose_single(scope, &PlayerAction::RollPlanarDie {}).is_ok()
    {
        out.special_actions.push(PlayerAction::RollPlanarDie {});
    }
    // Emblem activations
    probe_emblem_activations(
        scope,
        &own_battlefield_creatures,
        &out.mana_sources,
        snapshot,
        &mut out.action_offers,
        &mut out.special_actions,
    );

    out.has_any_legal_non_pass = !out.land_plays.is_empty()
        || !out.castable_spells.is_empty()
        || !out.activatable_abilities.is_empty()
        || !out.special_actions.is_empty();

    out
}

fn native_actor_pool(state: &GameState, actor: SeatId) -> BTreeMap<ManaColor, u32> {
    let mut pool = BTreeMap::new();
    for kind in ManaType::ALL {
        let amt = rules_int_to_u32(&state.execution().mana(actor, kind));
        if amt > 0 {
            pool.insert(wire_mana_color(kind), amt);
        }
    }
    pool
}

fn native_characteristics<'a>(
    scope: &NativeScope<'_>,
    evaluated: Option<&'a EvaluatedCharacteristics>,
    handle: &PlayerHandle,
) -> Option<&'a ObjectCharacteristics> {
    let evaluated = evaluated?;
    let NativeReference::Object(id) = scope.reference(handle).ok()? else {
        return None;
    };
    evaluated.get(id)
}

fn native_program<'a>(scope: &'a NativeScope<'a>, handle: &PlayerHandle) -> Option<&'a Program> {
    let NativeReference::Object(id) = scope.reference(handle).ok()? else {
        return None;
    };
    let physical = scope.source.execution().window().cards().get(id)?;
    scope.source.execution().printed_face(physical)
}

fn is_snow_object(object: &PlayerObject, native_char: Option<&ObjectCharacteristics>) -> bool {
    if native_char.is_some_and(|c| c.defined.supertypes.contains(&Supertype::Snow)) {
        return true;
    }
    if let PlayerObjectIdentity::Known {
        characteristics, ..
    } = &object.identity
    {
        return characteristics.type_line.contains("Snow");
    }
    false
}

fn is_potential_land(
    object: &PlayerObject,
    native_char: Option<&ObjectCharacteristics>,
    native_prog: Option<&Program>,
) -> bool {
    if object
        .public_properties
        .as_ref()
        .is_some_and(|p| p.card_types.contains(&PlayerCardType::Land))
    {
        return true;
    }
    if native_char.is_some_and(|c| c.current_types.contains(&CardType::Land)) {
        return true;
    }
    if native_prog.is_some_and(|p| {
        p.card_types.contains(&CardType::Land)
            || p.modal_back
                .as_deref()
                .is_some_and(|b| b.card_types.contains(&CardType::Land))
    }) {
        return true;
    }
    if let PlayerObjectIdentity::Known {
        characteristics, ..
    } = &object.identity
        && characteristics.type_line.contains("Land")
    {
        return true;
    }
    if let Some(tf) = &object.transform_face
        && tf.opposite.type_line.contains("Land")
    {
        return true;
    }
    false
}

fn is_pure_land_without_spell_face(
    object: &PlayerObject,
    native_char: Option<&ObjectCharacteristics>,
    native_prog: Option<&Program>,
) -> bool {
    let is_land = object
        .public_properties
        .as_ref()
        .is_some_and(|p| p.card_types.contains(&PlayerCardType::Land))
        || native_char.is_some_and(|c| c.current_types.contains(&CardType::Land));
    if !is_land {
        return false;
    }
    // Check if it has an adventure, modal back spell face, or split face.
    if object.adventure_face.is_some() || object.split_faces.is_some() {
        return false;
    }
    if let Some(p) = native_prog
        && (p.adventure.is_some()
            || p.modal_back
                .as_deref()
                .is_some_and(|b| !b.card_types.contains(&CardType::Land)))
    {
        return false;
    }
    true
}

fn probe_land_play(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    own_hand_handles: &[PlayerHandle],
) -> Option<PlayerAction> {
    let basic = PlayerAction::PlayLand {
        source: object.handle.clone(),
    };
    let Err(error) = propose_single(scope, &basic) else {
        return Some(basic);
    };
    // All three land commands check the same zone permissions, turn allowance
    // and timing before processing an entry choice. Keep probing other lands: a flash
    // land can be legal in the exact window where an ordinary land failed.
    if matches!(
        error.native_error(),
        Some(
            GameError::Turn(TurnError::LandLimitReached)
                | GameError::Effect(
                    EffectError::NotOwnHand | EffectError::CastingFromZoneProhibited
                )
                | GameError::Effect(EffectError::Timing(
                    TimingError::MainPhaseRequired | TimingError::StackNotEmpty
                ))
        )
    ) {
        return None;
    }
    // Entry-color lands (e.g. "As ~ enters, choose a color").
    for color in [
        ManaColor::White,
        ManaColor::Blue,
        ManaColor::Black,
        ManaColor::Red,
        ManaColor::Green,
    ] {
        let act = PlayerAction::PlayLandWithEntryColor {
            source: object.handle.clone(),
            color,
        };
        if propose_single(scope, &act).is_ok() {
            return Some(act);
        }
    }
    // Entry-reveal lands (e.g. "reveal a card from your hand, or enters tapped").
    let reveal_none = PlayerAction::PlayLandWithEntryReveal {
        source: object.handle.clone(),
        reveal: None,
    };
    if propose_single(scope, &reveal_none).is_ok() {
        return Some(reveal_none);
    }
    for hand_card in own_hand_handles {
        if hand_card == &object.handle {
            continue;
        }
        let act = PlayerAction::PlayLandWithEntryReveal {
            source: object.handle.clone(),
            reveal: Some(hand_card.clone()),
        };
        if propose_single(scope, &act).is_ok() {
            return Some(act);
        }
    }
    None
}

fn classify_mana_source(
    object: &PlayerObject,
    ability: &PlayerHandle,
    before_pool: &BTreeMap<ManaColor, u32>,
    after_state: &GameState,
    actor: SeatId,
    is_creature: bool,
    is_snow: bool,
) -> ManaSourceInfo {
    if let Some(pending) = after_state.pending_decision()
        && let RuleFrame::ManaColor(frame) = pending.frame()
    {
        let colors: BTreeSet<ManaColor> = frame
            .colors()
            .iter()
            .copied()
            .map(wire_mana_color)
            .collect();
        let amount = rules_int_to_u32(frame.amount());
        return ManaSourceInfo::choose_color(
            object.handle.clone(),
            ability.clone(),
            amount,
            colors,
            is_creature,
            is_snow,
        );
    }

    let after_pool = native_actor_pool(after_state, actor);
    let mut diff: BTreeMap<ManaColor, u32> = BTreeMap::new();
    for (color, after_amt) in after_pool {
        let before_amt = before_pool.get(&color).copied().unwrap_or(0);
        if after_amt > before_amt {
            diff.insert(color, after_amt - before_amt);
        }
    }
    // A legal activation may produce zero mana. Keep the action available
    // without crediting a guessed amount or colour to an automatic payment.
    ManaSourceInfo::fixed_bundle(
        object.handle.clone(),
        ability.clone(),
        diff,
        is_creature,
        is_snow,
    )
}

fn is_castable_zone(zone: PlayerZoneKind, object: &PlayerObject, viewer: Uuid) -> bool {
    match zone {
        PlayerZoneKind::Hand => object.owner_seat_id == viewer,
        PlayerZoneKind::Graveyard => true,
        PlayerZoneKind::Exile => {
            object.may_play_from_exile
                || object.may_cast_free_from_exile
                || object.foretold_on_turn.is_some()
                || object.plotted_on_turn.is_some()
                || object.warped_on_turn.is_some()
                || object.owner_seat_id == viewer
        }
        PlayerZoneKind::Command => object.owner_seat_id == viewer,
        PlayerZoneKind::Library => object.may_play_from_library,
        PlayerZoneKind::Battlefield
        | PlayerZoneKind::Stack
        | PlayerZoneKind::OutsideTheGame
        | PlayerZoneKind::Ante
        | PlayerZoneKind::AbsolutelyRemoved => false,
    }
}

fn object_mana_cost(object: &PlayerObject, native_prog: Option<&Program>) -> ParsedManaCost {
    if let Some(prog) = native_prog {
        let mc = program_mana_cost(prog);
        if mc.total() > 0 || mc.has_x || !mc.hybrid.is_empty() {
            return mc;
        }
    }
    match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics
            .mana_cost
            .as_deref()
            .map(ParsedManaCost::parse)
            .unwrap_or_default(),
        PlayerObjectIdentity::Concealed {} => ParsedManaCost::default(),
    }
}

fn object_cost_text(object: &PlayerObject) -> String {
    match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics.mana_cost.clone().unwrap_or_default(),
        PlayerObjectIdentity::Concealed {} => String::new(),
    }
}

fn commander_tax_generic(object: &PlayerObject, zone: PlayerZoneKind) -> u32 {
    if zone != PlayerZoneKind::Command {
        return 0;
    }
    let Some(cmd) = &object.commander else {
        return 0;
    };
    let casts: u32 = String::from(cmd.command_zone_casts.clone())
        .parse()
        .unwrap_or(0);
    casts.saturating_mul(2)
}

mod cast_variants;
pub(crate) use cast_variants::prices;
mod face_up_costs;
mod mana_choices;
use cast_variants::probe_spell_object;
pub(crate) use mana_choices::quote_mana_output;

/// A static target discount may make X larger than the printed-price
/// solver allows. Quote both exact totals at each X. Only a second
/// successful payment at the same X needs a separate cost choice.
#[allow(clippy::too_many_arguments)]
fn probe_discounted_x(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    base: &ParsedManaCost,
    mana_sources: &[ManaSourceInfo],
    targets: &[PlayerTarget],
    discount: u32,
) -> Option<CastableSpell> {
    if base.x_count == 0 {
        return None;
    }
    let mut minimum = base.clone();
    minimum.generic = minimum.generic.saturating_sub(discount);
    let spell_policy = scope
        .object(&object.handle)
        .ok()
        .map(|id| {
            scope
                .source
                .execution()
                .cast_mana_spend_policy(scope.binding.actor, id)
        })
        .unwrap_or_else(|| {
            scope
                .source
                .execution()
                .general_mana_spend_policy(scope.binding.actor)
        });
    let (base_x, x_overflow) =
        max_affordable_x_checked_with_policy(&minimum, snapshot, mana_sources, &spell_policy);
    let unclamped =
        base_x.saturating_add(discount.saturating_sub(base.generic).div_ceil(base.x_count));
    let limit = unclamped.min(MAX_OFFERED_X);
    let mut first = None;
    let mut choices = Vec::new();
    let mut alternatives = Vec::new();
    for x in 0..=limit {
        let full = base.with_x(x);
        let mut reduced = full.clone();
        reduced.generic = reduced.generic.saturating_sub(discount);
        let mut found = false;
        for cost in std::iter::once(&full).chain((reduced != full).then_some(&reduced)) {
            let text = cost.format_mana_text();
            let Some(quote) =
                spell_mana_plans(scope, &object.handle, false, cost, snapshot, mana_sources)
                    .into_iter()
                    .find_map(|plan| {
                        probe_cast_with_resources_simple(
                            scope,
                            object,
                            zone,
                            &text,
                            &plan,
                            None,
                            false,
                            Some(x),
                            false,
                            &[],
                            targets,
                        )
                    })
            else {
                continue;
            };
            if quote.untargeted || quote.legal_targets.is_empty() {
                return None;
            }
            if found {
                let mut option = spell_to_cost_option(
                    format!("target-x-{x}"),
                    "Reduced cost".into(),
                    &quote,
                    vec![],
                );
                option.x = Some(x);
                alternatives.push(option);
            } else {
                choices.push(crate::player_wire::PlayerCastXOffer {
                    x,
                    cost: text,
                    slots: None,
                    target_query: None,
                    target_plans: vec![],
                    use_slot_targets: false,
                    hybrid_choices: vec![],
                    payment: quote.payment.clone(),
                    taps: quote.taps.clone(),
                    pay_sources: quote.pay_sources.clone(),
                    targets: Some(quote.legal_targets.clone()),
                });
                first = Some(quote);
                found = true;
            }
        }
    }
    if limit == MAX_OFFERED_X {
        let next_x = MAX_OFFERED_X.saturating_add(1);
        let full = base.with_x(next_x);
        let mut reduced = full.clone();
        reduced.generic = reduced.generic.saturating_sub(discount);
        let overflow = std::iter::once(&full)
            .chain((reduced != full).then_some(&reduced))
            .any(|cost| {
                let text = cost.format_mana_text();
                spell_mana_plans(scope, &object.handle, false, cost, snapshot, mana_sources)
                    .into_iter()
                    .any(|plan| {
                        probe_cast_with_resources_simple(
                            scope,
                            object,
                            zone,
                            &text,
                            &plan,
                            None,
                            false,
                            Some(next_x),
                            false,
                            &[],
                            targets,
                        )
                        .is_some()
                    })
            });
        if overflow && let Some(error) = &scope.probe_error {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
    } else if x_overflow
        && (!choices.is_empty() || base_x == 0)
        && let Some(error) = &scope.probe_error
    {
        error.get_or_init(|| NativeBridgeError::TargetCapacity);
    }
    let mut result = first?;
    result.cost_text = object_cost_text(object);
    result.x_choices = Some(choices);
    result.cost_options = (!alternatives.is_empty()).then_some(alternatives);
    Some(result)
}

/// A legal printed-cost cast does not imply it is the only price.
/// Keep both partitions of one target-conditioned generic modifier.
/// Probe the actual game after each tap plan, including the cheaper
/// branch when the printed cost cannot be paid at all.
#[allow(clippy::too_many_arguments)]
fn probe_target_prices(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    program: &Program,
    base: &ParsedManaCost,
    mana_sources: &[ManaSourceInfo],
    targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    use spellwake_engine::program::{BodyTarget, CastReduction, ProgramKind, ValueExpr};
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    if zone != PlayerZoneKind::Hand
        || !base.hybrid.is_empty()
        || program.split.is_some()
        || def.modes.is_some()
        || !program.additional_cast_costs.is_empty()
        || def.body.target_division_expr().is_some()
    {
        return None;
    }
    if base.has_x {
        let [CastReduction::IfTargets { discount, .. }] = program.cast_reductions.as_slice() else {
            return None;
        };
        if program.graveyard_exile_x_cost
            || def.body.permanent_target_bounds().is_some()
            || def.body.target.multi_target().is_some()
        {
            return None;
        }
        return probe_discounted_x(
            scope,
            snapshot,
            object,
            zone,
            base,
            mana_sources,
            targets,
            u32::from(*discount),
        );
    }
    let (filter, changed) = match program.cast_reductions.as_slice() {
        [CastReduction::IfTargets { filter, discount }] => {
            let mut reduced = base.clone();
            reduced.generic = reduced.generic.saturating_sub(u32::from(*discount));
            (filter, reduced)
        }
        [
            CastReduction::Increase {
                amount,
                condition: None,
                if_targets: Some(filter),
            },
        ] => {
            let ValueExpr::Literal(delta) = amount.as_ref() else {
                return None;
            };
            (filter, base.with_extra_generic(rules_int_to_u32(delta)))
        }
        _ => return None,
    };
    if changed == *base {
        return None;
    }
    let grouped = matches!(&def.body.target, BodyTarget::MultiTarget(_));
    if grouped
        && (!fixed_ordered_slots(Some(program)) || def.body.target.multi_target()?.slots.len() != 2)
    {
        return None;
    }
    let mut quotes = Vec::new();
    let mut first: Option<CastableSpell> = None;
    for (applies, cost) in [(false, base), (true, &changed)] {
        let text = cost.format_mana_text();
        for plan in spell_mana_plans(scope, &object.handle, false, cost, snapshot, mana_sources) {
            let price = GroupPrice {
                target_filter: Some((filter.as_ref(), applies)),
                ..Default::default()
            };
            let spell = if grouped {
                probe_announced_groups(
                    scope,
                    snapshot,
                    object,
                    zone,
                    Some(program),
                    &text,
                    &plan,
                    &[],
                    targets,
                    &mut false,
                    price,
                )
            } else if def
                .body
                .permanent_target_bounds()
                .is_some_and(|(min, max)| min != max || max > 1)
            {
                variable_spell(
                    scope,
                    snapshot,
                    object,
                    zone,
                    Some(program),
                    &text,
                    &plan,
                    &[],
                    targets,
                    price,
                )
            } else {
                probe_standard_cast_with_plan(scope, object, zone, &text, &plan, targets)
            };
            let Some(spell) = spell else { continue };
            quotes.push(spell_to_cost_option(
                format!("target-price-{}", quotes.len()),
                if !applies {
                    "Printed cost"
                } else if changed.generic < base.generic {
                    "Reduced cost"
                } else {
                    "Increased cost"
                }
                .into(),
                &spell,
                vec![],
            ));
            if let Some(existing) = &mut first {
                for t in spell.legal_targets {
                    if !existing.legal_targets.contains(&t) {
                        existing.legal_targets.push(t);
                    }
                }
            } else {
                first = Some(spell);
            }
            break;
        }
    }
    let mut spell = first?;
    if quotes.len() > 1 {
        spell.cost_options = Some(quotes);
    }
    Some(spell)
}

#[allow(clippy::too_many_arguments)]
fn probe_primary_cast(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    evaluated: Option<&EvaluatedCharacteristics>,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[PlayerTarget],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
) -> Option<CastableSpell> {
    let base_cost = object_mana_cost(object, native_prog)
        .with_extra_generic(commander_tax_generic(object, zone));
    let cost_text = object_cost_text(object);
    if let Some(program) = native_prog
        && let Some(offer) = probe_target_prices(
            scope,
            snapshot,
            object,
            zone,
            program,
            &base_cost,
            mana_sources,
            candidate_targets,
        )
    {
        return Some(offer);
    }

    // 1. Standard cast (CastUntargeted / CastTargeted / CastWithResources) â€” covers hand,
    //    command zone, impulse exile, library, graveyard self-cast, flashback, granted flashback,
    //    and free casts (Plot / may_cast_free_from_exile).
    let mut standard_costs: Vec<(ParsedManaCost, bool)> = Vec::new();
    let mut x_costs: Vec<ParsedManaCost> = Vec::new();
    if object.plotted_on_turn.is_some() || object.may_cast_free_from_exile {
        standard_costs.push((ParsedManaCost::default(), false));
    }
    if zone == PlayerZoneKind::Exile
        && object.foretold_on_turn.is_some()
        && let Some(ExileAction::Foretell { price, x_symbols }) =
            native_prog.and_then(|p| p.exile_action.as_ref())
    {
        let ft_cost = ParsedManaCost::from_native(price, &[], *x_symbols);
        if ft_cost.has_x {
            x_costs.push(ft_cost);
        } else {
            standard_costs.push((ft_cost, false));
        }
    }
    if zone == PlayerZoneKind::Graveyard
        && let Some(fb) = native_prog.and_then(|p| p.flashback.as_ref())
    {
        let fb_x = native_prog.map_or(0, |p| p.flashback_x_mana_symbols);
        let fb_cost = ParsedManaCost::from_native(fb, &[], fb_x);
        if fb_cost.has_x {
            x_costs.push(fb_cost);
        } else {
            standard_costs.push((fb_cost, false));
        }
    }
    if zone == PlayerZoneKind::Graveyard
        && let Some(spellwake_engine::program::GraveyardSelfCast::WithAlternativeCost {
            mana, ..
        }) = native_prog.and_then(|p| p.graveyard_self_cast.as_ref())
    {
        standard_costs.push((ParsedManaCost::from_native(mana, &[], 0), false));
    }
    let exile_for_x = native_prog.is_some_and(|p| p.graveyard_exile_x_cost);
    if base_cost.has_x || exile_for_x {
        x_costs.push(base_cost.clone());
    } else {
        standard_costs.push((base_cost.clone(), false));
    }
    if zone == PlayerZoneKind::Graveyard
        && !base_cost.has_x
        && native_prog.is_none_or(|p| p.flashback.is_some() || p.split.is_some())
    {
        // The engine selects granted flashback automatically in the absence
        // of printed flashback. Probe the explicit override when both prices
        // can apply, including a split card with flashback on its selected half.
        standard_costs.push((base_cost.clone(), true));
    }

    let is_modal_spell = native_prog.is_some_and(|p| {
        matches!(
            &p.kind,
            spellwake_engine::program::ProgramKind::Spell(s) if s.modes.is_some()
        )
    });
    let mut stage1_ran_for_base = false;
    let mut stage1_saw_payment_error = false;
    for (cost_variant, use_granted_flashback) in if is_modal_spell {
        Vec::new()
    } else {
        standard_costs
    } {
        for mut plan in spell_mana_plans(
            scope,
            &object.handle,
            use_granted_flashback,
            &cost_variant,
            snapshot,
            mana_sources,
        ) {
            if use_granted_flashback {
                plan.payment.use_granted_flashback = true;
            }
            let is_base_variant =
                !base_cost.has_x && !use_granted_flashback && cost_variant == base_cost;
            let mut variant_payment_error = false;
            let base_spell = variable_spell(
                scope,
                snapshot,
                object,
                zone,
                native_prog,
                &cost_text,
                &plan,
                &[],
                candidate_targets,
                GroupPrice::default(),
            )
            .or_else(|| {
                // Multiple required slots cannot be supplied through the
                // scalar action. Avoid probing it once for each bystander.
                if fixed_ordered_slots(native_prog) {
                    return None;
                }
                if !plan.hybrid_choices.is_empty()
                    || use_granted_flashback
                    || native_prog.and_then(fixed_division).is_some()
                {
                    probe_cast_with_resources_observing(
                        scope,
                        object,
                        zone,
                        &cost_text,
                        &plan,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        candidate_targets,
                        None,
                        None,
                        &[],
                        &mut variant_payment_error,
                    )
                } else {
                    probe_standard_cast_with_plan_observing(
                        scope,
                        object,
                        zone,
                        &cost_text,
                        &plan,
                        candidate_targets,
                        &mut variant_payment_error,
                    )
                }
            })
            .or_else(|| {
                probe_multi_target_cast(
                    scope,
                    snapshot,
                    object,
                    zone,
                    native_prog,
                    &cost_text,
                    &plan,
                    &[],
                    candidate_targets,
                    &mut variant_payment_error,
                )
            });
            if is_base_variant {
                stage1_ran_for_base = true;
                stage1_saw_payment_error |= variant_payment_error;
            }
            if let Some(mut spell) = base_spell {
                if let Some(prog) = native_prog {
                    spell.kicker_options = probe_kicker_options(
                        scope,
                        snapshot,
                        object,
                        &cost_variant,
                        prog,
                        mana_sources,
                        candidate_targets,
                    );
                }
                if is_base_variant
                    && spell.kicker_options.is_none()
                    && spell.modes.is_none()
                    && has_delve_ability(
                        scope,
                        object,
                        evaluated,
                        native_characteristics(scope, evaluated, &object.handle),
                    )
                    && base_cost.generic > 0
                    && !own_graveyard_handles.is_empty()
                {
                    let delve_opts = probe_delve_cost_options(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        &base_cost,
                        mana_sources,
                        own_graveyard_handles,
                        candidate_targets,
                    );
                    if !delve_opts.is_empty() {
                        if delve_opts.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                            if let Some(error) = &scope.probe_error {
                                error.get_or_init(|| NativeBridgeError::TargetCapacity);
                            }
                            return None;
                        }
                        let mut options = Vec::with_capacity(1 + delve_opts.len());
                        options.push(spell_to_cost_option(
                            "normal".to_owned(),
                            "Cast without Delve".to_owned(),
                            &spell,
                            Vec::new(),
                        ));
                        options.extend(delve_opts);
                        spell.cost_options = Some(options);
                    }
                }
                // The printed and granted flashback prices can both be legal.
                // Keep each verified payment with its own targets and mana plan.
                if zone == PlayerZoneKind::Graveyard
                    && !base_cost.has_x
                    && !use_granted_flashback
                    && spell.cost_options.is_none()
                    && spell.kicker_options.is_none()
                    && spell.modes.is_none()
                    && let Some(printed) = native_prog.and_then(|p| p.flashback.as_ref())
                    && cost_variant == ParsedManaCost::from_native(printed, &[], 0)
                    && let Some(mut granted) = spell_mana_plans(
                        scope,
                        &object.handle,
                        true,
                        &base_cost,
                        snapshot,
                        mana_sources,
                    )
                    .into_iter()
                    .next()
                {
                    spell.cost_text = cost_variant.format_mana_text();
                    granted.payment.use_granted_flashback = true;
                    let mut refused = false;
                    if let Some(other) = probe_cast_with_resources_observing(
                        scope,
                        object,
                        zone,
                        &cost_text,
                        &granted,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        candidate_targets,
                        None,
                        None,
                        &[],
                        &mut refused,
                    ) {
                        spell.cost_options = Some(vec![
                            spell_to_cost_option(
                                "printed-flashback".into(),
                                "Printed flashback".into(),
                                &spell,
                                Vec::new(),
                            ),
                            spell_to_cost_option(
                                "granted-flashback".into(),
                                "Granted flashback".into(),
                                &other,
                                Vec::new(),
                            ),
                        ]);
                    }
                }
                return Some(spell);
            }
        }
    }

    // 2. X-spells (including Foretell X and Flashback X): probe every affordable X (0..=max_x).
    for x_cost in x_costs {
        let all_exile_pool: Vec<PlayerCastResource> = if exile_for_x {
            own_graveyard_handles
                .iter()
                .filter(|h| *h != &object.handle)
                .map(|h| PlayerCastResource::ExileGraveyardCardForSpell { source: h.clone() })
                .collect()
        } else {
            Vec::new()
        };
        let pool: Vec<PlayerCastResource> = all_exile_pool
            .iter()
            .take(crate::player_wire::MAX_PLAYER_ITEMS.saturating_sub(1))
            .cloned()
            .collect();
        let x_spell_policy = scope
            .object(&object.handle)
            .ok()
            .map(|id| {
                scope
                    .source
                    .execution()
                    .cast_mana_spend_policy(scope.binding.actor, id)
            })
            .unwrap_or_else(|| {
                scope
                    .source
                    .execution()
                    .general_mana_spend_policy(scope.binding.actor)
            });
        let (mana_limit, mana_overflow) =
            max_affordable_x_checked_with_policy(&x_cost, snapshot, mana_sources, &x_spell_policy);
        let max_x = if exile_for_x {
            let available = u32::try_from(pool.len()).unwrap_or(u32::MAX);
            if x_cost.x_count == 0 {
                available
            } else {
                available.min(mana_limit)
            }
        } else {
            mana_limit
        };
        let mut choices: Vec<crate::player_wire::PlayerCastXOffer> = Vec::new();
        let mut best_spell: Option<CastableSpell> = None;
        for x in 0..=max_x {
            let concrete = x_cost.with_x(x);
            for plan in spell_mana_plans(
                scope,
                &object.handle,
                false,
                &concrete,
                snapshot,
                mana_sources,
            ) {
                if let Some(spell) = variable_spell(
                    scope,
                    snapshot,
                    object,
                    zone,
                    native_prog,
                    &concrete.format_mana_text(),
                    &plan,
                    &pool[..if exile_for_x { x as usize } else { 0 }],
                    candidate_targets,
                    GroupPrice {
                        x: Some(x),
                        ..Default::default()
                    },
                )
                .or_else(|| {
                    if fixed_ordered_slots(native_prog) {
                        return None;
                    }
                    probe_cast_with_resources_simple(
                        scope,
                        object,
                        zone,
                        &concrete.format_mana_text(),
                        &plan,
                        None,
                        false,
                        Some(x),
                        false,
                        &pool[..if exile_for_x { x as usize } else { 0 }],
                        candidate_targets,
                    )
                })
                .or_else(|| {
                    probe_announced_groups(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        &concrete.format_mana_text(),
                        &plan,
                        &pool[..if exile_for_x { x as usize } else { 0 }],
                        candidate_targets,
                        &mut false,
                        GroupPrice {
                            x: Some(x),
                            ..Default::default()
                        },
                    )
                }) {
                    choices.push(crate::player_wire::PlayerCastXOffer {
                        slots: spell.slots.clone(),
                        target_query: spell.target_query,
                        target_plans: spell.target_plans.clone(),
                        use_slot_targets: spell.use_slot_targets,
                        hybrid_choices: plan.hybrid_choices.clone(),
                        x,
                        cost: concrete.format_mana_text(),
                        taps: spell.taps.clone(),
                        pay_sources: spell.pay_sources.clone(),
                        payment: spell.payment.clone(),
                        targets: if spell.untargeted || spell.slots.is_some() {
                            None
                        } else {
                            Some(spell.legal_targets.clone())
                        },
                    });
                    best_spell = Some(spell);
                    break;
                }
            }
        }
        if max_x == MAX_OFFERED_X {
            let next_x = MAX_OFFERED_X.saturating_add(1);
            let next_resources = if exile_for_x {
                all_exile_pool.get(..next_x as usize)
            } else {
                Some(&[][..])
            };
            if let Some(next_resources) = next_resources {
                let concrete = x_cost.with_x(next_x);
                let overflow = spell_mana_plans(
                    scope,
                    &object.handle,
                    false,
                    &concrete,
                    snapshot,
                    mana_sources,
                )
                .into_iter()
                .any(|plan| {
                    variable_spell(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        &concrete.format_mana_text(),
                        &plan,
                        next_resources,
                        candidate_targets,
                        GroupPrice {
                            x: Some(next_x),
                            ..Default::default()
                        },
                    )
                    .or_else(|| {
                        if fixed_ordered_slots(native_prog) {
                            return None;
                        }
                        probe_cast_with_resources_simple(
                            scope,
                            object,
                            zone,
                            &concrete.format_mana_text(),
                            &plan,
                            None,
                            false,
                            Some(next_x),
                            false,
                            next_resources,
                            candidate_targets,
                        )
                    })
                    .or_else(|| {
                        probe_announced_groups(
                            scope,
                            snapshot,
                            object,
                            zone,
                            native_prog,
                            &concrete.format_mana_text(),
                            &plan,
                            next_resources,
                            candidate_targets,
                            &mut false,
                            GroupPrice {
                                x: Some(next_x),
                                ..Default::default()
                            },
                        )
                    })
                    .is_some()
                });
                if overflow && let Some(error) = &scope.probe_error {
                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                }
            }
        } else if mana_overflow
            && (!exile_for_x || all_exile_pool.len() > mana_limit as usize)
            && (best_spell.is_some() || mana_limit == 0)
            && let Some(error) = &scope.probe_error
        {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
        if let Some(mut spell) = best_spell {
            if exile_for_x
                && all_exile_pool.len() >= crate::player_wire::MAX_PLAYER_ITEMS
                && let Some(error) = &scope.probe_error
            {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            spell.cost_text = cost_text.clone();
            // The last successful probe is only a witness. Its groups and
            // distribution must not be inherited by lower values of X.
            spell.slots = None;
            spell.target_plans.clear();
            spell.use_slot_targets = false;
            spell.x_choices = Some(choices);
            if exile_for_x {
                // The sample is a witness, never permission to spend those cards.
                spell.resources.clear();
                spell.x_resources = pool;
            }
            return Some(spell);
        }
    }

    let modal_base = if object.plotted_on_turn.is_some() || object.may_cast_free_from_exile {
        ParsedManaCost::default()
    } else {
        base_cost.clone()
    };
    if let Some(spell) = probe_mode_prices(
        scope,
        snapshot,
        object,
        zone,
        &modal_base,
        mana_sources,
        candidate_targets,
        native_prog,
    ) {
        return Some(spell);
    }

    // 6. Modal spells (`modes: [0..N]`).
    if let Some(plan) = spell_mana_plans(
        scope,
        &object.handle,
        false,
        &modal_base,
        snapshot,
        mana_sources,
    )
    .into_iter()
    .next()
        && let Some(spell) = probe_modal_spell(
            scope,
            object,
            zone,
            &modal_base.format_mana_text(),
            &plan,
            candidate_targets,
            native_prog,
        )
    {
        return Some(spell);
    }

    // 8. Resource-backed casts: Escape, Jump-start, Retrace, DiscardForSpell, SacrificeForSpell.
    if let Some(spell) = probe_resource_backed_cast(
        scope,
        snapshot,
        object,
        zone,
        native_prog,
        evaluated,
        &base_cost,
        &cost_text,
        mana_sources,
        own_hand_handles,
        own_graveyard_handles,
        own_battlefield_objects,
        candidate_targets,
    ) {
        return Some(spell);
    }

    // 8b. Extra cast costs with a mana branch (e.g. Eaten Alive: "sacrifice a creature or pay {3}{B}").
    //     `ExtraActivationCost::PayMana` debits from remaining floating mana AFTER the base spell
    //     payment is reserved, so `taps` must cover `base_cost + extra_mana` while `payment`
    //     only pays `base_cost`.
    if !base_cost.has_x
        && let Some(prog) = native_prog
    {
        let mut extra_mana_options: Vec<&ManaCost> = Vec::new();
        for extra in &prog.extra_cast_costs {
            match extra {
                spellwake_engine::activated::ExtraActivationCost::PayMana(mc) => {
                    extra_mana_options.push(mc);
                }
                spellwake_engine::activated::ExtraActivationCost::Either(a, b) => {
                    if let spellwake_engine::activated::ExtraActivationCost::PayMana(mc) =
                        a.as_ref()
                    {
                        extra_mana_options.push(mc);
                    }
                    if let spellwake_engine::activated::ExtraActivationCost::PayMana(mc) =
                        b.as_ref()
                    {
                        extra_mana_options.push(mc);
                    }
                }
                _ => {}
            }
        }
        for extra_mc in extra_mana_options {
            let extra_parsed = ParsedManaCost::from_native(extra_mc, &[], 0);
            let combined_cost = base_cost.with_extra_cost(&extra_parsed);
            let spell_policy = scope
                .object(&object.handle)
                .ok()
                .map(|id| {
                    scope
                        .source
                        .execution()
                        .cast_mana_spend_policy(scope.binding.actor, id)
                })
                .unwrap_or_else(|| {
                    scope
                        .source
                        .execution()
                        .general_mana_spend_policy(scope.binding.actor)
                });
            if let Some(full_plan) = spell_mana_plans(
                scope,
                &object.handle,
                false,
                &combined_cost,
                snapshot,
                mana_sources,
            )
            .into_iter()
            .next()
                && let Some(base_payment) =
                    carve_base_payment(&base_cost, &extra_parsed, &full_plan.payment, &spell_policy)
            {
                let combined_plan = ManaPlan {
                    taps: full_plan.taps,
                    payment: base_payment,
                    hybrid_choices: full_plan.hybrid_choices,
                    requires_color_choice: full_plan.requires_color_choice,
                };
                if let Some(spell) = probe_standard_cast_with_plan(
                    scope,
                    object,
                    zone,
                    &cost_text,
                    &combined_plan,
                    candidate_targets,
                ) {
                    return Some(spell);
                }
            }
        }
    }

    // 9. Cost-reduction and cost-increase fallback:
    //    The native engine enforces exact payment totals (`ManaPaymentError::WrongTotal`).
    //    Query the engine directly (`quote_effective_cast_costs`) for modified costs
    //    (generic reducers, colored-pip reducers like Morophon/Bard Class/Ragemonger,
    //    free casts like Omniscience, and taxes like Thalia/Defense Grid/Trinisphere).
    //    - If Stage 1 ran on `base_cost` and NO candidate `0..=N` failed with `ManaPaymentError`,
    //      the rejection is non-payment (timing/zone/targets) so Stage 9 cannot succeed.
    //    - If `base_cost` was unaffordable (`!stage1_ran_for_base`), quote directly so
    //      colored-pip or generic reductions still surface without gating on `stage1_saw_payment_error`.
    if !base_cost.has_x && (!stage1_ran_for_base || stage1_saw_payment_error) {
        let is_silent_optional_life = |spell: &CastableSpell| {
            let game = scope.source.execution();
            let actor = scope.binding.actor;
            let has_life_discount = own_battlefield_objects.iter().any(|perm| {
                native_characteristics(scope, evaluated, &perm.handle).is_some_and(|ch| {
                    ch.active_battlefield_rules().any(|rule| {
                        matches!(
                            rule,
                            spellwake_engine::characteristics::StaticContinuousAbility::CostModifier {
                                modifier: spellwake_engine::characteristics::SpellCostModifier::OptionalPayLifeColorDiscount { .. },
                                ..
                            }
                        )
                    })
                })
            });
            has_life_discount
                && spell
                    .sample_action
                    .as_ref()
                    .and_then(|action| {
                        let cmd = PlayerCommand {
                            request_id: Uuid::new_v4(),
                            basis: scope.basis().clone(),
                            action: action.clone(),
                        };
                        scope.propose(&cmd).ok()
                    })
                    .is_some_and(|proposed| {
                        let before = game.life_total(actor);
                        let after = proposed.candidate().state().execution().life_total(actor);
                        before.is_some() && after < before
                    })
        };
        let quoted_costs = quote_effective_cast_costs(scope, object, candidate_targets);
        for effective in &quoted_costs {
            if effective == &base_cost {
                continue;
            }
            let effective_text = effective.format_mana_text();
            let mut ignored = false;
            for plan in spell_mana_plans(
                scope,
                &object.handle,
                false,
                effective,
                snapshot,
                mana_sources,
            ) {
                if let Some(spell) = probe_standard_cast_with_plan(
                    scope,
                    object,
                    zone,
                    &effective_text,
                    &plan,
                    candidate_targets,
                )
                .or_else(|| {
                    probe_multi_target_cast(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        &effective_text,
                        &plan,
                        &[],
                        candidate_targets,
                        &mut ignored,
                    )
                }) {
                    if effective.total() == 0 && is_silent_optional_life(&spell) {
                        continue;
                    }
                    return Some(spell);
                }
            }
        }
        // Fallback only when direct single-target/untargeted quoting could not run
        // (e.g. multi-target spells whose target list cannot be quoted via a single TargetRef).
        if quoted_costs.is_empty() {
            for reduced_generic in (0..base_cost.generic).rev() {
                let mut reduced = base_cost.clone();
                reduced.generic = reduced_generic;
                let mut ignored = false;
                if let Some(plan) = spell_mana_plans(
                    scope,
                    &object.handle,
                    false,
                    &reduced,
                    snapshot,
                    mana_sources,
                )
                .into_iter()
                .next()
                    && let Some(spell) = probe_standard_cast_with_plan(
                        scope,
                        object,
                        zone,
                        &cost_text,
                        &plan,
                        candidate_targets,
                    )
                    .or_else(|| {
                        probe_multi_target_cast(
                            scope,
                            snapshot,
                            object,
                            zone,
                            native_prog,
                            &cost_text,
                            &plan,
                            &[],
                            candidate_targets,
                            &mut ignored,
                        )
                    })
                {
                    return Some(spell);
                }
            }
            if base_cost.total() > 0 {
                let free_plan = ManaPlan::free();
                let mut ignored = false;
                if let Some(spell) = probe_standard_cast_with_plan(
                    scope,
                    object,
                    zone,
                    &cost_text,
                    &free_plan,
                    candidate_targets,
                )
                .or_else(|| {
                    probe_multi_target_cast(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        &cost_text,
                        &free_plan,
                        &[],
                        candidate_targets,
                        &mut ignored,
                    )
                }) && !is_silent_optional_life(&spell)
                {
                    return Some(spell);
                }
            }
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn probe_resource_backed_cast(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    evaluated: Option<&EvaluatedCharacteristics>,
    base_cost: &ParsedManaCost,
    cost_text: &str,
    mana_sources: &[ManaSourceInfo],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
    candidate_targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let native_char = native_characteristics(scope, evaluated, &object.handle);

    // Graveyard Jump-start / Retrace (discard 1 card from hand as cast resource).
    // Driven strictly by engine keywords (printed or granted), never rules text.
    let has_jump_start = object.public_properties.as_ref().is_some_and(|p| {
        p.keywords
            .contains(&crate::player_wire::PlayerKeyword::JumpStart)
    }) || native_char.is_some_and(|c| {
        c.has_keyword(KeywordAbility::JumpStart)
            || evaluated.is_some_and(|ev| {
                scope.source.execution().spell_has_granted_keyword(
                    ev,
                    c,
                    scope.binding.actor,
                    KeywordAbility::JumpStart,
                )
            })
    });
    let has_retrace = object.public_properties.as_ref().is_some_and(|p| {
        p.keywords
            .contains(&crate::player_wire::PlayerKeyword::Retrace)
    }) || native_char.is_some_and(|c| {
        c.has_keyword(KeywordAbility::Retrace)
            || evaluated.is_some_and(|ev| {
                scope.source.execution().spell_has_granted_keyword(
                    ev,
                    c,
                    scope.binding.actor,
                    KeywordAbility::Retrace,
                )
            })
    });
    if zone == PlayerZoneKind::Graveyard && (has_jump_start || has_retrace) {
        let plans = spell_mana_plans(
            scope,
            &object.handle,
            false,
            base_cost,
            snapshot,
            mana_sources,
        );
        let mut options = Vec::new();
        let mut first_spell: Option<CastableSpell> = None;
        for (is_jump_start, prefix) in [(true, "jump-start"), (false, "retrace")] {
            if (is_jump_start && !has_jump_start) || (!is_jump_start && !has_retrace) {
                continue;
            }
            for (idx, hand_card) in own_hand_handles.iter().enumerate() {
                let res = if is_jump_start {
                    PlayerCastResource::JumpStart {
                        source: hand_card.clone(),
                    }
                } else {
                    PlayerCastResource::Retrace {
                        source: hand_card.clone(),
                    }
                };
                if let Some(spell) = plans.iter().find_map(|plan| {
                    probe_cast_with_resources_or_multi(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        cost_text,
                        plan,
                        std::slice::from_ref(&res),
                        candidate_targets,
                    )
                }) {
                    if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                        if let Some(error) = &scope.probe_error {
                            error.get_or_init(|| NativeBridgeError::TargetCapacity);
                        }
                        return None;
                    }
                    let name = object_display_name(snapshot, hand_card);
                    options.push(spell_to_cost_option(
                        format!("{prefix}-{idx}"),
                        format!("Discard {name}"),
                        &spell,
                        vec![res],
                    ));
                    if first_spell.is_none() {
                        first_spell = Some(spell);
                    }
                }
            }
        }
        if let Some(mut spell) = first_spell {
            if !options.is_empty() {
                spell.cost_options = Some(options);
            }
            return Some(spell);
        }
    }

    // Graveyard Escape (printed ConditionalCastCost::Escape or granted EscapeEqualToManaCost).
    // Driven strictly by engine definitions/characteristics with no card-count cap.
    if zone == PlayerZoneKind::Graveyard {
        let gy_abilities_removed = native_char.is_some_and(|c| c.abilities.cast_abilities_removed);
        let mut escape_routes: Vec<(ParsedManaCost, usize, usize)> = Vec::new();
        if !gy_abilities_removed
            && let Some(spellwake_engine::program::ConditionalCastCost::Escape {
                mana,
                exile,
                min_card_types,
                ..
            }) = native_prog.and_then(|p| p.conditional_cost.as_ref())
        {
            escape_routes.push((
                ParsedManaCost::from_native(mana, &[], 0),
                usize::from(*exile),
                usize::from(*min_card_types),
            ));
        }
        if let Some(nc) = native_char {
            for kw in &nc.keywords {
                if let KeywordAbility::EscapeEqualToManaCost { exile } = kw {
                    let route = (base_cost.clone(), usize::from(*exile), 0usize);
                    if !escape_routes.contains(&route) {
                        escape_routes.push(route);
                    }
                }
            }
        }
        if !escape_routes.is_empty() {
            let other_gy: Vec<PlayerHandle> = own_graveyard_handles
                .iter()
                .filter(|h| *h != &object.handle)
                .cloned()
                .collect();
            let mut options = Vec::new();
            let mut first_spell: Option<CastableSpell> = None;
            for (route_idx, (escape_cost, min_exile, min_card_types)) in
                escape_routes.into_iter().enumerate()
            {
                let Some(witness_handles) =
                    select_escape_witness(scope, evaluated, &other_gy, min_exile, min_card_types)
                else {
                    continue;
                };
                let resources: Vec<PlayerCastResource> = witness_handles
                    .into_iter()
                    .map(|h| PlayerCastResource::Escape { source: h })
                    .collect();
                let count = resources.len();
                let escape_cost_text = escape_cost.format_mana_text();
                let plans = spell_mana_plans_with_flags(
                    scope,
                    &object.handle,
                    spellwake_engine::effects::SpellRestrictedSpendFlags {
                        paid_alternative: true,
                        ..Default::default()
                    },
                    &escape_cost,
                    snapshot,
                    mana_sources,
                );
                if let Some(spell) = plans.iter().find_map(|plan| {
                    probe_cast_with_resources_alt(
                        scope,
                        snapshot,
                        object,
                        zone,
                        native_prog,
                        &escape_cost_text,
                        plan,
                        &resources,
                        candidate_targets,
                    )
                }) {
                    if other_gy.len() > crate::player_wire::MAX_PLAYER_ITEMS
                        || options.len() >= crate::player_wire::MAX_PLAYER_ITEMS
                    {
                        if let Some(error) = &scope.probe_error {
                            error.get_or_init(|| NativeBridgeError::TargetCapacity);
                        }
                        return None;
                    }
                    let mut option = spell_to_cost_option(
                        format!("escape-{route_idx}-{count}"),
                        format!("Escape \u{2014} exile {count}"),
                        &spell,
                        resources,
                    );
                    option.use_alternative = true;
                    option.candidates.clone_from(&other_gy);
                    if first_spell.is_none() {
                        first_spell = Some(spell);
                    }
                    options.push(option);
                }
            }
            if let Some(mut spell) = first_spell {
                spell.cost_options = Some(options);
                return Some(spell);
            }
        }
    }

    // Delve (CR 702.66: exile cards from own graveyard to pay {1} each toward generic cost).
    if base_cost.generic > 0
        && !own_graveyard_handles.is_empty()
        && has_delve_ability(scope, object, evaluated, native_char)
    {
        let delve_opts = probe_delve_cost_options(
            scope,
            snapshot,
            object,
            zone,
            native_prog,
            base_cost,
            mana_sources,
            own_graveyard_handles,
            candidate_targets,
        );
        if let Some(first) = delve_opts.first().cloned() {
            return Some(spell_from_cost_options(object, zone, &first, delve_opts));
        }
    }

    // Mandatory discard cast cost (`discard_cast_cost`, e.g. Thrill of Possibility).
    if native_prog.is_some_and(|p| p.discard_cast_cost)
        && let Some(plan) = spell_mana_plans(
            scope,
            &object.handle,
            false,
            base_cost,
            snapshot,
            mana_sources,
        )
        .into_iter()
        .next()
    {
        let mut options = Vec::new();
        let mut first_spell: Option<CastableSpell> = None;
        for (idx, hand_card) in own_hand_handles.iter().enumerate() {
            if hand_card == &object.handle {
                continue;
            }
            let res = PlayerCastResource::DiscardForSpell {
                source: hand_card.clone(),
            };
            if let Some(spell) = probe_cast_with_resources_or_multi(
                scope,
                snapshot,
                object,
                zone,
                native_prog,
                cost_text,
                &plan,
                std::slice::from_ref(&res),
                candidate_targets,
            ) {
                if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                    if let Some(error) = &scope.probe_error {
                        error.get_or_init(|| NativeBridgeError::TargetCapacity);
                    }
                    return None;
                }
                let name = object_display_name(snapshot, hand_card);
                options.push(spell_to_cost_option(
                    format!("discard-{idx}"),
                    format!("Discard {name}"),
                    &spell,
                    vec![res],
                ));
                if first_spell.is_none() {
                    first_spell = Some(spell);
                }
            }
        }
        if let Some(mut spell) = first_spell {
            if !options.is_empty() {
                spell.cost_options = Some(options);
            }
            return Some(spell);
        }
    }

    // Mandatory sacrifice cast cost (`sacrifice_creature_cast_cost`).
    if native_prog.is_some_and(|p| p.sacrifice_creature_cast_cost)
        && let Some(plan) = spell_mana_plans(
            scope,
            &object.handle,
            false,
            base_cost,
            snapshot,
            mana_sources,
        )
        .into_iter()
        .next()
    {
        let mut options = Vec::new();
        let mut first_spell: Option<CastableSpell> = None;
        for (idx, perm) in own_battlefield_objects.iter().enumerate() {
            let res = PlayerCastResource::SacrificeForSpell {
                source: perm.handle.clone(),
            };
            if let Some(spell) = probe_cast_with_resources_or_multi(
                scope,
                snapshot,
                object,
                zone,
                native_prog,
                cost_text,
                &plan,
                std::slice::from_ref(&res),
                candidate_targets,
            ) {
                if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                    if let Some(error) = &scope.probe_error {
                        error.get_or_init(|| NativeBridgeError::TargetCapacity);
                    }
                    return None;
                }
                let name = object_display_name(snapshot, &perm.handle);
                options.push(spell_to_cost_option(
                    format!("sac-{idx}"),
                    format!("Sacrifice {name}"),
                    &spell,
                    vec![res],
                ));
                if first_spell.is_none() {
                    first_spell = Some(spell);
                }
            }
        }
        if let Some(mut spell) = first_spell {
            if !options.is_empty() {
                spell.cost_options = Some(options);
            }
            return Some(spell);
        }
    }

    // Extra cast costs (`prog.extra_cast_costs`), including `Either(Sacrifice, PayMana)`
    // such as Eaten Alive, or `DiscardCards` / `SacrificePermanent` / `ExileObjects` /
    // `TapPermanent` / `BouncePermanent`.
    if !base_cost.has_x
        && let Some(prog) = native_prog
        && !prog.extra_cast_costs.is_empty()
    {
        let mut object_branches: Vec<(&'static str, Vec<PlayerHandle>)> = Vec::new();
        let mut extra_mana_branches: Vec<&ManaCost> = Vec::new();
        collect_extra_cast_branches(
            &prog.extra_cast_costs,
            &object.handle,
            own_hand_handles,
            own_graveyard_handles,
            own_battlefield_objects,
            &mut object_branches,
            &mut extra_mana_branches,
        );
        if !object_branches.is_empty() {
            let mut options = Vec::new();
            let mut first_spell: Option<CastableSpell> = None;
            if let Some(plan) = spell_mana_plans(
                scope,
                &object.handle,
                false,
                base_cost,
                snapshot,
                mana_sources,
            )
            .into_iter()
            .next()
            {
                let mut seen_handles = BTreeSet::new();
                for (branch_idx, (verb, handles)) in object_branches.into_iter().enumerate() {
                    for (obj_idx, handle) in handles.into_iter().enumerate() {
                        if !seen_handles.insert((verb, handle.clone())) {
                            continue;
                        }
                        let res = PlayerCastResource::ExtraCost {
                            source: handle.clone(),
                        };
                        if let Some(spell) = probe_cast_with_resources_or_multi(
                            scope,
                            snapshot,
                            object,
                            zone,
                            native_prog,
                            cost_text,
                            &plan,
                            std::slice::from_ref(&res),
                            candidate_targets,
                        ) {
                            if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                                if let Some(error) = &scope.probe_error {
                                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                                }
                                return None;
                            }
                            let name = object_display_name(snapshot, &handle);
                            options.push(spell_to_cost_option(
                                format!("extra-{branch_idx}-{obj_idx}"),
                                format!("{verb} {name}"),
                                &spell,
                                vec![res],
                            ));
                            if first_spell.is_none() {
                                first_spell = Some(spell);
                            }
                        }
                    }
                }
            }
            let spell_policy = scope
                .object(&object.handle)
                .ok()
                .map(|id| {
                    scope
                        .source
                        .execution()
                        .cast_mana_spend_policy(scope.binding.actor, id)
                })
                .unwrap_or_else(|| {
                    scope
                        .source
                        .execution()
                        .general_mana_spend_policy(scope.binding.actor)
                });
            for (mana_idx, extra_mc) in extra_mana_branches.into_iter().enumerate() {
                let extra_parsed = ParsedManaCost::from_native(extra_mc, &[], 0);
                let combined_cost = base_cost.with_extra_cost(&extra_parsed);
                let extra_text = extra_parsed.format_mana_text();
                let combined_text = combined_cost.format_mana_text();
                if let Some(full_plan) = spell_mana_plans(
                    scope,
                    &object.handle,
                    false,
                    &combined_cost,
                    snapshot,
                    mana_sources,
                )
                .into_iter()
                .next()
                    && let Some(base_payment) = carve_base_payment(
                        base_cost,
                        &extra_parsed,
                        &full_plan.payment,
                        &spell_policy,
                    )
                {
                    let combined_plan = ManaPlan {
                        taps: full_plan.taps,
                        payment: base_payment,
                        hybrid_choices: full_plan.hybrid_choices,
                        requires_color_choice: full_plan.requires_color_choice,
                    };
                    let mut ignored = false;
                    if let Some(spell) = probe_standard_cast_with_plan(
                        scope,
                        object,
                        zone,
                        &combined_text,
                        &combined_plan,
                        candidate_targets,
                    )
                    .or_else(|| {
                        probe_multi_target_cast(
                            scope,
                            snapshot,
                            object,
                            zone,
                            native_prog,
                            &combined_text,
                            &combined_plan,
                            &[],
                            candidate_targets,
                            &mut ignored,
                        )
                    }) {
                        if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                            if let Some(error) = &scope.probe_error {
                                error.get_or_init(|| NativeBridgeError::TargetCapacity);
                            }
                            return None;
                        }
                        options.push(spell_to_cost_option(
                            format!("pay-extra-{mana_idx}"),
                            format!("Pay {extra_text} instead"),
                            &spell,
                            Vec::new(),
                        ));
                        if first_spell.is_none() {
                            first_spell = Some(spell);
                        }
                    }
                }
            }
            if let Some(mut spell) = first_spell {
                if !options.is_empty() {
                    spell.cost_options = Some(options);
                }
                return Some(spell);
            }
        }
    }

    None
}

fn select_escape_witness(
    scope: &NativeScope<'_>,
    evaluated: Option<&EvaluatedCharacteristics>,
    other_gy: &[PlayerHandle],
    min_exile: usize,
    min_card_types: usize,
) -> Option<Vec<PlayerHandle>> {
    if min_card_types == 0 {
        if min_exile == 0 || other_gy.len() < min_exile {
            return None;
        }
        return Some(other_gy[..min_exile].to_vec());
    }
    let mut picked = Vec::new();
    let mut used = vec![false; other_gy.len()];
    let mut seen_types = BTreeSet::new();
    for (idx, handle) in other_gy.iter().enumerate() {
        if seen_types.len() >= min_card_types {
            break;
        }
        let types: BTreeSet<CardType> = native_characteristics(scope, evaluated, handle)
            .map(|c| c.current_types.iter().copied().collect())
            .or_else(|| {
                native_program(scope, handle).map(|p| p.card_types.iter().copied().collect())
            })
            .unwrap_or_default();
        if types.iter().any(|ty| !seen_types.contains(ty)) {
            seen_types.extend(types);
            used[idx] = true;
            picked.push(handle.clone());
        }
    }
    if seen_types.len() < min_card_types {
        return None;
    }
    for (idx, handle) in other_gy.iter().enumerate() {
        if picked.len() >= min_exile {
            break;
        }
        if !used[idx] {
            used[idx] = true;
            picked.push(handle.clone());
        }
    }
    (picked.len() >= min_exile && !picked.is_empty()).then_some(picked)
}

fn quote_effective_cast_costs(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    candidate_targets: &[PlayerTarget],
) -> Vec<ParsedManaCost> {
    let Ok(spell_id) = scope.object(&object.handle) else {
        return Vec::new();
    };
    let game = scope.source.execution();
    let actor = scope.binding.actor;
    let turn = scope.source.turn();
    let try_target = |target: Option<spellwake_engine::targets::TargetRef>| {
        game.quote_cast_mana_cost(
            actor,
            spell_id,
            target,
            spellwake_engine::mana::CastingPayment::default(),
            None,
            turn,
        )
        .map(|quoted| ParsedManaCost::from_native(&quoted, &[], 0))
    };
    if let Some(quoted) = try_target(None) {
        return vec![quoted];
    }
    let mut out = Vec::new();
    for t in candidate_targets {
        if let Ok(native_target) = scope.target(t)
            && let Some(quoted) = try_target(Some(native_target))
            && !out.contains(&quoted)
        {
            out.push(quoted);
        }
    }
    out
}

fn has_delve_ability(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    evaluated: Option<&EvaluatedCharacteristics>,
    native_char: Option<&ObjectCharacteristics>,
) -> bool {
    object.public_properties.as_ref().is_some_and(|p| {
        p.keywords
            .contains(&crate::player_wire::PlayerKeyword::Delve)
    }) || native_char.is_some_and(|c| {
        c.has_keyword(KeywordAbility::Delve)
            || evaluated.is_some_and(|ev| {
                scope.source.execution().spell_has_granted_keyword(
                    ev,
                    c,
                    scope.binding.actor,
                    KeywordAbility::Delve,
                )
            })
    })
}

fn object_display_name(snapshot: &PlayerSnapshot, handle: &PlayerHandle) -> String {
    snapshot
        .visible_objects
        .iter()
        .find(|o| &o.handle == handle)
        .and_then(|o| match &o.identity {
            PlayerObjectIdentity::Known {
                characteristics, ..
            } => Some(characteristics.name.clone()),
            PlayerObjectIdentity::Concealed {} => None,
        })
        .unwrap_or_else(|| "card".to_owned())
}

fn spell_to_cost_option(
    id: String,
    label: String,
    spell: &CastableSpell,
    resources: Vec<PlayerCastResource>,
) -> crate::player_wire::PlayerCastCostOption {
    let mut seen_pay = BTreeSet::new();
    let pay_sources: Vec<PlayerHandle> = spell
        .pay_sources
        .iter()
        .filter(|h| seen_pay.insert((*h).clone()))
        .cloned()
        .collect();
    let (face, adventure, use_alternative, hybrid_choices) = match &spell.sample_action {
        Some(PlayerAction::CastWithResources {
            face,
            adventure,
            use_alternative,
            hybrid_choices,
            ..
        }) => (*face, *adventure, *use_alternative, hybrid_choices.clone()),
        _ => (None, false, false, Vec::new()),
    };
    crate::player_wire::PlayerCastCostOption {
        mode_slots: Vec::new(),
        target_query: spell.target_query,
        target_plans: spell.target_plans.clone(),
        x: None,
        additional: match &spell.sample_action {
            Some(PlayerAction::CastWithResources { additional, .. }) => additional.clone(),
            _ => Vec::new(),
        },
        intent: match &spell.sample_action {
            Some(PlayerAction::CastWithResources { intent, .. }) => intent.clone(),
            _ => None,
        },
        gift_recipient_seat_id: match &spell.sample_action {
            Some(PlayerAction::CastWithResources {
                gift_recipient_seat_id,
                ..
            }) => *gift_recipient_seat_id,
            _ => None,
        },
        face,
        adventure,
        use_alternative,
        hybrid_choices,
        candidates: Vec::new(),
        id,
        label: truncate_utf8_bytes(&label, 256),
        cost: spell.cost_text.clone(),
        taps: spell.taps.clone(),
        pay_sources,
        payment: spell.payment.clone(),
        resources,
        targets: if spell.untargeted || spell.slots.is_some() {
            None
        } else {
            Some(spell.legal_targets.clone())
        },
        slots: spell.slots.clone(),
        use_slot_targets: spell.use_slot_targets,
    }
}

fn spell_from_cost_options(
    object: &PlayerObject,
    zone: PlayerZoneKind,
    first: &crate::player_wire::PlayerCastCostOption,
    options: Vec<crate::player_wire::PlayerCastCostOption>,
) -> CastableSpell {
    let slots = first.slots.as_deref().unwrap_or_default();
    let targets = slots
        .first()
        .and_then(|slot| slot.tuples.first())
        .cloned()
        .or_else(|| {
            let [first, second] = slots else { return None };
            let row = first.second_target_masks.first()?;
            let j = (0..second.targets.len()).find(|j| row[j / 32] & (1 << (j % 32)) != 0)?;
            Some(vec![first.targets[0].clone(), second.targets[j].clone()])
        })
        .unwrap_or_else(|| {
            slots
                .iter()
                .filter_map(|slot| slot.targets.first().cloned())
                .collect()
        });
    let division = slots.first().and_then(|s| s.division.as_ref());
    let (mut fixed_targets, slot_targets) = if first.use_slot_targets {
        (
            Vec::new(),
            grouped_picks(
                &targets,
                &slots.iter().filter_map(|s| s.group).collect::<Vec<_>>(),
            ),
        )
    } else {
        (targets, Vec::new())
    };
    let permanent_targets =
        if division.is_some() || slots.first().is_some_and(|s| s.group.is_some()) {
            std::mem::take(&mut fixed_targets)
        } else {
            Vec::new()
        };
    CastableSpell {
        target_query: first.target_query,
        target_plans: first.target_plans.clone(),
        source: object.handle.clone(),
        zone,
        untargeted: first.targets.is_none() && first.slots.is_none(),
        legal_targets: first.targets.clone().unwrap_or_default(),
        cost_text: first.cost.clone(),
        pay_sources: first.pay_sources.clone(),
        taps: first.taps.clone(),
        payment: first.payment.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: first.slots.clone(),
        use_slot_targets: first.use_slot_targets,
        resources: first.resources.clone(),
        x_resources: Vec::new(),
        cost_options: Some(options),
        sample_action: Some(PlayerAction::CastWithResources {
            adventure: first.adventure,
            face: first.face,
            hybrid_choices: first.hybrid_choices.clone(),
            fixed_targets,
            permanent_targets,
            slot_targets,
            target_division: division.iter().map(|d| d.total.clone()).collect(),
            chosen_x: None,
            modes: Vec::new(),
            use_alternative: first.use_alternative,
            additional: first.additional.clone(),
            intent: first.intent.clone(),
            gift_recipient_seat_id: first.gift_recipient_seat_id,
            sticker_kicker: false,
            source: object.handle.clone(),
            target: first.targets.as_ref().and_then(|t| t.first().cloned()),
            payment: first.payment.clone(),
            resources: first.resources.clone(),
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_delve_cost_options(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    base_cost: &ParsedManaCost,
    mana_sources: &[ManaSourceInfo],
    own_graveyard_handles: &[PlayerHandle],
    candidate_targets: &[PlayerTarget],
) -> Vec<crate::player_wire::PlayerCastCostOption> {
    let other_gy: Vec<PlayerHandle> = own_graveyard_handles
        .iter()
        .filter(|h| *h != &object.handle)
        .cloned()
        .collect();
    let max_delve = other_gy.len().min(base_cost.generic as usize);
    let mut out = Vec::new();
    for count in (1..=max_delve).rev() {
        let mut reduced = base_cost.clone();
        reduced.generic -= count as u32;
        let reduced_text = reduced.format_mana_text();
        let Some(plan) = spell_mana_plans(
            scope,
            &object.handle,
            false,
            &reduced,
            snapshot,
            mana_sources,
        )
        .into_iter()
        .next() else {
            continue;
        };
        if count == 1 && other_gy.len() == 1 {
            for (idx, card) in other_gy.iter().enumerate() {
                let res = vec![PlayerCastResource::Delve {
                    source: card.clone(),
                }];
                if let Some(spell) = probe_cast_with_resources_or_multi(
                    scope,
                    snapshot,
                    object,
                    zone,
                    native_prog,
                    &reduced_text,
                    &plan,
                    &res,
                    candidate_targets,
                ) {
                    if out.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                        if let Some(error) = &scope.probe_error {
                            error.get_or_init(|| NativeBridgeError::TargetCapacity);
                        }
                        return Vec::new();
                    }
                    let name = object_display_name(snapshot, card);
                    out.push(spell_to_cost_option(
                        format!("delve-1-{idx}"),
                        format!("Delve 1 \u{2014} Exile {name}"),
                        &spell,
                        res,
                    ));
                }
            }
        } else {
            let chosen = &other_gy[..count];
            let resources: Vec<PlayerCastResource> = chosen
                .iter()
                .map(|h| PlayerCastResource::Delve { source: h.clone() })
                .collect();
            if let Some(spell) = probe_cast_with_resources_or_multi(
                scope,
                snapshot,
                object,
                zone,
                native_prog,
                &reduced_text,
                &plan,
                &resources,
                candidate_targets,
            ) {
                if other_gy.len() > crate::player_wire::MAX_PLAYER_ITEMS
                    || out.len() >= crate::player_wire::MAX_PLAYER_ITEMS
                {
                    if let Some(error) = &scope.probe_error {
                        error.get_or_init(|| NativeBridgeError::TargetCapacity);
                    }
                    return Vec::new();
                }
                let mut option = spell_to_cost_option(
                    format!("delve-{count}"),
                    format!("Delve \u{2014} exile {count}"),
                    &spell,
                    resources,
                );
                option.candidates.clone_from(&other_gy);
                out.push(option);
            }
        }
    }
    out
}

fn collect_extra_cast_branches<'a>(
    costs: &'a [spellwake_engine::activated::ExtraActivationCost],
    source_handle: &PlayerHandle,
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
    object_branches: &mut Vec<(&'static str, Vec<PlayerHandle>)>,
    extra_mana_branches: &mut Vec<&'a ManaCost>,
) {
    use spellwake_engine::activated::{CostExileZone, ExtraActivationCost};
    for extra in costs {
        match extra {
            ExtraActivationCost::SacrificePermanent { count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                let handles: Vec<PlayerHandle> = own_battlefield_objects
                    .iter()
                    .map(|o| o.handle.clone())
                    .collect();
                if !handles.is_empty() {
                    object_branches.push(("Sacrifice", handles));
                }
            }
            ExtraActivationCost::DiscardCards {
                count,
                whole_hand: false,
                random: false,
                ..
            } if count.is_none_or(|c| c.get() == 1) => {
                let handles: Vec<PlayerHandle> = own_hand_handles
                    .iter()
                    .filter(|h| *h != source_handle)
                    .cloned()
                    .collect();
                if !handles.is_empty() {
                    object_branches.push(("Discard", handles));
                }
            }
            ExtraActivationCost::ExileObjects { zone, count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                let handles: Vec<PlayerHandle> = match zone {
                    CostExileZone::Graveyard => own_graveyard_handles
                        .iter()
                        .filter(|h| *h != source_handle)
                        .cloned()
                        .collect(),
                    CostExileZone::Hand => own_hand_handles
                        .iter()
                        .filter(|h| *h != source_handle)
                        .cloned()
                        .collect(),
                    CostExileZone::Battlefield => own_battlefield_objects
                        .iter()
                        .map(|o| o.handle.clone())
                        .collect(),
                    _ => Vec::new(),
                };
                if !handles.is_empty() {
                    object_branches.push(("Exile", handles));
                }
            }
            ExtraActivationCost::TapPermanent { count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                let handles: Vec<PlayerHandle> = own_battlefield_objects
                    .iter()
                    .filter(|o| !o.tapped)
                    .map(|o| o.handle.clone())
                    .collect();
                if !handles.is_empty() {
                    object_branches.push(("Tap", handles));
                }
            }
            ExtraActivationCost::BouncePermanent { count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                let handles: Vec<PlayerHandle> = own_battlefield_objects
                    .iter()
                    .map(|o| o.handle.clone())
                    .collect();
                if !handles.is_empty() {
                    object_branches.push(("Return", handles));
                }
            }
            ExtraActivationCost::PayMana(mc) => {
                extra_mana_branches.push(mc);
            }
            ExtraActivationCost::Either(a, b) => {
                collect_extra_cast_branches(
                    std::slice::from_ref(a.as_ref()),
                    source_handle,
                    own_hand_handles,
                    own_graveyard_handles,
                    own_battlefield_objects,
                    object_branches,
                    extra_mana_branches,
                );
                collect_extra_cast_branches(
                    std::slice::from_ref(b.as_ref()),
                    source_handle,
                    own_hand_handles,
                    own_graveyard_handles,
                    own_battlefield_objects,
                    object_branches,
                    extra_mana_branches,
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_cast_with_resources_alt(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    candidate_targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let mut ignored = false;
    probe_cast_with_resources_simple(
        scope,
        object,
        zone,
        cost_text,
        plan,
        None,
        false,
        None,
        true,
        resources,
        candidate_targets,
    )
    .or_else(|| {
        probe_announced_groups(
            scope,
            snapshot,
            object,
            zone,
            native_prog,
            cost_text,
            plan,
            resources,
            candidate_targets,
            &mut ignored,
            GroupPrice {
                use_alternative: true,
                ..Default::default()
            },
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn probe_cast_with_resources_or_multi(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    candidate_targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let mut ignored = false;
    probe_cast_with_resources_simple(
        scope,
        object,
        zone,
        cost_text,
        plan,
        None,
        false,
        None,
        false,
        resources,
        candidate_targets,
    )
    .or_else(|| {
        probe_multi_target_cast(
            scope,
            snapshot,
            object,
            zone,
            native_prog,
            cost_text,
            plan,
            resources,
            candidate_targets,
            &mut ignored,
        )
    })
}

fn filter_targets_for_single_kind(
    scope: &NativeScope<'_>,
    kind: &spellwake_engine::program::SingleTargetKind,
    snapshot: &PlayerSnapshot,
    candidate_targets: &[PlayerTarget],
    limit: usize,
) -> Vec<PlayerTarget> {
    use spellwake_engine::program::SingleTargetKind;
    let zone_by_handle: HashMap<&str, PlayerZoneKind> = snapshot
        .zones
        .iter()
        .map(|z| (z.handle().as_str(), z.zone_type()))
        .collect();
    let object_zone = |handle: &PlayerHandle| -> Option<PlayerZoneKind> {
        snapshot
            .visible_objects
            .iter()
            .find(|o| &o.handle == handle)
            .and_then(|o| zone_by_handle.get(o.zone.as_str()).copied())
    };
    // Filter by zone before bounding the product. An off-zone object
    // must not crowd out a later legal pair. The engine still checks type,
    // controller, restrictions and relationships between the chosen targets.
    let battlefield = |t: &PlayerTarget| {
        matches!(t, PlayerTarget::Object { handle }
            if object_zone(handle) == Some(PlayerZoneKind::Battlefield))
    };
    let filtered = candidate_targets.iter().filter(|t| match kind {
        SingleTargetKind::Player { opponents_only } => match t {
            PlayerTarget::Seat { seat_id } => {
                !*opponents_only || *seat_id != snapshot.viewer_seat_id
            }
            _ => false,
        },
        SingleTargetKind::PlayerFiltered(_) => matches!(t, PlayerTarget::Seat { .. }),
        SingleTargetKind::Spell { .. } | SingleTargetKind::StackEntry(_) => {
            matches!(t, PlayerTarget::Stack { .. })
        }
        SingleTargetKind::Object { zone, .. } => match t {
            PlayerTarget::Object { handle } => {
                let obj_z = object_zone(handle);
                match zone {
                    spellwake_engine::program::TargetZone::Battlefield => {
                        obj_z == Some(PlayerZoneKind::Battlefield)
                    }
                    spellwake_engine::program::TargetZone::OwnGraveyard
                    | spellwake_engine::program::TargetZone::AnyGraveyard { .. } => {
                        obj_z == Some(PlayerZoneKind::Graveyard)
                    }
                    spellwake_engine::program::TargetZone::Exile { .. } => {
                        obj_z == Some(PlayerZoneKind::Exile)
                    }
                    spellwake_engine::program::TargetZone::OwnGraveyardOrExile => {
                        matches!(
                            obj_z,
                            Some(PlayerZoneKind::Graveyard | PlayerZoneKind::Exile)
                        )
                    }
                    _ => true,
                }
            }
            _ => false,
        },
        SingleTargetKind::AnyTarget(_) | SingleTargetKind::PermanentOrPlayer { .. } => {
            matches!(t, PlayerTarget::Seat { .. }) || battlefield(t)
        }
        SingleTargetKind::SpellOrPermanent { .. } => {
            matches!(t, PlayerTarget::Stack { .. }) || battlefield(t)
        }
    });
    let mut matched = Vec::new();
    for target in filtered {
        if matched.len() >= limit {
            if let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            break;
        }
        matched.push(target.clone());
    }
    matched
}

fn describe_verified_slot_targets(
    snapshot: &PlayerSnapshot,
    targets: &[PlayerTarget],
    slot_index: usize,
) -> String {
    if targets.is_empty() {
        return format!("Choose target {}", slot_index + 1);
    }
    if targets
        .iter()
        .all(|t| matches!(t, PlayerTarget::Seat { .. }))
    {
        if targets.iter().all(
            |t| matches!(t, PlayerTarget::Seat { seat_id } if *seat_id != snapshot.viewer_seat_id),
        ) {
            return "Choose an opponent".to_owned();
        }
        return "Choose a player".to_owned();
    }
    if targets
        .iter()
        .all(|t| matches!(t, PlayerTarget::Stack { .. }))
    {
        return "Choose a spell".to_owned();
    }
    if targets
        .iter()
        .all(|t| matches!(t, PlayerTarget::Object { .. }))
    {
        let mut all_creatures = true;
        let mut all_creatures_or_pw = true;
        let mut all_yours = true;
        let mut all_opponents = true;
        for t in targets {
            if let PlayerTarget::Object { handle } = t
                && let Some(obj) = snapshot
                    .visible_objects
                    .iter()
                    .find(|o| &o.handle == handle)
            {
                let is_creature = obj
                    .public_properties
                    .as_ref()
                    .is_some_and(|p| p.card_types.contains(&PlayerCardType::Creature));
                let is_pw = obj
                    .public_properties
                    .as_ref()
                    .is_some_and(|p| p.card_types.contains(&PlayerCardType::Planeswalker));
                all_creatures &= is_creature;
                all_creatures_or_pw &= is_creature || is_pw;
                all_yours &= obj.controller_seat_id == Some(snapshot.viewer_seat_id);
                all_opponents &= obj.controller_seat_id.is_some()
                    && obj.controller_seat_id != Some(snapshot.viewer_seat_id);
            } else {
                all_creatures = false;
                all_creatures_or_pw = false;
                all_yours = false;
                all_opponents = false;
            }
        }
        if all_creatures && all_yours {
            return "Choose a creature you control".to_owned();
        }
        if all_creatures && all_opponents {
            return "Choose a creature an opponent controls".to_owned();
        }
        if all_creatures {
            return "Choose a creature".to_owned();
        }
        if all_creatures_or_pw && all_opponents {
            return "Choose a creature or planeswalker an opponent controls".to_owned();
        }
        if all_yours {
            return "Choose a permanent you control".to_owned();
        }
        if all_opponents {
            return "Choose a permanent an opponent controls".to_owned();
        }
        return "Choose a permanent".to_owned();
    }
    "Choose a target".to_owned()
}

/// Only independent recipients can be probed one at a time. A relation, a per-player
/// grouping or a scaled cost would require probing joint assignments instead.
fn fixed_division(program: &Program) -> Option<(bool, crate::player_wire::PlayerCastDivision)> {
    division_for_price(program, None)
}

fn division_for_price(
    program: &Program,
    x: Option<u32>,
) -> Option<(bool, crate::player_wire::PlayerCastDivision)> {
    use spellwake_engine::program::{BodyTarget, ProgramKind, TargetBound, ValueExpr};
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    let body = &def.body;
    let (slots, amount, limit) = if let BodyTarget::MultiTarget(spec) = &body.target {
        let [slot] = spec.slots.as_slice() else {
            return None;
        };
        if !spec.constraints.is_empty()
            || spec.scale_additional_cost_beyond_first
            || slot.per_player.is_some()
            || slot.per_player_condition.is_some()
            || !slot.relations.is_empty()
            || !matches!(slot.min, TargetBound::Fixed(0..=1))
        {
            return None;
        }
        let (0, n) = spec.division_slot.as_ref()? else {
            return None;
        };
        let maximum = match slot.max {
            TargetBound::Fixed(v) => usize::from(v),
            TargetBound::AnyNumber => usize::MAX,
            TargetBound::ChosenX => x? as usize,
            _ => return None,
        };
        (true, n, maximum)
    } else {
        let n = body.target_division_expr()?;
        let (min, max) = body.permanent_target_bounds()?;
        if min > 1 {
            return None;
        }
        (false, n, max)
    };
    let total = match amount {
        ValueExpr::Literal(n) if n.is_positive() => n.clone(),
        expr if expr.is_chosen_x() => i64::from(x?).into(),
        _ => return None,
    };
    let maximum = u16::try_from(
        limit
            .min(crate::player_wire::MAX_PLAYER_ITEMS)
            .min(total.to_usize().unwrap_or(usize::MAX)),
    )
    .ok()?;
    (maximum > 0).then_some((
        slots,
        crate::player_wire::PlayerCastDivision {
            total,
            maximum,
            require_one_of: vec![],
        },
    ))
}

/// A transport overflow invalidates this projection. Never interpret a missing
/// continuation or an oversized expression as an illegal announcement.
fn target_capacity(scope: &NativeScope<'_>, count: usize) -> bool {
    if count <= crate::player_wire::MAX_PLAYER_ITEMS {
        return true;
    }
    if let Some(error) = &scope.probe_error {
        error.get_or_init(|| NativeBridgeError::TargetCapacity);
    }
    false
}

fn fixed_ordered_slots(program: Option<&Program>) -> bool {
    use spellwake_engine::program::{ProgramKind, TargetBound};
    let Some(Program {
        kind: ProgramKind::Spell(def),
        ..
    }) = program
    else {
        return false;
    };
    def.modes.is_none()
        && def.body.target.multi_target().is_some_and(|spec| {
            spec.slots.len() >= 2
                && spec.division_slot.is_none()
                && spec.slots.iter().all(|s| {
                    s.min == TargetBound::Fixed(1)
                        && s.max == TargetBound::Fixed(1)
                        && s.per_player.is_none()
                        && s.chooser.is_none()
                })
        })
}

/// Probe multi-target spells (`BodyTarget::MultiTarget` using `slot_targets`, or
/// multiple `Instruction::FixedTargetClause` instructions using `fixed_targets`).
#[allow(clippy::too_many_arguments)]
fn probe_multi_target_cast(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    candidate_targets: &[PlayerTarget],
    saw_payment_error: &mut bool,
) -> Option<CastableSpell> {
    probe_announced_groups(
        scope,
        snapshot,
        object,
        zone,
        native_prog,
        cost_text,
        plan,
        resources,
        candidate_targets,
        saw_payment_error,
        GroupPrice::default(),
    )
}

#[derive(Default)]
struct GroupPrice<'a> {
    target_filter: Option<(&'a spellwake_engine::program::ObjectFilter, bool)>,
    mode_slots: &'a [(u8, bool)],
    intent: Option<&'a crate::player_wire::PlayerCastIntent>,
    additional: &'a [crate::player_wire::PlayerAdditionalCost],
    gift_recipient_seat_id: Option<Uuid>,
    x: Option<u32>,
    use_alternative: bool,
}

impl GroupPrice<'_> {
    fn pays(&self, cost: spellwake_engine::program::TargetPayment) -> bool {
        use spellwake_engine::program::TargetPayment;
        match cost {
            TargetPayment::Gift => self.gift_recipient_seat_id.is_some(),
            TargetPayment::Kicker(index) => self
                .additional
                .iter()
                .any(|a| usize::from(a.index) == index && a.times.as_rules_integer().is_positive()),
        }
    }
}

fn grouped_picks(choices: &[PlayerTarget], groups: &[u8]) -> Vec<Vec<PlayerTarget>> {
    let mut rows: Vec<Vec<PlayerTarget>> = vec![];
    for (index, target) in choices.iter().enumerate() {
        if index == 0 || groups.get(index).is_none() || groups.get(index) != groups.get(index - 1) {
            rows.push(vec![target.clone()]);
        } else if let Some(row) = rows.last_mut() {
            row.push(target.clone());
        }
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn probe_announced_groups(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    candidate_targets: &[PlayerTarget],
    saw_payment_error: &mut bool,
    price: GroupPrice<'_>,
) -> Option<CastableSpell> {
    use spellwake_engine::program::{BodyTarget, Instruction, ProgramKind};
    let prog = native_prog?;
    let ProgramKind::Spell(def) = &prog.kind else {
        return None;
    };
    if def
        .body
        .target
        .multi_target()
        .is_some_and(|s| s.slots.len() >= 3)
        && let Some(offer) = cast_variants::compound_groups(
            scope,
            snapshot,
            object,
            zone,
            prog,
            cost_text,
            plan,
            resources,
            candidate_targets,
            &price,
        )
    {
        return Some(offer);
    }
    let mut groups = Vec::new();
    let (use_slot_targets, mut per_slot_candidates): (bool, Vec<Vec<PlayerTarget>>) =
        match &def.body.target {
            BodyTarget::MultiTarget(multi_spec)
                if !multi_spec.slots.is_empty()
                    && target_capacity(scope, multi_spec.slots.len())
                    && multi_spec.division_slot.is_none() =>
            {
                use spellwake_engine::program::TargetBound;
                let mut per_slot = vec![];
                for (idx, slot) in multi_spec.slots.iter().enumerate() {
                    let count = match (&slot.min, &slot.max) {
                        (TargetBound::Fixed(a), TargetBound::Fixed(b)) if a == b => usize::from(*a),
                        (TargetBound::ChosenX, TargetBound::ChosenX) => {
                            usize::try_from(price.x?).ok()?
                        }
                        _ => 1,
                    };
                    if count == 0 || !target_capacity(scope, per_slot.len().saturating_add(count)) {
                        return None;
                    }
                    let candidates = filter_targets_for_single_kind(
                        scope,
                        &slot.kind,
                        snapshot,
                        candidate_targets,
                        crate::player_wire::MAX_PLAYER_ITEMS,
                    );
                    for _ in 0..count {
                        groups.push(u8::try_from(idx).ok()?);
                        per_slot.push(candidates.clone());
                    }
                }
                (true, per_slot)
            }
            _ if let Some((min, max)) = def
                .body
                .for_target_payment(|cost| price.pays(cost))
                .permanent_target_bounds()
                && min == max
                && min > 0
                && target_capacity(scope, min)
                && def.body.target_division_expr().is_none() =>
            {
                let candidates = body_candidates(
                    scope,
                    &def.body,
                    snapshot,
                    candidate_targets,
                    crate::player_wire::MAX_PLAYER_ITEMS,
                );
                groups = vec![0; min];
                (false, vec![candidates; min])
            }
            _ => {
                let fixed_clauses: Vec<&spellwake_engine::program::ExecutableBody> = def
                    .body
                    .instructions
                    .iter()
                    .filter_map(|op| match op {
                        Instruction::FixedTargetClause(body) => Some(body.as_ref()),
                        _ => None,
                    })
                    .collect();
                if fixed_clauses.len() < 2 || !target_capacity(scope, fixed_clauses.len()) {
                    return None;
                }
                let per_slot = fixed_clauses
                    .iter()
                    .map(|clause| {
                        body_candidates(
                            scope,
                            clause,
                            snapshot,
                            candidate_targets,
                            crate::player_wire::MAX_PLAYER_ITEMS,
                        )
                    })
                    .collect();
                (false, per_slot)
            }
        };

    // Apply the engine's slot domains before counting ordered
    // combinations. Visible but ineligible objects (e.g. lands
    // for damage) must not crowd legal pairs out of the budget.
    // Keep candidate order. For fixed pairs, the engine can test every
    // relation on the same board and share a target-independent cast probe.
    let mut pair_rows = None;
    let plain = price.intent.is_none()
        && price.additional.is_empty()
        && price.gift_recipient_seat_id.is_none()
        && resources.is_empty();
    // Extra costs can spend a chosen target after announcement. A fixed
    // pair with no widened or rewritten clauses still has the same domains.
    // Keep the exact resources and payment in the verified cast witness.
    let unchanged_pair = fixed_ordered_slots(Some(prog))
        && def.body.unpaid_target_bounds.is_none()
        && !resources
            .iter()
            .any(|r| matches!(r, PlayerCastResource::Splice { .. }))
        && def.body.target.multi_target().is_some_and(|spec| {
            spec.slots
                .iter()
                .all(|s| s.kicker_widened_kind.is_none() && s.kicker_widened_max.is_none())
        });
    if (plain || unchanged_pair)
        && price.mode_slots.is_empty()
        && per_slot_candidates.len() > 1
        && (groups.is_empty()
            || groups
                .iter()
                .enumerate()
                .all(|(i, &group)| usize::from(group) == i))
    {
        let post = if plan.taps.is_empty() {
            None
        } else {
            Some(resolve_post_tap_state(scope, &plan.taps)?)
        };
        let game = post.as_deref().unwrap_or(scope.source).execution();
        let x = price
            .x
            .map(|v| spellwake_contracts::RulesInteger::from(i64::from(v)));
        if let Ok(Some(mut domains)) = game.spell_target_domains(
            scope.binding.actor,
            scope.object(&object.handle).ok()?,
            &def.body,
            x.as_ref(),
        ) && domains.len() == per_slot_candidates.len()
            && domains.iter().enumerate().all(|(i, d)| {
                usize::from(d.slot_index) == i
                    && d.per_player_seat.is_none()
                    && d.minimum == 1
                    && d.maximum == 1
            })
        {
            let mut complete = true;
            for (slot, domain) in per_slot_candidates.iter_mut().zip(&mut domains) {
                let legal: BTreeSet<_> = domain.targets.iter().copied().collect();
                slot.retain(|target| scope.target(target).is_ok_and(|id| legal.contains(&id)));
                domain.targets = slot.iter().filter_map(|t| scope.target(t).ok()).collect();
                complete &= domain.targets.len() == legal.len();
            }
            if complete
                && domains.len() == 2
                && let BodyTarget::MultiTarget(spec) = &def.body.target
                && let Ok(current) = game.evaluated_characteristics_shared()
                && {
                    let risk = target_price(prog, &current, price.target_filter.is_some());
                    !risk.identity
                        && (!risk.life_per_target
                            || spec.slots[1].relations.contains(
                                &spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(0),
                            ))
                }
                && !matches!(
                    prog.conditional_flash,
                    Some(spellwake_engine::program::SelfFlashPermission::IfTargets(_))
                )
            {
                pair_rows = game
                    .spell_target_pair_rows(scope.binding.actor, spec, &domains, x.as_ref())
                    .ok()
                    .flatten();
                if let Some((filter, applies)) = price.target_filter
                    && let Some(rows) = &mut pair_rows
                {
                    // Apply the conditional price after must-target reachability.
                    // A price does not erase a target obligation.
                    let matches = |&t| {
                        game.matches_cast_target_filter(t, *filter, scope.binding.actor, &current)
                    };
                    let second = domains[1].targets.iter().map(matches).collect::<Vec<_>>();
                    for (row, first) in rows.iter_mut().zip(domains[0].targets.iter().map(matches))
                    {
                        for (legal, &other) in row.iter_mut().zip(&second) {
                            *legal &= (first || other) == applies;
                        }
                    }
                }
            }
        }
    }
    let distinct_pair = matches!(groups.as_slice(), [a,b] if a == b)
        || (groups.as_slice() == [0, 1]
            && matches!(&def.body.target,
            BodyTarget::MultiTarget(spec) if spec.slots[1].relations.contains(
                &spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(0))));
    probe_target_groups(
        scope,
        snapshot,
        object,
        zone,
        cost_text,
        plan,
        resources,
        distinct_pair,
        saw_payment_error,
        use_slot_targets,
        per_slot_candidates,
        match &def.body.target {
            BodyTarget::MultiTarget(spec) if use_slot_targets => Some(spec.as_ref()),
            _ => None,
        },
        pair_rows,
        None,
        false,
        price.use_alternative,
        &groups,
        price,
    )
}

#[allow(clippy::too_many_arguments)]
fn probe_target_groups(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    distinct_pair: bool,
    saw_payment_error: &mut bool,
    use_slot_targets: bool,
    per_slot_candidates: Vec<Vec<PlayerTarget>>,
    constraints: Option<&spellwake_engine::program::MultiTargetSpec>,
    pair_rows: Option<Vec<Vec<bool>>>,
    face: Option<PlayerCastFace>,
    adventure: bool,
    use_alternative: bool,
    groups: &[u8],
    price: GroupPrice<'_>,
) -> Option<CastableSpell> {
    let payment_opt = if plan.payment.spend.is_empty() && !plan.payment.use_granted_flashback {
        None
    } else {
        Some(plan.payment.clone())
    };
    let make_action = |chosen: &[PlayerTarget]| -> PlayerAction {
        let mut picks = chosen.iter();
        PlayerAction::CastWithResources {
            adventure,
            face,
            hybrid_choices: plan.hybrid_choices.clone(),
            fixed_targets: if price.mode_slots.is_empty() && groups.is_empty() && !use_slot_targets
            {
                chosen.to_vec()
            } else {
                vec![]
            },
            permanent_targets: if !groups.is_empty() && !use_slot_targets {
                chosen.to_vec()
            } else {
                vec![]
            },
            slot_targets: if use_slot_targets {
                grouped_picks(chosen, groups)
            } else {
                vec![]
            },
            target_division: Vec::new(),
            chosen_x: price
                .x
                .and_then(|x| RulesCount::try_from(x.to_string()).ok()),
            modes: price
                .mode_slots
                .iter()
                .map(|&(mode, targeted)| PlayerCastMode {
                    mode,
                    target: if targeted {
                        picks.next().cloned()
                    } else {
                        None
                    },
                    targets: Vec::new(),
                })
                .collect(),
            use_alternative,
            additional: price.additional.to_vec(),
            gift_recipient_seat_id: price.gift_recipient_seat_id,
            intent: price.intent.cloned(),
            sticker_kicker: false,
            source: object.handle.clone(),
            target: None,
            payment: payment_opt.clone(),
            resources: resources.to_vec(),
        }
    };

    // The direct engine relation can be unavailable when choosing the
    // recipients changes payment or timing. Check those assignments against
    // the complete action. Each page is disposable, the cursor is not.
    // Compact `second_target_masks` is wire-valid ONLY when `use_slot_targets == true`,
    // `mode_slots.is_empty()`, and the two slots carry sequential group indices `[0, 1]`.
    // For wide non-compact 2-slot offers (e.g. modal combos, FixedTargetClause, Fuse),
    // skip eager pair-matrix materialization and route through `target_search::quote` pagination.
    let allow_compact = use_slot_targets
        && price.mode_slots.is_empty()
        && groups.first() == Some(&0)
        && groups.get(1) == Some(&1);
    let pair_rows = if let Some(rows) = pair_rows {
        let legal_pairs = rows.iter().flatten().filter(|&&ok| ok).count();
        if legal_pairs > crate::player_wire::MAX_PLAYER_ITEMS && !allow_compact {
            None
        } else {
            Some(rows)
        }
    } else if let [left, right] = per_slot_candidates.as_slice()
        && (allow_compact
            || left.len().saturating_mul(right.len()) <= crate::player_wire::MAX_PLAYER_ITEMS)
    {
        use spellwake_engine::targets::{TargetSearch, TargetSearchSlot, TargetSearchStep};
        let mut search = TargetSearch::new([left, right].map(|domain| TargetSearchSlot {
            minimum: 1,
            maximum: 1,
            candidates: domain.len(),
        }));
        let mut rows = vec![vec![false; right.len()]; left.len()];
        let mut indices = Vec::new();
        let mut actions = Vec::new();
        loop {
            let mut done = false;
            for _ in 0..256 {
                match search.step(|slot, picks| {
                    !distinct_pair || slot == 0 || left[picks[0][0]] != right[picks[1][0]]
                }) {
                    TargetSearchStep::Pending => {}
                    TargetSearchStep::Exhausted => {
                        done = true;
                        break;
                    }
                    TargetSearchStep::Assignment => {
                        let (i, j) = (search.picks()[0][0], search.picks()[1][0]);
                        indices.push((i, j));
                        actions.push(make_action(&[left[i].clone(), right[j].clone()]));
                    }
                }
            }
            // Neither a failed payment nor a target-specific timing error
            // on one page rules out a legal completion on another.
            let accepts = probe_plan(
                scope,
                plan,
                &actions,
                |_, _, _| false,
                |error| {
                    *saw_payment_error |= is_mana_payment_error(error);
                },
            );
            if scope.checked_probe().is_err() {
                return None;
            }
            for index in accepts {
                let (i, j) = indices[index];
                rows[i][j] = true;
            }
            if done {
                break;
            }
            indices.clear();
            actions.clear();
        }
        Some(rows)
    } else {
        None
    };
    let (mut tuples, sample_action, target_query) = if let Some(rows) = &pair_rows {
        let (i, j) = rows
            .iter()
            .enumerate()
            .find_map(|(i, row)| row.iter().position(|&legal| legal).map(|j| (i, j)))?;
        let chosen = vec![
            per_slot_candidates[0][i].clone(),
            per_slot_candidates[1][j].clone(),
        ];
        let action = make_action(&chosen);
        if probe_cast_targets_observing(
            scope,
            plan,
            std::slice::from_ref(&action),
            saw_payment_error,
        )
        .is_empty()
        {
            return None;
        }
        (vec![chosen], Some(action), None)
    } else {
        let mut search = target_search::PlanSearch::fixed(&per_slot_candidates, distinct_pair);
        if let Some(spec) = constraints.filter(|s| !s.constraints.is_empty()) {
            let post = if plan.taps.is_empty() {
                None
            } else {
                Some(resolve_post_tap_state(scope, &plan.taps)?)
            };
            let game = post.as_deref().unwrap_or(scope.source).execution();
            search = search.with_power_bounds(
                scope,
                game,
                spec,
                price.x,
                &vec![(1, 1); per_slot_candidates.len()],
            )?;
        }
        let quoted = target_search::quote(
            scope,
            plan,
            search,
            Some(groups),
            |row| make_action(&row.iter().flatten().cloned().collect::<Vec<_>>()),
            saw_payment_error,
        )?;
        (
            quoted
                .plans
                .into_iter()
                .map(|row| row.into_iter().flatten().collect())
                .collect::<Vec<_>>(),
            Some(quoted.witness),
            quoted.query,
        )
    };
    let witness = tuples.first()?.clone();
    let mut slot_offers = Vec::with_capacity(per_slot_candidates.len());
    let mut second_target_masks = Vec::new();
    let verified_slots = if let Some(rows) = pair_rows {
        let first = &per_slot_candidates[0];
        let second = &per_slot_candidates[1];
        let columns = (0..second.len())
            .filter(|&j| rows.iter().any(|row| row[j]))
            .collect::<Vec<_>>();
        let compact =
            rows.iter().flatten().filter(|&&ok| ok).count() > crate::player_wire::MAX_PLAYER_ITEMS;
        tuples.clear();
        let mut starts = Vec::new();
        for (a, row) in first.iter().zip(rows) {
            if !row.iter().any(|&ok| ok) {
                continue;
            }
            starts.push(a.clone());
            if compact {
                let mut mask = vec![0u32; columns.len().div_ceil(32)];
                for (index, &j) in columns.iter().enumerate() {
                    if row[j] {
                        mask[index / 32] |= 1 << (index % 32);
                    }
                }
                second_target_masks.push(mask);
            } else {
                for &j in &columns {
                    if row[j] {
                        tuples.push(vec![a.clone(), second[j].clone()]);
                    }
                }
            }
        }
        vec![
            starts,
            columns.into_iter().map(|j| second[j].clone()).collect(),
        ]
    } else {
        (0..per_slot_candidates.len())
            .map(|slot_idx| {
                let mut verified = vec![witness[slot_idx].clone()];
                for tuple in &tuples {
                    if !verified.contains(&tuple[slot_idx]) {
                        verified.push(tuple[slot_idx].clone());
                    }
                }
                verified
            })
            .collect()
    };
    for (slot_idx, verified) in verified_slots.into_iter().enumerate() {
        let ask = describe_verified_slot_targets(snapshot, &verified, slot_idx);
        slot_offers.push(crate::player_wire::PlayerCastSlotOffer {
            minimum: None,
            maximum: None,
            require_each_of: vec![],
            group: groups.get(slot_idx).copied(),
            ask,
            targets: verified,
            tuples: Vec::new(),
            second_target_masks: Vec::new(),
            third_target_masks: Vec::new(),
            distinct_slots: false,
            division: None,
        });
    }

    if let Some(first) = slot_offers.first_mut() {
        first.tuples = tuples;
        first.second_target_masks = second_target_masks;
    }
    Some(CastableSpell {
        target_query,
        target_plans: Vec::new(),
        source: object.handle.clone(),
        zone,
        untargeted: slot_offers.is_empty(),
        legal_targets: Vec::new(),
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_source_handles(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: (!slot_offers.is_empty()).then_some(slot_offers),
        use_slot_targets,
        x_resources: Vec::new(),
        cost_options: None,
        resources: resources.to_vec(),
        sample_action,
    })
}

/// A search is not itself a mana window. A verified announcement can open
/// one and preserve the interrupted search for either payment or abandonment.
pub(super) fn search_announcement(source: &PlayerHandle) -> PlayerAction {
    PlayerAction::CastWithResources {
        source: source.clone(),
        adventure: false,
        face: None,
        hybrid_choices: vec![],
        fixed_targets: vec![],
        permanent_targets: vec![],
        slot_targets: vec![],
        target_division: vec![],
        chosen_x: None,
        modes: vec![],
        use_alternative: false,
        additional: vec![],
        gift_recipient_seat_id: None,
        intent: Some(crate::player_wire::PlayerCastIntent {
            open_mana_window: true,
            ..Default::default()
        }),
        sticker_kicker: false,
        target: None,
        payment: None,
        resources: vec![],
    }
}

pub(super) fn search_cast_offer(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: PlayerHandle,
    program: &Program,
    label: String,
) -> Option<crate::player_wire::PlayerSearchCastOffer> {
    let payment = spell_mana_plans(
        scope,
        &source,
        false,
        &program_mana_cost(program),
        snapshot,
        &[],
    )
    .into_iter()
    .find_map(|plan| {
        let action = PlayerAction::CastUntargeted {
            source: source.clone(),
            payment: Some(plan.payment.clone()),
        };
        propose_single(scope, &action).ok().map(|_| plan.payment)
    });
    if payment.is_none() {
        let offered = propose_single(scope, &search_announcement(&source)).ok()?;
        if !matches!(
            offered.candidate().state().pending_decision().map(|d| d.frame()),
            Some(spellwake_engine::game::RuleFrame::CastRecovery(frame))
                if frame.chooser() == scope.binding.actor
        ) {
            return None;
        }
    }
    Some(crate::player_wire::PlayerSearchCastOffer {
        source,
        label,
        payment,
    })
}

fn program_mana_cost(prog: &Program) -> ParsedManaCost {
    match &prog.kind {
        spellwake_engine::program::ProgramKind::Permanent(def) => def
            .casting_cost
            .as_ref()
            .map(|mc| ParsedManaCost::from_native(mc, &prog.hybrid_symbols, prog.x_mana_symbols))
            .unwrap_or_default(),
        spellwake_engine::program::ProgramKind::Spell(def) => {
            ParsedManaCost::from_native(&def.cost, &prog.hybrid_symbols, prog.x_mana_symbols)
        }
    }
}

fn probe_standard_cast_with_plan(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    cost_text: &str,
    plan: &ManaPlan,
    candidate_targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let mut ignored = false;
    probe_standard_cast_with_plan_observing(
        scope,
        object,
        zone,
        cost_text,
        plan,
        candidate_targets,
        &mut ignored,
    )
}

fn probe_standard_cast_with_plan_observing(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    cost_text: &str,
    plan: &ManaPlan,
    candidate_targets: &[PlayerTarget],
    saw_payment_error: &mut bool,
) -> Option<CastableSpell> {
    let payment_opt = if plan.payment.spend.is_empty() && !plan.payment.use_granted_flashback {
        None
    } else {
        Some(plan.payment.clone())
    };
    let mut candidates = Vec::with_capacity(1 + candidate_targets.len());
    candidates.push(PlayerAction::CastUntargeted {
        source: object.handle.clone(),
        payment: payment_opt.clone(),
    });
    for target in candidate_targets {
        candidates.push(PlayerAction::CastTargeted {
            source: object.handle.clone(),
            target: target.clone(),
            payment: payment_opt.clone(),
        });
    }

    let accepted = probe_cast_targets_observing(scope, plan, &candidates, saw_payment_error);
    if accepted.is_empty() {
        return None;
    }
    let untargeted = accepted.contains(&0);
    let sample_action = Some(candidates[accepted[0]].clone());
    let legal_targets: Vec<PlayerTarget> = accepted
        .into_iter()
        .filter(|&i| i > 0)
        .map(|i| candidate_targets[i - 1].clone())
        .collect();
    Some(CastableSpell {
        target_query: None,
        target_plans: Vec::new(),
        source: object.handle.clone(),
        zone,
        untargeted,
        legal_targets,
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_source_handles(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: None,
        use_slot_targets: false,
        x_resources: Vec::new(),
        cost_options: None,
        resources: Vec::new(),
        sample_action,
    })
}

fn kicker_changes_targets(prog: &Program) -> bool {
    use spellwake_engine::program::{ProgramKind, TargetBound, TargetPayment};
    let ProgramKind::Spell(spell) = &prog.kind else {
        return false;
    };
    if matches!(
        spell.body.unpaid_target_bounds,
        Some((TargetPayment::Kicker(_), ..))
    ) {
        return true;
    }
    spell.body.target.multi_target().is_some_and(|spec| {
        spec.slots.iter().any(|s| {
            matches!(
                s.min,
                TargetBound::KickerCount { .. } | TargetBound::Dynamic(_)
            ) || matches!(
                s.max,
                TargetBound::KickerCount { .. } | TargetBound::Dynamic(_)
            )
        })
    })
}

/// Probe affordable Kicker / Multikicker cast variants for `object` using `prog.additional_cast_costs`.
fn probe_kicker_options(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    base_cost: &ParsedManaCost,
    prog: &Program,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[PlayerTarget],
) -> Option<Vec<crate::player_wire::PlayerCastKickerOffer>> {
    use spellwake_engine::program::AdditionalCastCost;
    if prog.additional_cast_costs.is_empty()
        || kicker_changes_targets(prog)
        || fixed_ordered_slots(Some(prog))
    {
        return None;
    }
    // One quote verifies the entire price and target set. Two individually
    // affordable kickers can compete for the same mana or change legal targets.
    let quote = |index: u16, second_index: Option<u16>, times: u32, running: &ParsedManaCost| {
        let kicked = additional_cost_is_kicked(prog, usize::from(index))
            || second_index
                .is_some_and(|second| additional_cost_is_kicked(prog, usize::from(second)));
        spell_mana_plans_with_flags(
            scope,
            &object.handle,
            spellwake_engine::effects::SpellRestrictedSpendFlags {
                kicked,
                ..Default::default()
            },
            running,
            snapshot,
            mana_sources,
        )
        .into_iter()
        .find_map(|plan| {
            let times_rc = RulesCount::try_from(times.to_string()).ok()?;
            let payment_opt =
                if plan.payment.spend.is_empty() && !plan.payment.use_granted_flashback {
                    None
                } else {
                    Some(plan.payment.clone())
                };
            let mut add = vec![crate::player_wire::PlayerAdditionalCost {
                index,
                times: times_rc,
            }];
            if let Some(second) = second_index {
                add.push(crate::player_wire::PlayerAdditionalCost {
                    index: second,
                    times: RulesCount::try_from("1".to_owned()).ok()?,
                });
            }
            let make_action = |target: Option<PlayerTarget>| PlayerAction::CastWithResources {
                adventure: false,
                face: None,
                hybrid_choices: plan.hybrid_choices.clone(),
                fixed_targets: Vec::new(),
                permanent_targets: Vec::new(),
                slot_targets: Vec::new(),
                target_division: Vec::new(),
                chosen_x: None,
                modes: Vec::new(),
                use_alternative: false,
                additional: add.clone(),
                gift_recipient_seat_id: None,
                intent: None,
                sticker_kicker: false,
                source: object.handle.clone(),
                target,
                payment: payment_opt.clone(),
                resources: Vec::new(),
            };
            let mut candidates = Vec::with_capacity(1 + candidate_targets.len());
            candidates.push(make_action(None));
            for target in candidate_targets {
                candidates.push(make_action(Some(target.clone())));
            }
            let accepted = probe_cast_targets(scope, &plan, &candidates);
            if accepted.is_empty() {
                return None;
            }
            let untargeted = accepted.contains(&0);
            let legal_targets: Vec<PlayerTarget> = accepted
                .into_iter()
                .filter(|&i| i > 0)
                .map(|i| candidate_targets[i - 1].clone())
                .collect();
            let label = if second_index.is_some() {
                "Both kickers".to_owned()
            } else if times == 1 {
                "Kicked".to_owned()
            } else {
                format!("Kicked \u{00d7}{times}")
            };
            let times_u8 = u8::try_from(times).unwrap_or(u8::MAX);
            Some(crate::player_wire::PlayerCastKickerOffer {
                hybrid_choices: plan.hybrid_choices.clone(),
                index,
                second_index,
                times: times_u8,
                label,
                cost: running.format_mana_text(),
                taps: plan.taps.clone(),
                pay_sources: plan.pay_source_handles(),
                payment: payment_opt,
                targets: if untargeted {
                    None
                } else {
                    Some(legal_targets)
                },
            })
        })
    };
    let mut out = Vec::new();
    let mut independent = Vec::new();
    for (idx, cost) in prog.additional_cast_costs.iter().enumerate() {
        let Ok(index) = u16::try_from(idx) else {
            continue;
        };
        let (kicker_mana, max_times, is_multikicker): (&ManaCost, u32, bool) = match cost {
            AdditionalCastCost::Kicker(mana) => (mana, 1, false),
            AdditionalCastCost::Multikicker(mana) => (mana, u32::from(u8::MAX), true),
            _ => continue,
        };
        let kicker = ParsedManaCost::from_native(kicker_mana, &[], 0);
        let mut running = base_cost.clone();
        let mut reached_max = false;
        for times in 1..=max_times {
            running = running.with_extra_cost(&kicker);
            let Some(option) = quote(index, None, times, &running) else {
                break;
            };
            if out.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                if let Some(error) = &scope.probe_error {
                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                }
                return None;
            }
            out.push(option);
            if times == max_times {
                reached_max = true;
            }
        }
        if is_multikicker && reached_max {
            let next_running = running.with_extra_cost(&kicker);
            if quote(index, None, max_times.saturating_add(1), &next_running).is_some() {
                if let Some(error) = &scope.probe_error {
                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                }
                return None;
            }
        }
        if max_times == 1 {
            independent.push((index, kicker));
        }
    }
    if let [(first, left), (second, right)] = independent.as_slice() {
        let combined = base_cost.with_extra_cost(left).with_extra_cost(right);
        if let Some(option) = quote(*first, Some(*second), 1, &combined) {
            if out.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                if let Some(error) = &scope.probe_error {
                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                }
                return None;
            }
            out.push(option);
        }
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn carve_base_payment(
    base_cost: &ParsedManaCost,
    extra_cost: &ParsedManaCost,
    full_payment: &PlayerPayment,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> Option<PlayerPayment> {
    let mut available: BTreeMap<ManaColor, u32> = BTreeMap::new();
    for entry in &full_payment.spend {
        let n = rules_int_to_u32(entry.amount.as_rules_integer());
        if n > 0 {
            *available.entry(entry.color).or_insert(0) += n;
        }
    }
    let mut base_spend: BTreeMap<ManaColor, u32> = BTreeMap::new();
    const ALL: [ManaColor; 6] = [
        ManaColor::White,
        ManaColor::Blue,
        ManaColor::Black,
        ManaColor::Red,
        ManaColor::Green,
        ManaColor::Colourless,
    ];
    let supply: [u32; 6] = std::array::from_fn(|i| available.get(&ALL[i]).copied().unwrap_or(0));
    let base_demand: [u32; 6] =
        std::array::from_fn(|i| base_cost.colored.get(&ALL[i]).copied().unwrap_or(0));
    let extra_demand: [u32; 6] =
        std::array::from_fn(|i| extra_cost.colored.get(&ALL[i]).copied().unwrap_or(0));
    let combined_demand: [u32; 6] =
        std::array::from_fn(|i| base_demand[i].saturating_add(extra_demand[i]));
    let total_demand: u32 = combined_demand.iter().sum();
    if total_demand > 0 {
        const N: usize = 14;
        const SRC: usize = 0;
        const SINK: usize = 13;
        let mut cap = [[0i64; N]; N];
        let mut flow = [[0i64; N]; N];
        for i in 0..6 {
            cap[SRC][1 + i] = i64::from(supply[i]);
            cap[7 + i][SINK] = i64::from(combined_demand[i]);
            for j in 0..6 {
                if policy.can_pay_pip(
                    spellwake_engine::mana::ManaType::ALL[i],
                    spellwake_engine::mana::ManaType::ALL[j],
                ) {
                    cap[1 + i][7 + j] = i64::from(supply[i].min(combined_demand[j]));
                }
            }
        }
        let mut pushed = 0i64;
        for i in 0..6 {
            if policy.can_pay_pip(
                spellwake_engine::mana::ManaType::ALL[i],
                spellwake_engine::mana::ManaType::ALL[i],
            ) && supply[i] > 0
                && combined_demand[i] > 0
            {
                let take = i64::from(supply[i].min(combined_demand[i]));
                flow[SRC][1 + i] = take;
                flow[1 + i][SRC] = -take;
                flow[1 + i][7 + i] = take;
                flow[7 + i][1 + i] = -take;
                flow[7 + i][SINK] = take;
                flow[SINK][7 + i] = -take;
                pushed += take;
            }
        }
        while pushed < i64::from(total_demand) {
            let mut parent = [None; N];
            let mut queue = std::collections::VecDeque::new();
            parent[SRC] = Some(SRC);
            queue.push_back(SRC);
            while let Some(u) = queue.pop_front() {
                if u == SINK {
                    break;
                }
                for v in 0..N {
                    if parent[v].is_none() && cap[u][v] > flow[u][v] {
                        parent[v] = Some(u);
                        queue.push_back(v);
                    }
                }
            }
            if parent[SINK].is_none() {
                break;
            }
            let mut aug = i64::MAX;
            let mut v = SINK;
            while v != SRC {
                let u = parent[v].unwrap();
                aug = aug.min(cap[u][v] - flow[u][v]);
                v = u;
            }
            let mut v = SINK;
            while v != SRC {
                let u = parent[v].unwrap();
                flow[u][v] += aug;
                flow[v][u] -= aug;
                v = u;
            }
            pushed += aug;
        }
        if pushed < i64::from(total_demand) {
            return None;
        }
        // Split incoming flow for each pip color `j` into `base_demand[j]` for `base_spend`
        // and `extra_demand[j]` reserved for `extra_cost` (subtracted from `available` so
        // `base_cost.generic` never steals mana needed by `ExtraActivationCost::PayMana`).
        let mut base_used = [0u32; 6];
        let mut total_pip_used = [0u32; 6];
        for j in 0..6 {
            let mut need_base = base_demand[j];
            for i in 0..6 {
                let edge = flow[1 + i][7 + j].max(0) as u32;
                if edge == 0 {
                    continue;
                }
                total_pip_used[i] = total_pip_used[i].saturating_add(edge);
                let to_base = edge.min(need_base);
                if to_base > 0 {
                    base_used[i] = base_used[i].saturating_add(to_base);
                    need_base -= to_base;
                }
            }
        }
        for (i, &color) in ALL.iter().enumerate() {
            if total_pip_used[i] > 0 {
                let avail = available.get_mut(&color)?;
                *avail = avail.checked_sub(total_pip_used[i])?;
            }
            if base_used[i] > 0 {
                *base_spend.entry(color).or_insert(0) += base_used[i];
            }
        }
    }
    let mut generic_left = base_cost.generic;
    for (&color, avail) in &mut available {
        if generic_left == 0 {
            break;
        }
        let take = (*avail).min(generic_left);
        if take > 0 {
            *avail -= take;
            *base_spend.entry(color).or_insert(0) += take;
            generic_left -= take;
        }
    }
    if generic_left > 0 {
        return None;
    }
    let mut restricted_mana = Vec::new();
    let mut restricted_budget = base_spend.clone();
    for lot in &full_payment.restricted_mana {
        let lot_amt = rules_int_to_u32(lot.amount.as_rules_integer());
        let cap = restricted_budget.get_mut(&lot.color);
        if let Some(left) = cap {
            let take = lot_amt.min(*left);
            if take > 0 {
                *left -= take;
                let mut cloned = lot.clone();
                cloned.amount = RulesCount::try_from(take.to_string()).ok()?;
                restricted_mana.push(cloned);
            }
        }
    }
    let spend = build_spend_vec(base_spend)?;
    Some(PlayerPayment {
        spend,
        restricted_mana,
        ..empty_payment()
    })
}

#[allow(clippy::too_many_arguments)]
fn probe_cast_with_resources_simple(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    cost_text: &str,
    plan: &ManaPlan,
    face: Option<PlayerCastFace>,
    adventure: bool,
    chosen_x: Option<u32>,
    use_alternative: bool,
    resources: &[PlayerCastResource],
    candidate_targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let mut ignored = false;
    probe_cast_with_resources_observing(
        scope,
        object,
        zone,
        cost_text,
        plan,
        face,
        adventure,
        chosen_x,
        use_alternative,
        resources,
        candidate_targets,
        None,
        None,
        &[],
        &mut ignored,
    )
}

#[allow(clippy::too_many_arguments)]
fn probe_cast_with_resources_observing(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    cost_text: &str,
    plan: &ManaPlan,
    face: Option<PlayerCastFace>,
    adventure: bool,
    chosen_x: Option<u32>,
    use_alternative: bool,
    resources: &[PlayerCastResource],
    candidate_targets: &[PlayerTarget],
    gift_recipient_seat_id: Option<Uuid>,
    intent: Option<&crate::player_wire::PlayerCastIntent>,
    additional: &[crate::player_wire::PlayerAdditionalCost],
    saw_payment_error: &mut bool,
) -> Option<CastableSpell> {
    let payment_opt = if plan.payment.spend.is_empty() && !plan.payment.use_granted_flashback {
        None
    } else {
        Some(plan.payment.clone())
    };
    let chosen_x_rc = chosen_x.and_then(|x| RulesCount::try_from(x.to_string()).ok());
    let make_action = |target: Option<PlayerTarget>| PlayerAction::CastWithResources {
        adventure,
        face,
        hybrid_choices: plan.hybrid_choices.clone(),
        fixed_targets: Vec::new(),
        permanent_targets: Vec::new(),
        slot_targets: Vec::new(),
        target_division: Vec::new(),
        chosen_x: chosen_x_rc.clone(),
        modes: Vec::new(),
        use_alternative,
        additional: additional.to_vec(),
        intent: intent.cloned(),
        gift_recipient_seat_id,
        sticker_kicker: false,
        source: object.handle.clone(),
        target,
        payment: payment_opt.clone(),
        resources: resources.to_vec(),
    };

    let division = native_program(scope, &object.handle)
        .and_then(|p| match face {
            Some(PlayerCastFace::SplitLeft) => Some(&p.split.as_ref()?.left),
            Some(PlayerCastFace::SplitRight) => Some(&p.split.as_ref()?.right),
            Some(PlayerCastFace::Prepare) => p.prepare_spell.as_deref(),
            None if adventure => p.adventure.as_deref(),
            None => Some(p),
            _ => None,
        })
        .and_then(|p| division_for_price(p, chosen_x));
    let mut candidates = Vec::with_capacity(1 + candidate_targets.len());
    let (accepted, offset) = if let Some((use_slots, d)) = &division {
        for target in candidate_targets {
            let mut action = make_action(None);
            if let PlayerAction::CastWithResources {
                slot_targets,
                permanent_targets,
                target_division,
                ..
            } = &mut action
            {
                if *use_slots {
                    slot_targets.push(vec![target.clone()]);
                } else {
                    permanent_targets.push(target.clone());
                }
                target_division.push(d.total.clone());
            }
            candidates.push(action);
        }
        (probe_candidates_with_plan(scope, plan, &candidates), 0)
    } else {
        candidates.push(make_action(None));
        for target in candidate_targets {
            candidates.push(make_action(Some(target.clone())));
        }
        (
            probe_cast_targets_observing(scope, plan, &candidates, saw_payment_error),
            1,
        )
    };
    let sample_action = Some(candidates[*accepted.first()?].clone());
    let untargeted = offset == 1 && accepted.contains(&0);
    let mut legal_targets: Vec<PlayerTarget> = accepted
        .into_iter()
        .filter(|&i| i >= offset)
        .map(|i| candidate_targets[i - offset].clone())
        .collect();
    let use_slot_targets = division.as_ref().is_some_and(|(slots, _)| *slots);
    let slots = division.map(|(_, d)| {
        vec![crate::player_wire::PlayerCastSlotOffer {
            minimum: None,
            maximum: None,
            group: None,
            require_each_of: vec![],
            ask: format!("Divide {}", String::from(d.total.clone())),
            targets: std::mem::take(&mut legal_targets),
            tuples: Vec::new(),
            second_target_masks: Vec::new(),
            third_target_masks: Vec::new(),
            distinct_slots: false,
            division: Some(d),
        }]
    });
    Some(CastableSpell {
        target_query: None,
        target_plans: Vec::new(),
        source: object.handle.clone(),
        zone,
        untargeted,
        legal_targets,
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_source_handles(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots,
        use_slot_targets,
        x_resources: Vec::new(),
        cost_options: None,
        resources: resources.to_vec(),
        sample_action,
    })
}

/// Each quoted mode combination owns its payment and exact target tuples.
/// The ordinary mode picker is for independent choices with one common price.
#[allow(clippy::too_many_arguments)]
fn probe_mode_prices(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    base: &ParsedManaCost,
    sources: &[ManaSourceInfo],
    candidates: &[PlayerTarget],
    program: Option<&Program>,
) -> Option<CastableSpell> {
    use spellwake_engine::program::{BodyTarget, ModalUniqueness, ProgramKind};
    let ProgramKind::Spell(spell) = &program?.kind else {
        return None;
    };
    let spec = spell.modes.as_ref()?;
    let count = spec.additional.len() + 1;
    let pawprint_repeat = spec.pawprint_budget.is_some() && spec.allow_repeat;
    if count > 8
        || base.has_x
        || spec.random
        || (spec.allow_repeat && !pawprint_repeat)
        || spec.up_to_x
        || spec.dynamic_count.is_some()
        || spec.kicked_count.is_some()
        || (spec.mode_costs.is_empty()
            && spec.escalate_mana.is_none()
            && spec.escalate_extra_costs.is_empty()
            && spec.minimum == spec.maximum
            && spec.conditional_maximum.is_none()
            && spec.pawprint_budget.is_none()
            && !spec.distinct_targets
            && spec.uniqueness == ModalUniqueness::None
            && (spec.minimum <= 1
                || std::iter::once(&spell.body)
                    .chain(&spec.additional)
                    .filter(|body| matches!(body.target, BodyTarget::None))
                    .count()
                    >= usize::from(spec.minimum - 1)))
    {
        return None;
    }
    let labels: Vec<&str> = match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics
            .rules_text
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.strip_prefix("\u{2022} ")
                    .or_else(|| line.strip_prefix("â€¢ "))
                    .or_else(|| {
                        line.strip_prefix("+ ").and_then(|s| {
                            s.split_once(" \u{2014} ")
                                .or_else(|| s.split_once(" â€” "))
                                .map(|(_, label)| label)
                        })
                    })
            })
            .collect(),
        PlayerObjectIdentity::Concealed {} => Vec::new(),
    };
    let bodies: Vec<_> = std::iter::once(&spell.body)
        .chain(&spec.additional)
        .collect();
    let mut first = None;
    let mut options = Vec::new();
    let maximum = spec
        .conditional_maximum
        .as_ref()
        .map_or(spec.maximum, |(_, n)| *n);
    let mut combinations: Vec<(String, Vec<usize>)> = Vec::new();
    if let Some(budget) = spec.pawprint_budget
        && spec.allow_repeat
    {
        fn collect_pawprints(
            start: usize,
            count: usize,
            budget_left: u8,
            min_len: usize,
            max_len: usize,
            costs: &[u8],
            current: &mut Vec<usize>,
            out: &mut Vec<(String, Vec<usize>)>,
            overflow: &mut bool,
        ) {
            if *overflow {
                return;
            }
            if (min_len..=max_len).contains(&current.len()) && !current.is_empty() {
                if current.len() > 8 || out.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                    *overflow = true;
                    return;
                }
                let key = current
                    .iter()
                    .map(|idx| idx.to_string())
                    .collect::<Vec<_>>()
                    .join("-");
                out.push((format!("modes-p-{key}"), current.clone()));
            }
            if current.len() >= max_len {
                return;
            }
            for idx in start..count {
                let cost = costs.get(idx).copied().unwrap_or(1).max(1);
                if cost <= budget_left {
                    current.push(idx);
                    collect_pawprints(
                        idx,
                        count,
                        budget_left - cost,
                        min_len,
                        max_len,
                        costs,
                        current,
                        out,
                        overflow,
                    );
                    current.pop();
                    if *overflow {
                        return;
                    }
                }
            }
        }
        let max_len = if maximum == 0 {
            usize::from(budget)
        } else {
            usize::from(maximum)
        };
        let mut current = Vec::new();
        let mut pawprint_overflow = false;
        collect_pawprints(
            0,
            count,
            budget,
            usize::from(spec.minimum),
            max_len,
            &spec.mode_pawprint_costs,
            &mut current,
            &mut combinations,
            &mut pawprint_overflow,
        );
        if pawprint_overflow {
            if let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            return None;
        }
    } else {
        for mask in 1u16..(1 << count) {
            if !(spec.minimum..=maximum).contains(&(mask.count_ones() as u8)) {
                continue;
            }
            let picked: Vec<usize> = (0..count).filter(|&i| mask & (1 << i) != 0).collect();
            combinations.push((format!("modes-{mask}"), picked));
        }
    }
    for (combo_id, picked) in combinations {
        let mut price = base.clone();
        let mut mode_slots = Vec::new();
        let mut names = Vec::new();
        let mut slots = Vec::new();
        for index in picked {
            let body = bodies[index];
            if let Some(cost) = spec.mode_costs.get(index) {
                price = price.with_extra_cost(&ParsedManaCost::from_native(cost, &[], 0));
            }
            if !mode_slots.is_empty()
                && let Some(extra) = &spec.escalate_mana
            {
                price = price.with_extra_cost(&ParsedManaCost::from_native(extra, &[], 0));
            }
            let targeted = !matches!(body.target, BodyTarget::None);
            if targeted {
                slots.push(body_candidates(
                    scope,
                    body,
                    snapshot,
                    candidates,
                    crate::player_wire::MAX_PLAYER_ITEMS,
                ));
            }
            mode_slots.push((index as u8, targeted));
            names.push(
                labels
                    .get(index)
                    .map_or_else(|| format!("Mode {}", index + 1), |s| (*s).to_string()),
            );
        }
        let escalate_costs =
            spellwake_engine::effects::EffectWindow::escalate_extra_costs_for_modes(
                spec,
                mode_slots.len(),
            );
        let escalate_selections = if !escalate_costs.is_empty() {
            let Some(source_id) = scope.object(&object.handle).ok() else {
                continue;
            };
            let sel = face_up_costs::selections(scope, snapshot, source_id, &escalate_costs, false);
            if sel.examples.is_empty() {
                continue;
            }
            Some(sel)
        } else {
            None
        };
        // Build candidate witness lists for escalate extra costs, preferring witnesses
        // that avoid mana-producing permanents so mana taps and escalate tap/sacrifice
        // costs do not collide on the same permanent.
        let mut escalate_witnesses: Vec<Vec<PlayerCastResource>> = Vec::new();
        if let Some(sel) = &escalate_selections {
            let mana_handles: BTreeSet<&PlayerHandle> = sources.iter().map(|s| &s.source).collect();
            if !sel.steps.is_empty() {
                let mut reordered_steps = Vec::with_capacity(sel.steps.len());
                for step in &sel.steps {
                    let mut cands: Vec<PlayerHandle> = step
                        .candidates
                        .iter()
                        .filter(|h| !mana_handles.contains(*h))
                        .cloned()
                        .collect();
                    cands.extend(
                        step.candidates
                            .iter()
                            .filter(|h| mana_handles.contains(*h))
                            .cloned(),
                    );
                    reordered_steps.push((step.kind, step.count, cands));
                }
                let demands: Vec<_> = reordered_steps
                    .iter()
                    .map(
                        |(kind, count, cands)| spellwake_engine::activated::ObjectDemand {
                            candidates: cands.as_slice(),
                            count: usize::from(*count),
                            reveal: *kind == crate::player_wire::PlayerObjectCostKind::Reveal,
                        },
                    )
                    .collect();
                if let Some(alt_handles) = spellwake_engine::activated::object_payment(&demands) {
                    escalate_witnesses.push(
                        alt_handles
                            .into_iter()
                            .map(|h| PlayerCastResource::ExtraCost { source: h })
                            .collect(),
                    );
                }
            }
            if let Some(first_handles) = sel.examples.first() {
                let first_res: Vec<PlayerCastResource> = first_handles
                    .iter()
                    .map(|h| PlayerCastResource::ExtraCost { source: h.clone() })
                    .collect();
                if !escalate_witnesses.contains(&first_res) {
                    escalate_witnesses.push(first_res);
                }
            }
        } else {
            escalate_witnesses.push(Vec::new());
        }
        let Some((escalate_resources, spell)) =
            escalate_witnesses.into_iter().find_map(|esc_res| {
                let reserved: BTreeSet<&PlayerHandle> =
                    esc_res.iter().map(PlayerCastResource::source).collect();
                let filtered_sources: Vec<ManaSourceInfo> = if reserved.is_empty() {
                    sources.to_vec()
                } else {
                    sources
                        .iter()
                        .filter(|s| !reserved.contains(&s.source))
                        .cloned()
                        .collect()
                };
                spell_mana_plans(
                    scope,
                    &object.handle,
                    false,
                    &price,
                    snapshot,
                    &filtered_sources,
                )
                .into_iter()
                .find_map(|plan| {
                    probe_target_groups(
                        scope,
                        snapshot,
                        object,
                        zone,
                        &price.format_mana_text(),
                        &plan,
                        &esc_res,
                        false,
                        &mut false,
                        false,
                        slots.clone(),
                        None,
                        None,
                        None,
                        false,
                        false,
                        &[],
                        GroupPrice {
                            mode_slots: &mode_slots,
                            ..Default::default()
                        },
                    )
                })
                .map(|spell| (esc_res, spell))
            })
        else {
            continue;
        };
        if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
            if let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            return None;
        }
        let mut option =
            spell_to_cost_option(combo_id, names.join(" + "), &spell, escalate_resources);
        if let Some(sel) = escalate_selections {
            if !sel.candidates.is_empty() {
                option.candidates = sel.candidates;
            } else if !sel.steps.is_empty() {
                let mut merged = Vec::new();
                let mut seen = BTreeSet::new();
                for step in sel.steps {
                    for handle in step.candidates {
                        if seen.insert(handle.clone()) {
                            if merged.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                                if let Some(error) = &scope.probe_error {
                                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                                }
                                return None;
                            }
                            merged.push(handle);
                        }
                    }
                }
                option.candidates = merged;
            }
        }
        option.mode_slots = mode_slots;
        options.push(option);
        first.get_or_insert(spell);
    }
    let mut first = first?;
    first.cost_options = Some(options);
    Some(first)
}

fn probe_modal_spell(
    scope: &NativeScope<'_>,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    cost_text: &str,
    plan: &ManaPlan,
    candidate_targets: &[PlayerTarget],
    program: Option<&Program>,
) -> Option<CastableSpell> {
    use spellwake_engine::program::{BodyTarget, ModalUniqueness, ProgramKind};
    let ProgramKind::Spell(spell) = &program?.kind else {
        return None;
    };
    let spec = spell.modes.as_ref()?;
    let count = spec.additional.len() + 1;
    let mode_count = u8::try_from(count).ok().filter(|&n| n <= 16)?;
    let bullet_labels: Vec<String> = match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics
            .rules_text
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.strip_prefix("\u{2022} ")
                    .or_else(|| line.strip_prefix("â€¢ "))
                    .map(|rest| rest.trim().to_owned())
                    .filter(|s| !s.is_empty())
            })
            .collect(),
        PlayerObjectIdentity::Concealed {} => Vec::new(),
    };
    // Fixed independent modes can be quoted with untargeted partners. Each
    // offered target must survive an entire legal cast. Interdependent,
    // variable-priced, or variable mode counts require their own joint offer.
    if spec.minimum != spec.maximum
        || spec.minimum > 8
        || spec.distinct_targets
        || spec.uniqueness != ModalUniqueness::None
        || spec.random
        || spec.dynamic_count.is_some()
        || spec.conditional_maximum.is_some()
        || spec.pawprint_budget.is_some()
        || spec.up_to_x
        || !spec.mode_costs.is_empty()
        || spec.escalate_mana.is_some()
        || !spec.escalate_extra_costs.is_empty()
    {
        return None;
    }
    let mut partners = Vec::new();
    let mut choose = 1;
    let mut allow_repeat = false;
    if spec.minimum > 1 {
        choose = spec.minimum;
        allow_repeat = spec.allow_repeat;
        for (index, body) in std::iter::once(&spell.body)
            .chain(&spec.additional)
            .enumerate()
        {
            if matches!(body.target, BodyTarget::None) {
                partners.push(u8::try_from(index).ok()?);
            }
        }
        if !allow_repeat && partners.len() < usize::from(choose - 1) {
            return None;
        }
    }
    let payment_opt = if plan.payment.spend.is_empty() {
        None
    } else {
        Some(plan.payment.clone())
    };
    let mut candidates = Vec::new();
    for mode_idx in 0u8..mode_count {
        let untargeted = partners.contains(&mode_idx);
        let targets = std::iter::once(None).chain(
            candidate_targets
                .iter()
                .filter(|_| !untargeted)
                .cloned()
                .map(Some),
        );
        for target in targets {
            let mut modes: Vec<_> = partners
                .iter()
                .copied()
                .filter(|&mode| mode != mode_idx)
                .take(usize::from(choose - 1))
                .map(|mode| PlayerCastMode {
                    mode,
                    target: None,
                    targets: Vec::new(),
                })
                .collect();
            // For independent repeatable modes, verify an entire cast of the same
            // choice. This also covers spells with no untargeted partner.
            if allow_repeat {
                modes = vec![
                    PlayerCastMode {
                        mode: mode_idx,
                        target: target.clone(),
                        targets: Vec::new(),
                    };
                    usize::from(choose - 1)
                ];
            }
            if modes.len() != usize::from(choose - 1) {
                continue;
            }
            modes.push(PlayerCastMode {
                mode: mode_idx,
                target: target.clone(),
                targets: Vec::new(),
            });
            modes.sort_by_key(|choice| choice.mode);
            candidates.push(PlayerAction::CastWithResources {
                adventure: false,
                face: None,
                hybrid_choices: plan.hybrid_choices.clone(),
                fixed_targets: Vec::new(),
                permanent_targets: Vec::new(),
                slot_targets: Vec::new(),
                target_division: Vec::new(),
                chosen_x: None,
                modes,
                use_alternative: false,
                additional: Vec::new(),
                gift_recipient_seat_id: None,
                intent: None,
                sticker_kicker: false,
                source: object.handle.clone(),
                target: None,
                payment: payment_opt.clone(),
                resources: Vec::new(),
            });
        }
    }
    let accepted = probe_candidates_with_plan(scope, plan, &candidates);
    let first = *accepted.first()?;
    let mut per_mode_untargeted = vec![false; usize::from(mode_count)];
    let mut per_mode_targets: Vec<Vec<PlayerTarget>> = vec![Vec::new(); usize::from(mode_count)];
    for &idx in &accepted {
        let PlayerAction::CastWithResources { modes, .. } = &candidates[idx] else {
            return None;
        };
        for choice in modes {
            let slot = usize::from(choice.mode);
            if let Some(target) = &choice.target {
                if !per_mode_targets[slot].contains(target) {
                    per_mode_targets[slot].push(target.clone());
                }
            } else {
                per_mode_untargeted[slot] = true;
            }
        }
    }
    let mode_offers: Vec<crate::player_wire::PlayerCastModeOffer> = (0u8..mode_count)
        .map(|m| {
            let slot = usize::from(m);
            let label = bullet_labels
                .get(slot)
                .cloned()
                .unwrap_or_else(|| format!("Mode {}", m + 1));
            if per_mode_untargeted[slot] {
                crate::player_wire::PlayerCastModeOffer {
                    mode: m,
                    allow_repeat,
                    label,
                    targets: None,
                    ask: None,
                    unavailable_reason: None,
                }
            } else if !per_mode_targets[slot].is_empty() {
                crate::player_wire::PlayerCastModeOffer {
                    mode: m,
                    allow_repeat,
                    label,
                    targets: Some(per_mode_targets[slot].clone()),
                    ask: None,
                    unavailable_reason: None,
                }
            } else {
                crate::player_wire::PlayerCastModeOffer {
                    mode: m,
                    allow_repeat,
                    label,
                    targets: Some(Vec::new()),
                    ask: None,
                    unavailable_reason: Some("No legal targets".to_owned()),
                }
            }
        })
        .collect();
    Some(CastableSpell {
        target_query: None,
        target_plans: Vec::new(),
        source: object.handle.clone(),
        zone,
        untargeted: true,
        legal_targets: Vec::new(),
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_source_handles(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        modes: (!mode_offers.is_empty()).then_some(mode_offers),
        choose: (choose > 1).then_some(choose),
        kicker_options: None,
        x_choices: None,
        slots: None,
        use_slot_targets: false,
        x_resources: Vec::new(),
        cost_options: None,
        resources: Vec::new(),
        sample_action: Some(candidates[first].clone()),
    })
}

/// Preserve the same verified action and payment for the player and the AI.
/// Enforces the wire `MAX_PLAYER_ITEMS` limit and records `TargetCapacity` on overflow.
fn offer_special(
    scope: &NativeScope<'_>,
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
    action: PlayerAction,
    taps: Vec<PlannedTap>,
) -> bool {
    if action_offers.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
        if let Some(error) = &scope.probe_error {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
        return false;
    }
    action_offers.push(crate::player_wire::PlayerActionOffer {
        mana_bundle: None,
        quote_mana_output: false,
        mana_inputs: Vec::new(),
        object_candidates: Vec::new(),
        sacrifice_to_turn_up: false,
        object_cost_steps: Vec::new(),
        action: action.clone(),
        taps,
    });
    special_actions.push(action);
    true
}

fn probe_cast_face_down(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    native_char: Option<&ObjectCharacteristics>,
    mana_sources: &[ManaSourceInfo],
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    let has_face_down = native_char.is_some_and(|c| {
        !c.abilities.face_up.is_empty() && !c.printed_text.face_up_abilities.is_empty()
    });
    if !has_face_down {
        return;
    }
    let Ok(spell_id) = scope.object(&object.handle) else {
        return;
    };
    let game = scope.source.execution();
    let actor = scope.binding.actor;
    let turn = scope.source.turn();
    // Quote the exact CR 601.2f face-down cost per appearance (including Commander
    // tax, cost reducers, taxes, and Trinisphere) directly from the engine.
    for (appearance, native_kind) in [
        (
            PlayerFaceDownKind::Morph,
            spellwake_engine::face_down::FaceDownKind::Morph,
        ),
        (
            PlayerFaceDownKind::Disguise,
            spellwake_engine::face_down::FaceDownKind::Disguise,
        ),
    ] {
        let Some(quoted) = game.quote_cast_mana_cost(
            actor,
            spell_id,
            None,
            spellwake_engine::mana::CastingPayment::default(),
            Some(native_kind),
            turn,
        ) else {
            continue;
        };
        let cost = ParsedManaCost::from_native(&quoted, &[], 0);
        let (plans, plans_overflow) =
            action_mana_plans_checked(scope, &cost, snapshot, mana_sources);
        let mut offered_face_down = false;
        for plan in plans {
            let candidate = PlayerAction::CastFaceDown {
                source: object.handle.clone(),
                appearance,
                payment: (!plan.payment.spend.is_empty()).then(|| plan.payment.clone()),
            };
            if !probe_candidates_with_plan(scope, &plan, std::slice::from_ref(&candidate))
                .is_empty()
            {
                if !offer_special(
                    scope,
                    action_offers,
                    special_actions,
                    candidate,
                    plan.taps.clone(),
                ) {
                    return;
                }
                offered_face_down = true;
                break;
            }
        }
        if !offered_face_down
            && plans_overflow
            && let Some(error) = &scope.probe_error
        {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
    }
}

fn is_target_independent_activation_error(error: &NativeBridgeError) -> bool {
    use spellwake_engine::stack_window::StackWindowError;
    matches!(
        error.native_error(),
        Some(GameError::Effect(
            EffectError::UnexpectedTarget
                | EffectError::Timing(_)
                | EffectError::NotAbilitySource
                | EffectError::UnknownActivatedAbility
                | EffectError::NotOwnHand
                | EffectError::SplitSecond
                | EffectError::OpponentActionProhibited
                | EffectError::ArtifactActivationProhibited
                | EffectError::CreatureTapRestricted
                | EffectError::LoyaltyAlreadyActivated
                | EffectError::InsufficientLoyalty
                | EffectError::AlreadyExhausted
                | EffectError::ActivationConditionNotMet
                | EffectError::WrongPhase
                | EffectError::Window(
                    StackWindowError::NotOwnHand
                        | StackWindowError::WrongController
                        | StackWindowError::SourceTapped
                        | StackWindowError::NotInPriority
                        | StackWindowError::Priority(_)
                        | StackWindowError::Objects(_)
                )
        ))
    )
}

// A plan is a sequence of ordered target groups. Uniqueness applies within
// a group only. Keep a bounded frontier and interleave prefixes so a single
// first choice cannot consume the entire probe budget.
pub(crate) mod target_search;
type TargetPlan = Vec<Vec<PlayerTarget>>;

// For one large group the members are interchangeable. Probe distinct sets,
// keeping the engine-approved order as the witness sent back by the client.
fn body_candidates(
    scope: &NativeScope<'_>,
    body: &spellwake_engine::program::ExecutableBody,
    snapshot: &PlayerSnapshot,
    candidates: &[PlayerTarget],
    limit: usize,
) -> Vec<PlayerTarget> {
    let Some(kind) = spellwake_engine::program::SingleTargetKind::from_body_target(&body.target)
    else {
        return candidates.to_vec();
    };
    filter_targets_for_single_kind(scope, &kind, snapshot, candidates, limit)
}

/// Expand clauses in the same engine state used by the native probe. In
/// particular a printed slot can disappear, widen or become several clauses.
#[allow(clippy::too_many_arguments)]
fn announcement_plans(
    scope: &NativeScope<'_>,
    source: &PlayerHandle,
    plan: &ManaPlan,
    cast: Option<(&GroupPrice<'_>, &[PlayerCastResource])>,
    body: &spellwake_engine::program::ExecutableBody,
    snapshot: &PlayerSnapshot,
    candidates: &[PlayerTarget],
) -> Option<(bool, target_search::PlanSearch)> {
    use spellwake_engine::program::BodyTarget;
    let x = cast.and_then(|(price, _)| price.x);
    if let BodyTarget::MultiTarget(spec) = &body.target {
        if spec.division_slot.is_some() {
            return None;
        }
        let post = if plan.taps.is_empty() {
            None
        } else {
            Some(resolve_post_tap_state(scope, &plan.taps)?)
        };
        let game = post.as_deref().unwrap_or(scope.source).execution();
        let payment = match cast {
            Some((price, resources)) => Some(
                scope
                    .cast_payment(false, Some(&plan.payment), resources, price.additional)
                    .ok()?,
            ),
            None => None,
        };
        let domains = game
            .announcement_target_domains(
                scope.binding.actor,
                scope.object(source).ok()?,
                spec,
                x.map(|v| spellwake_contracts::RulesInteger::from(i64::from(v)))
                    .as_ref(),
                payment.as_ref(),
            )
            .ok()??;
        if domains.is_empty() {
            return None;
        }
        // A grouped plan is constrained by the actual command envelope,
        // independently of the small tuple/mask format used for fast paths.
        if !target_capacity(scope, domains.len()) {
            return None;
        }
        let visible = candidates
            .iter()
            .filter_map(|t| Some((scope.target(t).ok()?, t)))
            .collect::<Vec<_>>();
        let sizes = domains
            .iter()
            .map(|d| (d.minimum, d.maximum))
            .collect::<Vec<_>>();
        let slots = domains
            .into_iter()
            .map(|domain| {
                let legal = domain.targets.into_iter().collect::<BTreeSet<_>>();
                let targets = visible
                    .iter()
                    .filter(|(t, _)| legal.contains(t))
                    .map(|(_, t)| (*t).clone())
                    .collect();
                (domain.minimum, domain.maximum, targets)
            })
            .collect();
        let search = target_search::PlanSearch::new(slots, true)
            .with_power_bounds(scope, game, spec, x, &sizes)?;
        return Some((true, search));
    }
    let (min, max) = if body.has_x_target_count() || body.has_up_to_x_target_count() {
        // A non-mana X may be bound by the board at announcement time.
        let max = x.map_or(usize::MAX, |n| n as usize);
        (
            if body.has_x_target_count() && x.is_some() {
                max
            } else {
                0
            },
            max,
        )
    } else {
        body.permanent_target_bounds()
            .or_else(|| body.graveyard_target_bounds())?
    };
    Some((
        false,
        target_search::PlanSearch::new(
            vec![(
                min,
                max,
                body_candidates(
                    scope,
                    body,
                    snapshot,
                    candidates,
                    crate::player_wire::MAX_PLAYER_ITEMS,
                ),
            )],
            !(min == max && min >= 3),
        ),
    ))
}

#[derive(Default)]
struct TargetPrice {
    identity: bool,
    life_per_target: bool,
    mana_per_target: bool,
}

/// Proving the price on one witness is safe only when substitutions keep
/// both eligibility and the effective cost. Source-specific rules can vary
/// even at a fixed count. Count-based rules can vary when slots overlap.
fn target_price(
    program: &Program,
    current: &EvaluatedCharacteristics,
    filtered: bool,
) -> TargetPrice {
    use spellwake_engine::characteristics::{
        AdditionalCostScale, SpellCostModifier, SpellDiscount, StaticContinuousAbility,
    };
    use spellwake_engine::program::{CastReduction, ObjectFilterFlags, SpellTargetShape};
    let mut price = TargetPrice {
        identity: !filtered
            && program.cast_reductions.iter().any(|r| {
                matches!(
                    r,
                    CastReduction::IfTargets { .. }
                        | CastReduction::ManaDiscount {
                            if_targets: Some(_),
                            ..
                        }
                        | CastReduction::Increase {
                            if_targets: Some(_),
                            ..
                        }
                )
            }),
        ..Default::default()
    };
    for rule in program
        .continuous
        .iter()
        .chain(&program.additional_battlefield_abilities)
        .chain(
            current
                .objects
                .values()
                .flat_map(|o| o.active_battlefield_rules()),
        )
    {
        let StaticContinuousAbility::CostModifier { modifier, .. } = rule else {
            continue;
        };
        match modifier {
            SpellCostModifier::AdditionalExtraCost {
                filter,
                cost,
                scale,
                is_activation: false,
                ..
            } => {
                let (first, second) = filter.clauses();
                price.identity |= std::iter::once(first)
                    .chain(second)
                    .any(|clause| clause.flags.contains(ObjectFilterFlags::TARGETS_SOURCE));
                if *scale == AdditionalCostScale::PerTarget {
                    if matches!(
                        **cost,
                        spellwake_engine::activated::ExtraActivationCost::PayLife(_)
                    ) {
                        price.life_per_target = true;
                    } else {
                        price.identity = true;
                    }
                }
            }
            SpellCostModifier::Increase {
                matching, amount, ..
            }
            | SpellCostModifier::Discount {
                matching, amount, ..
            } => {
                price.identity |= matching.target_shape != SpellTargetShape::Any;
                price.mana_per_target |= matches!(amount, SpellDiscount::PerTarget(_));
            }
            SpellCostModifier::IncreaseMana { matching, .. }
            | SpellCostModifier::DiscountMana { matching, .. }
            | SpellCostModifier::DiscountHalfGeneric { matching, .. } => {
                price.identity |= matching.target_shape != SpellTargetShape::Any;
            }
            _ => {}
        }
    }
    price
}

struct FlatDomain {
    life_per_target: bool,
    minimum: usize,
    maximum: usize,
    targets: Vec<PlayerTarget>,
    requirements: Vec<Vec<PlayerTarget>>,
    required: Vec<PlayerTarget>,
}

impl FlatDomain {
    fn witnesses(&self) -> Vec<TargetPlan> {
        let flat = self;
        // The same minimum witness can be extended with any remaining
        // candidates because there are no other relations. Cover both ends
        // and every candidate for large domains without growing the list of
        // witnesses quadratically for every X.
        let others = flat
            .targets
            .iter()
            .filter(|t| !flat.required.contains(t))
            .cloned()
            .collect::<Vec<_>>();
        let mut witnesses = Vec::new();
        if flat.minimum == 0 {
            witnesses.push(vec![vec![]]);
        }
        let least = flat.minimum.max(flat.required.len()).max(1);
        for size in least..=flat.maximum {
            if flat.maximum > 8 && size != least && size != flat.maximum {
                continue;
            }
            let fill = size - flat.required.len();
            let variants = if size == flat.maximum && fill > 0 {
                others.len().div_ceil(fill)
            } else {
                1
            };
            for offset in 0..variants {
                let mut picks = flat.required.clone();
                picks.extend((0..fill).map(|i| others[(offset * fill + i) % others.len()].clone()));
                witnesses.push(vec![picks]);
            }
        }
        witnesses
    }

    fn slots(&self, snapshot: &PlayerSnapshot) -> Vec<crate::player_wire::PlayerCastSlotOffer> {
        let flat = self;
        let FlatDomain {
            minimum,
            maximum: count,
            targets,
            requirements,
            ..
        } = flat;
        let compact = *count > 8;
        let slots = if compact { 1 } else { *count };
        (0..slots)
            .map(|index| crate::player_wire::PlayerCastSlotOffer {
                require_each_of: if index == 0 {
                    requirements.clone()
                } else {
                    vec![]
                },
                minimum: (index == 0 && (compact || minimum != count)).then_some(*minimum as u16),
                maximum: compact.then_some(*count as u16),
                group: Some(0),
                tuples: vec![],
                second_target_masks: vec![],
                third_target_masks: vec![],
                distinct_slots: false,
                division: None,
                ask: describe_verified_slot_targets(snapshot, targets, index),
                targets: targets.clone(),
            })
            .collect()
    }
}

fn independent_activation_slots(
    scope: &NativeScope<'_>,
    source: &PlayerHandle,
    body: &spellwake_engine::program::ExecutableBody,
    plan: &ManaPlan,
    candidates: &[PlayerTarget],
) -> Option<FlatDomain> {
    let post = if plan.taps.is_empty() {
        None
    } else {
        Some(resolve_post_tap_state(scope, &plan.taps)?)
    };
    let game = post.as_deref().unwrap_or(scope.source).execution();
    let legal =
        game.independent_activation_objects(scope.binding.actor, scope.object(source).ok()?, body)?;
    let targets: Vec<_> = candidates
        .iter()
        .filter(|t| scope.target(t).is_ok_and(|id| legal.contains(&id)))
        .cloned()
        .collect();
    let (minimum, maximum) = body.permanent_target_bounds()?;
    let maximum = maximum.min(targets.len());
    if maximum == 0 || minimum > maximum || targets.len() != legal.len() {
        return None;
    }
    if !target_capacity(scope, targets.len()) {
        return None;
    }
    let current = game.evaluated_characteristics_shared().ok()?;
    let requirements = cast_variants::target_requirements(
        scope,
        &targets,
        game.must_target_sets(scope.binding.actor, &current),
        legal,
    )?;
    let required = cast_variants::required_picks(&targets, maximum, &requirements)?;
    Some(FlatDomain {
        minimum,
        maximum,
        targets,
        requirements,
        required,
        life_per_target: false,
    })
}

/// A flat object clause has one domain, not one offer per permutation.
/// Ask the engine on the same post-payment cut used for cast probes. Keep
/// relationships and unbound additional costs on the joint path.
fn independent_spell_slots(
    scope: &NativeScope<'_>,
    source: &PlayerHandle,
    body: &spellwake_engine::program::ExecutableBody,
    plan: &ManaPlan,
    candidates: &[PlayerTarget],
    price: &GroupPrice<'_>,
) -> Option<FlatDomain> {
    use spellwake_engine::{
        program::{BodyTarget, TargetZone},
        targets::TargetRef,
    };
    let printed = body.permanent_target_bounds()?;
    let uses_x = body.has_x_target_count() || body.has_up_to_x_target_count();
    if (uses_x && price.x.is_none())
        || !matches!(
            body.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield | TargetZone::OwnGraveyard,
                ..
            }
        )
        || body.has_multi_target_constraints()
        || price.intent.is_some()
        || !price.mode_slots.is_empty()
    {
        return None;
    }
    let post = if plan.taps.is_empty() {
        None
    } else {
        Some(resolve_post_tap_state(scope, &plan.taps)?)
    };
    let game = post.as_deref().unwrap_or(scope.source).execution();
    let current = game.evaluated_characteristics_shared().ok()?;
    let variation = target_price(
        native_program(scope, source)?,
        &current,
        price.target_filter.is_some(),
    );
    if variation.identity || (variation.mana_per_target && printed.0 != printed.1) {
        return None;
    }
    let domains = game
        .spell_target_domains(
            scope.binding.actor,
            scope.object(source).ok()?,
            body,
            price
                .x
                .map(|x| spellwake_contracts::RulesInteger::from(i64::from(x)))
                .as_ref(),
        )
        .ok()??;
    let [domain] = domains.as_slice() else {
        return None;
    };
    // Only applicable rules with a legal candidate make the picks dependent.
    // A teammate's restriction must not truncate an otherwise independent group.
    let (count, maximum) = (domain.minimum, domain.maximum);
    if (!uses_x && (count, maximum) != printed)
        || domain.division_total.is_some()
        || !domain.relations.is_empty()
        || domain.per_player_seat.is_some()
    {
        return None;
    }
    let mut targets = candidates
        .iter()
        .filter(|t| {
            matches!(t, PlayerTarget::Object { handle }
        if scope.object(handle).is_ok_and(|id| domain.targets.contains(&TargetRef::Object(id))))
        })
        .cloned()
        .collect::<Vec<_>>();
    // An "up to X" payment may exceed the entire legal domain.
    let maximum = maximum.min(targets.len());
    if maximum == 0 || count > maximum {
        return None;
    }
    if !target_capacity(scope, targets.len()) {
        return None;
    }
    let mut requirements = cast_variants::target_requirements(
        scope,
        &targets,
        game.must_target_sets(scope.binding.actor, &current),
        domain.targets.iter().copied().collect(),
    )?;
    let mut minimum = count;
    if let Some((filter, applies)) = price.target_filter {
        let matches = |t: &PlayerTarget| {
            scope.target(t).is_ok_and(|id| {
                game.matches_cast_target_filter(id, *filter, scope.binding.actor, &current)
            })
        };
        if applies {
            let eligible = targets
                .iter()
                .filter(|t| matches(t))
                .cloned()
                .collect::<Vec<_>>();
            if eligible.is_empty() || !target_capacity(scope, requirements.len() + 1) {
                return None;
            }
            requirements.push(eligible);
            minimum = minimum.max(1);
        } else {
            targets.retain(|t| !matches(t));
            for row in &mut requirements {
                row.retain(|t| targets.contains(t));
            }
        }
    }
    let maximum = maximum.min(targets.len());
    if maximum == 0 || maximum < minimum {
        return None;
    }
    let required = cast_variants::required_picks(&targets, maximum, &requirements)?;
    Some(FlatDomain {
        life_per_target: variation.life_per_target,
        minimum,
        maximum,
        targets,
        requirements,
        required,
    })
}

#[allow(clippy::too_many_arguments)]
fn variable_spell(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    prog: Option<&Program>,
    text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    targets: &[PlayerTarget],
    price: GroupPrice<'_>,
) -> Option<CastableSpell> {
    use spellwake_engine::program::{BodyTarget, ProgramKind, TargetBound};
    let program = prog?;
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    let bound = def.body.for_target_payment(|cost| price.pays(cost));
    let body = bound.as_ref();
    if let BodyTarget::MultiTarget(spec) = &body.target
        && spec.division_slot.is_some()
        && spec.slots.len() > 1
    {
        return cast_variants::compound_groups(
            scope, snapshot, object, zone, program, text, plan, resources, targets, &price,
        );
    }
    if let BodyTarget::MultiTarget(spec) = &body.target
        && spec.slots.len() >= 3
        && let Some(offer) = cast_variants::compound_groups(
            scope, snapshot, object, zone, program, text, plan, resources, targets, &price,
        )
    {
        return Some(offer);
    }
    if body.target_division_expr().is_some() {
        return None;
    }
    let variable = def.body.unpaid_target_bounds.is_some()
        || body.has_x_target_count()
        || body.has_up_to_x_target_count()
        || match &body.target {
            BodyTarget::MultiTarget(spec) => spec.slots.iter().any(|s| {
                s.min != s.max
                    || !matches!(s.min, TargetBound::Fixed(1 | 2))
                    || spec.slots.len() >= 3
            }),
            _ => body
                .permanent_target_bounds()
                .or_else(|| body.graveyard_target_bounds())
                .is_some_and(|(a, b)| a != b || b >= 2),
        };
    if !variable {
        return None;
    }
    // A qualifying member can grant timing to a whole group. Two valid
    // samples need not imply that a mixture of their members is legal.
    let mut independent = if resources.is_empty()
        && (price.additional.is_empty()
            || (price.additional.len() == 1
                && def
                    .body
                    .unpaid_target_bounds
                    .is_some_and(|(cost, ..)| price.pays(cost))))
        && !matches!(
            program.conditional_flash,
            Some(spellwake_engine::program::SelfFlashPermission::IfTargets(_))
        ) {
        independent_spell_slots(scope, &object.handle, body, plan, targets, &price)
    } else {
        None
    };
    let (grouped, search) = if independent.is_some() {
        (false, None)
    } else {
        let (grouped, search) = announcement_plans(
            scope,
            &object.handle,
            plan,
            Some((&price, resources)),
            body,
            snapshot,
            targets,
        )?;
        (grouped, Some(search))
    };
    let payment = (!plan.payment.spend.is_empty() || plan.payment.use_granted_flashback)
        .then(|| plan.payment.clone());
    let make = |groups: &TargetPlan| PlayerAction::CastWithResources {
        adventure: false,
        face: None,
        hybrid_choices: plan.hybrid_choices.clone(),
        fixed_targets: vec![],
        permanent_targets: if grouped { vec![] } else { groups[0].clone() },
        slot_targets: if grouped { groups.clone() } else { vec![] },
        target_division: vec![],
        chosen_x: price
            .x
            .and_then(|x| RulesCount::try_from(x.to_string()).ok()),
        modes: vec![],
        use_alternative: false,
        additional: price.additional.to_vec(),
        gift_recipient_seat_id: price.gift_recipient_seat_id,
        intent: price.intent.cloned(),
        sticker_kicker: false,
        source: object.handle.clone(),
        target: None,
        payment: payment.clone(),
        resources: resources.to_vec(),
    };
    let (proposals, accepted, candidates, target_query) = if let Some(search) = search {
        let quoted = target_search::quote(scope, plan, search, None, make, &mut false)?;
        let accepted = (0..quoted.plans.len()).collect::<Vec<_>>();
        (quoted.plans, accepted, vec![quoted.witness], quoted.query)
    } else {
        let proposals = independent.as_ref()?.witnesses();
        let candidates = proposals.iter().map(make).collect::<Vec<_>>();
        let accepted = probe_candidates_with_plan(scope, plan, &candidates);
        (proposals, accepted, candidates, None)
    };
    let first = *accepted.first()?;
    let mut complete = accepted.len() == proposals.len();
    if !complete
        && let Some(flat) = independent.as_mut().filter(|flat| flat.life_per_target)
        && accepted.iter().copied().eq(0..accepted.len())
        && let Some(&last) = accepted.last()
    {
        // An independent life charge is monotone in the number of targets.
        // If the largest witness is too costly, find the exact affordable
        // boundary using the existing native payment validator. Do not
        // truncate to a handful of example objects (or iterate over subsets).
        let mut low = proposals[last][0].len();
        let mut high = proposals[accepted.len()][0].len();
        if low > 0 && low < high {
            while high > low + 1 {
                let mid = low + (high - low) / 2;
                let mut trial = candidates[accepted.len()].clone();
                let PlayerAction::CastWithResources {
                    permanent_targets, ..
                } = &mut trial
                else {
                    return None;
                };
                permanent_targets.truncate(mid);
                if probe_candidates_with_plan(scope, plan, &[trial]).is_empty() {
                    high = mid;
                } else {
                    low = mid;
                }
            }
            flat.maximum = low;
            complete = true;
        }
    }
    Some(CastableSpell {
        source: object.handle.clone(),
        zone,
        untargeted: true,
        legal_targets: vec![],
        cost_text: text.to_owned(),
        pay_sources: plan.pay_source_handles(),
        taps: plan.taps.clone(),
        payment,
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: independent
            .as_ref()
            .filter(|_| complete)
            .map(|flat| flat.slots(snapshot)),
        use_slot_targets: grouped,
        target_query,
        target_plans: if independent.is_some() && complete {
            vec![]
        } else {
            accepted.iter().map(|&i| proposals[i].clone()).collect()
        },
        cost_options: None,
        x_resources: vec![],
        resources: resources.to_vec(),
        sample_action: Some(candidates[first].clone()),
    })
}

#[allow(clippy::too_many_arguments)]
fn probe_activated_ability(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    ability: &crate::player_wire::PlayerAbilityView,
    native_char: Option<&ObjectCharacteristics>,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[PlayerTarget],
    own_untapped_creatures: &[PlayerHandle],
    own_battlefield_creatures: &[PlayerHandle],
    activatable_abilities: &mut Vec<(PlayerHandle, PlayerHandle)>,
    activation_offers: &mut Vec<(PlayerHandle, crate::player_wire::PlayerCastOffer)>,
    object_cost_offers: &mut BTreeMap<PlayerHandle, ActivationObjectOffer>,
    unfunded_activations: &mut BTreeSet<PlayerHandle>,
    power_offers: &mut Vec<(PlayerHandle, crate::player_wire::PlayerPowerCost)>,
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    // Keep the granting effect through pricing. Its ability ID is local to the
    // grant and can also name a completely different printed ability.
    let (native_ability, grant) = match scope.reference(&ability.handle) {
        Ok(NativeReference::ActivatedAbility { ability: id, .. }) => (
            native_char.and_then(|c| c.printed_text.activated.iter().find(|a| a.id == id)),
            None,
        ),
        Ok(NativeReference::GrantedAbility { effect, .. }) => (
            native_char.and_then(|c| c.granted_activated.get(&effect)),
            Some(effect),
        ),
        _ => (None, None),
    };
    // Sound pre-check: a tapped permanent cannot pay `{T}` (`SourceCost::Tap`).
    // Never pre-skip `{Q}` (`SourceCost::Untap`) or summoning sickness.
    if object.tapped
        && native_ability.is_some_and(|ab| {
            matches!(ab.source_cost, spellwake_engine::activated::SourceCost::Tap)
        })
    {
        return;
    }
    // Deployment has no printed definition and costs only a tap. Text is
    // presentation and must never supply mana symbols or X multiplicity.
    let activation_data = native_char.zip(native_ability).map(|(current, ab)| {
        let terms = current.activation_terms(ab.id, grant);
        (current, ab, terms)
    });
    let x_syms = activation_data.as_ref().map_or(0, |(_, ab, terms)| {
        ab.source_cost
            .generic_x_symbols()
            .unwrap_or(terms.x_mana_symbols)
    });
    let base_extras = activation_data
        .as_ref()
        .map(|(_, _, terms)| terms.extra_costs.clone())
        .unwrap_or_default();
    let modal_spec = activation_data
        .as_ref()
        .and_then(|(_, _, terms)| terms.modes());
    let quote_at_x = |x: u32| {
        let Some((current, ab, terms)) = activation_data.as_ref() else {
            return ParsedManaCost::default();
        };
        let game = scope.source.execution();
        let quote = game
            .evaluated_characteristics_shared()
            .ok()
            .map(|evaluated| {
                game.activation_base_price(
                    &evaluated,
                    current,
                    ab,
                    terms,
                    scope.binding.actor,
                    (None, &i64::from(x).into()),
                )
            });
        ParsedManaCost::from_native(
            quote.as_ref().unwrap_or(&ab.mana_cost),
            &terms.hybrid_symbols,
            0,
        )
    };
    let ability_cost = quote_at_x(0);
    let mut on_target = false;
    let quoted_extras = native_ability.and_then(|ab| {
        let current = native_char?;
        let game = scope.source.execution();
        let evaluated = game.evaluated_characteristics_shared().ok()?;
        let minimum = ab.body.permanent_target_bounds().map_or_else(
            || {
                usize::from(
                    !matches!(ab.body.target, spellwake_engine::program::BodyTarget::None)
                        && !ab.body.is_up_to_one_target(),
                )
            },
            |(min, _)| min,
        );
        let quote = |count, printed| {
            game.activation_extra_costs(
                scope.binding.actor,
                &evaluated,
                current,
                ab,
                count,
                printed,
            )
            .ok()
        };
        // An optional target can itself create the object payment. Check both
        // announcements before the zero-target success can mask the other one.
        if !ab.source_cost.uses_selected_cost_origin()
            && (ab.body.is_up_to_one_target() || ab.body.permanent_target_bounds() == Some((0, 1)))
        {
            let zero = quote(0, base_extras.clone())?;
            if !zero.iter().any(|cost| cost.uses_selected_objects())
                && let Some(one) = quote(1, base_extras)
                && one.iter().any(|cost| cost.uses_selected_objects())
            {
                on_target = true;
                return Some(one);
            }
            return Some(zero);
        }
        quote(minimum, base_extras)
    });
    let native_extra_costs = quoted_extras.as_deref().unwrap_or_default();

    let funded = |price: &ParsedManaCost, has_x| {
        let (current, selected, terms) = activation_data.as_ref()?;
        mana_choices::activation_payment(scope, current, selected, terms, price, has_x)
    };
    let act_policy = scope
        .object(&object.handle)
        .ok()
        .map(|id| {
            scope
                .source
                .execution()
                .activation_mana_spend_policy(scope.binding.actor, id)
        })
        .unwrap_or_else(|| {
            scope
                .source
                .execution()
                .general_mana_spend_policy(scope.binding.actor)
        });
    let (plans, plans_overflow) = if ability_cost.total() > 0 || !ability_cost.hybrid.is_empty() {
        let (mut plans, plans_overflow) = activation_mana_plans_checked(
            scope,
            &object.handle,
            activation_data.as_ref(),
            x_syms > 0,
            &ability_cost,
            snapshot,
            mana_sources,
        );
        if let Some(plan) = funded(&ability_cost, x_syms > 0)
            && !plans.contains(&plan)
        {
            plans.insert(0, plan);
        }
        (plans, plans_overflow)
    } else {
        (vec![ManaPlan::free()], false)
    };
    // A missing plan is normally inconclusive. For a single independent
    // payment with no target or X, the complete domain lets the native
    // engine prove that no card can pay the activation now. Never infer this
    // from the printed price alone (discounts and alternative costs exist).
    if plans.is_empty()
        && mana_sources.is_empty()
        && ability.input.as_ref().is_some_and(|input| {
            input.selected_cost && !input.needs_target && !input.chosen_x && !input.loyalty_x
        })
        && native_actor_pool(scope.source, scope.binding.actor).is_empty()
        && let Some(ab) = native_ability
        && let Ok(source) = scope.object(&object.handle)
        && let Some(extras) = quoted_extras.as_deref()
    {
        let selection = face_up_costs::activation(scope, snapshot, source, ab.source_cost, extras);
        if let [step] = selection.steps.as_slice()
            && step.count == 1
            && !step.candidates.is_empty()
            && step.candidates.iter().all(|candidate| {
                let action = PlayerAction::ActivateWithCostObjects {
                    source: object.handle.clone(),
                    ability: ability.handle.clone(),
                    payment: None,
                    objects: vec![candidate.clone()],
                    target: None,
                };
                propose_single(scope, &action).is_err_and(|error| {
                    matches!(
                        error.native_error(),
                        Some(GameError::Effect(EffectError::InsufficientMana))
                    )
                })
            })
        {
            unfunded_activations.insert(ability.handle.clone());
        }
    }
    let mut offered_ability = false;
    for plan in plans {
        let before = (
            activatable_abilities.len(),
            action_offers.len(),
            special_actions.len(),
            power_offers.len(),
        );
        let probe = || {
            let payment_opt = if plan.payment.spend.is_empty() {
                None
            } else {
                Some(plan.payment.clone())
            };

            let activation = |x_choices: Vec<crate::player_wire::PlayerCastXOffer>| {
                (
                    ability.handle.clone(),
                    crate::player_wire::PlayerCastOffer {
                        has_more_prices: false,
                        target_query: None,
                        target_plans: Vec::new(),
                        hybrid_choices: Vec::new(),
                        source: object.handle.clone(),
                        targets: None,
                        slots: None,
                        use_slot_targets: false,
                        modes: None,
                        choose: None,
                        kicker_options: None,
                        x_choices: (!x_choices.is_empty()).then_some(x_choices),
                        x_resources: Vec::new(),
                        cost_options: None,
                        resources: Vec::new(),
                        cost: String::new(),
                        pay_sources: plan.pay_source_handles(),
                        taps: plan.taps.clone(),
                        payment: payment_opt.clone(),
                    },
                )
            };
            let ability_max_x = || {
                // Generic discounts can cover the first several X symbols.
                // Quote each price through the same engine path as submission.
                let mut lo = 0;
                let mut hi = MAX_OFFERED_X;
                let mut overflow = false;
                while lo < hi {
                    let mid = lo + (hi - lo).div_ceil(2);
                    if solve_mana_plan_checked_with_policy(
                        &quote_at_x(mid),
                        snapshot,
                        mana_sources,
                        &act_policy,
                        &mut overflow,
                    )
                    .is_some()
                    {
                        lo = mid;
                    } else {
                        hi = mid - 1;
                    }
                }
                (lo, overflow)
            };
            match ability.kind {
                PlayerAbilityKind::Cycling => {
                    if x_syms > 0 {
                        let mut choices = Vec::new();
                        let (max_x, mut x_overflow) = ability_max_x();
                        for x in 0..=max_x {
                            let Some(x_rc) = RulesCount::try_from(x.to_string()).ok() else {
                                continue;
                            };
                            let x_cost = quote_at_x(x);
                            let Some(x_plan) = (if x_cost.total() > 0 {
                                funded(&x_cost, true).or_else(|| {
                                    solve_mana_plan_checked_with_policy(
                                        &x_cost,
                                        snapshot,
                                        mana_sources,
                                        &act_policy,
                                        &mut x_overflow,
                                    )
                                })
                            } else {
                                Some(ManaPlan::free())
                            }) else {
                                continue;
                            };
                            let x_pay = if x_plan.payment.spend.is_empty() {
                                None
                            } else {
                                Some(x_plan.payment.clone())
                            };
                            let candidates = [PlayerAction::Cycle {
                                source: object.handle.clone(),
                                ability: ability.handle.clone(),
                                chosen_x: Some(x_rc),
                                payment: x_pay.clone(),
                            }];
                            if !probe_candidates_with_plan(scope, &x_plan, &candidates).is_empty() {
                                if choices.is_empty() {
                                    special_actions.push(candidates[0].clone());
                                }
                                choices.push(crate::player_wire::PlayerCastXOffer {
                                    slots: None,
                                    target_query: None,
                                    target_plans: vec![],
                                    use_slot_targets: false,
                                    x,
                                    hybrid_choices: Vec::new(),
                                    cost: x_cost.format_mana_text(),
                                    taps: x_plan.taps.clone(),
                                    pay_sources: x_plan.pay_source_handles(),
                                    payment: x_pay,
                                    targets: None,
                                });
                            }
                        }
                        if max_x == MAX_OFFERED_X {
                            let next_x = MAX_OFFERED_X.saturating_add(1);
                            let x_cost = quote_at_x(next_x);
                            let mut next_overflow = false;
                            if let Ok(x_rc) = RulesCount::try_from(next_x.to_string()) {
                                if let Some(x_plan) = if x_cost.total() > 0 {
                                    funded(&x_cost, true).or_else(|| {
                                        solve_mana_plan_checked_with_policy(
                                            &x_cost,
                                            snapshot,
                                            mana_sources,
                                            &act_policy,
                                            &mut next_overflow,
                                        )
                                    })
                                } else {
                                    Some(ManaPlan::free())
                                } {
                                    let x_pay = (!x_plan.payment.spend.is_empty())
                                        .then(|| x_plan.payment.clone());
                                    let candidates = [PlayerAction::Cycle {
                                        source: object.handle.clone(),
                                        ability: ability.handle.clone(),
                                        chosen_x: Some(x_rc),
                                        payment: x_pay,
                                    }];
                                    if !probe_candidates_with_plan(scope, &x_plan, &candidates)
                                        .is_empty()
                                        && let Some(error) = &scope.probe_error
                                    {
                                        error.get_or_init(|| NativeBridgeError::TargetCapacity);
                                    }
                                } else if next_overflow && let Some(error) = &scope.probe_error {
                                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                                }
                            }
                        } else if x_overflow
                            && (!choices.is_empty() || max_x == 0)
                            && let Some(error) = &scope.probe_error
                        {
                            error.get_or_init(|| NativeBridgeError::TargetCapacity);
                        }
                        if !choices.is_empty() {
                            activatable_abilities
                                .push((object.handle.clone(), ability.handle.clone()));
                            activation_offers.push(activation(choices));
                        }
                        return;
                    }
                    let candidates = [PlayerAction::Cycle {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        chosen_x: None,
                        payment: payment_opt.clone(),
                    }];
                    if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                        activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                        activation_offers.push(activation(Vec::new()));
                        special_actions.push(candidates[0].clone());
                    }
                    return;
                }
                PlayerAbilityKind::Transmute => {
                    let candidates = [PlayerAction::Transmute {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        payment: payment_opt.clone(),
                    }];
                    if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                        activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                        activation_offers.push(activation(Vec::new()));
                        special_actions.push(candidates[0].clone());
                    }
                    return;
                }
                PlayerAbilityKind::Ninjutsu => {
                    let candidates: Vec<PlayerAction> = own_battlefield_creatures
                        .iter()
                        .map(|attacker| PlayerAction::Ninjutsu {
                            source: object.handle.clone(),
                            ability: ability.handle.clone(),
                            attacker: attacker.clone(),
                            payment: payment_opt.clone(),
                        })
                        .collect();
                    let accepted = probe_candidates_with_plan(scope, &plan, &candidates);
                    if let Some(&idx) = accepted.first() {
                        activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                        activation_offers.push(activation(Vec::new()));
                        special_actions.push(candidates[idx].clone());
                    }
                    return;
                }
                PlayerAbilityKind::Crew
                | PlayerAbilityKind::Saddle
                | PlayerAbilityKind::Station => {
                    use crate::player_wire::{
                        PlayerCounter, PlayerPowerContributor, PlayerPowerCost, RulesCount,
                    };
                    let Some((kind, minimum)) =
                        native_ability.and_then(|ab| ab.source_cost.power_cost())
                    else {
                        return;
                    };
                    let execution = scope.source.execution();
                    let (Ok(source), Ok(current), Ok(required)) = (
                        scope.object(&object.handle),
                        execution.evaluated_characteristics_shared(),
                        RulesCount::try_from(minimum.to_string()),
                    ) else {
                        return;
                    };
                    let actor = scope.binding.actor;
                    let mut contributors = Vec::new();
                    let mut positive = Vec::new();
                    let mut candidates = Vec::new();
                    let action = |creatures, use_counter| PlayerAction::ActivateWithCreatures {
                        use_counter,
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        creatures,
                    };
                    for card in &snapshot.visible_objects {
                        let Ok(member) = scope.object(&card.handle) else {
                            continue;
                        };
                        let power = execution
                            .normal_power_contribution(kind, source, actor, member, &current)
                            .ok();
                        let alternative = execution
                            .matching_alternative_power_cost(
                                kind,
                                source,
                                actor,
                                &[member],
                                &current,
                            )
                            .and_then(|(counter, amount)| {
                                Some(PlayerCounter {
                                    name: counter.oracle_label().into_owned(),
                                    count: RulesCount::try_from(amount.to_string()).ok()?,
                                })
                            });
                        if power.is_none() && alternative.is_none() {
                            continue;
                        }
                        if power.as_ref().is_some_and(|n| n.is_positive()) {
                            positive.push(card.handle.clone());
                        }
                        if alternative.is_some() {
                            candidates.push(action(vec![card.handle.clone()], true));
                        }
                        if ability.kind == PlayerAbilityKind::Station
                            || power
                                .as_ref()
                                .is_some_and(|n| n >= required.as_rules_integer())
                        {
                            candidates.push(action(vec![card.handle.clone()], false));
                        }
                        contributors.push(PlayerPowerContributor {
                            source: card.handle.clone(),
                            power,
                            alternative,
                        });
                    }
                    if positive.len() > 1 && ability.kind != PlayerAbilityKind::Station {
                        candidates.push(action(positive, false));
                    }
                    if minimum == 0 && ability.kind != PlayerAbilityKind::Station {
                        candidates.push(action(Vec::new(), false));
                    }
                    if let Some(&idx) =
                        probe_candidates_with_plan(scope, &ManaPlan::free(), &candidates).first()
                    {
                        activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                        special_actions.push(candidates[idx].clone());
                        power_offers.push((
                            ability.handle.clone(),
                            PlayerPowerCost {
                                minimum: required,
                                contributors,
                            },
                        ));
                    }
                    return;
                }
                PlayerAbilityKind::TapChosenPermanent => {
                    let eligible: Vec<PlayerHandle> = own_untapped_creatures
                        .iter()
                        .filter(|h| *h != &object.handle)
                        .cloned()
                        .collect();
                    let mut candidates = Vec::new();
                    for c in &eligible {
                        candidates.push(PlayerAction::ActivateWithCreatures {
                            use_counter: false,
                            source: object.handle.clone(),
                            ability: ability.handle.clone(),
                            creatures: vec![c.clone()],
                        });
                    }
                    if eligible.len() >= 2 {
                        candidates.push(PlayerAction::ActivateWithCreatures {
                            use_counter: false,
                            source: object.handle.clone(),
                            ability: ability.handle.clone(),
                            creatures: eligible,
                        });
                    }
                    let accepted =
                        probe_candidates_with_plan(scope, &ManaPlan::free(), &candidates);
                    if let Some(&idx) = accepted.first() {
                        activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                        special_actions.push(candidates[idx].clone());
                    }
                    return;
                }
                _ => {}
            }

            // Quote a complete, validated payment before trying a command with no
            // selected objects. An empty command cannot prove this ability unusable.
            if let Some(ab) = native_ability
                && (ab.source_cost.uses_selected_cost_origin()
                    || native_extra_costs
                        .iter()
                        .any(|cost| cost.uses_selected_objects()))
                && let Ok(source) = scope.object(&object.handle)
            {
                let selection = face_up_costs::activation(
                    scope,
                    snapshot,
                    source,
                    ab.source_cost,
                    native_extra_costs,
                );
                if let Some(objects) = selection.examples.first() {
                    let action = |target| PlayerAction::ActivateWithCostObjects {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        payment: payment_opt.clone(),
                        target,
                        objects: objects.clone(),
                    };
                    let untargeted =
                        matches!(ab.body.target, spellwake_engine::program::BodyTarget::None);
                    // Probe the empty choice independently of every singleton.
                    // A legal target can itself be selected as a payment.
                    let optional = ab.body.is_up_to_one_target()
                        || ab.body.permanent_target_bounds() == Some((0, 1));
                    let mut candidates = Vec::new();
                    if untargeted || optional {
                        candidates.push(if on_target {
                            PlayerAction::ActivatePermanentTargets {
                                source: object.handle.clone(),
                                ability: ability.handle.clone(),
                                targets: Vec::new(),
                                slot_targets: Vec::new(),
                                payment: payment_opt.clone(),
                            }
                        } else {
                            action(None)
                        });
                    }
                    if !untargeted {
                        candidates
                            .extend(candidate_targets.iter().map(|t| action(Some(t.clone()))));
                    }
                    let accepted = probe_candidates_with_plan(scope, &plan, &candidates);
                    if let Some(&first) = accepted.first()
                        && (!on_target || accepted.iter().any(|&i| i > 0))
                    {
                        let (handle, mut offer) = activation(Vec::new());
                        let targets: Vec<_> = accepted
                            .iter()
                            .filter_map(|&i| match &candidates[i] {
                                PlayerAction::ActivateWithCostObjects { target, .. } => {
                                    target.clone()
                                }
                                _ => None,
                            })
                            .collect();
                        if !targets.is_empty() {
                            if optional && first == 0 {
                                offer.slots = Some(vec![crate::player_wire::PlayerCastSlotOffer {
                                    group: Some(0),
                                    minimum: Some(0),
                                    maximum: None,
                                    targets,
                                    ask: "Target".into(),
                                    tuples: Vec::new(),
                                    second_target_masks: Vec::new(),
                                    third_target_masks: Vec::new(),
                                    distinct_slots: false,
                                    require_each_of: Vec::new(),
                                    division: None,
                                }]);
                            } else {
                                offer.targets = Some(targets);
                            }
                        }
                        object_cost_offers.insert(
                            handle.clone(),
                            ActivationObjectOffer {
                                steps: selection.steps,
                                on_target: on_target && first == 0,
                            },
                        );
                        activation_offers.push((handle, offer));
                        activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                        special_actions.push(candidates[first].clone());
                        return;
                    }
                }
            }

            // A zero-object command may fail before checking the target.
            // Probe single-object choices on the paid scope before taking
            // any shortcut based on that failure. Only the engine can decide
            // whether a particular visible object may pay for this target.
            if let Some(ab) = native_ability
                && (ab.source_cost.uses_selected_cost_origin()
                    || native_extra_costs
                        .iter()
                        .any(|cost| cost.uses_selected_objects()))
            {
                let targetless =
                    matches!(ab.body.target, spellwake_engine::program::BodyTarget::None);
                let optional = ab.body.is_up_to_one_target()
                    || ab.body.permanent_target_bounds() == Some((0, 1));
                let make = |h: &PlayerHandle, target: Option<PlayerTarget>| {
                    PlayerAction::ActivateWithCostObjects {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        target,
                        objects: vec![h.clone()],
                        payment: payment_opt.clone(),
                    }
                };
                let Some((first, targets)) = with_plan_probe(scope, &plan, |probe| {
                    let mut first = None;
                    let mut targets = Vec::new();
                    for target in std::iter::once(None)
                        .filter(|_| targetless || optional)
                        .chain(candidate_targets.iter().filter(|_| !targetless).map(Some))
                    {
                        for cost in &snapshot.visible_objects {
                            let action = make(&cost.handle, target.cloned());
                            if probe(&action).is_ok() {
                                first.get_or_insert(action);
                                if let Some(t) = target {
                                    targets.push(t.clone());
                                }
                                break;
                            }
                        }
                    }
                    (first, targets)
                }) else {
                    return;
                };
                if let Some(action) = first {
                    let (handle, mut offer) = activation(Vec::new());
                    offer.hybrid_choices.clone_from(&plan.hybrid_choices);
                    offer.targets = (!targets.is_empty()).then_some(targets);
                    activation_offers.push((handle, offer));
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                    special_actions.push(action);
                    return;
                }
            }

            // A plain activation is invalid by construction for these inputs.
            // Its rejection says nothing about a fully announced action.
            // Modal activated abilities.
            if let Some(spec) = modal_spec {
                let mut m_cands = Vec::new();
                for mode_idx in 0..=u8::try_from(spec.additional.len()).unwrap_or(u8::MAX) {
                    m_cands.push(PlayerAction::ActivateModalAbility {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        modes: vec![PlayerCastMode {
                            mode: mode_idx,
                            target: None,
                            targets: Vec::new(),
                        }],
                        payment: payment_opt.clone(),
                    });
                    for target in candidate_targets {
                        m_cands.push(PlayerAction::ActivateModalAbility {
                            source: object.handle.clone(),
                            ability: ability.handle.clone(),
                            modes: vec![PlayerCastMode {
                                mode: mode_idx,
                                target: Some(target.clone()),
                                targets: Vec::new(),
                            }],
                            payment: payment_opt.clone(),
                        });
                    }
                }
                let accepted = probe_candidates_with_plan(scope, &plan, &m_cands);
                if !accepted.is_empty() {
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                    for idx in accepted {
                        let action = m_cands[idx].clone();
                        if !offer_special(
                            scope,
                            action_offers,
                            special_actions,
                            action,
                            plan.taps.clone(),
                        ) {
                            return;
                        }
                    }
                }
                return;
            }

            // Variable-X / Loyalty-X abilities.
            let uses_x = native_extra_costs.iter().any(|c| c.uses_chosen_x())
                || activation_data.as_ref().is_some_and(|(_, ab, terms)| {
                    terms.variable_loyalty || ab.source_cost.uses_chosen_x()
                })
                || x_syms > 0;
            if uses_x {
                let mut choices = Vec::new();
                let (max_x, mut x_overflow) = if x_syms > 0 {
                    ability_max_x()
                } else {
                    // A non-mana X may pay life, pay energy, exile from library,
                    // remove counters on any own permanent, or consume visible objects.
                    let counters = snapshot
                        .visible_objects
                        .iter()
                        .filter(|o| o.controller_seat_id == Some(snapshot.viewer_seat_id))
                        .flat_map(|o| o.counters.iter())
                        .filter_map(|counter| {
                            String::from(counter.count.clone()).parse::<u32>().ok()
                        })
                        .max()
                        .unwrap_or_default();
                    let life = snapshot
                        .players
                        .iter()
                        .find(|p| p.seat_id == snapshot.viewer_seat_id)
                        .and_then(|p| String::from(p.life.clone()).parse::<i64>().ok())
                        .map(|n| u32::try_from(n.max(0)).unwrap_or(u32::MAX))
                        .unwrap_or(0);
                    let player_counters = snapshot
                        .players
                        .iter()
                        .find(|p| p.seat_id == snapshot.viewer_seat_id)
                        .into_iter()
                        .flat_map(|p| p.counters.iter())
                        .filter_map(|c| String::from(c.count.clone()).parse::<u32>().ok())
                        .max()
                        .unwrap_or(0);
                    let lib_count = snapshot
                        .zones
                        .iter()
                        .find(|z| {
                            z.zone_type() == PlayerZoneKind::Library
                                && z.owner_seat_id() == Some(snapshot.viewer_seat_id)
                        })
                        .map(|z| match z {
                            crate::player_wire::PlayerZone::Hidden { hidden_count, .. } => {
                                String::from(hidden_count.clone())
                                    .parse::<u32>()
                                    .unwrap_or(u32::MAX)
                            }
                            crate::player_wire::PlayerZone::Visible { objects, .. } => {
                                u32::try_from(objects.len()).unwrap_or(u32::MAX)
                            }
                            crate::player_wire::PlayerZone::Mixed {
                                objects,
                                hidden_count,
                                ..
                            } => u32::try_from(objects.len())
                                .unwrap_or(u32::MAX)
                                .saturating_add(
                                    String::from(hidden_count.clone())
                                        .parse::<u32>()
                                        .unwrap_or(u32::MAX),
                                ),
                        })
                        .unwrap_or(0);
                    (
                        counters
                            .max(life)
                            .max(player_counters)
                            .max(lib_count)
                            .max(snapshot.visible_objects.len() as u32)
                            .clamp(24, MAX_OFFERED_X),
                        false,
                    )
                };
                for x in 0..=max_x {
                    let x_cost = quote_at_x(x);
                    let Some(x_plan) = funded(&x_cost, true).or_else(|| {
                        solve_mana_plan_checked_with_policy(
                            &x_cost,
                            snapshot,
                            mana_sources,
                            &act_policy,
                            &mut x_overflow,
                        )
                    }) else {
                        continue;
                    };
                    let x_pay = if x_plan.payment.spend.is_empty() {
                        None
                    } else {
                        Some(x_plan.payment.clone())
                    };
                    let Ok(x_rc) = RulesCount::try_from(x.to_string()) else {
                        continue;
                    };
                    let mut x_cands = vec![PlayerAction::ActivateUntargetedX {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        chosen_x: x_rc.clone(),
                        payment: x_pay.clone(),
                    }];
                    for target in candidate_targets {
                        x_cands.push(PlayerAction::ActivateLoyaltyX {
                            source: object.handle.clone(),
                            ability: ability.handle.clone(),
                            target: target.clone(),
                            chosen_x: x_rc.clone(),
                            payment: x_pay.clone(),
                        });
                    }
                    let accepted = probe_candidates_with_plan(scope, &x_plan, &x_cands);
                    if let Some(&idx) = accepted.first() {
                        if choices.is_empty() {
                            special_actions.push(x_cands[idx].clone());
                        }
                        choices.push(crate::player_wire::PlayerCastXOffer {
                            slots: None,
                            target_query: None,
                            target_plans: vec![],
                            use_slot_targets: false,
                            x,
                            hybrid_choices: Vec::new(),
                            cost: x_cost.format_mana_text(),
                            taps: x_plan.taps.clone(),
                            pay_sources: x_plan.pay_source_handles(),
                            payment: x_pay,
                            targets: (idx != 0).then(|| {
                                accepted
                                    .iter()
                                    .filter_map(|i| {
                                        i.checked_sub(1).map(|j| candidate_targets[j].clone())
                                    })
                                    .collect()
                            }),
                        });
                    }
                }
                if max_x == MAX_OFFERED_X {
                    let next_x = MAX_OFFERED_X.saturating_add(1);
                    let x_cost = quote_at_x(next_x);
                    let mut next_overflow = false;
                    if let Ok(x_rc) = RulesCount::try_from(next_x.to_string()) {
                        if let Some(x_plan) = funded(&x_cost, true).or_else(|| {
                            solve_mana_plan_checked_with_policy(
                                &x_cost,
                                snapshot,
                                mana_sources,
                                &act_policy,
                                &mut next_overflow,
                            )
                        }) {
                            let x_pay =
                                (!x_plan.payment.spend.is_empty()).then(|| x_plan.payment.clone());
                            let mut x_cands = vec![PlayerAction::ActivateUntargetedX {
                                source: object.handle.clone(),
                                ability: ability.handle.clone(),
                                chosen_x: x_rc.clone(),
                                payment: x_pay.clone(),
                            }];
                            for target in candidate_targets {
                                x_cands.push(PlayerAction::ActivateLoyaltyX {
                                    source: object.handle.clone(),
                                    ability: ability.handle.clone(),
                                    target: target.clone(),
                                    chosen_x: x_rc.clone(),
                                    payment: x_pay.clone(),
                                });
                            }
                            if !probe_candidates_with_plan(scope, &x_plan, &x_cands).is_empty()
                                && let Some(error) = &scope.probe_error
                            {
                                error.get_or_init(|| NativeBridgeError::TargetCapacity);
                            }
                        } else if next_overflow && let Some(error) = &scope.probe_error {
                            error.get_or_init(|| NativeBridgeError::TargetCapacity);
                        }
                    }
                } else if x_overflow
                    && (!choices.is_empty() || max_x == 0)
                    && let Some(error) = &scope.probe_error
                {
                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                }
                if !choices.is_empty() {
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                    activation_offers.push(activation(choices));
                    return;
                }
            }

            let independent = native_ability.and_then(|ab| {
                independent_activation_slots(
                    scope,
                    &object.handle,
                    &ab.body,
                    &plan,
                    candidate_targets,
                )
            });
            let search = if independent.is_none() {
                native_ability.and_then(|ab| {
                    announcement_plans(
                        scope,
                        &object.handle,
                        &plan,
                        None,
                        &ab.body,
                        snapshot,
                        candidate_targets,
                    )
                })
            } else {
                None
            };
            if independent.is_some() || search.is_some() {
                let grouped = search.as_ref().is_some_and(|(grouped, _)| *grouped);
                let make = |groups: &TargetPlan| PlayerAction::ActivatePermanentTargets {
                    source: object.handle.clone(),
                    ability: ability.handle.clone(),
                    targets: if grouped {
                        Vec::new()
                    } else {
                        groups[0].clone()
                    },
                    slot_targets: if grouped { groups.clone() } else { Vec::new() },
                    payment: payment_opt.clone(),
                };
                let (handle, mut offer) = activation(Vec::new());
                offer.use_slot_targets = grouped;
                let witness = if let Some((_, search)) = search {
                    target_search::quote(scope, &plan, search, None, make, &mut false).map(
                        |quoted| {
                            offer.target_query = quoted.query;
                            offer.target_plans = quoted.plans;
                            quoted.witness
                        },
                    )
                } else if let Some(flat) = independent {
                    let proposals = flat.witnesses();
                    let candidates: Vec<_> = proposals.iter().map(make).collect();
                    let accepted = probe_candidates_with_plan(scope, &plan, &candidates);
                    if accepted.len() == proposals.len() {
                        offer.slots = Some(flat.slots(snapshot));
                    } else {
                        offer.target_plans =
                            accepted.iter().map(|&i| proposals[i].clone()).collect();
                    }
                    accepted.first().map(|&i| candidates[i].clone())
                } else {
                    None
                };
                if let Some(first) = witness {
                    activation_offers.push((handle, offer));
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                    special_actions.push(first);
                    return;
                }
            }

            // Standard Activated / ActivatedUntargeted (with solved mana payment!).
            // Probe `ActivateUntargetedAbility` first (1 probe); if it succeeds, skip the
            // O(|targets|) targeted fan-out (optional "up to one target" abilities are
            // already handled above via `ActivatePermanentTargets`). If it fails with a
            // target-independent error (e.g. `StackNotEmpty`, `MainPhaseRequired`,
            // `NotAbilitySource`, `LoyaltyAlreadyActivated`), bail immediately instead of
            // cloning `GameState` across every target on the board.
            let untargeted = [PlayerAction::ActivateUntargetedAbility {
                source: object.handle.clone(),
                ability: ability.handle.clone(),
                payment: payment_opt.clone(),
            }];
            let mut untargeted_blocked = false;
            let untargeted_ok = !probe_plan(
                scope,
                &plan,
                &untargeted,
                |_, _, _| false,
                |error| {
                    if (is_target_independent_activation_error(error)
                        || matches!(
                            error.native_error(),
                            Some(GameError::Effect(EffectError::InvalidCastResource))
                        ))
                        && !matches!(
                            error.native_error(),
                            Some(GameError::Effect(EffectError::UnexpectedTarget))
                        )
                    {
                        untargeted_blocked = true;
                    }
                },
            )
            .is_empty();
            if untargeted_ok {
                activation_offers.push((
                    ability.handle.clone(),
                    crate::player_wire::PlayerCastOffer {
                        has_more_prices: false,
                        target_query: None,
                        target_plans: Vec::new(),
                        hybrid_choices: plan.hybrid_choices.clone(),
                        source: object.handle.clone(),
                        targets: None,
                        slots: None,
                        use_slot_targets: false,
                        modes: None,
                        choose: None,
                        kicker_options: None,
                        x_choices: None,
                        x_resources: Vec::new(),
                        cost_options: None,
                        resources: Vec::new(),
                        cost: String::new(),
                        pay_sources: plan.pay_source_handles(),
                        taps: plan.taps,
                        payment: payment_opt,
                    },
                ));
                activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                return;
            }
            if untargeted_blocked {
                return;
            }

            if !native_extra_costs.iter().any(|c| c.uses_selected_objects())
                && !candidate_targets.is_empty()
            {
                let targeted_cands: Vec<PlayerAction> = candidate_targets
                    .iter()
                    .map(|target| PlayerAction::ActivateAbility {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        target: target.clone(),
                        payment: payment_opt.clone(),
                    })
                    .collect();
                let accepted = probe_plan(
                    scope,
                    &plan,
                    &targeted_cands,
                    |idx, _, error| {
                        idx == 0
                            && (is_target_independent_activation_error(error)
                                || matches!(
                                    error.native_error(),
                                    Some(GameError::Effect(
                                        EffectError::InvalidCastResource
                                            | EffectError::InsufficientMana
                                            | EffectError::ManaPaymentRequired
                                            | EffectError::InvalidManaPayment(_)
                                    ))
                                ))
                    },
                    |_| {},
                );
                if !accepted.is_empty() {
                    let legal_targets: Vec<PlayerTarget> = accepted
                        .into_iter()
                        .map(|i| candidate_targets[i].clone())
                        .collect();
                    activation_offers.push((
                        ability.handle.clone(),
                        crate::player_wire::PlayerCastOffer {
                            has_more_prices: false,
                            target_query: None,
                            target_plans: Vec::new(),
                            hybrid_choices: plan.hybrid_choices.clone(),
                            source: object.handle.clone(),
                            targets: (!legal_targets.is_empty()).then_some(legal_targets),
                            slots: None,
                            use_slot_targets: false,
                            modes: None,
                            choose: None,
                            kicker_options: None,
                            x_choices: None,
                            x_resources: Vec::new(),
                            cost_options: None,
                            resources: Vec::new(),
                            cost: String::new(),
                            pay_sources: plan.pay_source_handles(),
                            taps: plan.taps,
                            payment: payment_opt,
                        },
                    ));
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                }
            }
        };
        probe();
        if before
            != (
                activatable_abilities.len(),
                action_offers.len(),
                special_actions.len(),
                power_offers.len(),
            )
        {
            offered_ability = true;
            break;
        }
    }
    if !offered_ability
        && plans_overflow
        && let Some(error) = &scope.probe_error
    {
        error.get_or_init(|| NativeBridgeError::TargetCapacity);
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_hand_special_actions(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    native_prog: Option<&Program>,
    own_battlefield_creatures: &[PlayerHandle],
    mana_sources: &[ManaSourceInfo],
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    // Foretell ({2} generic)
    if let Some(ExileAction::Foretell { .. }) = native_prog.and_then(|p| p.exile_action.as_ref()) {
        let cost = ParsedManaCost {
            generic: 2,
            ..ParsedManaCost::default()
        };
        if let Some(plan) = solve_mana_plan_scoped(scope, &cost, snapshot, mana_sources) {
            let candidates = [PlayerAction::Foretell {
                source: object.handle.clone(),
                payment: Some(plan.payment.clone()),
            }];
            if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                offer_special(
                    scope,
                    action_offers,
                    special_actions,
                    candidates[0].clone(),
                    plan.taps,
                );
            }
        }
    }

    // Suspend
    if let Some(ExileAction::Suspend { price, .. } | ExileAction::SuspendX { price, .. }) =
        native_prog.and_then(|p| p.exile_action.as_ref())
    {
        let cost = ParsedManaCost::from_native(price, &[], 0);
        if let Some(plan) = solve_mana_plan_scoped(scope, &cost, snapshot, mana_sources) {
            let pay = if plan.payment.spend.is_empty() {
                None
            } else {
                Some(plan.payment.clone())
            };
            let candidates = [PlayerAction::Suspend {
                source: object.handle.clone(),
                payment: pay,
            }];
            if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                offer_special(
                    scope,
                    action_offers,
                    special_actions,
                    candidates[0].clone(),
                    plan.taps,
                );
            }
        }
    }

    // Plot
    if let Some(plot_price) = native_prog.and_then(|p| p.plot.as_ref()) {
        let cost = ParsedManaCost::from_native(plot_price, &[], 0);
        if let Some(plan) = solve_mana_plan_scoped(scope, &cost, snapshot, mana_sources) {
            let pay = if plan.payment.spend.is_empty() {
                None
            } else {
                Some(plan.payment.clone())
            };
            let candidates = [PlayerAction::Plot {
                source: object.handle.clone(),
                payment: pay,
            }];
            if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                offer_special(
                    scope,
                    action_offers,
                    special_actions,
                    candidates[0].clone(),
                    plan.taps,
                );
            }
        }
    }

    // DiscardSpecialAction (CR 116.2 discard-from-hand special action, e.g. Circling Vultures)
    if native_prog.is_some_and(|p| {
        p.continuous
            .iter()
            .chain(&p.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                        rule: spellwake_engine::characteristics::StaticModifierRule::DiscardFromHandAnyTimeAsInstant,
                        ..
                    }
                )
            })
    }) {
        let action = PlayerAction::DiscardSpecialAction {
            source: object.handle.clone(),
        };
        if propose_single(scope, &action).is_ok() {
            offer_special(scope, action_offers, special_actions, action, Vec::new());
        }
    }

    // Unstable Augment from hand onto an own Host creature on the battlefield.
    if let Some(aug) = native_prog.and_then(|p| p.augment.as_deref()) {
        let cost = ParsedManaCost::from_native(&aug.cost, &[], 0);
        if let Some(plan) = solve_mana_plan_scoped(scope, &cost, snapshot, mana_sources) {
            let pay = if plan.payment.spend.is_empty() {
                None
            } else {
                Some(plan.payment.clone())
            };
            let candidates: Vec<PlayerAction> = own_battlefield_creatures
                .iter()
                .map(|host| PlayerAction::Augment {
                    source: object.handle.clone(),
                    host: host.clone(),
                    payment: pay.clone(),
                })
                .collect();
            if !candidates.is_empty() {
                for valid_idx in probe_candidates_with_plan(scope, &plan, &candidates) {
                    if !offer_special(
                        scope,
                        action_offers,
                        special_actions,
                        candidates[valid_idx].clone(),
                        plan.taps.clone(),
                    ) {
                        return;
                    }
                }
            }
        }
    }
}

fn probe_companion_special_actions(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    native_prog: Option<&Program>,
    mana_sources: &[ManaSourceInfo],
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    let has_companion = native_prog.is_some_and(|p| {
        p.continuous
            .iter()
            .chain(&p.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    spellwake_engine::characteristics::StaticContinuousAbility::Companion { .. }
                )
            })
    });
    if !has_companion {
        return;
    }
    let reveal = PlayerAction::RevealCompanion {
        card: object.handle.clone(),
    };
    if propose_single(scope, &reveal).is_ok()
        && !offer_special(scope, action_offers, special_actions, reveal, Vec::new())
    {
        return;
    }
    let cost = ParsedManaCost::from_native(&ManaCost::generic(3.into()), &[], 0);
    if let Some(plan) = solve_mana_plan_scoped(scope, &cost, snapshot, mana_sources) {
        let pay = if plan.payment.spend.is_empty() {
            None
        } else {
            Some(plan.payment.clone())
        };
        let candidates = [PlayerAction::CompanionPutIntoHand {
            card: object.handle.clone(),
            payment: pay,
        }];
        if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
            offer_special(
                scope,
                action_offers,
                special_actions,
                candidates[0].clone(),
                plan.taps.clone(),
            );
        }
    }
}

fn probe_pay_to_ignore_static(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    native_char: Option<&ObjectCharacteristics>,
    mana_sources: &[ManaSourceInfo],
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    let Some(ch) = native_char else {
        return;
    };
    for ab in ch
        .printed_text
        .continuous
        .iter()
        .chain(&ch.printed_text.additional_battlefield_abilities)
    {
        let is_active = ch.abilities.continuous == Some(ab.id())
            || ch
                .abilities
                .additional_battlefield_abilities
                .contains(&ab.id());
        if !is_active {
            continue;
        }
        let spellwake_engine::characteristics::StaticContinuousAbility::IgnorableStatic {
            id,
            cost,
            ..
        } = ab
        else {
            continue;
        };
        match cost.as_ref() {
            spellwake_engine::activated::ExtraActivationCost::PayMana(mc) => {
                let parsed = ParsedManaCost::from_native(mc, &[], 0);
                if let Some(plan) = solve_mana_plan_scoped(scope, &parsed, snapshot, mana_sources) {
                    let pay = if plan.payment.spend.is_empty() {
                        None
                    } else {
                        Some(plan.payment.clone())
                    };
                    let candidates = [PlayerAction::PayToIgnoreStatic {
                        source: object.handle.clone(),
                        ability: id.0,
                        payment: pay,
                    }];
                    if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty()
                        && !offer_special(
                            scope,
                            action_offers,
                            special_actions,
                            candidates[0].clone(),
                            plan.taps.clone(),
                        )
                    {
                        return;
                    }
                }
            }
            spellwake_engine::activated::ExtraActivationCost::SacrificePermanent { .. }
            | spellwake_engine::activated::ExtraActivationCost::ExileObjects { .. } => {
                let cand = PlayerAction::PayToIgnoreStatic {
                    source: object.handle.clone(),
                    ability: id.0,
                    payment: None,
                };
                if propose_single(scope, &cand).is_ok()
                    && !offer_special(scope, action_offers, special_actions, cand, Vec::new())
                {
                    return;
                }
            }
            _ => {}
        }
    }
}

fn probe_turn_face_up(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    mana_sources: &[ManaSourceInfo],
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    // Use the same private preview as the controller. Battlefield characteristics
    // are face down and omit the printed options, including variable costs.
    if object.face_up_options.is_empty() {
        return;
    }
    let Ok(NativeReference::Object(source)) = scope.reference(&object.handle) else {
        return;
    };
    let game = scope.source.execution();
    let Ok(Some(preview)) = game.face_up_preview(source) else {
        return;
    };
    for opt in &object.face_up_options {
        let extras = preview
            .printed_text
            .face_up_abilities
            .get(usize::from(opt.ability))
            .map_or(
                &[][..],
                spellwake_engine::face_down::FaceUpAbility::extra_costs,
            );
        let selections = face_up_costs::selections(scope, snapshot, source, extras, true);
        if selections.examples.is_empty() {
            continue;
        }
        let mut cost = ParsedManaCost {
            generic: String::from(opt.generic.clone())
                .parse()
                .unwrap_or(u32::MAX),
            has_x: opt.x_count.is_some(),
            x_count: u32::from(opt.x_count.unwrap_or(0)),
            ..ParsedManaCost::default()
        };
        for req in &opt.required {
            let value = String::from(req.amount.clone()).parse().unwrap_or(u32::MAX);
            cost.colored.insert(req.color, value);
        }
        let face_up_policy = scope
            .source
            .execution()
            .general_mana_spend_policy(scope.binding.actor);
        let (max_x, x_overflow) =
            max_affordable_x_checked_with_policy(&cost, snapshot, mana_sources, &face_up_policy);
        let mut offered_any = false;
        for x in 0..=max_x {
            let (plans, plans_overflow) =
                action_mana_plans_checked(scope, &cost.with_x(x), snapshot, mana_sources);
            let mut offered_for_x = false;
            for selected_objects in &selections.examples {
                for plan in &plans {
                    // TurnFaceUp accepts color totals. The engine allocates compatible
                    // restricted mana against the post-tap pool and rejects deficits.
                    let mut payment = plan.payment.clone();
                    payment.restricted_mana.clear();
                    let action = PlayerAction::TurnFaceUp {
                        source: object.handle.clone(),
                        ability: opt.ability,
                        payment: (!payment.spend.is_empty()).then_some(payment),
                        selected_objects: selected_objects.clone(),
                    };
                    if !probe_candidates_with_plan(scope, plan, std::slice::from_ref(&action))
                        .is_empty()
                    {
                        if !offer_special(
                            scope,
                            action_offers,
                            special_actions,
                            action,
                            plan.taps.clone(),
                        ) {
                            return;
                        }
                        if let Some(offer) = action_offers.last_mut() {
                            offer.object_candidates.clone_from(&selections.candidates);
                            offer.object_cost_steps.clone_from(&selections.steps);
                            offer.sacrifice_to_turn_up = selections.sacrifice;
                        }
                        offered_any = true;
                        offered_for_x = true;
                        break;
                    }
                }
            }
            if !offered_for_x
                && plans_overflow
                && let Some(error) = &scope.probe_error
            {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
        }
        if cost.has_x && max_x == MAX_OFFERED_X {
            let next_x = MAX_OFFERED_X.saturating_add(1);
            let (plans, plans_overflow) =
                action_mana_plans_checked(scope, &cost.with_x(next_x), snapshot, mana_sources);
            let overflow = plans_overflow
                || selections.examples.iter().any(|selected_objects| {
                    plans.iter().any(|plan| {
                        let mut payment = plan.payment.clone();
                        payment.restricted_mana.clear();
                        let action = PlayerAction::TurnFaceUp {
                            source: object.handle.clone(),
                            ability: opt.ability,
                            payment: (!payment.spend.is_empty()).then_some(payment),
                            selected_objects: selected_objects.clone(),
                        };
                        !probe_candidates_with_plan(scope, plan, std::slice::from_ref(&action))
                            .is_empty()
                    })
                });
            if overflow && let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
        } else if cost.has_x
            && x_overflow
            && (offered_any || max_x == 0)
            && let Some(error) = &scope.probe_error
        {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
    }
}

fn probe_emblem_activations(
    scope: &NativeScope<'_>,
    own_battlefield_creatures: &[PlayerHandle],
    mana_sources: &[ManaSourceInfo],
    snapshot: &PlayerSnapshot,
    offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    if own_battlefield_creatures.is_empty() {
        return;
    }
    for (index, emblem) in scope
        .source
        .execution()
        .emblems()
        .filter(|e| e.controller == scope.binding.actor)
        .enumerate()
    {
        let Some(cost) = emblem.definition.sacrifice_activation_cost() else {
            continue;
        };
        let parsed = ParsedManaCost::from_native(&cost, &[], 0);
        let mut accepted = BTreeSet::new();
        let (plans, plans_overflow) =
            action_mana_plans_checked(scope, &parsed, snapshot, mana_sources);
        for plan in plans {
            // The command accepts ordinary mana only.
            if !plan.payment.restricted_mana.is_empty() {
                continue;
            }
            let candidates = own_battlefield_creatures
                .iter()
                .filter(|c| !accepted.contains(*c))
                .map(|creature| PlayerAction::ActivateEmblem {
                    emblem_index: index as u32,
                    creature: creature.clone(),
                    payment: Some(plan.payment.clone()),
                })
                .collect::<Vec<_>>();
            for i in probe_candidates_with_plan(scope, &plan, &candidates) {
                let action = &candidates[i];
                if let PlayerAction::ActivateEmblem { creature, .. } = action {
                    if accepted.is_empty() {
                        special_actions.push(action.clone());
                    }
                    accepted.insert(creature.clone());
                    if offers.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                        if let Some(error) = &scope.probe_error {
                            error.get_or_init(|| NativeBridgeError::TargetCapacity);
                        }
                        return;
                    }
                    offers.push(crate::player_wire::PlayerActionOffer {
                        mana_bundle: None,
                        quote_mana_output: false,
                        mana_inputs: Vec::new(),
                        object_candidates: Vec::new(),
                        sacrifice_to_turn_up: false,
                        object_cost_steps: Vec::new(),
                        action: action.clone(),
                        taps: plan.taps.clone(),
                    });
                }
            }
        }
        if accepted.is_empty()
            && plans_overflow
            && let Some(error) = &scope.probe_error
        {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
    }
}

fn propose_single(
    scope: &NativeScope<'_>,
    action: &PlayerAction,
) -> Result<PreparedNativeInput, NativeBridgeError> {
    let cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope.basis().clone(),
        action: action.clone(),
    };
    scope.propose(&cmd)
}

/// Apply `plan.taps` once on a cloned `GameState` (automatically resolving `ManaColor` decisions
/// for dual/any-color sources during read-only probing) and return indices of all `candidates`
/// accepted by the native rules engine.
fn probe_candidates_with_plan(
    scope: &NativeScope<'_>,
    plan: &ManaPlan,
    candidates: &[PlayerAction],
) -> Vec<usize> {
    probe_plan(scope, plan, candidates, |_, _, _| false, |_| {})
}

fn is_mana_payment_error(error: &NativeBridgeError) -> bool {
    matches!(
        error.native_error(),
        Some(GameError::Effect(
            EffectError::InsufficientMana
                | EffectError::ManaPaymentRequired
                | EffectError::InvalidManaPayment(_)
        ))
    )
}

fn probe_cast_targets(
    scope: &NativeScope<'_>,
    plan: &ManaPlan,
    candidates: &[PlayerAction],
) -> Vec<usize> {
    let mut ignored = false;
    probe_cast_targets_observing(scope, plan, candidates, &mut ignored)
}

/// Only these two cast builders vary the target while keeping the source,
/// face, modes, resources and exact post-tap state constant. A failed zone
/// check precedes all target processing in `cast_in_context`. Do not apply
/// this shortcut to groups that also vary modes, costs or activation origins.
fn probe_cast_targets_observing(
    scope: &NativeScope<'_>,
    plan: &ManaPlan,
    candidates: &[PlayerAction],
    saw_payment_error: &mut bool,
) -> Vec<usize> {
    probe_plan(
        scope,
        plan,
        candidates,
        |idx, action, error| {
            if idx == 1 {
                // Homogeneous `(untargeted_0, targeted_1..N)` slice: `UnexpectedTarget` at `idx == 1`
                // proves `BodyTarget::None` (never fires for up-to-one-target spells).
                return matches!(
                    error.native_error(),
                    Some(GameError::Effect(EffectError::UnexpectedTarget))
                );
            }
            if idx != 0 {
                return false;
            }
            match error.native_error() {
                Some(GameError::Effect(
                    EffectError::NotOwnHand | EffectError::CastingFromZoneProhibited,
                )) => true,
                Some(GameError::Effect(EffectError::Timing(
                    TimingError::NotActivePlayer
                    | TimingError::MainPhaseRequired
                    | TimingError::StackNotEmpty,
                ))) => {
                    // A qualifying target can grant flash (e.g. Timely Ward).
                    // Restrict timing pruning to the ordinary, fixed front face.
                    matches!(action, PlayerAction::CastUntargeted { source, .. }
                        if native_program(scope, source).is_some_and(|prog|
                            prog.split.is_none()
                                && !prog.has_type(CardType::Land)
                                && !matches!(prog.conditional_flash, Some(spellwake_engine::program::SelfFlashPermission::IfTargets(_)))))
                }
                _ => false,
            }
        },
        |error| {
            if is_mana_payment_error(error) {
                *saw_payment_error = true;
            }
        },
    )
}

fn resolve_post_tap_state(scope: &NativeScope<'_>, taps: &[PlannedTap]) -> Option<Arc<GameState>> {
    let full_key: Vec<TapCacheKey> = taps
        .iter()
        .map(|tap| TapCacheKey {
            source: tap.source.as_str().to_owned(),
            ability: tap.ability.as_str().to_owned(),
            chosen_color: tap.chosen_color,
        })
        .collect();

    let (mut prefix_len, mut cached_start): (usize, Option<Arc<GameState>>) = (0, None);
    let mut cache_hit: Option<Option<Arc<GameState>>> = None;
    POST_TAP_CACHE.with(|cell| {
        if let Some(cache) = cell.borrow().as_ref() {
            if let Some(found) = cache.get(&full_key) {
                cache_hit = Some(found.clone());
                return;
            }
            for len in (1..full_key.len()).rev() {
                if let Some(entry) = cache.get(&full_key[..len]) {
                    match entry {
                        Some(state) => {
                            prefix_len = len;
                            cached_start = Some(Arc::clone(state));
                        }
                        None => {
                            cache_hit = Some(None);
                        }
                    }
                    break;
                }
            }
        }
    });
    if let Some(hit) = cache_hit {
        return hit;
    }

    let mut state = match cached_start {
        Some(prefix_state) => (*prefix_state).clone(),
        None => scope.source.clone(),
    };
    for (offset, tap) in taps[prefix_len..].iter().enumerate() {
        let step_len = prefix_len + offset + 1;
        let mut binding = scope.binding.clone();
        binding.basis = state.basis().clone();
        binding.public_basis.revision = state.basis().revision.into();
        let Ok(mut step_scope) = NativeScope::new(&state, binding) else {
            POST_TAP_CACHE.with(|cell| {
                if let Some(cache) = cell.borrow_mut().as_mut() {
                    cache.insert(full_key[..step_len].to_vec(), None);
                }
            });
            return None;
        };
        step_scope.probe_error.clone_from(&scope.probe_error);
        for handle in [&tap.source, &tap.ability] {
            let Ok(reference) = scope.reference(handle) else {
                POST_TAP_CACHE.with(|cell| {
                    if let Some(cache) = cell.borrow_mut().as_mut() {
                        cache.insert(full_key[..step_len].to_vec(), None);
                    }
                });
                return None;
            };
            if step_scope.validate_reference(reference).is_err() {
                POST_TAP_CACHE.with(|cell| {
                    if let Some(cache) = cell.borrow_mut().as_mut() {
                        cache.insert(full_key[..step_len].to_vec(), None);
                    }
                });
                return None;
            }
            if !step_scope
                .references
                .iter()
                .any(|(existing, _)| existing == handle)
            {
                step_scope.references.push((handle.clone(), reference));
            }
        }
        let cmd = PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: step_scope.basis().clone(),
            action: PlayerAction::ActivateMana {
                source: tap.source.clone(),
                ability: tap.ability.clone(),
            },
        };
        let Ok(prepared) = step_scope.propose(&cmd) else {
            POST_TAP_CACHE.with(|cell| {
                if let Some(cache) = cell.borrow_mut().as_mut() {
                    cache.insert(full_key[..step_len].to_vec(), None);
                }
            });
            return None;
        };
        state = prepared.into_parts().3.into_state();

        // Automatically resolve `RuleFrame::ManaColor` on the cloned read-only probe state.
        if let Some(pending) = state.pending_decision() {
            if let RuleFrame::ManaColor(frame) = pending.frame() {
                // Only advertise a payment the client can complete without a new choice.
                let desired = tap
                    .chosen_color
                    .map(native_mana_color)
                    .filter(|c| frame.colors().contains(c));
                let Some(color) = desired else {
                    POST_TAP_CACHE.with(|cell| {
                        if let Some(cache) = cell.borrow_mut().as_mut() {
                            cache.insert(full_key[..step_len].to_vec(), None);
                        }
                    });
                    return None;
                };
                let reply = GameInput {
                    basis: state.basis().clone(),
                    actor: scope.binding.actor,
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::ManaColor(color),
                    },
                };
                let Ok(cand) = state
                    .advance(reply)
                    .inspect_err(|cause| scope.observe_fault(cause))
                else {
                    POST_TAP_CACHE.with(|cell| {
                        if let Some(cache) = cell.borrow_mut().as_mut() {
                            cache.insert(full_key[..step_len].to_vec(), None);
                        }
                    });
                    return None;
                };
                state = cand.into_state();
            } else {
                POST_TAP_CACHE.with(|cell| {
                    if let Some(cache) = cell.borrow_mut().as_mut() {
                        cache.insert(full_key[..step_len].to_vec(), None);
                    }
                });
                return None;
            }
        }
        let step_arc = Arc::new(state.clone());
        POST_TAP_CACHE.with(|cell| {
            if let Some(cache) = cell.borrow_mut().as_mut() {
                cache.insert(full_key[..step_len].to_vec(), Some(step_arc));
            }
        });
    }

    let final_arc = Arc::new(state);
    POST_TAP_CACHE.with(|cell| {
        if let Some(cache) = cell.borrow_mut().as_mut() {
            cache.insert(full_key, Some(Arc::clone(&final_arc)));
        }
    });
    Some(final_arc)
}

fn probe_plan(
    scope: &NativeScope<'_>,
    plan: &ManaPlan,
    candidates: &[PlayerAction],
    exhausted: impl Fn(usize, &PlayerAction, &NativeBridgeError) -> bool,
    mut on_error: impl FnMut(&NativeBridgeError),
) -> Vec<usize> {
    if candidates.is_empty() {
        return Vec::new();
    }
    with_plan_probe(scope, plan, |probe| {
        let mut accepted = Vec::new();
        for (idx, candidate) in candidates.iter().enumerate() {
            match probe(candidate) {
                Ok(()) => accepted.push(idx),
                Err(error) => {
                    on_error(&error);
                    if error.probe_unavailable() || exhausted(idx, candidate, &error) {
                        break;
                    }
                }
            }
        }
        accepted
    })
    .unwrap_or_default()
}

type PlanProbe<'a> = dyn FnMut(&PlayerAction) -> Result<(), NativeBridgeError> + 'a;

/// Reuse the same paid state for both batched proposals and adaptive
/// continuations. No candidate can alter the next candidate's price.
fn with_plan_probe<R>(
    scope: &NativeScope<'_>,
    plan: &ManaPlan,
    visit: impl FnOnce(&mut PlanProbe<'_>) -> R,
) -> Option<R> {
    if plan.taps.len() > MAX_CAST_BATCH_TAPS {
        if let Some(error) = &scope.probe_error {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
        return None;
    }
    if plan.taps.is_empty() {
        return Some(visit(&mut |action| propose_single(scope, action).map(drop)));
    }
    let post_state = resolve_post_tap_state(scope, &plan.taps)?;
    let mut binding = scope.binding.clone();
    binding.basis = post_state.basis().clone();
    binding.public_basis.revision = post_state.basis().revision.into();
    let mut post_scope = NativeScope::new(&post_state, binding).ok()?;
    post_scope.probe_error.clone_from(&scope.probe_error);
    Some(visit(&mut |candidate| {
        let mut handles = Vec::new();
        collect_action_handles(candidate, &mut handles);
        for handle in handles {
            if post_scope
                .references
                .iter()
                .any(|(existing, _)| existing == handle)
            {
                continue;
            }
            let reference = scope.reference(handle)?;
            post_scope.validate_reference(reference)?;
            post_scope.references.push((handle.clone(), reference));
        }
        propose_single(&post_scope, candidate).map(drop)
    }))
}

fn collect_target_handle<'a>(target: &'a PlayerTarget, out: &mut Vec<&'a PlayerHandle>) {
    match target {
        PlayerTarget::Object { handle } | PlayerTarget::Stack { handle } => out.push(handle),
        PlayerTarget::Seat { .. } => {}
    }
}

fn collect_payment_handles<'a>(
    payment: &'a Option<PlayerPayment>,
    out: &mut Vec<&'a PlayerHandle>,
) {
    if let Some(p) = payment {
        if let Some(h) = &p.graveyard_permission {
            out.push(h);
        }
        if let Some(h) = &p.alternative_cost_source {
            out.push(h);
        }
    }
}

fn collect_action_handles<'a>(action: &'a PlayerAction, out: &mut Vec<&'a PlayerHandle>) {
    match action {
        PlayerAction::CastUntargeted { source, payment } => {
            out.push(source);
            collect_payment_handles(payment, out);
        }
        PlayerAction::CastTargeted {
            source,
            target,
            payment,
        } => {
            out.push(source);
            collect_target_handle(target, out);
            collect_payment_handles(payment, out);
        }
        PlayerAction::CastWithResources {
            intent,
            source,
            target,
            payment,
            fixed_targets,
            permanent_targets,
            slot_targets,
            modes,
            resources,
            ..
        } => {
            if let Some(intent) = intent {
                out.extend(intent.sources());
            }
            out.push(source);
            if let Some(t) = target {
                collect_target_handle(t, out);
            }
            collect_payment_handles(payment, out);
            for t in fixed_targets {
                collect_target_handle(t, out);
            }
            for t in permanent_targets {
                collect_target_handle(t, out);
            }
            for slot in slot_targets {
                for t in slot {
                    collect_target_handle(t, out);
                }
            }
            for m in modes {
                if let Some(t) = &m.target {
                    collect_target_handle(t, out);
                }
                for t in &m.targets {
                    collect_target_handle(t, out);
                }
            }
            for r in resources {
                out.push(r.source());
                if let PlayerCastResource::Splice {
                    target: Some(t), ..
                } = r
                {
                    collect_target_handle(t, out);
                }
            }
        }
        PlayerAction::CastFaceDown {
            source, payment, ..
        }
        | PlayerAction::Foretell { source, payment }
        | PlayerAction::Plot { source, payment }
        | PlayerAction::Suspend { source, payment }
        | PlayerAction::PayToIgnoreStatic {
            source, payment, ..
        } => {
            out.push(source);
            collect_payment_handles(payment, out);
        }
        PlayerAction::RevealCompanion { card } => {
            out.push(card);
        }
        PlayerAction::CompanionPutIntoHand { card, payment } => {
            out.push(card);
            collect_payment_handles(payment, out);
        }
        PlayerAction::Augment {
            source,
            host,
            payment,
        } => {
            out.push(source);
            out.push(host);
            collect_payment_handles(payment, out);
        }
        PlayerAction::TurnFaceUp {
            source,
            payment,
            selected_objects,
            ..
        } => {
            out.push(source);
            collect_payment_handles(payment, out);
            out.extend(selected_objects.iter());
        }
        PlayerAction::ActivateUntargetedAbility {
            source,
            ability,
            payment,
        }
        | PlayerAction::Cycle {
            source,
            ability,
            payment,
            ..
        }
        | PlayerAction::Transmute {
            source,
            ability,
            payment,
        }
        | PlayerAction::ActivateUntargetedX {
            source,
            ability,
            payment,
            ..
        } => {
            out.push(source);
            out.push(ability);
            collect_payment_handles(payment, out);
        }
        PlayerAction::ActivateAbility {
            source,
            ability,
            target,
            payment,
        }
        | PlayerAction::ActivateLoyaltyX {
            source,
            ability,
            target,
            payment,
            ..
        } => {
            out.push(source);
            out.push(ability);
            collect_target_handle(target, out);
            collect_payment_handles(payment, out);
        }
        PlayerAction::Ninjutsu {
            source,
            ability,
            attacker,
            payment,
        } => {
            out.push(source);
            out.push(ability);
            out.push(attacker);
            collect_payment_handles(payment, out);
        }
        PlayerAction::ActivateWithCreatures {
            source,
            ability,
            creatures,
            ..
        } => {
            out.push(source);
            out.push(ability);
            out.extend(creatures.iter());
        }
        PlayerAction::ActivateWithCostObjects {
            source,
            ability,
            target,
            objects,
            payment,
        } => {
            out.push(source);
            out.push(ability);
            if let Some(t) = target {
                collect_target_handle(t, out);
            }
            out.extend(objects.iter());
            collect_payment_handles(payment, out);
        }
        PlayerAction::ActivateModalAbility {
            source,
            ability,
            modes,
            payment,
        } => {
            out.push(source);
            out.push(ability);
            for m in modes {
                if let Some(t) = &m.target {
                    collect_target_handle(t, out);
                }
                for t in &m.targets {
                    collect_target_handle(t, out);
                }
            }
            collect_payment_handles(payment, out);
        }
        PlayerAction::ActivatePermanentTargets {
            source,
            ability,
            targets,
            slot_targets,
            payment,
        } => {
            out.push(source);
            out.push(ability);
            for t in targets {
                collect_target_handle(t, out);
            }
            for slot in slot_targets {
                for t in slot {
                    collect_target_handle(t, out);
                }
            }
            collect_payment_handles(payment, out);
        }
        PlayerAction::ActivateEmblem {
            creature, payment, ..
        } => {
            out.push(creature);
            collect_payment_handles(payment, out);
        }
        PlayerAction::ActivateMana { source, ability } => {
            out.push(source);
            out.push(ability);
        }
        PlayerAction::PlayLand { source }
        | PlayerAction::PlayLandWithEntryColor { source, .. }
        | PlayerAction::DiscardSpecialAction { source } => {
            out.push(source);
        }
        PlayerAction::PlayLandWithEntryReveal { source, reveal } => {
            out.push(source);
            if let Some(h) = reveal {
                out.push(h);
            }
        }
        _ => {}
    }
}

fn collect_candidate_targets(
    snapshot: &PlayerSnapshot,
    zone_kinds: &HashMap<&str, PlayerZoneKind>,
) -> Vec<PlayerTarget> {
    let mut targets = Vec::new();
    // Opponent seats first (burn / player-targeted spells).
    for p in &snapshot.players {
        if p.seat_id != snapshot.viewer_seat_id {
            targets.push(PlayerTarget::Seat { seat_id: p.seat_id });
        }
    }
    // Opponent battlefield objects, then own battlefield objects.
    for obj in &snapshot.visible_objects {
        if zone_kinds.get(obj.zone.as_str()).copied() == Some(PlayerZoneKind::Battlefield)
            && obj.controller_seat_id != Some(snapshot.viewer_seat_id)
        {
            targets.push(PlayerTarget::Object {
                handle: obj.handle.clone(),
            });
        }
    }
    for obj in &snapshot.visible_objects {
        if zone_kinds.get(obj.zone.as_str()).copied() == Some(PlayerZoneKind::Battlefield)
            && obj.controller_seat_id == Some(snapshot.viewer_seat_id)
        {
            targets.push(PlayerTarget::Object {
                handle: obj.handle.clone(),
            });
        }
    }
    // Stack entries (counterspells).
    for entry in &snapshot.stack {
        targets.push(PlayerTarget::Stack {
            handle: entry.handle.clone(),
        });
    }
    // Graveyard objects (Reanimate, Scavenging Ooze, Surgical Extraction, etc.).
    for obj in &snapshot.visible_objects {
        if zone_kinds.get(obj.zone.as_str()).copied() == Some(PlayerZoneKind::Graveyard) {
            targets.push(PlayerTarget::Object {
                handle: obj.handle.clone(),
            });
        }
    }
    // An owner can inspect a foretold or face-down card without making its
    // printed characteristics available for targeting.
    for obj in &snapshot.visible_objects {
        if zone_kinds.get(obj.zone.as_str()).copied() == Some(PlayerZoneKind::Exile)
            && !obj.exiled_face_down
            && obj.foretold_on_turn.is_none()
            && matches!(obj.identity, PlayerObjectIdentity::Known { .. })
        {
            targets.push(PlayerTarget::Object {
                handle: obj.handle.clone(),
            });
        }
    }
    // Own seat last (e.g. Sign in Blood targeting self).
    targets.push(PlayerTarget::Seat {
        seat_id: snapshot.viewer_seat_id,
    });
    targets
}

#[cfg(test)]
mod tests;
