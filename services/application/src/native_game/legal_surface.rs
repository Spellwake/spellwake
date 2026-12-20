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
//!   `MAX_CAST_BATCH_TAPS` (32) mana activations without ever double-tapping a permanent.
use super::*;
use crate::player_wire::{
    ManaColor, ManaSpend, PlayerAbilityKind, PlayerAction, PlayerCardType, PlayerCastFace,
    PlayerCastMode, PlayerCastResource, PlayerCommand, PlayerFaceDownKind, PlayerHandle,
    PlayerHybridSide, PlayerObject, PlayerObjectIdentity, PlayerPayment, PlayerSnapshot,
    PlayerTarget, PlayerZoneKind, RulesCount,
};
use spellwake_engine::{
    actions::TimingError,
    characteristics::{EvaluatedCharacteristics, ObjectCharacteristics},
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
pub const MAX_CAST_BATCH_TAPS: usize = 32;

/// Maximum hybrid/Phyrexian branching factor explored by the mana solver.
const MAX_HYBRID_BRANCHES: usize = 64;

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
    /// `{W/U}` or `{C/W}` — pay with `first` or `second`.
    TwoColors(ManaColor, ManaColor),
    /// `{2/W}` — pay with `color` (`First`) or `{2}` generic (`Second`).
    TwoGenericOrColor(ManaColor),
    /// `{R/P}` — pay with `color` (`First`) or 2 life (`Second`).
    Phyrexian(ManaColor),
    /// `{G/U/P}` — pay with `first` (`First`), `second` (`Second`), or 2 life (`Third`).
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

/// Authoritative, sound full-zone legal priority action surface computed on one `NativeScope`.
#[derive(Default, Clone)]
pub struct LegalActionSurface {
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
/// Phyrexian pips, snow pips, and up to `MAX_CAST_BATCH_TAPS` (32) taps.
pub fn solve_mana_plan(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    mana_plans(cost, snapshot, mana_sources).into_iter().next()
}

/// The pool includes restricted amounts. Reserve exact rows in the proposed
/// payment and let the engine check them against the announced spell/ability.
/// A rejected row must never shadow a legal alternative of the same colour.
fn mana_plans(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    let free = current_mana_pool(snapshot);
    let rows = snapshot
        .players
        .iter()
        .find(|p| p.seat_id == snapshot.viewer_seat_id)
        .map(|p| p.restricted_mana.as_slice())
        .unwrap_or_default();
    plans_from_lots(cost, free, rows, sources)
}

/// The tap preview is already cached for validating the action. Reuse its
/// actual restricted lots instead of assuming all tapped mana is fungible.
fn action_mana_plans(
    scope: &NativeScope<'_>,
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    let mut out = Vec::new();
    let mut alternatives = BTreeSet::new();
    let actor = scope.binding.actor;
    // Every fallback has to pass through the same post-tap pricing step.
    // A second restrictive land may replace the first one, even with the
    // same colour and amount. Keep a bounded queue of excluded producers.
    let mut queue = std::collections::VecDeque::from([BTreeSet::new()]);
    while let Some(excluded) = queue.pop_front() {
        let remaining = sources
            .iter()
            .filter(|s| !excluded.contains(&s.source))
            .cloned()
            .collect::<Vec<_>>();
        for plan in mana_plans(cost, snapshot, &remaining) {
            if out.contains(&plan) {
                continue;
            }
            if plan.taps.is_empty() {
                out.push(plan);
                continue;
            }
            if let Some(post) = resolve_post_tap_state(scope, &plan.taps) {
                let game = post.execution();
                if game.restricted_mana() == scope.source.execution().restricted_mana() {
                    out.push(plan);
                    continue;
                }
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
                                scope.binding.seats.iter()
                                .find(|entry| entry.native_seat == seat)
                                .map(|entry| entry.seat_id)
                                .ok_or(super::projection::NativeProjectionError::MissingNativeValue)
                            },
                        )
                    })
                    .collect::<Result<Vec<_>, _>>();
                if let Ok(rows) = rows {
                    for mut priced in
                        plans_from_lots(cost, native_actor_pool(&post, actor), &rows, &[])
                    {
                        priced.taps.clone_from(&plan.taps);
                        priced.requires_color_choice = plan.requires_color_choice;
                        if !out.contains(&priced) {
                            out.push(priced);
                        }
                    }
                }
            }
            for tap in &plan.taps {
                if alternatives.len() >= 16 {
                    break;
                }
                let mut next = excluded.clone();
                next.insert(tap.source.clone());
                if alternatives.insert(next.clone()) {
                    queue.push_back(next);
                }
            }
        }
    }
    out
}

fn plans_from_lots(
    cost: &ParsedManaCost,
    mut free: BTreeMap<ManaColor, u32>,
    rows: &[crate::player_wire::PlayerRestrictedManaSpend],
    sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    if !cost.hybrid.is_empty() && !rows.is_empty() {
        let mut plans = Vec::new();
        for (concrete, sides) in hybrid_costs(cost) {
            for mut plan in plans_from_lots(&concrete, free.clone(), rows, sources) {
                plan.hybrid_choices.clone_from(&sides);
                plans.push(plan);
            }
        }
        return plans;
    }
    if rows.is_empty() || cost.total() == 0 {
        return solve_mana_plan_from_pool(cost, &free, sources)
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
        let mut required = cost.colored.clone();
        let mut allowed = Vec::new();
        for i in indices {
            let row = &rows[i];
            let mut n = amount(&row.amount);
            if row.predicate.as_ref().is_some_and(|p| p.disallow_generic) {
                let left = required.entry(row.color).or_default();
                n = n.min(*left);
                *left -= n;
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
        let Some(mut plan) = solve_concrete_cost(cost, &pool, sources, Vec::new(), &preferred)
        else {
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
    if cost.x_count == 0 {
        return 0;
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
    // Binary search for exact maximum solvable X (handles color constraints and 32-tap cap).
    let mut lo = 0u32;
    // Zero is a separate offer. Bound enumeration by the wire list capacity.
    let mut hi = max_possible.min(MAX_OFFERED_X);
    if solve_mana_plan_from_pool(&cost.with_x(0), &pool, mana_sources).is_none() {
        return 0;
    }
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if solve_mana_plan_from_pool(&cost.with_x(mid), &pool, mana_sources).is_some() {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

const MAX_OFFERED_X: u32 = (crate::player_wire::MAX_PLAYER_ITEMS - 1) as u32;

fn solve_mana_plan_from_pool(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    if cost.hybrid.is_empty() {
        return solve_concrete_cost(cost, base_pool, mana_sources, Vec::new(), &BTreeMap::new());
    }

    hybrid_costs(cost)
        .into_iter()
        .find_map(|(concrete, sides)| {
            solve_concrete_cost(&concrete, base_pool, mana_sources, sides, &BTreeMap::new())
        })
}

fn hybrid_costs(cost: &ParsedManaCost) -> Vec<(ParsedManaCost, Vec<PlayerHybridSide>)> {
    // Enumerate hybrid / Phyrexian side assignments (bounded to MAX_HYBRID_BRANCHES).
    // Order prefers paying colored mana over 2 generic or 2 life, falling back to 2 life
    // when mana is unavailable.
    let mut branches: Vec<(ParsedManaCost, Vec<PlayerHybridSide>)> = vec![(
        ParsedManaCost {
            colored: cost.colored.clone(),
            generic: cost.generic,
            snow: cost.snow,
            hybrid: Vec::new(),
            has_x: false,
            x_count: 0,
        },
        Vec::with_capacity(cost.hybrid.len()),
    )];

    for &pip in &cost.hybrid {
        let mut next = Vec::new();
        for (partial, sides) in &branches {
            let options: Vec<(Option<ManaColor>, u32, PlayerHybridSide)> = match pip {
                HybridPip::TwoColors(c1, c2) => vec![
                    (Some(c1), 0, PlayerHybridSide::First),
                    (Some(c2), 0, PlayerHybridSide::Second),
                ],
                HybridPip::TwoGenericOrColor(c) => vec![
                    (Some(c), 0, PlayerHybridSide::First),
                    (None, 2, PlayerHybridSide::Second),
                ],
                HybridPip::Phyrexian(c) => vec![
                    (Some(c), 0, PlayerHybridSide::First),
                    (None, 0, PlayerHybridSide::Second),
                ],
                HybridPip::HybridPhyrexian(c1, c2) => vec![
                    (Some(c1), 0, PlayerHybridSide::First),
                    (Some(c2), 0, PlayerHybridSide::Second),
                    (None, 0, PlayerHybridSide::Third),
                ],
            };
            for (color_opt, extra_generic, side) in options {
                if next.len() >= MAX_HYBRID_BRANCHES {
                    break;
                }
                let mut c = partial.clone();
                if let Some(col) = color_opt {
                    *c.colored.entry(col).or_insert(0) += 1;
                }
                c.generic = c.generic.saturating_add(extra_generic);
                let mut s = sides.clone();
                s.push(side);
                next.push((c, s));
            }
        }
        branches = next;
    }

    branches
}

fn hybrid_payment_text(
    cost: &ParsedManaCost,
    concrete: &ParsedManaCost,
    sides: &[PlayerHybridSide],
) -> String {
    let life = cost
        .hybrid
        .iter()
        .zip(sides)
        .filter(|pair| {
            matches!(
                pair,
                (HybridPip::Phyrexian(_), PlayerHybridSide::Second)
                    | (HybridPip::HybridPhyrexian(_, _), PlayerHybridSide::Third)
            )
        })
        .count()
        * 2;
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

fn solve_concrete_cost(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
    hybrid_choices: Vec<PlayerHybridSide>,
    preferred: &BTreeMap<ManaColor, u32>,
) -> Option<ManaPlan> {
    let mut pool = base_pool.clone();
    let mut spend: BTreeMap<ManaColor, u32> = BTreeMap::new();
    let mut used_permanents: BTreeSet<PlayerHandle> = BTreeSet::new();
    let mut taps: Vec<PlannedTap> = Vec::new();

    // Precompute source indices sorted by optimal tap preference.
    let mut ordered_indices: Vec<usize> = (0..mana_sources.len()).collect();
    ordered_indices.sort_by_key(|&i| source_sort_key(&mana_sources[i], false));

    // Step 0: satisfy snow mana requirements `{S}` using snow sources first,
    // preferring snow sources that do NOT produce a color required by `cost.colored`
    // so we don't starve colored requirements (e.g. `{S}{G}` with Snow Forest + Snow Mountain).
    let mut snow_left = cost.snow;
    if snow_left > 0 {
        let mut snow_indices: Vec<usize> = (0..mana_sources.len())
            .filter(|&i| mana_sources[i].is_snow && mana_sources[i].total_amount() > 0)
            .collect();
        snow_indices.sort_by_key(|&i| {
            let src = &mana_sources[i];
            let produces_needed = cost.colored.keys().any(|&c| src.can_produce(c) > 0);
            (produces_needed, source_sort_key(src, true))
        });
        for idx in snow_indices {
            if snow_left == 0 {
                break;
            }
            let src = &mana_sources[idx];
            if used_permanents.contains(&src.source) {
                continue;
            }
            // Pick a color that also helps colored requirements if ChooseColor.
            let chosen = match &src.production {
                ManaProduction::Fixed(_) => None,
                ManaProduction::ChooseColor { colors, .. } => cost
                    .colored
                    .keys()
                    .find(|c| colors.contains(c))
                    .copied()
                    .or_else(|| colors.iter().next().copied()),
            };
            used_permanents.insert(src.source.clone());
            taps.push(PlannedTap {
                source: src.source.clone(),
                ability: src.ability.clone(),
                chosen_color: chosen,
            });
            // Add produced mana to pool, and immediately earmark up to `snow_left` as spent.
            let produced = produced_bundle(src, chosen);
            for (c, amt) in produced {
                let take = amt.min(snow_left);
                if take > 0 {
                    *spend.entry(c).or_insert(0) += take;
                    snow_left -= take;
                }
                let leftover = amt - take;
                if leftover > 0 {
                    *pool.entry(c).or_insert(0) += leftover;
                }
            }
        }
        if snow_left > 0 {
            return None;
        }
    }

    // Step 1: satisfy colored / colorless required pips from pool first.
    let mut remaining_colored: Vec<ManaColor> = Vec::new();
    for (&color, &needed) in &cost.colored {
        let mut rem = needed;
        if let Some(avail) = pool.get_mut(&color) {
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

    // Step 2: assign unused permanents to remaining colored pips using MRV backtracking
    // (handles dual lands + basics, e.g. {W}{U} with one W/U dual and one Island!).
    if !remaining_colored.is_empty() {
        let mut search_budget = 512usize;
        if !assign_colored_pips(
            &remaining_colored,
            mana_sources,
            &ordered_indices,
            &mut used_permanents,
            &mut pool,
            &mut spend,
            &mut taps,
            &mut search_budget,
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
        hybrid_choices,
        requires_color_choice,
    })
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

/// MRV backtracking search assigning unused permanents to satisfy every required colored pip.
/// Any leftover mana produced by multi-mana sources (e.g. bounce lands or Gilded Lotus) is
/// deposited into `pool` and immediately available for subsequent colored pips and generic.
#[allow(clippy::too_many_arguments)]
fn assign_colored_pips(
    remaining: &[ManaColor],
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    used_permanents: &mut BTreeSet<PlayerHandle>,
    pool: &mut BTreeMap<ManaColor, u32>,
    spend: &mut BTreeMap<ManaColor, u32>,
    taps: &mut Vec<PlannedTap>,
    budget: &mut usize,
) -> bool {
    if remaining.is_empty() {
        return true;
    }
    if *budget == 0 {
        return false;
    }
    *budget -= 1;

    // First, check if any remaining pip can already be paid from leftover `pool`
    // (produced by an earlier multi-mana tap like a bounce land or Gilded Lotus).
    for (pos, &color) in remaining.iter().enumerate() {
        if pool.get(&color).copied().unwrap_or(0) > 0 {
            *pool.get_mut(&color).unwrap() -= 1;
            *spend.entry(color).or_insert(0) += 1;
            let mut next_rem = Vec::with_capacity(remaining.len() - 1);
            next_rem.extend_from_slice(&remaining[..pos]);
            next_rem.extend_from_slice(&remaining[pos + 1..]);
            if assign_colored_pips(
                &next_rem,
                mana_sources,
                ordered_indices,
                used_permanents,
                pool,
                spend,
                taps,
                budget,
            ) {
                return true;
            }
            // Undo
            *pool.entry(color).or_insert(0) += 1;
            let s = spend.get_mut(&color).unwrap();
            *s -= 1;
            if *s == 0 {
                spend.remove(&color);
            }
            return false;
        }
    }

    if taps.len() >= MAX_CAST_BATCH_TAPS {
        return false;
    }

    // MRV: pick the pip position whose color has the fewest available distinct candidate sources.
    let mut best_pos = 0usize;
    let mut best_count = usize::MAX;
    let mut seen_colors: BTreeSet<ManaColor> = BTreeSet::new();
    for (pos, &color) in remaining.iter().enumerate() {
        if !seen_colors.insert(color) {
            continue;
        }
        let count = ordered_indices
            .iter()
            .filter(|&&i| {
                let s = &mana_sources[i];
                !used_permanents.contains(&s.source) && s.can_produce(color) > 0
            })
            .count();
        if count == 0 {
            return false;
        }
        if count < best_count {
            best_count = count;
            best_pos = pos;
        }
    }

    let target_color = remaining[best_pos];
    let mut next_rem = Vec::with_capacity(remaining.len() - 1);
    next_rem.extend_from_slice(&remaining[..best_pos]);
    next_rem.extend_from_slice(&remaining[best_pos + 1..]);

    // Try candidate abilities in optimal preference order.
    // Avoid trying two identical-signature abilities of the same permanent redundantly.
    let mut tried_perms: BTreeSet<&PlayerHandle> = BTreeSet::new();
    for &idx in ordered_indices {
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) || src.can_produce(target_color) == 0 {
            continue;
        }
        if !tried_perms.insert(&src.source) {
            continue;
        }
        let chosen = match &src.production {
            ManaProduction::Fixed(_) => None,
            ManaProduction::ChooseColor { .. } => Some(target_color),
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
            if c == target_color {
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
            used_permanents,
            pool,
            spend,
            taps,
            budget,
        ) {
            return true;
        }

        // Backtrack
        taps.pop();
        used_permanents.remove(&src.source);
        *pool = saved_pool;
        *spend = saved_spend;
    }

    false
}

/// Probe every verified legal priority action across ALL zones on the exact current `NativeScope`.
pub fn probe_legal_surface(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
) -> LegalActionSurface {
    let mut out = LegalActionSurface::default();
    if !snapshot.decisions.is_empty()
        || scope.source.outcome().is_some()
        || !scope
            .source
            .execution()
            .window()
            .has_priority(scope.binding.actor)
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
    let before_pool = native_actor_pool(scope.source, scope.binding.actor);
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
        if scope.source.execution().is_active_seat(scope.binding.actor)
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

        // Mana abilities (battlefield permanents controlled by viewer, or any-zone mana abilities).
        if object.owner_seat_id == snapshot.viewer_seat_id
            || object.controller_seat_id == Some(snapshot.viewer_seat_id)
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
                        scope.binding.actor,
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

        // Face-down casting (Morph / Disguise) from hand.
        if zone == PlayerZoneKind::Hand && object.owner_seat_id == snapshot.viewer_seat_id {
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
        // cards outright; for opponent battlefield permanents, only probe abilities
        // explicitly marked AnyPlayer / OnlyOpponents (CR 602.5).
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
                        _ => None,
                    })
                    .is_some_and(|restriction| {
                        matches!(
                            restriction,
                            spellwake_engine::activated::ActivationRestriction::AnyPlayer
                                | spellwake_engine::activated::ActivationRestriction::OnlyOpponents
                        )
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
                &own_battlefield_objects,
                &own_hand_handles,
                &own_graveyard_handles,
                &mut out.activatable_abilities,
                &mut out.activation_offers,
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
        let amount = rules_int_to_u32(frame.amount()).max(1);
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
    if !diff.is_empty() {
        return ManaSourceInfo::fixed_bundle(
            object.handle.clone(),
            ability.clone(),
            diff,
            is_creature,
            is_snow,
        );
    }

    // Fallback if pool diff was empty (e.g. restricted mana lot or special effect):
    // infer from identity text if available, otherwise mark as 1-mana any-color.
    if let Some(color) = infer_mana_color_fallback(&object.identity) {
        ManaSourceInfo::fixed_one(
            object.handle.clone(),
            ability.clone(),
            color,
            is_creature,
            is_snow,
        )
    } else {
        let mut bundle = BTreeMap::new();
        bundle.insert(ManaColor::Colourless, 1);
        ManaSourceInfo::fixed_bundle(
            object.handle.clone(),
            ability.clone(),
            bundle,
            is_creature,
            is_snow,
        )
    }
}

fn infer_mana_color_fallback(identity: &PlayerObjectIdentity) -> Option<ManaColor> {
    let PlayerObjectIdentity::Known {
        characteristics, ..
    } = identity
    else {
        return None;
    };
    match characteristics.name.as_str() {
        "Plains" => return Some(ManaColor::White),
        "Island" => return Some(ManaColor::Blue),
        "Swamp" => return Some(ManaColor::Black),
        "Mountain" => return Some(ManaColor::Red),
        "Forest" => return Some(ManaColor::Green),
        "Wastes" => return Some(ManaColor::Colourless),
        _ => {}
    }
    let text = characteristics.rules_text.as_str();
    if text.contains("Add {W}") {
        Some(ManaColor::White)
    } else if text.contains("Add {U}") {
        Some(ManaColor::Blue)
    } else if text.contains("Add {B}") {
        Some(ManaColor::Black)
    } else if text.contains("Add {R}") {
        Some(ManaColor::Red)
    } else if text.contains("Add {G}") {
        Some(ManaColor::Green)
    } else if text.contains("Add {C}") {
        Some(ManaColor::Colourless)
    } else {
        None
    }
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
mod mana_choices;
use cast_variants::probe_spell_object;

#[allow(clippy::too_many_arguments)]
fn probe_primary_cast(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[PlayerTarget],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
) -> Option<CastableSpell> {
    let base_cost = object_mana_cost(object, native_prog)
        .with_extra_generic(commander_tax_generic(object, zone));
    let cost_text = object_cost_text(object);

    // 1. Standard cast (CastUntargeted / CastTargeted / CastWithResources) — covers hand,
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

    let mut stage1_ran_for_base = false;
    let mut stage1_saw_payment_error = false;
    for (cost_variant, use_granted_flashback) in standard_costs {
        for mut plan in action_mana_plans(scope, &cost_variant, snapshot, mana_sources) {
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
                    && has_delve_ability(object)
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
                    && let Some(mut granted) = solve_mana_plan(&base_cost, snapshot, mana_sources)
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
        let mut pool = Vec::new();
        if exile_for_x {
            pool.extend(
                own_graveyard_handles
                    .iter()
                    .filter(|h| *h != &object.handle)
                    .take(crate::player_wire::MAX_PLAYER_ITEMS.saturating_sub(1))
                    .map(|h| PlayerCastResource::ExileGraveyardCardForSpell { source: h.clone() }),
            );
        }
        let mana_limit = max_affordable_x(&x_cost, snapshot, mana_sources);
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
            for plan in action_mana_plans(scope, &concrete, snapshot, mana_sources) {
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
                }) {
                    choices.push(crate::player_wire::PlayerCastXOffer {
                        slots: spell.slots.clone(),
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
        if let Some(mut spell) = best_spell {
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

    if let Some(spell) = probe_mode_prices(
        scope,
        snapshot,
        object,
        zone,
        &base_cost,
        mana_sources,
        candidate_targets,
        native_prog,
    ) {
        return Some(spell);
    }

    // 6. Modal spells (`modes: [0..N]`).
    if let Some(plan) = solve_mana_plan(&base_cost, snapshot, mana_sources)
        && let Some(spell) = probe_modal_spell(
            scope,
            object,
            zone,
            &cost_text,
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
            if let Some(full_plan) = solve_mana_plan(&combined_cost, snapshot, mana_sources)
                && let Some(base_payment) = carve_base_payment(&base_cost, &full_plan.payment.spend)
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
    //    When a cost reducer (e.g. Emerald Medallion) or tax (e.g. Thalia / Kopala) modifies
    //    generic cost, probe reduced generic costs (generic-1 down to 0, plus free) and small
    //    generic increases (+1, +2).
    //    - If Stage 1 ran on `base_cost` and NO candidate `0..=N` failed with `ManaPaymentError`,
    //      the rejection is non-payment (timing/zone/targets) so Stage 9 cannot succeed.
    //    - If `base_cost` was unaffordable (`!stage1_ran_for_base`), still probe reduced/free costs
    //      (e.g. Ghalta / Omniscience), while skipping `+1/+2` taxes (which are strictly costlier).
    if !base_cost.has_x && (!stage1_ran_for_base || stage1_saw_payment_error) {
        for reduced_generic in (0..base_cost.generic).rev() {
            let mut reduced = base_cost.clone();
            reduced.generic = reduced_generic;
            let mut ignored = false;
            if let Some(plan) = solve_mana_plan(&reduced, snapshot, mana_sources)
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
            }) {
                return Some(spell);
            }
        }
        if stage1_saw_payment_error {
            for tax in [1u32, 2u32] {
                let taxed = base_cost.with_extra_generic(tax);
                let mut ignored = false;
                if let Some(plan) = solve_mana_plan(&taxed, snapshot, mana_sources)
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
    base_cost: &ParsedManaCost,
    cost_text: &str,
    mana_sources: &[ManaSourceInfo],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
    candidate_targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let rules_text = match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics.rules_text.as_str(),
        PlayerObjectIdentity::Concealed {} => "",
    };

    // Graveyard Jump-start / Retrace (discard 1 card from hand as cast resource).
    if zone == PlayerZoneKind::Graveyard
        && (rules_text.contains("Jump-start") || rules_text.contains("Retrace"))
        && let Some(plan) = solve_mana_plan(base_cost, snapshot, mana_sources)
    {
        let mut options = Vec::new();
        let mut first_spell: Option<CastableSpell> = None;
        for (idx, hand_card) in own_hand_handles.iter().enumerate() {
            let res = if rules_text.contains("Jump-start") {
                PlayerCastResource::JumpStart {
                    source: hand_card.clone(),
                }
            } else {
                PlayerCastResource::Retrace {
                    source: hand_card.clone(),
                }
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

    // Graveyard Escape (exile N other cards from own graveyard).
    if zone == PlayerZoneKind::Graveyard && rules_text.contains("Escape—") {
        let other_gy: Vec<PlayerHandle> = own_graveyard_handles
            .iter()
            .filter(|h| *h != &object.handle)
            .cloned()
            .collect();
        let escape_cost = rules_text
            .split("Escape—")
            .nth(1)
            .and_then(|rest| rest.split(',').next())
            .map(ParsedManaCost::parse)
            .unwrap_or_else(|| base_cost.clone());
        let escape_cost_text = escape_cost.format_mana_text();
        if let Some(plan) = solve_mana_plan(&escape_cost, snapshot, mana_sources) {
            for count in 1..=other_gy.len().min(8) {
                let resources: Vec<PlayerCastResource> = other_gy[..count]
                    .iter()
                    .map(|h| PlayerCastResource::Escape { source: h.clone() })
                    .collect();
                if let Some(mut spell) = probe_cast_with_resources_or_multi(
                    scope,
                    snapshot,
                    object,
                    zone,
                    native_prog,
                    &escape_cost_text,
                    &plan,
                    &resources,
                    candidate_targets,
                ) {
                    let mut option = spell_to_cost_option(
                        format!("escape-{count}"),
                        format!("Escape — exile {count}"),
                        &spell,
                        resources,
                    );
                    option.candidates.clone_from(&other_gy);
                    spell.cost_options = Some(vec![option]);
                    return Some(spell);
                }
            }
        }
    }

    // Delve (CR 702.66: exile cards from own graveyard to pay {1} each toward generic cost).
    if base_cost.generic > 0 && !own_graveyard_handles.is_empty() && has_delve_ability(object) {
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
        && let Some(plan) = solve_mana_plan(base_cost, snapshot, mana_sources)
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
        && let Some(plan) = solve_mana_plan(base_cost, snapshot, mana_sources)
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
            if let Some(plan) = solve_mana_plan(base_cost, snapshot, mana_sources) {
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
            for (mana_idx, extra_mc) in extra_mana_branches.into_iter().enumerate() {
                let extra_parsed = ParsedManaCost::from_native(extra_mc, &[], 0);
                let combined_cost = base_cost.with_extra_cost(&extra_parsed);
                let extra_text = extra_parsed.format_mana_text();
                let combined_text = combined_cost.format_mana_text();
                if let Some(full_plan) = solve_mana_plan(&combined_cost, snapshot, mana_sources)
                    && let Some(base_payment) =
                        carve_base_payment(base_cost, &full_plan.payment.spend)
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

fn has_delve_ability(object: &PlayerObject) -> bool {
    let rules_text = match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics.rules_text.as_str(),
        PlayerObjectIdentity::Concealed {} => "",
    };
    object.public_properties.as_ref().is_some_and(|p| {
        p.keywords
            .contains(&crate::player_wire::PlayerKeyword::Delve)
    }) || rules_text.contains("Delve")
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
        label: label.chars().take(256).collect(),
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
            target_division: division.iter().map(|d| d.total).collect(),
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
        let Some(plan) = solve_mana_plan(&reduced, snapshot, mana_sources) else {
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
                    let name = object_display_name(snapshot, card);
                    out.push(spell_to_cost_option(
                        format!("delve-1-{idx}"),
                        format!("Delve 1 — Exile {name}"),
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
                let mut option = spell_to_cost_option(
                    format!("delve-{count}"),
                    format!("Delve — exile {count}"),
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
    kind: &spellwake_engine::program::SingleTargetKind,
    snapshot: &PlayerSnapshot,
    candidate_targets: &[PlayerTarget],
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
    let filtered: Vec<PlayerTarget> = candidate_targets
        .iter()
        .filter(|t| match kind {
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
                        _ => true,
                    }
                }
                _ => false,
            },
            SingleTargetKind::AnyTarget(_) | SingleTargetKind::PermanentOrPlayer { .. } => {
                matches!(t, PlayerTarget::Seat { .. } | PlayerTarget::Object { .. })
            }
            SingleTargetKind::SpellOrPermanent { .. } => {
                matches!(t, PlayerTarget::Stack { .. } | PlayerTarget::Object { .. })
            }
        })
        .cloned()
        .collect();
    if filtered.is_empty() {
        candidate_targets.iter().take(24).cloned().collect()
    } else {
        filtered.into_iter().take(24).collect()
    }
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
        ValueExpr::Literal(n) => u16::try_from(n.to_usize()?).ok()?,
        expr if expr.is_chosen_x() => u16::try_from(x?).ok()?,
        _ => return None,
    };
    let maximum = limit.min(usize::from(total)) as u16;
    (maximum > 0).then_some((
        slots,
        crate::player_wire::PlayerCastDivision { total, maximum },
    ))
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
    mode_slots: &'a [(u8, bool)],
    intent: Option<&'a crate::player_wire::PlayerCastIntent>,
    additional: &'a [crate::player_wire::PlayerAdditionalCost],
    x: Option<u32>,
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
    let mut groups = Vec::new();
    let (use_slot_targets, per_slot_candidates): (bool, Vec<Vec<PlayerTarget>>) =
        match &def.body.target {
            BodyTarget::MultiTarget(multi_spec)
                if !multi_spec.slots.is_empty()
                    && multi_spec.slots.len() <= 8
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
                    if count == 0 || count + per_slot.len() > 8 {
                        return None;
                    }
                    let candidates =
                        filter_targets_for_single_kind(&slot.kind, snapshot, candidate_targets);
                    for _ in 0..count {
                        groups.push(u8::try_from(idx).ok()?);
                        per_slot.push(candidates.clone());
                    }
                }
                (true, per_slot)
            }
            _ if let Some((min, max)) = def
                .body
                .permanent_target_bounds()
                .or_else(|| def.body.graveyard_target_bounds())
                && min == max
                && (1..=8).contains(&min)
                && def.body.target_division_expr().is_none() =>
            {
                let candidates = candidate_targets
                    .iter()
                    .filter(|t| {
                        !matches!(&def.body.target, BodyTarget::Player { .. })
                            || matches!(t, PlayerTarget::Seat { .. })
                    })
                    .cloned()
                    .collect::<Vec<_>>();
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
                if fixed_clauses.len() < 2 || fixed_clauses.len() > 8 {
                    return None;
                }
                let per_slot = fixed_clauses
                    .iter()
                    .map(|clause| match &clause.target {
                        BodyTarget::Player { opponents_only } => candidate_targets
                            .iter()
                            .filter(|t| {
                                matches!(
                                    t,
                                    PlayerTarget::Seat { seat_id }
                                        if !*opponents_only || *seat_id != snapshot.viewer_seat_id
                                )
                            })
                            .take(24)
                            .cloned()
                            .collect(),
                        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_) => candidate_targets
                            .iter()
                            .filter(|t| matches!(t, PlayerTarget::Stack { .. }))
                            .take(24)
                            .cloned()
                            .collect(),
                        _ => candidate_targets.iter().take(24).cloned().collect(),
                    })
                    .collect();
                (false, per_slot)
            }
        };

    probe_target_groups(
        scope,
        snapshot,
        object,
        zone,
        cost_text,
        plan,
        resources,
        candidate_targets,
        saw_payment_error,
        use_slot_targets,
        per_slot_candidates,
        None,
        false,
        false,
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
    _candidate_targets: &[PlayerTarget],
    saw_payment_error: &mut bool,
    use_slot_targets: bool,
    per_slot_candidates: Vec<Vec<PlayerTarget>>,
    face: Option<PlayerCastFace>,
    adventure: bool,
    use_alternative: bool,
    groups: &[u8],
    price: GroupPrice<'_>,
) -> Option<CastableSpell> {
    if per_slot_candidates.iter().any(|cands| cands.is_empty()) {
        return None;
    }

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
            gift_recipient_seat_id: None,
            intent: price.intent.cloned(),
            sticker_kicker: false,
            source: object.handle.clone(),
            target: None,
            payment: payment_opt.clone(),
            resources: resources.to_vec(),
        }
    };

    // Step 1: Find one verified witness tuple across all slots.
    let mut combos: Vec<Vec<PlayerTarget>> = Vec::new();
    if per_slot_candidates.len() == 1 {
        combos.extend(
            per_slot_candidates[0]
                .iter()
                .take(crate::player_wire::MAX_PLAYER_ITEMS)
                .map(|target| vec![target.clone()]),
        );
    } else if per_slot_candidates.len() == 2 {
        for a in per_slot_candidates[0].iter().take(12) {
            for b in per_slot_candidates[1].iter().take(12) {
                combos.push(vec![a.clone(), b.clone()]);
                if combos.len() >= 144 {
                    break;
                }
            }
            if combos.len() >= 144 {
                break;
            }
        }
    } else {
        // Bounded Cartesian search for 3..=8 slots.
        fn build_combos(
            slots: &[Vec<PlayerTarget>],
            idx: usize,
            cur: &mut Vec<PlayerTarget>,
            out: &mut Vec<Vec<PlayerTarget>>,
        ) {
            if out.len() >= 64 {
                return;
            }
            if idx == slots.len() {
                out.push(cur.clone());
                return;
            }
            for t in slots[idx].iter().take(4) {
                cur.push(t.clone());
                build_combos(slots, idx + 1, cur, out);
                cur.pop();
                if out.len() >= 64 {
                    return;
                }
            }
        }
        let mut cur = Vec::with_capacity(per_slot_candidates.len());
        build_combos(&per_slot_candidates, 0, &mut cur, &mut combos);
    }

    let combo_actions: Vec<PlayerAction> = combos.iter().map(|c| make_action(c)).collect();
    let accepted = probe_cast_targets_observing(scope, plan, &combo_actions, saw_payment_error);
    let first_idx = *accepted.first()?;
    let witness = combos[first_idx].clone();
    let sample_action = Some(combo_actions[first_idx].clone());

    // Collect an alternate witness value per slot (from other accepted tuples) so
    // distinct-target spells can verify every candidate in both slots.
    let mut alt_witness: Vec<Option<PlayerTarget>> = vec![None; per_slot_candidates.len()];
    for &idx in &accepted {
        for (s, target) in combos[idx].iter().enumerate() {
            if alt_witness[s].is_none() && target != &witness[s] {
                alt_witness[s] = Some(target.clone());
            }
        }
    }

    // Step 2: For each slot, probe all candidate targets to collect its complete legal set.
    let mut slot_offers = Vec::with_capacity(per_slot_candidates.len());
    let mut tuples = accepted
        .iter()
        .map(|&idx| combos[idx].clone())
        .collect::<Vec<_>>();
    for (slot_idx, slot_cands) in per_slot_candidates.iter().enumerate() {
        let mut test_actions = Vec::with_capacity(slot_cands.len());
        let mut test_tuples = Vec::with_capacity(slot_cands.len());
        for cand in slot_cands {
            let mut tuple = witness.clone();
            tuple[slot_idx] = cand.clone();
            // If substituting `cand` collides with another slot's witness, swap that
            // other slot to an alternate witness value when available.
            for other in 0..tuple.len() {
                if other != slot_idx
                    && tuple[other] == *cand
                    && let Some(alt) = &alt_witness[other]
                    && alt != cand
                {
                    tuple[other] = alt.clone();
                }
            }
            test_actions.push(make_action(&tuple));
            test_tuples.push(tuple);
        }
        let ok = probe_cast_targets(scope, plan, &test_actions);
        for idx in ok {
            if !tuples.contains(&test_tuples[idx])
                && tuples.len() < crate::player_wire::MAX_PLAYER_ITEMS
            {
                tuples.push(test_tuples[idx].clone());
            }
        }
    }
    for slot_idx in 0..per_slot_candidates.len() {
        let mut verified = vec![witness[slot_idx].clone()];
        for tuple in &tuples {
            if !verified.contains(&tuple[slot_idx]) {
                verified.push(tuple[slot_idx].clone());
            }
        }
        let ask = describe_verified_slot_targets(snapshot, &verified, slot_idx);
        slot_offers.push(crate::player_wire::PlayerCastSlotOffer {
            group: groups.get(slot_idx).copied(),
            ask,
            targets: verified,
            tuples: Vec::new(),
            division: None,
        });
    }

    if let Some(first) = slot_offers.first_mut() {
        first.tuples = tuples;
    }
    Some(CastableSpell {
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

/// Searching keeps the resolution frame active. Only offer payments the
/// engine accepts in that frame, without staging unrelated priority actions.
pub(super) fn search_cast_payment(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: &PlayerHandle,
    program: &Program,
) -> Option<PlayerPayment> {
    mana_plans(&program_mana_cost(program), snapshot, &[])
        .into_iter()
        .find_map(|plan| {
            let action = PlayerAction::CastUntargeted {
                source: source.clone(),
                payment: Some(plan.payment.clone()),
            };
            propose_single(scope, &action).ok().map(|_| plan.payment)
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
    use spellwake_engine::program::{ProgramKind, TargetBound};
    let ProgramKind::Spell(spell) = &prog.kind else {
        return false;
    };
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
    if prog.additional_cast_costs.is_empty() || kicker_changes_targets(prog) {
        return None;
    }
    // One quote verifies the entire price and target set. Two individually
    // affordable kickers can compete for the same mana or change legal targets.
    let quote = |index: u16, second_index: Option<u16>, times: u8, running: &ParsedManaCost| {
        action_mana_plans(scope, running, snapshot, mana_sources)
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
                    format!("Kicked ×{times}")
                };
                Some(crate::player_wire::PlayerCastKickerOffer {
                    hybrid_choices: plan.hybrid_choices.clone(),
                    index,
                    second_index,
                    times,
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
        let (kicker_mana, max_times): (&ManaCost, u8) = match cost {
            AdditionalCastCost::Kicker(mana) => (mana, 1),
            AdditionalCastCost::Multikicker(mana) => (mana, u8::MAX),
            _ => continue,
        };
        let kicker = ParsedManaCost::from_native(kicker_mana, &[], 0);
        let mut running = base_cost.clone();
        for times in 1..=max_times {
            running = running.with_extra_cost(&kicker);
            let Some(option) = quote(index, None, times, &running) else {
                break;
            };
            out.push(option);
            if out.len() == crate::player_wire::MAX_PLAYER_ITEMS {
                return Some(out);
            }
        }
        if max_times == 1 {
            independent.push((index, kicker));
        }
    }
    if let [(first, left), (second, right)] = independent.as_slice() {
        let combined = base_cost.with_extra_cost(left).with_extra_cost(right);
        if let Some(option) = quote(*first, Some(*second), 1, &combined) {
            out.push(option);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn carve_base_payment(
    base_cost: &ParsedManaCost,
    full_spend: &[ManaSpend],
) -> Option<PlayerPayment> {
    let mut available: BTreeMap<ManaColor, u32> = BTreeMap::new();
    for entry in full_spend {
        let n = rules_int_to_u32(entry.amount.as_rules_integer());
        if n > 0 {
            *available.entry(entry.color).or_insert(0) += n;
        }
    }
    let mut base_spend: BTreeMap<ManaColor, u32> = BTreeMap::new();
    for (&color, &req) in &base_cost.colored {
        let avail = available.get_mut(&color)?;
        if *avail < req {
            return None;
        }
        *avail -= req;
        *base_spend.entry(color).or_insert(0) += req;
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
    let spend = build_spend_vec(base_spend)?;
    Some(PlayerPayment {
        spend,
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
                target_division.push(d.total);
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
            group: None,
            ask: format!("Divide {}", d.total),
            targets: std::mem::take(&mut legal_targets),
            tuples: Vec::new(),
            division: Some(d),
        }]
    });
    Some(CastableSpell {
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
    use spellwake_engine::program::{BodyTarget, ProgramKind};
    let ProgramKind::Spell(spell) = &program?.kind else {
        return None;
    };
    let spec = spell.modes.as_ref()?;
    let count = spec.additional.len() + 1;
    if count > 8
        || base.has_x
        || spec.random
        || spec.allow_repeat
        || spec.up_to_x
        || spec.dynamic_count.is_some()
        || spec.kicked_count.is_some()
        || (spec.mode_costs.is_empty()
            && spec.escalate_mana.is_none()
            && spec.minimum == spec.maximum
            && spec.conditional_maximum.is_none()
            && spec.pawprint_budget.is_none()
            && !spec.distinct_targets
            && (spec.minimum <= 1
                || std::iter::once(&spell.body)
                    .chain(&spec.additional)
                    .filter(|body| matches!(body.target, BodyTarget::None))
                    .count()
                    >= usize::from(spec.minimum - 1)))
    {
        return None;
    }
    let PlayerObjectIdentity::Known {
        characteristics, ..
    } = &object.identity
    else {
        return None;
    };
    let labels: Vec<_> = characteristics
        .rules_text
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("• ").or_else(|| {
                line.strip_prefix("+ ")
                    .and_then(|s| s.split_once(" — ").map(|(_, label)| label))
            })
        })
        .collect();
    let bodies: Vec<_> = std::iter::once(&spell.body)
        .chain(&spec.additional)
        .collect();
    let mut first = None;
    let mut options = Vec::new();
    let maximum = spec
        .conditional_maximum
        .as_ref()
        .map_or(spec.maximum, |(_, n)| *n);
    for mask in 1u16..(1 << count) {
        if !(spec.minimum..=maximum).contains(&(mask.count_ones() as u8)) {
            continue;
        }
        let mut price = base.clone();
        let mut mode_slots = Vec::new();
        let mut names = Vec::new();
        let mut slots = Vec::new();
        for (index, body) in bodies.iter().enumerate() {
            if mask & (1 << index) == 0 {
                continue;
            }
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
                slots.push(body_candidates(body, snapshot, candidates));
            }
            mode_slots.push((index as u8, targeted));
            names.push(
                labels
                    .get(index)
                    .map_or_else(|| format!("Mode {}", index + 1), |s| s.to_string()),
            );
        }
        let Some(spell) = action_mana_plans(scope, &price, snapshot, sources)
            .into_iter()
            .find_map(|plan| {
                probe_target_groups(
                    scope,
                    snapshot,
                    object,
                    zone,
                    &price.format_mana_text(),
                    &plan,
                    &[],
                    candidates,
                    &mut false,
                    false,
                    slots.clone(),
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
        else {
            continue;
        };
        let mut option = spell_to_cost_option(
            format!("modes-{mask}"),
            names.join(" + "),
            &spell,
            Vec::new(),
        );
        option.mode_slots = mode_slots;
        options.push(option);
        first.get_or_insert(spell);
        if options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
            break;
        }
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
    let rules_text = match &object.identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics.rules_text.as_str(),
        PlayerObjectIdentity::Concealed {} => "",
    };
    if !rules_text.contains("Choose ") && !rules_text.contains("• ") {
        return None;
    }
    let bullet_labels: Vec<String> = rules_text
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("• ")
                .map(|rest| rest.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .collect();
    use spellwake_engine::program::{BodyTarget, ModalUniqueness, ProgramKind};
    let definition = program.and_then(|p| match &p.kind {
        ProgramKind::Spell(spell) => spell.modes.as_ref().map(|modes| (spell, modes)),
        _ => None,
    });
    let count = definition.map_or_else(
        || {
            if bullet_labels.is_empty() {
                4
            } else {
                bullet_labels.len()
            }
        },
        |(_, m)| m.additional.len() + 1,
    );
    let mode_count = u8::try_from(count).ok().filter(|&n| n <= 16)?;
    // Fixed independent modes can be quoted with untargeted partners. Each
    // offered target must survive an entire legal cast. Interdependent or
    // variable mode counts require their own joint offer.
    let mut partners = Vec::new();
    let mut choose = 1;
    let mut allow_repeat = false;
    if let Some((spell, spec)) = definition
        && spec.minimum > 1
    {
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
        .filter(|&m| {
            usize::from(m) < bullet_labels.len()
                || per_mode_untargeted[usize::from(m)]
                || !per_mode_targets[usize::from(m)].is_empty()
        })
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
fn offer_special(
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
    action: PlayerAction,
    taps: Vec<PlannedTap>,
) {
    action_offers.push(crate::player_wire::PlayerActionOffer {
        action: action.clone(),
        taps,
    });
    special_actions.push(action);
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
    let has_face_down = native_char.is_some_and(|c| !c.printed_text.face_up_abilities.is_empty())
        || matches!(
            &object.identity,
            PlayerObjectIdentity::Known { characteristics, .. }
                if characteristics.rules_text.contains("Morph")
                    || characteristics.rules_text.contains("Disguise")
        );
    if !has_face_down {
        return;
    }
    let cost_3 = ParsedManaCost {
        generic: 3,
        ..ParsedManaCost::default()
    };
    let Some(plan) = solve_mana_plan(&cost_3, snapshot, mana_sources) else {
        return;
    };
    let candidates = [
        PlayerAction::CastFaceDown {
            source: object.handle.clone(),
            appearance: PlayerFaceDownKind::Morph,
            payment: Some(plan.payment.clone()),
        },
        PlayerAction::CastFaceDown {
            source: object.handle.clone(),
            appearance: PlayerFaceDownKind::Disguise,
            payment: Some(plan.payment.clone()),
        },
    ];
    let accepted = probe_candidates_with_plan(scope, &plan, &candidates);
    for idx in accepted {
        offer_special(
            action_offers,
            special_actions,
            candidates[idx].clone(),
            plan.taps.clone(),
        );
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
type TargetPlan = Vec<Vec<PlayerTarget>>;

// For one large group the members are interchangeable. Probe distinct sets,
// keeping the engine-approved order as the witness sent back by the client.
fn spell_plans(slots: Vec<(usize, usize, Vec<PlayerTarget>)>) -> Vec<TargetPlan> {
    const LIMIT: usize = 256;
    let [(min, max, targets)] = slots.as_slice() else {
        return activation_plans(slots);
    };
    let n = targets.len();
    let max = (*max).min(n);
    if max < 3 || *min != max {
        return activation_plans(slots);
    }
    let mut plans = Vec::new();
    let mut indices: Vec<_> = (0..max).collect();
    // Start with circular windows so late candidates are reachable even
    // if the complete combination count exceeds the probe budget.
    for start in 0..n.min(LIMIT) {
        if start > 0 && max == n {
            break;
        }
        let mut window: Vec<_> = (0..max).map(|i| (start + i) % n).collect();
        window.sort_unstable();
        plans.push(vec![window.iter().map(|&i| targets[i].clone()).collect()]);
    }
    while plans.len() < LIMIT {
        let Some(i) = (0..max).rev().find(|&i| indices[i] < n - max + i) else {
            break;
        };
        indices[i] += 1;
        for j in i + 1..max {
            indices[j] = indices[j - 1] + 1;
        }
        let plan = vec![indices.iter().map(|&j| targets[j].clone()).collect()];
        if !plans.contains(&plan) {
            plans.push(plan);
        }
    }
    plans
}

fn activation_plans(slots: Vec<(usize, usize, Vec<PlayerTarget>)>) -> Vec<TargetPlan> {
    const LIMIT: usize = 256;
    let mut plans = vec![Vec::new()];
    for (min, max, targets) in slots {
        let max = max.min(targets.len());
        if min > max {
            return vec![];
        }
        // Reserve space for each length. Otherwise one- and two-target
        // permutations can exhaust the budget before a dynamic minimum.
        let mut lengths = Vec::new();
        let mut frontier = vec![Vec::new()];
        for count in 0..=max {
            if count >= min {
                lengths.push(frontier.clone());
            }
            if count == max {
                break;
            }
            let mut next = Vec::new();
            // Round-robin starting offsets also reach disjoint groups when
            // the number of permutations is larger than the probe budget.
            'extend: for offset in 0..targets.len() {
                for (index, prefix) in frontier.iter().enumerate() {
                    let target = &targets[(index + offset + count) % targets.len()];
                    if prefix.contains(target) {
                        continue;
                    }
                    let mut more = prefix.clone();
                    more.push(target.clone());
                    next.push(more);
                    if next.len() == LIMIT {
                        break 'extend;
                    }
                }
            }
            frontier = next;
        }
        let mut choices = Vec::new();
        'lengths: for index in 0..lengths.iter().map(Vec::len).max().unwrap_or(0) {
            for length in &lengths {
                if let Some(choice) = length.get(index) {
                    choices.push(choice);
                    if choices.len() == LIMIT {
                        break 'lengths;
                    }
                }
            }
        }
        let mut next = Vec::new();
        // Cycle the smaller side first, so every choice on both sides gets
        // a witness even when only a diagonal of the product can be probed.
        let width = plans.len().max(choices.len());
        'combine: for offset in 0..plans.len().min(choices.len()) {
            for index in 0..width {
                let (p, c) = if choices.len() >= plans.len() {
                    ((index + offset) % plans.len(), index)
                } else {
                    (index, (index + offset) % choices.len())
                };
                let mut plan = plans[p].clone();
                plan.push(choices[c].clone());
                next.push(plan);
                if next.len() == LIMIT {
                    break 'combine;
                }
            }
        }
        plans = next;
        if plans.is_empty() {
            break;
        }
    }
    plans
}

fn body_candidates(
    body: &spellwake_engine::program::ExecutableBody,
    snapshot: &PlayerSnapshot,
    candidates: &[PlayerTarget],
) -> Vec<PlayerTarget> {
    use spellwake_engine::program::{BodyTarget, SingleTargetKind};
    let kind = match &body.target {
        BodyTarget::Object { zone, filter } => SingleTargetKind::Object {
            zone: *zone,
            filter: *filter,
        },
        BodyTarget::Player { opponents_only } => SingleTargetKind::Player {
            opponents_only: *opponents_only,
        },
        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_) => {
            return candidates
                .iter()
                .filter(|t| matches!(t, PlayerTarget::Stack { .. }))
                .cloned()
                .collect();
        }
        _ => return candidates.to_vec(),
    };
    filter_targets_for_single_kind(&kind, snapshot, candidates)
}

fn announcement_plans(
    x: Option<u32>,
    kickers: usize,
    body: &spellwake_engine::program::ExecutableBody,
    snapshot: &PlayerSnapshot,
    candidates: &[PlayerTarget],
) -> Option<(bool, Vec<TargetPlan>)> {
    use spellwake_engine::program::{BodyTarget, TargetBound};
    if let BodyTarget::MultiTarget(spec) = &body.target {
        if spec.division_slot.is_some() || !(1..=8).contains(&spec.slots.len()) {
            return None;
        }
        let mut slots = Vec::new();
        for slot in &spec.slots {
            // Dynamic expressions depend on the announcement state. Probe
            // possible sizes, and publish only complete engine-approved plans.
            let bound = |limit: &TargetBound, fallback: usize| match limit {
                TargetBound::Fixed(n) => Some(usize::from(*n)),
                TargetBound::ChosenX => usize::try_from(x?).ok(),
                TargetBound::KickerCount { base } => usize::from(*base).checked_add(kickers),
                TargetBound::AnyNumber | TargetBound::Dynamic(_) => Some(fallback),
                TargetBound::ChosenY | TargetBound::ChosenZ => None,
            };
            let min = bound(&slot.min, 0)?;
            let max = bound(&slot.max, usize::MAX)?;
            if slot.per_player.is_some() || slot.chooser.is_some() || slot.condition_only {
                return None;
            }
            slots.push((
                min,
                max,
                filter_targets_for_single_kind(&slot.kind, snapshot, candidates),
            ));
        }
        return Some((true, spell_plans(slots)));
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
        spell_plans(vec![(
            min,
            max,
            body_candidates(body, snapshot, candidates),
        )]),
    ))
}

/// A flat battlefield clause has one domain, not one offer per permutation.
/// Ask the engine on the same post-payment cut used for cast probes. Keep
/// relationships, mandatory targets and additional costs on the joint path.
fn independent_spell_slots(
    scope: &NativeScope<'_>,
    source: &PlayerHandle,
    body: &spellwake_engine::program::ExecutableBody,
    plan: &ManaPlan,
    candidates: &[PlayerTarget],
    price: &GroupPrice<'_>,
) -> Option<(usize, Vec<PlayerTarget>)> {
    use spellwake_engine::{
        characteristics::StaticContinuousAbility,
        program::{BodyTarget, TargetZone},
        targets::TargetRef,
    };
    let (count, maximum) = body.permanent_target_bounds()?;
    if !(3..=8).contains(&count)
        || count != maximum
        || !matches!(
            body.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            }
        )
        || body.has_multi_target_constraints()
        || price.intent.is_some()
        || !price.additional.is_empty()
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
    if current.objects.values().any(|object| {
        object
            .active_battlefield_rules()
            .any(|rule| matches!(rule, StaticContinuousAbility::MustTargetFilter { .. }))
    }) {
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
    if domain.minimum != count
        || domain.maximum != count
        || domain.division_total.is_some()
        || !domain.relations.is_empty()
        || domain.per_player_seat.is_some()
    {
        return None;
    }
    let targets = candidates
        .iter()
        .filter(|t| {
            matches!(t, PlayerTarget::Object { handle }
        if scope.object(handle).is_ok_and(|id| domain.targets.contains(&TargetRef::Object(id))))
        })
        .cloned()
        .collect::<Vec<_>>();
    (targets.len() >= count && targets.len() <= crate::player_wire::MAX_PLAYER_ITEMS)
        .then_some((count, targets))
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
    let body = &def.body;
    if body.target_division_expr().is_some() {
        return None;
    }
    let variable = body.has_x_target_count()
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
                .is_some_and(|(a, b)| a != b || b >= 3),
        };
    if !variable {
        return None;
    }
    let kickers = price.additional.iter().try_fold(0usize, |n, add| {
        n.checked_add(String::from(add.times.clone()).parse::<usize>().ok()?)
    })?;
    // A qualifying member can grant timing to a whole group. Two valid
    // samples need not imply that a mixture of their members is legal.
    let independent = if resources.is_empty()
        && !matches!(
            program.conditional_flash,
            Some(spellwake_engine::program::SelfFlashPermission::IfTargets(_))
        ) {
        independent_spell_slots(scope, &object.handle, body, plan, targets, &price)
    } else {
        None
    };
    let (grouped, proposals) = if let Some((count, domain)) = &independent {
        // A linear number of complete casts covers every domain member.
        (
            false,
            (0..domain.len())
                .step_by(*count)
                .map(|start| {
                    vec![
                        (0..*count)
                            .map(|i| domain[(start + i) % domain.len()].clone())
                            .collect(),
                    ]
                })
                .collect(),
        )
    } else {
        announcement_plans(price.x, kickers, body, snapshot, targets)?
    };
    let payment = (!plan.payment.spend.is_empty() || plan.payment.use_granted_flashback)
        .then(|| plan.payment.clone());
    let candidates = proposals
        .iter()
        .map(|groups| PlayerAction::CastWithResources {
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
            gift_recipient_seat_id: None,
            intent: price.intent.cloned(),
            sticker_kicker: false,
            source: object.handle.clone(),
            target: None,
            payment: payment.clone(),
            resources: resources.to_vec(),
        })
        .collect::<Vec<_>>();
    let accepted = probe_candidates_with_plan(scope, plan, &candidates);
    let first = *accepted.first()?;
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
            .filter(|_| accepted.len() == proposals.len())
            .map(|(count, targets)| {
                (0..*count)
                    .map(|index| crate::player_wire::PlayerCastSlotOffer {
                        group: Some(0),
                        tuples: vec![],
                        division: None,
                        ask: describe_verified_slot_targets(snapshot, targets, index),
                        targets: targets.clone(),
                    })
                    .collect()
            }),
        use_slot_targets: grouped,
        target_plans: if independent.is_some() && accepted.len() == proposals.len() {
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
    own_battlefield_objects: &[&PlayerObject],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    activatable_abilities: &mut Vec<(PlayerHandle, PlayerHandle)>,
    activation_offers: &mut Vec<(PlayerHandle, crate::player_wire::PlayerCastOffer)>,
    power_offers: &mut Vec<(PlayerHandle, crate::player_wire::PlayerPowerCost)>,
    action_offers: &mut Vec<crate::player_wire::PlayerActionOffer>,
    special_actions: &mut Vec<PlayerAction>,
) {
    // Resolve native `ActivatedAbility` when available to obtain exact mana cost and flags.
    let native_ability = scope.reference(&ability.handle).ok().and_then(|r| match r {
        NativeReference::ActivatedAbility { ability: id, .. } => {
            native_char.and_then(|c| c.printed_text.activated.iter().find(|a| a.id == id))
        }
        NativeReference::GrantedAbility { effect, .. }
            if matches!(
                ability.kind,
                PlayerAbilityKind::Crew | PlayerAbilityKind::Saddle | PlayerAbilityKind::Station
            ) =>
        {
            native_char.and_then(|c| c.granted_activated.get(&effect))
        }
        _ => None,
    });
    // Sound pre-check: a tapped permanent cannot pay `{T}` (`SourceCost::Tap`).
    // Never pre-skip `{Q}` (`SourceCost::Untap`) or summoning sickness.
    if object.tapped
        && native_ability.is_some_and(|ab| {
            matches!(ab.source_cost, spellwake_engine::activated::SourceCost::Tap)
        })
    {
        return;
    }
    let native_extra_costs: &[spellwake_engine::activated::ExtraActivationCost] = native_ability
        .and_then(|ab| {
            native_char.and_then(|c| {
                c.printed_text
                    .activation_tables
                    .extra_costs
                    .get(&ab.id)
                    .map(Vec::as_slice)
            })
        })
        .unwrap_or(&[]);

    let ability_cost = if let Some(ab) = native_ability {
        ParsedManaCost::from_native(&ab.mana_cost, &[], 0)
    } else {
        parse_ability_label_mana_cost(&ability.label)
    };

    let plans = if ability_cost.total() > 0 {
        action_mana_plans(scope, &ability_cost, snapshot, mana_sources)
    } else {
        vec![ManaPlan::free()]
    };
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
            let x_syms = native_ability
                .and_then(|ab| {
                    ab.source_cost.generic_x_symbols().or_else(|| {
                        native_char.and_then(|c| {
                            c.printed_text
                                .activation_tables
                                .x_mana_symbols
                                .get(&ab.id)
                                .copied()
                        })
                    })
                })
                .unwrap_or_else(|| {
                    u8::try_from(ability.label.matches("{X}").count()).unwrap_or(u8::MAX)
                });
            let ability_max_x = || {
                let mut cost = ability_cost.clone();
                cost.x_count = u32::from(x_syms);
                max_affordable_x(&cost, snapshot, mana_sources)
            };
            match ability.kind {
                PlayerAbilityKind::Cycling => {
                    if x_syms > 0 {
                        let mut choices = Vec::new();
                        for x in 0..=ability_max_x() {
                            let Some(x_rc) = RulesCount::try_from(x.to_string()).ok() else {
                                continue;
                            };
                            let mut x_cost = ability_cost.clone();
                            x_cost.generic += x * u32::from(x_syms);
                            let Some(x_plan) = (if x_cost.total() > 0 {
                                solve_mana_plan(&x_cost, snapshot, mana_sources)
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

            if let Some((grouped, proposals)) = native_ability
                .and_then(|ab| announcement_plans(None, 0, &ab.body, snapshot, candidate_targets))
            {
                let candidates: Vec<_> = proposals
                    .iter()
                    .map(|groups| PlayerAction::ActivatePermanentTargets {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        targets: if grouped {
                            Vec::new()
                        } else {
                            groups[0].clone()
                        },
                        slot_targets: if grouped { groups.clone() } else { Vec::new() },
                        payment: payment_opt.clone(),
                    })
                    .collect();
                let accepted = probe_plan(
                    scope,
                    &plan,
                    &candidates,
                    |idx, _, error| idx == 0 && is_target_independent_activation_error(error),
                    |_| {},
                );
                if let Some(&first) = accepted.first() {
                    let (handle, mut offer) = activation(Vec::new());
                    offer.use_slot_targets = grouped;
                    offer.target_plans = accepted.iter().map(|&i| proposals[i].clone()).collect();
                    activation_offers.push((handle, offer));
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                    special_actions.push(candidates[first].clone());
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
                    return;
                }
            }

            // Variable-X / Loyalty-X abilities.
            let uses_x = native_extra_costs.iter().any(|c| c.uses_chosen_x())
                || native_ability.is_some_and(|ab| {
                    native_char.is_some_and(|c| {
                        c.printed_text
                            .activation_tables
                            .variable_loyalty_costs
                            .contains(&ab.id)
                    })
                })
                || ability.label.contains("−X:")
                || x_syms > 0;
            if uses_x {
                let mut choices = Vec::new();
                let max_x = if x_syms > 0 {
                    ability_max_x()
                } else {
                    // A non-mana X may remove counters or consume other objects.
                    let counters = object
                        .counters
                        .iter()
                        .filter_map(|counter| {
                            String::from(counter.count.clone()).parse::<u32>().ok()
                        })
                        .max()
                        .unwrap_or_default();
                    counters
                        .max(snapshot.visible_objects.len() as u32)
                        .clamp(24, MAX_OFFERED_X)
                };
                for x in 0..=max_x {
                    let x_cost = ability_cost.with_extra_generic(x * u32::from(x_syms));
                    let Some(x_plan) = solve_mana_plan(&x_cost, snapshot, mana_sources) else {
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
                if !choices.is_empty() {
                    activatable_abilities.push((object.handle.clone(), ability.handle.clone()));
                    activation_offers.push(activation(choices));
                    return;
                }
            }

            // Cost-object abilities (sacrifice/exile/discard/tap cost objects).
            if native_extra_costs.iter().any(|c| c.uses_selected_objects()) {
                use spellwake_engine::activated::{CostExileZone, ExtraActivationCost};
                let wants_hand = native_extra_costs.iter().any(|c| {
                    matches!(
                        c,
                        ExtraActivationCost::DiscardCards { .. }
                            | ExtraActivationCost::RevealHand { .. }
                            | ExtraActivationCost::ExileObjects {
                                zone: CostExileZone::Hand,
                                ..
                            }
                    )
                });
                let wants_gy = native_extra_costs.iter().any(|c| {
                    matches!(
                        c,
                        ExtraActivationCost::ExileObjects {
                            zone: CostExileZone::Graveyard | CostExileZone::BattlefieldOrGraveyard,
                            ..
                        } | ExtraActivationCost::CollectEvidence(_)
                            | ExtraActivationCost::Forage
                    )
                });
                let mut cost_objs: Vec<PlayerHandle> = Vec::new();
                if wants_hand {
                    cost_objs.extend(
                        own_hand_handles
                            .iter()
                            .filter(|h| *h != &object.handle)
                            .take(8)
                            .cloned(),
                    );
                }
                if wants_gy {
                    cost_objs.extend(
                        own_graveyard_handles
                            .iter()
                            .filter(|h| *h != &object.handle)
                            .take(8)
                            .cloned(),
                    );
                }
                cost_objs.extend(
                    own_battlefield_objects
                        .iter()
                        .filter(|o| o.handle != object.handle)
                        .map(|o| o.handle.clone())
                        .take(8),
                );
                if !wants_hand {
                    cost_objs.extend(
                        own_hand_handles
                            .iter()
                            .filter(|h| *h != &object.handle)
                            .take(4)
                            .cloned(),
                    );
                }
                if !wants_gy {
                    cost_objs.extend(
                        own_graveyard_handles
                            .iter()
                            .filter(|h| *h != &object.handle)
                            .take(4)
                            .cloned(),
                    );
                }
                // First probe untargeted cost-object activations (`target: None`), stopping at
                // the first accepted cost object so untargeted sacrifice/discard/exile outlets
                // (e.g. Claws of Gix, Ashnod's Altar) never run an O(|cost_objs| * |targets|) fan-out.
                for co in cost_objs.iter().take(16) {
                    let untargeted_co = [PlayerAction::ActivateWithCostObjects {
                        source: object.handle.clone(),
                        ability: ability.handle.clone(),
                        target: None,
                        objects: vec![co.clone()],
                        payment: payment_opt.clone(),
                    }];
                    if !probe_candidates_with_plan(scope, &plan, &untargeted_co).is_empty() {
                        activation_offers.push((
                            ability.handle.clone(),
                            crate::player_wire::PlayerCastOffer {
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
                        special_actions.push(untargeted_co[0].clone());
                        return;
                    }
                }

                let mut co_cands = Vec::new();
                for co in cost_objs.iter().take(16) {
                    for target in candidate_targets {
                        co_cands.push(PlayerAction::ActivateWithCostObjects {
                            source: object.handle.clone(),
                            ability: ability.handle.clone(),
                            target: Some(target.clone()),
                            objects: vec![co.clone()],
                            payment: payment_opt.clone(),
                        });
                    }
                }
                let accepted = probe_plan(
                    scope,
                    &plan,
                    &co_cands,
                    |idx, _, error| {
                        idx == 0
                            && (is_target_independent_activation_error(error)
                                || matches!(
                                    error.native_error(),
                                    Some(GameError::Effect(
                                        EffectError::InsufficientMana
                                            | EffectError::ManaPaymentRequired
                                            | EffectError::InvalidManaPayment(_)
                                    ))
                                ))
                    },
                    |_| {},
                );
                if let Some(&idx) = accepted.first() {
                    let mut legal_targets = Vec::new();
                    for &i in &accepted {
                        if let PlayerAction::ActivateWithCostObjects {
                            target: Some(ref t),
                            ..
                        } = co_cands[i]
                            && !legal_targets.contains(t)
                        {
                            legal_targets.push(t.clone());
                        }
                    }
                    activation_offers.push((
                        ability.handle.clone(),
                        crate::player_wire::PlayerCastOffer {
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
                    special_actions.push(co_cands[idx].clone());
                    return;
                }
            }

            // Modal activated abilities.
            if ability.label.contains("Choose ")
                || ability.label.contains("• ")
                || ability
                    .oracle_text
                    .as_deref()
                    .is_some_and(|text| text.contains("Choose "))
            {
                let mut m_cands = Vec::new();
                for mode_idx in 0u8..4 {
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
                        action_offers.push(crate::player_wire::PlayerActionOffer {
                            action: action.clone(),
                            taps: plan.taps.clone(),
                        });
                        special_actions.push(action);
                    }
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
            break;
        }
    }
}

fn parse_ability_label_mana_cost(label: &str) -> ParsedManaCost {
    let prefix = label.split(':').next().unwrap_or("");
    ParsedManaCost::parse(prefix)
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
        if let Some(plan) = solve_mana_plan(&cost, snapshot, mana_sources) {
            let candidates = [PlayerAction::Foretell {
                source: object.handle.clone(),
                payment: Some(plan.payment.clone()),
            }];
            if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                offer_special(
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
        if let Some(plan) = solve_mana_plan(&cost, snapshot, mana_sources) {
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
        if let Some(plan) = solve_mana_plan(&cost, snapshot, mana_sources) {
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
            offer_special(action_offers, special_actions, action, Vec::new());
        }
    }

    // Unstable Augment from hand onto an own Host creature on the battlefield.
    if let Some(aug) = native_prog.and_then(|p| p.augment.as_deref()) {
        let cost = ParsedManaCost::from_native(&aug.cost, &[], 0);
        if let Some(plan) = solve_mana_plan(&cost, snapshot, mana_sources) {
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
                    action_offers.push(crate::player_wire::PlayerActionOffer {
                        action: candidates[valid_idx].clone(),
                        taps: plan.taps.clone(),
                    });
                    special_actions.push(candidates[valid_idx].clone());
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
    if propose_single(scope, &reveal).is_ok() {
        action_offers.push(crate::player_wire::PlayerActionOffer {
            action: reveal.clone(),
            taps: Vec::new(),
        });
        special_actions.push(reveal);
    }
    let cost = ParsedManaCost::from_native(&ManaCost::generic(3.into()), &[], 0);
    if let Some(plan) = solve_mana_plan(&cost, snapshot, mana_sources) {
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
            action_offers.push(crate::player_wire::PlayerActionOffer {
                action: candidates[0].clone(),
                taps: plan.taps.clone(),
            });
            special_actions.push(candidates[0].clone());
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
                if let Some(plan) = solve_mana_plan(&parsed, snapshot, mana_sources) {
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
                    if !probe_candidates_with_plan(scope, &plan, &candidates).is_empty() {
                        action_offers.push(crate::player_wire::PlayerActionOffer {
                            action: candidates[0].clone(),
                            taps: plan.taps.clone(),
                        });
                        special_actions.push(candidates[0].clone());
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
                if propose_single(scope, &cand).is_ok() {
                    action_offers.push(crate::player_wire::PlayerActionOffer {
                        action: cand.clone(),
                        taps: Vec::new(),
                    });
                    special_actions.push(cand);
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
    for opt in &object.face_up_options {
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
        for x in 0..=max_affordable_x(&cost, snapshot, mana_sources) {
            if action_offers.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                return;
            }
            for plan in action_mana_plans(scope, &cost.with_x(x), snapshot, mana_sources) {
                if !plan.payment.restricted_mana.is_empty() {
                    continue;
                }
                let action = PlayerAction::TurnFaceUp {
                    source: object.handle.clone(),
                    ability: opt.ability,
                    payment: (!plan.payment.spend.is_empty()).then_some(plan.payment.clone()),
                    selected_objects: vec![],
                };
                if !probe_candidates_with_plan(scope, &plan, std::slice::from_ref(&action))
                    .is_empty()
                {
                    offer_special(action_offers, special_actions, action, plan.taps);
                    break;
                }
            }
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
        for plan in action_mana_plans(scope, &parsed, snapshot, mana_sources) {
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
                    if offers.len() < crate::player_wire::MAX_PLAYER_ITEMS {
                        offers.push(crate::player_wire::PlayerActionOffer {
                            action: action.clone(),
                            taps: plan.taps.clone(),
                        });
                    }
                }
            }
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
                let Ok(cand) = state.advance(reply) else {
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
    if candidates.is_empty() || plan.taps.len() > MAX_CAST_BATCH_TAPS {
        return Vec::new();
    }

    // Fast path: zero taps — probe directly on `scope` without cloning `GameState`!
    if plan.taps.is_empty() {
        let mut accepted = Vec::new();
        for (idx, candidate) in candidates.iter().enumerate() {
            match propose_single(scope, candidate) {
                Ok(_) => accepted.push(idx),
                Err(error) => {
                    on_error(&error);
                    if exhausted(idx, candidate, &error) {
                        break;
                    }
                }
            }
        }
        return accepted;
    }

    let Some(post_state) = resolve_post_tap_state(scope, &plan.taps) else {
        return Vec::new();
    };

    let mut binding = scope.binding.clone();
    binding.basis = post_state.basis().clone();
    binding.public_basis.revision = post_state.basis().revision.into();
    let Ok(mut post_scope) = NativeScope::new(&post_state, binding) else {
        return Vec::new();
    };

    let mut accepted = Vec::new();
    for (idx, candidate) in candidates.iter().enumerate() {
        let mut handles = Vec::new();
        collect_action_handles(candidate, &mut handles);
        let mut refs_ok = true;
        for handle in handles {
            // This post-payment state is immutable across the candidate
            // group. In particular, avoid re-evaluating all characteristics
            // for the same activated ability once per target.
            if post_scope
                .references
                .iter()
                .any(|(existing, _)| existing == handle)
            {
                continue;
            }
            let Ok(reference) = scope.reference(handle) else {
                refs_ok = false;
                break;
            };
            if post_scope.validate_reference(reference).is_err() {
                refs_ok = false;
                break;
            }
            post_scope.references.push((handle.clone(), reference));
        }
        if !refs_ok {
            continue;
        }
        match propose_single(&post_scope, candidate) {
            Ok(_) => accepted.push(idx),
            Err(error) => {
                on_error(&error);
                if exhausted(idx, candidate, &error) {
                    break;
                }
            }
        }
    }
    accepted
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
    // Own seat last (e.g. Sign in Blood targeting self).
    targets.push(PlayerTarget::Seat {
        seat_id: snapshot.viewer_seat_id,
    });
    targets
}

#[cfg(test)]
mod tests;
