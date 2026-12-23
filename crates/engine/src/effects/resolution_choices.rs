//! Effect-time choices retain the one resolution cursor and the actual quote.
use super::*;
use crate::{
    occurrence::{EventCause, RulesOccurrence},
    program::ResolvingPlayer,
};
mod chooser_replacement;
pub use chooser_replacement::ReplacementChooserFrame;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CounterPlacement {
    Ordinary,
    Renown,
    Evolve,
    Training,
    Mentor(ObjectId),
    Modular,
}
#[cfg(test)]
mod tests;

/// The selected outcome of one optional primitive, not trigger placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OptionalEffectChoice {
    Take,
    Decline,
    PermanentTypeOrder([CardType; 3]),
    PermanentType(CardType),
}

/// Resolution payment supplies only an allocation, never its payer or cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionPaymentReply {
    Pay(ManaPayment),
    Decline,
}

/// Explicit cost truth. A zero payment has a record even without a debit event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionPaymentOutcome {
    Paid(ManaPaymentRecord),
    Declined,
    /// CR 800.4f prevents the departed player from paying the quote.
    UnpaidDeparted,
}

/// Immutable executor-issued view of an optional primitive's actual domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalEffectFrame {
    rebound_or_buyback: bool,
    cast: Option<ExileCastOffer>,
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    options: BTreeSet<OptionalEffectChoice>,
    token_offer: Option<super::token_offers::TemptingTokenOffer>,
}
impl OptionalEffectFrame {
    /// Optional event-replacement prompt (CR 614.1, e.g. `StaticReplacementAction::ReplaceWithBody`).
    pub(super) fn event_replacement(revision: u64, chooser: SeatId) -> Self {
        Self {
            rebound_or_buyback: false,
            cast: None,
            revision,
            entry: StackEntryId::entry_replacement_creator(),
            instruction: 0,
            chooser,
            options: BTreeSet::from([OptionalEffectChoice::Take, OptionalEffectChoice::Decline]),
            token_offer: None,
        }
    }

    /// The card owner is choosing between two replacements of the same spell exit.
    pub fn rebound_or_buyback(&self) -> bool {
        self.rebound_or_buyback
    }

    /// Spell offered by a resolving suspend trigger, including its legal target choices.
    pub fn suspended_cast(&self) -> Option<&SuspendedCastOffer> {
        self.cast
            .as_ref()
            .filter(|offer| offer.ability == ExileCastAbility::Suspend)
    }
    /// The spell and legal targets offered by a suspend or rebound trigger.
    pub fn exile_cast(&self) -> Option<&ExileCastOffer> {
        self.cast.as_ref()
    }
    /// Executor revision at which this domain was issued.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Actual resolving stack entry.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Absolute index of the optional wrapper in that entry's body.
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    /// Player derived by the owned instruction context.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Offered choices after checking the next primitive's current availability.
    pub fn options(&self) -> &BTreeSet<OptionalEffectChoice> {
        &self.options
    }
    /// Quantity offered to this opponent and the earlier public responses in order.
    pub fn token_offer(&self) -> Option<(&RulesInteger, &[(SeatId, bool)])> {
        self.token_offer
            .as_ref()
            .map(|offer| (&offer.amount, offer.replies.as_slice()))
    }
}

/// Immutable current-revision quote. The owned work retains its continuation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionPaymentFrame {
    variable: bool,
    restricted_colors: Option<[ManaType; 2]>,
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    payer: SeatId,
    cost: ManaCost,
}
impl ResolutionPaymentFrame {
    /// Latest executor revision, including accepted mana-ability prefixes.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Resolving offer entry, independently of its targeted spell or source card.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Absolute index of the payment instruction in its owned body.
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    /// The payer is also the only player authorized to answer this quote.
    pub fn chooser(&self) -> SeatId {
        self.payer
    }
    /// Player derived from the resolving instruction's actual context.
    pub fn payer(&self) -> SeatId {
        self.payer
    }
    /// The payer can choose any affordable generic amount including zero.
    pub fn variable(&self) -> bool {
        self.variable
    }
    /// The permissible mana types for a single hybrid payment, when restricted.
    pub fn restricted_colors(&self) -> Option<[ManaType; 2]> {
        self.restricted_colors
    }
    /// Fixed requirements and total quantity retained by the owned payment work.
    pub fn cost(&self) -> &ManaCost {
        &self.cost
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OptionalEffectWork {
    pub(super) rebound_or_buyback: bool,
    pub(super) cast: Option<ExileCastOffer>,
    pub(super) cursor: ResolutionCursor,
    pub(super) chooser: SeatId,
    pub(super) options: BTreeSet<OptionalEffectChoice>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolutionPaymentWork {
    variable: bool,
    defines_x: bool,
    x_factor: RulesInteger,
    record_last_action: bool,
    restricted_colors: Option<[ManaType; 2]>,
    snow_required: RulesInteger,
    pub(super) cursor: ResolutionCursor,
    pub(super) payer: SeatId,
    cost: ManaCost,
    paid_destination: usize,
    declined_destination: usize,
}
impl ResolutionPaymentWork {
    fn frame(&self, revision: u64) -> ResolutionPaymentFrame {
        ResolutionPaymentFrame {
            variable: self.variable,
            restricted_colors: self.restricted_colors,
            revision,
            entry: self.cursor.entry,
            instruction: self.cursor.instruction,
            payer: self.payer,
            cost: self.cost.clone(),
        }
    }
}

/// Private parent ownership never travels in the public ManaColorChoice token.
// Ephemeral mana-parent continuation stored only while a single color choice is pending.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ManaParent {
    CombatPayment(Box<crate::combat::CombatCursor>),
    Casting(StackEntryId),
    Recovery(CastRecoveryFrame, Option<StackEntryId>),
    /// CR 602.2b / 601.2g: Mana ability activated inline during activated ability activation,
    /// before costs are paid and without transitioning priority to `ChecksRequired`.
    AbilityActivation,
    Priority,
    Payment(ResolutionPaymentWork),
}
impl ManaParent {
    /// Controlling a search changes who makes the payer's decisions.
    /// The payer still receives the mana, and third parties choose for themselves.
    pub(super) fn color_chooser(&self, recipient: SeatId) -> SeatId {
        match self {
            Self::Recovery(frame, _) if frame.payer() == recipient => frame.chooser(),
            _ => recipient,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ManaColorWork {
    pub(super) frame: ManaColorChoice,
    pub(super) parent: ManaParent,
    pub(super) controller_damage: Option<RulesInteger>,
    pub(super) triggered: bool,
    pub(super) activation_controller: Option<SeatId>,
    pub(super) restriction: Option<crate::mana::ManaRestriction>,
    /// Whether a sacrificed-cost ability tapped a land; None uses its live source.
    pub(super) sacrificed_source: Option<SacrificedManaSource>,
}

/// Privileged borrowed continuation evidence; this cannot resume an instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionChoiceState<'a> {
    Optional {
        cursor: ResolutionState<'a>,
        chooser: SeatId,
        options: &'a BTreeSet<OptionalEffectChoice>,
    },
    Payment {
        cursor: ResolutionState<'a>,
        payer: SeatId,
        cost: &'a ManaCost,
        restricted_colors: Option<[ManaType; 2]>,
        paid_destination: usize,
        declined_destination: usize,
        suspended_for_mana_color: bool,
    },
}

/// Discriminant of the sole owned process; payload inspection stays borrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingWorkKind {
    PermanentEntry,
    CastRecovery,
    BattlefieldEntry,
    SearchEntry,
    /// A targeted return is waiting for replacement choices.
    ZoneMove,
    LandPlay,
    ActivationCost,
    LibraryTop,
    LookTop,
    /// One cursor owns frozen choices, owner orders and a resolving batch.
    ResolutionSelection,
    Resolution,
    OptionalEffect,
    ResolutionPayment,
    ManaColor,
    TokenEntry,
    Damage,
    Checks,
    Combat,
}

#[derive(Debug, Clone)]
pub(super) enum CompoundCostStep {
    /// Removes `need` distinct live objects from their current zone (sacrifice, discard, exile).
    ZoneRemove {
        candidates: Vec<ObjectId>,
        need: usize,
        req_tapped: Option<bool>,
    },
    /// Requires `need` distinct live objects without removing or mutating them (e.g. reveal/exert).
    ZoneRequireLive {
        candidates: Vec<ObjectId>,
        need: usize,
        req_tapped: Option<bool>,
    },
    /// Sets tapped state of `need` distinct live objects to `set_to`, requiring current effective
    /// tapped state `!set_to`.
    TapSet {
        candidates: Vec<ObjectId>,
        need: usize,
        set_to: bool,
    },
    /// Removes `per_obj_need` counters of `kind` (or any kind if `None`) from EACH of `obj_count`
    /// distinct live objects (CR 118.3 / 122.1).
    CounterRemoveSingular {
        candidates: Vec<ObjectId>,
        kind: Option<CounterKind>,
        per_obj_need: usize,
        obj_count: usize,
        req_tapped: Option<bool>,
    },
    /// Removes `total_need` counters of `kind` (or any kind if `None`) distributed across live
    /// objects in `candidates`.
    CounterRemovePool {
        candidates: Vec<ObjectId>,
        kind: Option<CounterKind>,
        total_need: usize,
        req_tapped: Option<bool>,
    },
    /// Collect evidence `min_mv` (CR 701.59a): exiles one or more live cards from `actor`'s
    /// graveyard with total mana value at least `min_mv`.
    CollectEvidence {
        graveyard_cards: Vec<(ObjectId, i64)>,
        min_mv: i64,
    },
    /// Sentinel for an immediately unsatisfiable cost step.
    Impossible,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum FutureStepMask {
    Small(u128),
    Large(Vec<usize>),
}

impl FutureStepMask {
    fn is_empty(&self) -> bool {
        match self {
            Self::Small(bits) => *bits == 0,
            Self::Large(v) => v.is_empty(),
        }
    }
}

#[derive(Debug, Clone)]
struct CompoundCostState {
    removed: BTreeSet<ObjectId>,
    tapped: BTreeMap<ObjectId, bool>,
    tracked_kinds: Vec<CounterKind>,
    specific_counters: BTreeMap<(ObjectId, CounterKind), usize>,
    other_counters: BTreeMap<ObjectId, usize>,
}

impl CompoundCostState {
    fn is_live(&self, id: ObjectId) -> bool {
        !self.removed.contains(&id)
    }

    fn is_tapped(&self, id: ObjectId) -> Option<bool> {
        self.tapped.get(&id).copied()
    }

    fn matches_tapped(&self, id: ObjectId, req: Option<bool>) -> bool {
        req.is_none_or(|want| self.is_tapped(id) == Some(want))
    }

    fn available_counters(&self, id: ObjectId, kind: Option<CounterKind>) -> usize {
        match kind {
            Some(k) => self.specific_counters.get(&(id, k)).copied().unwrap_or(0),
            None => {
                let mut total = self.other_counters.get(&id).copied().unwrap_or(0);
                for &k in &self.tracked_kinds {
                    total = total
                        .saturating_add(self.specific_counters.get(&(id, k)).copied().unwrap_or(0));
                }
                total
            }
        }
    }

    fn counter_signature(&self, id: ObjectId) -> Vec<usize> {
        let mut sig = Vec::with_capacity(self.tracked_kinds.len() + 1);
        sig.push(self.other_counters.get(&id).copied().unwrap_or(0));
        for &k in &self.tracked_kinds {
            sig.push(self.specific_counters.get(&(id, k)).copied().unwrap_or(0));
        }
        sig
    }

    /// Apply removing `amount` counters of `kind` from `id`, returning all non-dominated
    /// successor states. When `kind` is `None`, untracked (`other`) counters and tracked kinds
    /// unused by any future step are spent first before branching over future-needed kinds.
    fn deduct_counters(
        &self,
        id: ObjectId,
        kind: Option<CounterKind>,
        amount: usize,
        future_specific_kinds: &BTreeSet<CounterKind>,
    ) -> Vec<Self> {
        if amount == 0 {
            return vec![self.clone()];
        }
        match kind {
            Some(k) => {
                let avail = self.specific_counters.get(&(id, k)).copied().unwrap_or(0);
                if avail < amount {
                    return Vec::new();
                }
                let mut next = self.clone();
                let rem = avail - amount;
                if rem == 0 {
                    next.specific_counters.remove(&(id, k));
                } else {
                    next.specific_counters.insert((id, k), rem);
                }
                vec![next]
            }
            None => {
                if self.available_counters(id, None) < amount {
                    return Vec::new();
                }
                let mut base = self.clone();
                let mut rem = amount;
                // Spending `other_counters` strictly dominates spending any tracked kind.
                let other_avail = base.other_counters.get(&id).copied().unwrap_or(0);
                let take_other = rem.min(other_avail);
                if take_other > 0 {
                    let left = other_avail - take_other;
                    if left == 0 {
                        base.other_counters.remove(&id);
                    } else {
                        base.other_counters.insert(id, left);
                    }
                    rem -= take_other;
                }
                if rem == 0 {
                    return vec![base];
                }
                // Spending tracked kinds not requested by any future step also strictly dominates.
                for &k in &self.tracked_kinds {
                    if future_specific_kinds.contains(&k) {
                        continue;
                    }
                    let avail = base.specific_counters.get(&(id, k)).copied().unwrap_or(0);
                    let take = rem.min(avail);
                    if take > 0 {
                        let left = avail - take;
                        if left == 0 {
                            base.specific_counters.remove(&(id, k));
                        } else {
                            base.specific_counters.insert((id, k), left);
                        }
                        rem -= take;
                        if rem == 0 {
                            return vec![base];
                        }
                    }
                }
                let active_kinds: Vec<(CounterKind, usize)> = self
                    .tracked_kinds
                    .iter()
                    .copied()
                    .filter(|k| future_specific_kinds.contains(k))
                    .filter_map(|k| {
                        let avail = base.specific_counters.get(&(id, k)).copied().unwrap_or(0);
                        (avail > 0).then_some((k, avail))
                    })
                    .collect();
                if active_kinds.len() == 1 {
                    let (k, avail) = active_kinds[0];
                    if avail < rem {
                        return Vec::new();
                    }
                    let left = avail - rem;
                    if left == 0 {
                        base.specific_counters.remove(&(id, k));
                    } else {
                        base.specific_counters.insert((id, k), left);
                    }
                    return vec![base];
                }
                let mut out = Vec::new();
                let mut suffix = vec![0usize; active_kinds.len() + 1];
                for i in (0..active_kinds.len()).rev() {
                    suffix[i] = suffix[i + 1].saturating_add(active_kinds[i].1);
                }
                fn branch_kinds(
                    idx: usize,
                    rem: usize,
                    id: ObjectId,
                    active: &[(CounterKind, usize)],
                    suffix: &[usize],
                    cur: &mut CompoundCostState,
                    out: &mut Vec<CompoundCostState>,
                ) {
                    if rem == 0 {
                        out.push(cur.clone());
                        return;
                    }
                    if idx == active.len() || suffix[idx] < rem {
                        return;
                    }
                    let (k, avail) = active[idx];
                    let min_take = rem.saturating_sub(suffix[idx + 1]);
                    let max_take = rem.min(avail);
                    for take in min_take..=max_take {
                        let left = avail - take;
                        if left == 0 {
                            cur.specific_counters.remove(&(id, k));
                        } else {
                            cur.specific_counters.insert((id, k), left);
                        }
                        branch_kinds(idx + 1, rem - take, id, active, suffix, cur, out);
                    }
                    cur.specific_counters.insert((id, k), avail);
                }
                branch_kinds(0, rem, id, &active_kinds, &suffix, &mut base, &mut out);
                out
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ObjectEquivKey {
    future_mask: FutureStepMask,
    tapped: Option<bool>,
    gy_mv: i64,
    counters: Vec<usize>,
}

fn step_mentions_object(step: &CompoundCostStep, id: ObjectId) -> bool {
    match step {
        CompoundCostStep::ZoneRemove { candidates, .. }
        | CompoundCostStep::ZoneRequireLive { candidates, .. }
        | CompoundCostStep::TapSet { candidates, .. }
        | CompoundCostStep::CounterRemoveSingular { candidates, .. }
        | CompoundCostStep::CounterRemovePool { candidates, .. } => candidates.contains(&id),
        CompoundCostStep::CollectEvidence {
            graveyard_cards, ..
        } => graveyard_cards.iter().any(|&(gid, _)| gid == id),
        CompoundCostStep::Impossible => false,
    }
}

fn future_mask_for_object(
    id: ObjectId,
    steps: &[CompoundCostStep],
    start: usize,
) -> FutureStepMask {
    let rem = steps.len().saturating_sub(start);
    if rem <= 128 {
        let mut bits = 0u128;
        for (offset, step) in steps[start..].iter().enumerate() {
            if step_mentions_object(step, id) {
                bits |= 1u128 << offset;
            }
        }
        FutureStepMask::Small(bits)
    } else {
        let mut indices = Vec::new();
        for (offset, step) in steps[start..].iter().enumerate() {
            if step_mentions_object(step, id) {
                indices.push(offset);
            }
        }
        FutureStepMask::Large(indices)
    }
}

struct FutureNeeds {
    needs_tap: bool,
    needs_counters: bool,
    gy_mv_by_id: BTreeMap<ObjectId, i64>,
    specific_counter_kinds: BTreeSet<CounterKind>,
}

fn analyze_future_steps(steps: &[CompoundCostStep], start: usize) -> FutureNeeds {
    let mut needs_tap = false;
    let mut needs_counters = false;
    let mut gy_mv_by_id = BTreeMap::new();
    let mut specific_counter_kinds = BTreeSet::new();
    for step in &steps[start..] {
        match step {
            CompoundCostStep::TapSet { .. } => needs_tap = true,
            CompoundCostStep::ZoneRemove { req_tapped, .. }
            | CompoundCostStep::ZoneRequireLive { req_tapped, .. } => {
                if req_tapped.is_some() {
                    needs_tap = true;
                }
            }
            CompoundCostStep::CounterRemoveSingular {
                kind, req_tapped, ..
            } => {
                needs_counters = true;
                if req_tapped.is_some() {
                    needs_tap = true;
                }
                if let Some(k) = kind {
                    specific_counter_kinds.insert(*k);
                }
            }
            CompoundCostStep::CounterRemovePool {
                kind, req_tapped, ..
            } => {
                needs_counters = true;
                if req_tapped.is_some() {
                    needs_tap = true;
                }
                if let Some(k) = kind {
                    specific_counter_kinds.insert(*k);
                }
            }
            CompoundCostStep::CollectEvidence {
                graveyard_cards, ..
            } => {
                for &(id, mv) in graveyard_cards {
                    gy_mv_by_id.insert(id, mv);
                }
            }
            CompoundCostStep::Impossible => {}
        }
    }
    FutureNeeds {
        needs_tap,
        needs_counters,
        gy_mv_by_id,
        specific_counter_kinds,
    }
}

fn solve_compound_steps(state: &CompoundCostState, steps: &[CompoundCostStep], idx: usize) -> bool {
    if idx >= steps.len() {
        return true;
    }
    let next_idx = idx + 1;
    match &steps[idx] {
        CompoundCostStep::Impossible => false,
        CompoundCostStep::ZoneRequireLive {
            candidates,
            need,
            req_tapped,
        } => {
            if *need == 0 {
                return solve_compound_steps(state, steps, next_idx);
            }
            let mut seen = BTreeSet::new();
            let mut count = 0usize;
            for &id in candidates {
                if seen.insert(id) && state.is_live(id) && state.matches_tapped(id, *req_tapped) {
                    count += 1;
                    if count >= *need {
                        return solve_compound_steps(state, steps, next_idx);
                    }
                }
            }
            false
        }
        CompoundCostStep::ZoneRemove {
            candidates,
            need,
            req_tapped,
        } => {
            if *need == 0 {
                return solve_compound_steps(state, steps, next_idx);
            }
            let mut eligible = Vec::new();
            let mut seen = BTreeSet::new();
            for &id in candidates {
                if seen.insert(id) && state.is_live(id) && state.matches_tapped(id, *req_tapped) {
                    eligible.push(id);
                }
            }
            if eligible.len() < *need {
                return false;
            }
            branch_object_selection(state, steps, next_idx, &eligible, *need, |base, chosen| {
                let mut next = base.clone();
                next.removed.extend(chosen.iter().copied());
                solve_compound_steps(&next, steps, next_idx)
            })
        }
        CompoundCostStep::TapSet {
            candidates,
            need,
            set_to,
        } => {
            if *need == 0 {
                return solve_compound_steps(state, steps, next_idx);
            }
            let mut eligible = Vec::new();
            let mut seen = BTreeSet::new();
            for &id in candidates {
                if seen.insert(id) && state.is_live(id) && state.is_tapped(id) == Some(!*set_to) {
                    eligible.push(id);
                }
            }
            if eligible.len() < *need {
                return false;
            }
            let target_tap = *set_to;
            branch_object_selection(state, steps, next_idx, &eligible, *need, |base, chosen| {
                let mut next = base.clone();
                for &id in chosen {
                    next.tapped.insert(id, target_tap);
                }
                solve_compound_steps(&next, steps, next_idx)
            })
        }
        CompoundCostStep::CounterRemoveSingular {
            candidates,
            kind,
            per_obj_need,
            obj_count,
            req_tapped,
        } => {
            if *obj_count == 0 || *per_obj_need == 0 {
                return solve_compound_steps(state, steps, next_idx);
            }
            let mut eligible = Vec::new();
            let mut seen = BTreeSet::new();
            for &id in candidates {
                if seen.insert(id)
                    && state.is_live(id)
                    && state.matches_tapped(id, *req_tapped)
                    && state.available_counters(id, *kind) >= *per_obj_need
                {
                    eligible.push(id);
                }
            }
            if eligible.len() < *obj_count {
                return false;
            }
            let future_needs = analyze_future_steps(steps, next_idx);
            let k = *kind;
            let amt = *per_obj_need;
            branch_object_selection(
                state,
                steps,
                next_idx,
                &eligible,
                *obj_count,
                |base, chosen| {
                    #[allow(clippy::too_many_arguments)]
                    fn apply_each(
                        pos: usize,
                        chosen: &[ObjectId],
                        kind: Option<CounterKind>,
                        amt: usize,
                        future_kinds: &BTreeSet<CounterKind>,
                        cur: &CompoundCostState,
                        steps: &[CompoundCostStep],
                        next_idx: usize,
                    ) -> bool {
                        if pos == chosen.len() {
                            return solve_compound_steps(cur, steps, next_idx);
                        }
                        for next in cur.deduct_counters(chosen[pos], kind, amt, future_kinds) {
                            if apply_each(
                                pos + 1,
                                chosen,
                                kind,
                                amt,
                                future_kinds,
                                &next,
                                steps,
                                next_idx,
                            ) {
                                return true;
                            }
                        }
                        false
                    }
                    apply_each(
                        0,
                        chosen,
                        k,
                        amt,
                        &future_needs.specific_counter_kinds,
                        base,
                        steps,
                        next_idx,
                    )
                },
            )
        }
        CompoundCostStep::CounterRemovePool {
            candidates,
            kind,
            total_need,
            req_tapped,
        } => {
            if *total_need == 0 {
                return solve_compound_steps(state, steps, next_idx);
            }
            let mut seen = BTreeSet::new();
            let mut free_cap = 0usize;
            let mut shared: Vec<(ObjectEquivKey, ObjectId, usize)> = Vec::new();
            let future = analyze_future_steps(steps, next_idx);
            for &id in candidates {
                if !seen.insert(id) || !state.is_live(id) || !state.matches_tapped(id, *req_tapped)
                {
                    continue;
                }
                let avail = state.available_counters(id, *kind);
                if avail == 0 {
                    continue;
                }
                let mask = future_mask_for_object(id, steps, next_idx);
                if mask.is_empty() {
                    free_cap = free_cap.saturating_add(avail);
                } else {
                    let key = ObjectEquivKey {
                        future_mask: mask,
                        tapped: if future.needs_tap {
                            state.is_tapped(id)
                        } else {
                            None
                        },
                        gy_mv: future.gy_mv_by_id.get(&id).copied().unwrap_or(0),
                        counters: if future.needs_counters {
                            state.counter_signature(id)
                        } else {
                            Vec::new()
                        },
                    };
                    shared.push((key, id, avail));
                }
            }
            if free_cap >= *total_need {
                return solve_compound_steps(state, steps, next_idx);
            }
            let rem_need = *total_need - free_cap;
            let shared_cap: usize = shared
                .iter()
                .fold(0usize, |acc, &(_, _, a)| acc.saturating_add(a));
            if shared_cap < rem_need {
                return false;
            }
            shared.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut suffix = vec![0usize; shared.len() + 1];
            for i in (0..shared.len()).rev() {
                suffix[i] = suffix[i + 1].saturating_add(shared[i].2);
            }
            #[allow(clippy::too_many_arguments)]
            fn dfs_pool(
                pos: usize,
                rem: usize,
                prev_take: usize,
                shared: &[(ObjectEquivKey, ObjectId, usize)],
                suffix: &[usize],
                kind: Option<CounterKind>,
                future_kinds: &BTreeSet<CounterKind>,
                cur: &CompoundCostState,
                steps: &[CompoundCostStep],
                next_idx: usize,
            ) -> bool {
                if rem == 0 {
                    return solve_compound_steps(cur, steps, next_idx);
                }
                if pos == shared.len() || suffix[pos] < rem {
                    return false;
                }
                let (_, id, avail) = shared[pos];
                let same_as_prev = pos > 0
                    && shared[pos].0 == shared[pos - 1].0
                    && shared[pos].2 == shared[pos - 1].2;
                let max_take = if same_as_prev {
                    avail.min(rem).min(prev_take)
                } else {
                    avail.min(rem)
                };
                let min_take = rem.saturating_sub(suffix[pos + 1]);
                for take in (min_take..=max_take).rev() {
                    if take == 0 {
                        if dfs_pool(
                            pos + 1,
                            rem,
                            0,
                            shared,
                            suffix,
                            kind,
                            future_kinds,
                            cur,
                            steps,
                            next_idx,
                        ) {
                            return true;
                        }
                    } else {
                        for next in cur.deduct_counters(id, kind, take, future_kinds) {
                            if dfs_pool(
                                pos + 1,
                                rem - take,
                                take,
                                shared,
                                suffix,
                                kind,
                                future_kinds,
                                &next,
                                steps,
                                next_idx,
                            ) {
                                return true;
                            }
                        }
                    }
                }
                false
            }
            dfs_pool(
                0,
                rem_need,
                usize::MAX,
                &shared,
                &suffix,
                *kind,
                &future.specific_counter_kinds,
                state,
                steps,
                next_idx,
            )
        }
        CompoundCostStep::CollectEvidence {
            graveyard_cards,
            min_mv,
        } => {
            if *min_mv <= 0 {
                return solve_compound_steps(state, steps, next_idx);
            }
            let target_mv = i128::from(*min_mv);
            let mut seen = BTreeSet::new();
            let mut free_mv = 0i128;
            let mut class_map: BTreeMap<(FutureStepMask, i64), Vec<ObjectId>> = BTreeMap::new();
            for &(id, mv) in graveyard_cards {
                if mv <= 0 || !seen.insert(id) || !state.is_live(id) {
                    continue;
                }
                let mask = future_mask_for_object(id, steps, next_idx);
                if mask.is_empty() {
                    free_mv += i128::from(mv);
                } else {
                    class_map.entry((mask, mv)).or_default().push(id);
                }
            }
            if free_mv >= target_mv {
                return solve_compound_steps(state, steps, next_idx);
            }
            let rem_mv = target_mv - free_mv;
            let mut classes: Vec<(i128, Vec<ObjectId>)> = class_map
                .into_iter()
                .map(|((_, mv), ids)| (i128::from(mv), ids))
                .collect();
            // Higher-MV classes first to cross `rem_mv` with minimal branching.
            classes.sort_by_key(|a| std::cmp::Reverse(a.0));
            let mut suffix_mv = vec![0i128; classes.len() + 1];
            for i in (0..classes.len()).rev() {
                suffix_mv[i] = suffix_mv[i + 1] + classes[i].0 * (classes[i].1.len() as i128);
            }
            if suffix_mv[0] < rem_mv {
                return false;
            }
            #[allow(clippy::too_many_arguments)]
            fn dfs_evidence(
                c_idx: usize,
                cur_mv: i128,
                min_chosen_mv: i128,
                rem_mv: i128,
                classes: &[(i128, Vec<ObjectId>)],
                suffix_mv: &[i128],
                chosen: &mut Vec<ObjectId>,
                state: &CompoundCostState,
                steps: &[CompoundCostStep],
                next_idx: usize,
            ) -> bool {
                if cur_mv >= rem_mv {
                    // Minimality pruning: dropping the smallest chosen card must leave `< rem_mv`,
                    // since exiling extra graveyard cards only restricts later steps.
                    if min_chosen_mv <= cur_mv - rem_mv {
                        return false;
                    }
                    let mut next = state.clone();
                    next.removed.extend(chosen.iter().copied());
                    return solve_compound_steps(&next, steps, next_idx);
                }
                if c_idx == classes.len() || cur_mv + suffix_mv[c_idx] < rem_mv {
                    return false;
                }
                let (mv, ids) = &classes[c_idx];
                let need_left = rem_mv - cur_mv;
                let max_useful = ids
                    .len()
                    .min(usize::try_from((need_left + *mv - 1) / *mv).unwrap_or(ids.len()));
                let saved_len = chosen.len();
                for k in 0..=max_useful {
                    let next_mv = cur_mv + (*mv) * (k as i128);
                    if next_mv + suffix_mv[c_idx + 1] < rem_mv {
                        continue;
                    }
                    chosen.truncate(saved_len);
                    chosen.extend_from_slice(&ids[..k]);
                    let next_min = if k > 0 {
                        min_chosen_mv.min(*mv)
                    } else {
                        min_chosen_mv
                    };
                    if dfs_evidence(
                        c_idx + 1,
                        next_mv,
                        next_min,
                        rem_mv,
                        classes,
                        suffix_mv,
                        chosen,
                        state,
                        steps,
                        next_idx,
                    ) {
                        return true;
                    }
                }
                chosen.truncate(saved_len);
                false
            }
            let mut chosen = Vec::new();
            dfs_evidence(
                0,
                0,
                i128::MAX,
                rem_mv,
                &classes,
                &suffix_mv,
                &mut chosen,
                state,
                steps,
                next_idx,
            )
        }
    }
}

/// Group `eligible` objects into future-isomorphic equivalence classes, consume objects with an
/// empty future touch mask greedily, and branch over multiset counts summing to the remaining
/// demand. Invokes `on_choice(state, &chosen_shared)` for each distinct multiset choice.
fn branch_object_selection<F>(
    state: &CompoundCostState,
    steps: &[CompoundCostStep],
    next_idx: usize,
    eligible: &[ObjectId],
    need: usize,
    mut on_choice: F,
) -> bool
where
    F: FnMut(&CompoundCostState, &[ObjectId]) -> bool,
{
    let future = analyze_future_steps(steps, next_idx);
    let mut free_count = 0usize;
    let mut class_map: BTreeMap<ObjectEquivKey, Vec<ObjectId>> = BTreeMap::new();
    for &id in eligible {
        let mask = future_mask_for_object(id, steps, next_idx);
        if mask.is_empty() {
            free_count += 1;
        } else {
            let key = ObjectEquivKey {
                future_mask: mask,
                tapped: if future.needs_tap {
                    state.is_tapped(id)
                } else {
                    None
                },
                gy_mv: future.gy_mv_by_id.get(&id).copied().unwrap_or(0),
                counters: if future.needs_counters {
                    state.counter_signature(id)
                } else {
                    Vec::new()
                },
            };
            class_map.entry(key).or_default().push(id);
        }
    }
    if free_count >= need {
        return solve_compound_steps(state, steps, next_idx);
    }
    let rem_need = need - free_count;
    let classes: Vec<Vec<ObjectId>> = class_map.into_values().collect();
    let mut suffix = vec![0usize; classes.len() + 1];
    for i in (0..classes.len()).rev() {
        suffix[i] = suffix[i + 1].saturating_add(classes[i].len());
    }
    if suffix[0] < rem_need {
        return false;
    }
    fn dfs_classes<F>(
        c_idx: usize,
        rem: usize,
        classes: &[Vec<ObjectId>],
        suffix: &[usize],
        chosen: &mut Vec<ObjectId>,
        state: &CompoundCostState,
        on_choice: &mut F,
    ) -> bool
    where
        F: FnMut(&CompoundCostState, &[ObjectId]) -> bool,
    {
        if rem == 0 {
            return on_choice(state, chosen);
        }
        if c_idx == classes.len() || suffix[c_idx] < rem {
            return false;
        }
        let ids = &classes[c_idx];
        let min_take = rem.saturating_sub(suffix[c_idx + 1]);
        let max_take = rem.min(ids.len());
        let saved_len = chosen.len();
        for k in min_take..=max_take {
            chosen.truncate(saved_len);
            chosen.extend_from_slice(&ids[..k]);
            if dfs_classes(
                c_idx + 1,
                rem - k,
                classes,
                suffix,
                chosen,
                state,
                on_choice,
            ) {
                return true;
            }
        }
        chosen.truncate(saved_len);
        false
    }
    let mut chosen = Vec::with_capacity(rem_need);
    dfs_classes(
        0,
        rem_need,
        &classes,
        &suffix,
        &mut chosen,
        state,
        &mut on_choice,
    )
}

impl EffectWindow {
    /// Observe which mutually exclusive process actually owns pending work.
    pub fn pending_work_kind(&self) -> Option<PendingWorkKind> {
        self.pending_work.as_ref().map(|work| match work {
            PendingWork::PermanentEntry(_) => PendingWorkKind::PermanentEntry,
            PendingWork::CastRecovery(_) => PendingWorkKind::CastRecovery,
            PendingWork::BattlefieldEntry(work) => {
                if work.action == crate::program::ZoneActionKind::EffectEnterBattlefield {
                    PendingWorkKind::BattlefieldEntry
                } else {
                    PendingWorkKind::ZoneMove
                }
            }
            PendingWork::SearchEntry(_) => PendingWorkKind::SearchEntry,
            PendingWork::LandPlay(_) => PendingWorkKind::LandPlay,
            PendingWork::ManaSacrifice(_)
            | PendingWork::ActivationCost(_)
            | PendingWork::SelectedActivationCost(_)
            | PendingWork::GraveyardExile(_)
            | PendingWork::GraveyardShuffle(_) => PendingWorkKind::ActivationCost,
            PendingWork::LibraryTop(_) => PendingWorkKind::LibraryTop,
            PendingWork::LookTop(_) => PendingWorkKind::LookTop,
            PendingWork::ResolutionSelection(_) => PendingWorkKind::ResolutionSelection,
            PendingWork::Resolution(_)
            | PendingWork::AsEntersBody(_)
            | PendingWork::ResolutionExit(_) => PendingWorkKind::Resolution,
            PendingWork::OptionalEffect(_) => PendingWorkKind::OptionalEffect,
            PendingWork::ResolutionPayment(_) => PendingWorkKind::ResolutionPayment,
            PendingWork::ManaColor(_) => PendingWorkKind::ManaColor,
            PendingWork::TokenEntry(_) => PendingWorkKind::TokenEntry,
            PendingWork::Damage(_) => PendingWorkKind::Damage,
            PendingWork::Checks(_) => PendingWorkKind::Checks,
            PendingWork::Combat(_) => PendingWorkKind::Combat,
        })
    }
    /// Current actual effect-time choice, derived at the latest executor revision.
    /// A color child exposes its own decision until its mana ability completes.
    pub fn pending_resolution_decision(&self) -> Option<EffectDecision> {
        if let Some(frame) = self.pending_mana_conversion_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_turn_replacement_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_life_replacement_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_token_replacement_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_entering_attacker_decision() {
            return Some(frame);
        }
        match self.pending_work.as_ref() {
            Some(PendingWork::Combat(cursor))
                if cursor.attack_payment.is_some()
                    || matches!(cursor.frame, CombatDecision::Attackers(_)) =>
            {
                match &cursor.frame {
                    CombatDecision::Attackers(frame) => Some(EffectDecision::Combat(
                        CombatDecision::Attackers(frame.at_revision(self.revision)),
                    )),
                    _ => None,
                }
            }
            Some(PendingWork::Combat(cursor)) if cursor.block_payment.is_some() => {
                match &cursor.frame {
                    CombatDecision::Blockers(frame) => Some(EffectDecision::Combat(
                        CombatDecision::Blockers(frame.at_revision(self.revision)),
                    )),
                    _ => None,
                }
            }
            Some(PendingWork::ManaSacrifice(work)) => work
                .batch
                .as_ref()
                .and_then(|batch| batch.frame(self.revision))
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::GraveyardExile(work)) => work
                .batch
                .frame(self.revision)
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::GraveyardShuffle(work)) => self.graveyard_shuffle_frame(work),
            Some(PendingWork::ActivationCost(work)) => work
                .batch
                .frame(self.revision)
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::SelectedActivationCost(work)) => {
                self.selected_activation_cost_frame(work).ok().flatten()
            }
            Some(PendingWork::CastRecovery(frame)) => {
                let mut frame = frame.as_ref().clone();
                frame.revision = self.revision;
                Some(EffectDecision::CastRecovery(frame))
            }
            Some(PendingWork::LibraryTop(_)) => self.library_top_frame(),
            Some(PendingWork::LookTop(_)) => self.look_top_frame(),
            Some(PendingWork::ResolutionSelection(_)) => self.selection_frame(),
            Some(PendingWork::OptionalEffect(work)) => {
                if let Some(frame) = self.replacement_chooser_frame(work) {
                    return Some(EffectDecision::ReplacementChooser(frame));
                }
                Some(EffectDecision::OptionalEffect(OptionalEffectFrame {
                    rebound_or_buyback: work.rebound_or_buyback,
                    cast: work.cast.clone(),
                    revision: self.revision,
                    entry: work.cursor.entry,
                    instruction: work.cursor.instruction,
                    chooser: work.chooser,
                    options: work.options.clone(),
                    token_offer: work.cursor.tempting_token_offer.clone(),
                }))
            }
            Some(PendingWork::AsEntersBody(work)) => {
                work.pending_prompt.clone().map(|mut frame| {
                    frame.revision = self.revision;
                    EffectDecision::PromptChoice(frame)
                })
            }
            Some(PendingWork::ResolutionExit(work)) => work
                .batch
                .frame(self.revision)
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::ResolutionPayment(work)) => {
                Some(EffectDecision::ResolutionPayment(work.frame(self.revision)))
            }
            None
            | Some(
                PendingWork::Resolution(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::PermanentEntry(_)
                | PendingWork::BattlefieldEntry(_)
                | PendingWork::SearchEntry(_)
                | PendingWork::LandPlay(_)
                | PendingWork::Checks(_)
                | PendingWork::Combat(_)
                | PendingWork::ManaColor(_),
            ) => None,
            Some(PendingWork::Damage(work)) => work.pending_optional_redirect.as_ref().map(|p| {
                EffectDecision::OptionalEffect(OptionalEffectFrame::event_replacement(
                    self.revision,
                    p.chooser,
                ))
            }),
        }
    }

    /// Inspect the complete sole choice owner, including a suspended color parent.
    pub fn resolution_choice_state(&self) -> Option<ResolutionChoiceState<'_>> {
        let (work, suspended_for_mana_color) = match self.pending_work.as_ref() {
            Some(PendingWork::OptionalEffect(work)) => {
                return Some(ResolutionChoiceState::Optional {
                    cursor: (&work.cursor).into(),
                    chooser: work.chooser,
                    options: &work.options,
                });
            }
            Some(PendingWork::ResolutionPayment(work)) => (work.as_ref(), false),
            Some(PendingWork::ManaColor(work)) => match &work.parent {
                ManaParent::Payment(parent) => (parent, true),
                ManaParent::Priority
                | ManaParent::AbilityActivation
                | ManaParent::CombatPayment(_)
                | ManaParent::Casting(_)
                | ManaParent::Recovery(_, _) => return None,
            },
            None
            | Some(
                PendingWork::LibraryTop(_)
                | PendingWork::ManaSacrifice(_)
                | PendingWork::LookTop(_)
                | PendingWork::PermanentEntry(_)
                | PendingWork::CastRecovery(_)
                | PendingWork::BattlefieldEntry(_)
                | PendingWork::SearchEntry(_)
                | PendingWork::LandPlay(_)
                | PendingWork::ActivationCost(_)
                | PendingWork::SelectedActivationCost(_)
                | PendingWork::GraveyardExile(_)
                | PendingWork::GraveyardShuffle(_)
                | PendingWork::ResolutionSelection(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::Checks(_)
                | PendingWork::Combat(_)
                | PendingWork::Damage(_)
                | PendingWork::AsEntersBody(_)
                | PendingWork::ResolutionExit(_)
                | PendingWork::Resolution(_),
            ) => return None,
        };
        Some(ResolutionChoiceState::Payment {
            cursor: (&work.cursor).into(),
            payer: work.payer,
            cost: &work.cost,
            restricted_colors: work.restricted_colors,
            paid_destination: work.paid_destination,
            declined_destination: work.declined_destination,
            suspended_for_mana_color,
        })
    }

    pub(super) fn highest_entrant_controller(&self) -> Result<Option<SeatId>, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let trigger = self
            .execution_bindings(entry.id())
            .and_then(|binding| binding.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let [cause] = trigger.causes.members() else {
            return Err(EffectError::InconsistentProgram);
        };
        let (crate::occurrence::TriggerRelated::ZoneChange { after, .. }
        | crate::occurrence::TriggerRelated::TokenCreated { after, .. }) = &cause.related
        else {
            return Err(EffectError::InconsistentProgram);
        };
        let entrant = after.object.id();
        let view = self.evaluated_characteristics()?;
        let (power, controller) = if let Some(object) = view.get(entrant) {
            (
                object.power_toughness.as_ref().map(|pt| &pt.derived.power),
                object.controller,
            )
        } else if let Some(last) = self.departed_damage_sources.get(&entrant) {
            (last.power.as_ref(), last.object.controller())
        } else {
            return Ok(None);
        };
        let Some(power) = power else {
            return Ok(None);
        };
        let highest = view
            .objects
            .values()
            .filter(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.is_creature()
                    && other.object != entrant
            })
            .all(|other| {
                other
                    .power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.derived.power < *power)
            });
        Ok(controller.filter(|seat| highest && self.window.participants().contains(seat)))
    }

    pub(super) fn combat_damage_source_controller(&self) -> Result<Option<SeatId>, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let members = self
            .execution_bindings(entry.id())
            .and_then(|binding| binding.trigger.as_ref())
            .ok_or(EffectError::InvalidResolvingPlayer)?
            .causes
            .members();
        let [member] = members else {
            return Err(EffectError::InvalidResolvingPlayer);
        };
        let crate::occurrence::TriggerRelated::SubtypeCombatDamage { creature, .. } =
            member.related
        else {
            return Err(EffectError::InvalidResolvingPlayer);
        };
        let controller = self
            .current_characteristics(creature)?
            .and_then(|view| view.controller)
            .or_else(|| {
                self.departed_damage_sources
                    .get(&creature)
                    .and_then(|source| source.object.controller())
            });
        Ok(controller.filter(|seat| self.window.participants().contains(seat)))
    }

    pub(super) fn captured_related_player(&self) -> Result<SeatId, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        let binding = self
            .execution_bindings(entry.id())
            .and_then(|bindings| bindings.trigger.as_ref())
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        if !matches!(entry.kind(), StackKind::TriggeredAbility { source } if source == &binding.source.object)
        {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        let (first, rest) = binding
            .causes
            .members()
            .split_first()
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        let player = first
            .related_player
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        // Setup gives every admitted seat one life total. An invented seat cannot
        // become a legitimate former participant when checking a later payment.
        if self.life_total(player).is_none()
            || rest
                .iter()
                .any(|cause| cause.related_player != Some(player))
            || matches!(binding.causes.key(), crate::occurrence::TriggerCauseKey::Player(seat) if seat != player)
        {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        Ok(player)
    }

    fn triggering_attacker_controller(&self) -> Result<SeatId, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let binding = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let [member] = binding.causes.members() else {
            return Err(EffectError::InconsistentProgram);
        };
        let attacker = match &member.related {
            crate::occurrence::TriggerRelated::Combatant(id) => *id,
            crate::occurrence::TriggerRelated::AttackGroup { creatures, .. } => {
                let [id] = creatures.as_slice() else {
                    return Err(EffectError::InconsistentProgram);
                };
                *id
            }
            _ => return Err(EffectError::InconsistentProgram),
        };
        self.current_characteristics(attacker)?
            .filter(|p| p.zone == ObjectZone::Battlefield)
            .and_then(|p| p.controller)
            .or_else(|| {
                self.departed_damage_sources
                    .get(&attacker)
                    .and_then(|last| last.object.controller())
            })
            .ok_or(EffectError::InvalidResolvingPlayer)
    }

    pub(super) fn resolving_player(&self, role: ResolvingPlayer) -> Result<SeatId, EffectError> {
        self.resolving_player_at(role, None)
    }

    pub(super) fn resolving_player_at(
        &self,
        role: ResolvingPlayer,
        selection_cursor: Option<&ResolutionCursor>,
    ) -> Result<SeatId, EffectError> {
        let player = self.resolving_player_identity_at(role, selection_cursor)?;
        if !self.window.participants().contains(&player) {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        Ok(player)
    }

    /// Resolve the original subject independently of whether they can act now.
    pub(super) fn resolving_player_identity_at(
        &self,
        role: ResolvingPlayer,
        selection_cursor: Option<&ResolutionCursor>,
    ) -> Result<SeatId, EffectError> {
        if role == ResolvingPlayer::LoopPlayer
            && let Some(seat) = selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.results.loop_player)
        {
            return Ok(seat);
        }
        let index = selection_cursor
            .map(|cursor| cursor.instruction)
            .or_else(|| self.instruction_index());
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        let player = match role {
            ResolvingPlayer::Controller => entry.controller(),
            ResolvingPlayer::DestructionTargetController => selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.results.destruction_target_controller)
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::ExiledTargetController => {
                selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .and_then(|cursor| cursor.exiled_target.as_ref())
                    .ok_or(EffectError::InvalidResolvingPlayer)?
                    .controller
            }
            ResolvingPlayer::TargetPlayer => {
                let bound = self.instruction_target_at(entry, index)?;
                let TargetRef::Player(player) = bound.choice().target else {
                    return Err(EffectError::InvalidResolvingPlayer);
                };
                player
            }
            ResolvingPlayer::UniqueRelatedPlayer => self.captured_related_player()?,
            ResolvingPlayer::TriggeringAttackerController => {
                self.triggering_attacker_controller()?
            }
            ResolvingPlayer::HighestEntrantController => self
                .highest_entrant_controller()?
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::CombatDamageSourceController => self
                .combat_damage_source_controller()?
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::TargetSpellController => {
                let bound = self.instruction_target_at(entry, index)?;
                let TargetRef::Stack(target) = bound.choice().target else {
                    return Err(EffectError::InvalidResolvingPlayer);
                };
                self.window
                    .entries()
                    .iter()
                    .find(|candidate| candidate.id() == target)
                    .map(crate::stack_window::StackEntry::controller)
                    .or_else(|| {
                        selection_cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|cursor| cursor.results.countered_spell_controller)
                            .filter(|(id, _)| *id == target)
                            .map(|(_, controller)| controller)
                    })
                    .ok_or(EffectError::InvalidResolvingPlayer)?
            }
            ResolvingPlayer::TargetController => {
                let bound = self.instruction_target_at(entry, index)?;
                match bound.choice().target {
                    TargetRef::Player(player) => player,
                    TargetRef::Object(id) => {
                        self.evaluated_characteristics()?
                            .get(id)
                            .and_then(|view| view.controller)
                            .or_else(|| {
                                selection_cursor
                                    .or_else(|| self.resolution_cursor())
                                    .and_then(|cursor| {
                                        cursor
                                            .results
                                            .destruction_target_controller
                                            .or_else(|| {
                                                cursor.exiled_target.as_ref().map(|t| t.controller)
                                            })
                                            .or_else(|| {
                                                cursor.results.target_lki.get(&id).and_then(|lki| {
                                                    lki.controller.or(Some(lki.owner))
                                                })
                                            })
                                    })
                            })
                            .or_else(|| self.window.cards().get(id).map(GameObject::owner))
                            .ok_or(EffectError::InvalidResolvingPlayer)?
                    }
                    TargetRef::Stack(target) => self
                        .window
                        .entries()
                        .iter()
                        .find(|candidate| candidate.id() == target)
                        .map(crate::stack_window::StackEntry::controller)
                        .or_else(|| {
                            selection_cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|cursor| cursor.results.countered_spell_controller)
                                .filter(|(id, _)| *id == target)
                                .map(|(_, controller)| controller)
                        })
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                }
            }
            ResolvingPlayer::TargetOwner => {
                let bound = self.instruction_target_at(entry, index)?;
                match bound.choice().target {
                    TargetRef::Object(id) => self
                        .window
                        .cards()
                        .get(id)
                        .map(GameObject::owner)
                        .or_else(|| {
                            selection_cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|cursor| cursor.results.target_lki.get(&id))
                                .map(|lki| lki.owner)
                        })
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    TargetRef::Stack(target) => self
                        .window
                        .entries()
                        .iter()
                        .find(|candidate| candidate.id() == target)
                        .map(crate::stack_window::StackEntry::controller)
                        .or_else(|| {
                            selection_cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|cursor| cursor.results.countered_spell_controller)
                                .filter(|(id, _)| *id == target)
                                .map(|(_, controller)| controller)
                        })
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    TargetRef::Player(player) => player,
                }
            }
            ResolvingPlayer::ActivePlayer => self.effective_active_player(selection_cursor),
            ResolvingPlayer::ChallengeDeck => self
                .characteristics
                .challenge_deck_seat
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::PersonOutsideTheGame => self
                .characteristics
                .tabletop_external_chooser_seat
                .unwrap_or_else(|| entry.controller()),
            ResolvingPlayer::GiftRecipient => entry
                .cast_summary()
                .gift_recipient
                .or_else(|| {
                    let src = match entry.kind() {
                        StackKind::CardSpell(id) => Some(*id),
                        StackKind::TriggeredAbility { source }
                        | StackKind::ActivatedAbility { source } => Some(source.id()),
                        StackKind::SpellCopy { .. } => self.window.spell_object(entry),
                        _ => None,
                    }?;
                    self.characteristics
                        .cast_summaries
                        .get(&src)
                        .and_then(|s| s.gift_recipient)
                })
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::EnchantedPlayer | ResolvingPlayer::AttachedHostController => {
                let src = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source, .. } => source.id(),
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                };
                match self.attachment_host_for_ability(src) {
                    Some(TargetRef::Player(seat)) => seat,
                    Some(TargetRef::Object(host)) => self
                        .evaluated_characteristics()?
                        .get(host)
                        .and_then(|view| view.controller)
                        .or_else(|| self.window.cards().get(host).map(GameObject::owner))
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    _ => {
                        // Fall back to captured trigger attachment LKI when source left battlefield.
                        let lki_host = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.source.attached_to);
                        match lki_host {
                            Some(TargetRef::Player(seat)) => seat,
                            Some(TargetRef::Object(host)) => self
                                .evaluated_characteristics()?
                                .get(host)
                                .and_then(|view| view.controller)
                                .or_else(|| self.window.cards().get(host).map(GameObject::owner))
                                .ok_or(EffectError::InvalidResolvingPlayer)?,
                            _ => return Err(EffectError::InvalidResolvingPlayer),
                        }
                    }
                }
            }
            ResolvingPlayer::TriggerSubjectController => {
                let binding = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let member = binding
                    .causes
                    .members()
                    .first()
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let from_related = match &member.related {
                    crate::occurrence::TriggerRelated::ZoneChange { before, after } => {
                        if before.object.zone() == ObjectZone::Battlefield
                            && after.object.zone() != ObjectZone::Battlefield
                        {
                            before.object.controller().or(Some(before.object.owner()))
                        } else {
                            after
                                .object
                                .controller()
                                .or_else(|| before.object.controller())
                                .or(Some(after.object.owner()))
                        }
                    }
                    crate::occurrence::TriggerRelated::StatusChange(sc) => {
                        sc.after.controller().or_else(|| sc.before.controller())
                    }
                    crate::occurrence::TriggerRelated::TokenCreated { creator, after } => {
                        after.object.controller().or(Some(*creator))
                    }
                    crate::occurrence::TriggerRelated::Discard { player, .. } => Some(*player),
                    crate::occurrence::TriggerRelated::SpellCast(cast) => Some(cast.controller()),
                    crate::occurrence::TriggerRelated::CardDrawn { player, .. }
                    | crate::occurrence::TriggerRelated::PlayerLost(player) => Some(*player),
                    _ => None,
                };
                if let Some(seat) = from_related {
                    seat
                } else if let Some(subject_id) = member.subject_object_id() {
                    self.evaluated_characteristics()?
                        .get(subject_id)
                        .and_then(|view| view.controller)
                        .or_else(|| self.window.cards().get(subject_id).map(GameObject::owner))
                        .or(member.related_player)
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                } else {
                    member
                        .related_player
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                }
            }
            ResolvingPlayer::TriggerSubjectOwner => {
                let binding = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let member = binding
                    .causes
                    .members()
                    .first()
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let from_related = match &member.related {
                    crate::occurrence::TriggerRelated::ZoneChange { before, .. } => {
                        Some(before.object.owner())
                    }
                    crate::occurrence::TriggerRelated::StatusChange(sc) => Some(sc.after.owner()),
                    crate::occurrence::TriggerRelated::TokenCreated { after, .. } => {
                        Some(after.object.owner())
                    }
                    crate::occurrence::TriggerRelated::Discard { before, .. } => {
                        Some(before.object.owner())
                    }
                    crate::occurrence::TriggerRelated::SpellCast(cast) => {
                        Some(cast.spell().object.owner())
                    }
                    _ => None,
                };
                if let Some(seat) = from_related {
                    seat
                } else if let Some(subject_id) = member.subject_object_id() {
                    self.window
                        .cards()
                        .get(subject_id)
                        .map(GameObject::owner)
                        .or(member.related_player)
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                } else {
                    member
                        .related_player
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                }
            }
            ResolvingPlayer::SourceChosenPlayer => {
                let src = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source, .. } => source.id(),
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                };
                self.characteristics
                    .entry_player_choices
                    .get(&src)
                    .copied()
                    .or_else(|| match self.entry_choices.get(&src) {
                        Some(crate::land::EntryChoice::Opponent(seat)) => Some(*seat),
                        _ => None,
                    })
                    .ok_or(EffectError::InvalidResolvingPlayer)?
            }
            ResolvingPlayer::DefendingPlayer => {
                if let Some(chosen) = selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .and_then(|c| c.chosen_defending_player)
                {
                    chosen
                } else if let Some(defender) = self
                    .eligible_defending_players_for_entry(entry)
                    .into_iter()
                    .next()
                {
                    defender
                } else {
                    self.resolving_player_identity_at(
                        ResolvingPlayer::UniqueRelatedPlayer,
                        selection_cursor,
                    )?
                }
            }
            ResolvingPlayer::ChosenPlayer => selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.chosen_opponent)
                .or_else(|| {
                    let src = match entry.kind() {
                        StackKind::ActivatedAbility { source, .. }
                        | StackKind::TriggeredAbility { source, .. } => source.id(),
                        _ => return None,
                    };
                    self.characteristics.entry_player_choices.get(&src).copied()
                })
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::LoopPlayer => selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.results.loop_player)
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::RandomOpponent => {
                let opponents = self.opponents_of(entry.controller())?;
                if opponents.is_empty() {
                    return Err(EffectError::InvalidResolvingPlayer);
                }
                let pick = if opponents.len() == 1 {
                    0
                } else {
                    let mut h = self.revision
                        ^ u64::from(entry.controller().0).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ u64::try_from(self.window.entries().len())
                            .unwrap_or(0)
                            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
                        ^ u64::try_from(index.unwrap_or(0))
                            .unwrap_or(0)
                            .wrapping_mul(0x94D0_49BB_1331_11EB);
                    h ^= h >> 30;
                    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    h ^= h >> 27;
                    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
                    h ^= h >> 31;
                    let denom = u64::try_from(opponents.len()).unwrap_or(1);
                    usize::try_from(h % denom).unwrap_or(0)
                };
                opponents[pick]
            }
            ResolvingPlayer::SourceOwner => match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    source.owner()
                }
                StackKind::CardSpell(id) => self
                    .window
                    .cards()
                    .get(*id)
                    .map(GameObject::owner)
                    .unwrap_or_else(|| entry.controller()),
                _ => self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .map(|t| t.source.object.owner())
                    .unwrap_or_else(|| entry.controller()),
            },
            ResolvingPlayer::SourceController => match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    self.evaluated_characteristics()?
                        .get(source.id())
                        .and_then(|v| v.controller)
                        .unwrap_or_else(|| entry.controller())
                }
                _ => entry.controller(),
            },
            ResolvingPlayer::BoundObjectOwner(binding) => {
                let env = selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .map(|cursor| &cursor.env)
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                match env.get(binding) {
                    Some(crate::toolbox::ExecValue::Objects(ids)) => ids
                        .first()
                        .and_then(|id| self.window.cards().get(*id).map(GameObject::owner))
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    Some(crate::toolbox::ExecValue::ObjectSnapshots(snaps)) => snaps
                        .first()
                        .map(|s| s.owner)
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                }
            }
            ResolvingPlayer::BoundObjectController(binding) => {
                let env = selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .map(|cursor| &cursor.env)
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                match env.get(binding) {
                    Some(crate::toolbox::ExecValue::Objects(ids)) => {
                        let id = *ids.first().ok_or(EffectError::InvalidResolvingPlayer)?;
                        let eval = self.evaluated_characteristics()?;
                        eval.get(id)
                            .and_then(|c| c.controller)
                            .or_else(|| self.window.cards().get(id).map(GameObject::owner))
                            .ok_or(EffectError::InvalidResolvingPlayer)?
                    }
                    Some(crate::toolbox::ExecValue::ObjectSnapshots(snaps)) => snaps
                        .first()
                        .map(|s| s.controller)
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                }
            }
        };
        if !self.window.original_participants().contains(&player) {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        Ok(player)
    }

    fn optional_instruction(&self, cursor: &ResolutionCursor) -> Result<&Instruction, EffectError> {
        self.payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|body| body.get(cursor.instruction))
            .ok_or(EffectError::InconsistentProgram)
    }

    fn optional_following_instruction(
        &self,
        cursor: &ResolutionCursor,
    ) -> Result<&Instruction, EffectError> {
        let body = self
            .payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .ok_or(EffectError::InconsistentProgram)?;
        let start = cursor
            .instruction
            .checked_add(1)
            .ok_or(EffectError::InconsistentProgram)?;
        let count = match body.get(cursor.instruction) {
            Some(Instruction::OptionalSequence { instructions, .. }) => *instructions,
            _ => 1,
        };
        let end = start
            .checked_add(count)
            .ok_or(EffectError::InconsistentProgram)?;
        let window = body
            .get(start..end)
            .ok_or(EffectError::InconsistentProgram)?;
        // Skip leading setup BindEnv instructions (e.g. ok = false before Cost::Or / Forage)
        // so availability checks inspect the actual optional action.
        window
            .iter()
            .find(|op| !matches!(op, Instruction::BindEnv { .. }))
            .or_else(|| window.first())
            .ok_or(EffectError::InconsistentProgram)
    }

    fn skip_unpayable_optional_after_departure(&mut self) -> Result<(), EffectError> {
        let Some(PendingWork::OptionalEffect(work)) = &self.pending_work else {
            return Ok(());
        };
        if self.window.participants().contains(&work.chooser) {
            return Ok(());
        }
        let count = match self.optional_instruction(&work.cursor)? {
            Instruction::OptionalSequence { instructions, .. } => *instructions,
            _ => return Err(EffectError::WrongPhase),
        };
        if work.options.contains(&OptionalEffectChoice::Take) {
            let controller = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .controller();
            let next_instr = self.optional_following_instruction(&work.cursor)?;
            let is_payment = matches!(
                next_instr,
                Instruction::AdjustLife(spec) if matches!(spec.op, crate::toolbox::LifeOp::Pay(_))
            ) || matches!(
                next_instr,
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::PlayerMutation::Counter { pay: true, .. }
                    )
            );
            let unpaid_cost = is_payment && !self.window.participants().contains(&controller);
            if !unpaid_cost {
                return Ok(());
            }
        }
        let Some(PendingWork::OptionalEffect(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        work.cursor.results.last_action_succeeded = false;
        work.cursor.results.last_action_count = Some(0.into());
        let destination = work
            .cursor
            .instruction
            .checked_add(1)
            .and_then(|next| next.checked_add(count))
            .ok_or(EffectError::InconsistentProgram)?;
        self.pending_work = Some(PendingWork::Resolution(work.cursor));
        self.set_instruction(destination)?;
        Ok(())
    }

    fn start_resolution_payment(
        &mut self,
        work: ResolutionPaymentWork,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if self.window.participants().contains(&work.payer) {
            self.pending_work = Some(PendingWork::ResolutionPayment(Box::new(work)));
            Ok(())
        } else {
            self.finish_resolution_payment(work, ResolutionPaymentOutcome::UnpaidDeparted, append)
        }
    }

    pub(super) fn awaiting_departed_payer(&self) -> bool {
        matches!(&self.pending_work, Some(PendingWork::ResolutionPayment(work))
            if !self.window.participants().contains(&work.payer))
    }

    pub(super) fn settle_departed_payer(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        if !self.awaiting_departed_payer() {
            return Ok(false);
        }
        let Some(PendingWork::ResolutionPayment(work)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionPaymentFrame);
        };
        self.finish_resolution_payment(*work, ResolutionPaymentOutcome::UnpaidDeparted, append)?;
        Ok(true)
    }

    /// Distinct eligible defending players for `entry` under CR 508.5 / 508.5a / 802.2a.
    /// Returns a singleton when the source, trigger cause, attached permanent, or target
    /// unambiguously identifies one defending player, or multiple seats in APNAP order when
    /// multiple defending players are eligible and the ability's controller must choose one.
    pub(super) fn eligible_defending_players_for_entry(
        &self,
        entry: &crate::stack_window::StackEntry,
    ) -> Vec<SeatId> {
        let src_opt = match entry.kind() {
            StackKind::ActivatedAbility { source, .. }
            | StackKind::TriggeredAbility { source, .. } => Some(source.id()),
            _ => None,
        };
        let combat_ref = self.combat.as_ref();
        let combat_defender_for_object = |id: ObjectId| -> Option<SeatId> {
            let combat = combat_ref?;
            combat.last_known_defender(id).or_else(|| {
                combat
                    .last_known_blocker_attacker(id)
                    .and_then(|attacker| combat.last_known_defender(attacker))
            })
        };
        let defender_for_attacked_ref = |attacked: TargetRef| -> Option<SeatId> {
            match attacked {
                TargetRef::Player(seat) => Some(seat),
                TargetRef::Object(obj) => self
                    .characteristics
                    .battle_protectors
                    .get(&obj)
                    .copied()
                    .or_else(|| {
                        self.evaluated_characteristics()
                            .ok()?
                            .get(obj)
                            .and_then(|p| p.controller)
                    }),
                TargetRef::Stack(_) => None,
            }
        };
        let order_dedup = |raw: Vec<SeatId>| -> Vec<SeatId> {
            if raw.is_empty() {
                return raw;
            }
            let mut ordered: Vec<SeatId> = self
                .window
                .apnap_players()
                .ok()
                .map(|iter| iter.filter(|seat| raw.contains(seat)).collect())
                .unwrap_or_default();
            if ordered.is_empty() {
                for seat in raw {
                    if !ordered.contains(&seat) {
                        ordered.push(seat);
                    }
                }
            }
            ordered
        };

        if let Some(def) = src_opt.and_then(combat_defender_for_object) {
            return vec![def];
        }
        if let Some(trigger) = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
        {
            let mut from_combat = Vec::new();
            for member in trigger.causes.members() {
                match &member.related {
                    crate::occurrence::TriggerRelated::Combatant(id)
                    | crate::occurrence::TriggerRelated::AttackedAlone(id)
                    | crate::occurrence::TriggerRelated::SubtypeCombatDamage {
                        creature: id, ..
                    }
                    | crate::occurrence::TriggerRelated::AttachedCreatureDamaged {
                        creature: id,
                        ..
                    } => {
                        if let Some(def) = combat_defender_for_object(*id) {
                            from_combat.push(def);
                        }
                    }
                    crate::occurrence::TriggerRelated::AttackGroup { creatures, .. } => {
                        for id in creatures {
                            if let Some(def) = combat_defender_for_object(*id) {
                                from_combat.push(def);
                            }
                        }
                    }
                    _ => {}
                }
            }
            let ordered = order_dedup(from_combat);
            if !ordered.is_empty() {
                return ordered;
            }
            let mut from_post_combat = Vec::new();
            for member in trigger.causes.members() {
                if let crate::occurrence::TriggerRelated::AttackGroup { attacked, .. } =
                    member.related
                    && let Some(def) = defender_for_attacked_ref(attacked)
                {
                    from_post_combat.push(def);
                }
            }
            let ordered = order_dedup(from_post_combat);
            if !ordered.is_empty() {
                return ordered;
            }
        }
        if let Some(def) = src_opt.and_then(|src| {
            let host = match self.evaluated_characteristics().ok()?.get(src)?.attached_to {
                Some(TargetRef::Object(id)) => id,
                _ => return None,
            };
            combat_defender_for_object(host)
        }) {
            return vec![def];
        }
        let from_targets: Vec<SeatId> = entry
            .targets()
            .targets()
            .iter()
            .filter_map(|bound| {
                let TargetRef::Object(id) = bound.choice().target else {
                    return None;
                };
                combat_defender_for_object(id)
            })
            .collect();
        let ordered = order_dedup(from_targets);
        if !ordered.is_empty() {
            return ordered;
        }
        if let Some(combat) = combat_ref {
            let all: Vec<SeatId> = combat.attackers().map(|a| a.defender()).collect();
            return order_dedup(all);
        }
        Vec::new()
    }

    /// Effective active player for an effect that refers to "the active player" (CR 805.9):
    /// uses the controller's chosen active teammate when resolved in a shared-team-turns game,
    /// falling back to `self.window.active_player()`.
    pub(super) fn effective_active_player(
        &self,
        selection_cursor: Option<&ResolutionCursor>,
    ) -> SeatId {
        selection_cursor
            .or_else(|| self.resolution_cursor())
            .and_then(|c| c.chosen_active_player)
            .unwrap_or_else(|| self.window.active_player())
    }

    pub(super) fn instruction_references_defending_player(instruction: &Instruction) -> bool {
        Self::instruction_references_resolving_player(instruction, ResolvingPlayer::DefendingPlayer)
    }

    pub(super) fn instruction_references_active_player(instruction: &Instruction) -> bool {
        Self::instruction_references_resolving_player(instruction, ResolvingPlayer::ActivePlayer)
    }

    fn instruction_references_resolving_player(
        instruction: &Instruction,
        role: ResolvingPlayer,
    ) -> bool {
        let is_role = |r: ResolvingPlayer| r == role;
        let damage_amount_uses = |amt: &crate::program::DamageAmountSpec| -> bool {
            match amt {
                crate::program::DamageAmountSpec::Expr(e)
                | crate::program::DamageAmountSpec::HalfUnits(e)
                | crate::program::DamageAmountSpec::PiUnits(e) => {
                    e.references_resolving_player(role)
                }
                _ => false,
            }
        };
        fn damage_target_uses(
            dt: &crate::toolbox::DamageTargetQuery,
            role: ResolvingPlayer,
        ) -> bool {
            use crate::toolbox::DamageTargetQuery;
            match dt {
                DamageTargetQuery::Objects(q) => q.references_resolving_player(role),
                DamageTargetQuery::Players(p) => p.references_resolving_player(role),
                DamageTargetQuery::Both { objects, players } => {
                    objects.references_resolving_player(role)
                        || players.references_resolving_player(role)
                }
                DamageTargetQuery::ExcessToController { inner, .. } => {
                    damage_target_uses(inner, role)
                }
                DamageTargetQuery::Fight { first, second }
                | DamageTargetQuery::FightPairwise { first, second } => {
                    first.references_resolving_player(role)
                        || second.references_resolving_player(role)
                }
                DamageTargetQuery::DividedEvenly { objects, total } => {
                    objects.references_resolving_player(role)
                        || total.references_resolving_player(role)
                }
                DamageTargetQuery::DividedAmong {
                    objects,
                    chooser,
                    total,
                } => {
                    objects.references_resolving_player(role)
                        || chooser.references_resolving_player(role)
                        || total.references_resolving_player(role)
                }
                DamageTargetQuery::Divided { total, .. } => total.references_resolving_player(role),
                DamageTargetQuery::Relative(rel) => match rel.as_ref() {
                    crate::program::DamageRecipientsRef::Group(
                        crate::program::DamageGroup::AffectedPlayers(
                            crate::program::AffectedPlayers::One(r)
                            | crate::program::AffectedPlayers::OpponentsOf(r)
                            | crate::program::AffectedPlayers::EachPlayerExcept(r),
                        ),
                    ) => *r == role,
                    crate::program::DamageRecipientsRef::Group(
                        crate::program::DamageGroup::Filtered(f),
                    ) => f.has_resolving_player_role(role),
                    crate::program::DamageRecipientsRef::Group(
                        crate::program::DamageGroup::FilteredAndPlayers { filter, players },
                    ) => {
                        filter.has_resolving_player_role(role)
                            || matches!(
                                players,
                                crate::program::AffectedPlayers::One(r)
                                    | crate::program::AffectedPlayers::OpponentsOf(r)
                                    | crate::program::AffectedPlayers::EachPlayerExcept(r)
                                    if *r == role
                            )
                    }
                    _ => false,
                },
                _ => false,
            }
        }
        let zone_selection_uses = |sel: &crate::toolbox::ZoneSelection| -> bool {
            match sel {
                crate::toolbox::ZoneSelection::All => false,
                crate::toolbox::ZoneSelection::Random { count, chooser } => {
                    count.references_resolving_player(role)
                        || chooser.references_resolving_player(role)
                }
                crate::toolbox::ZoneSelection::Prompt {
                    chooser, min, max, ..
                } => {
                    chooser.references_resolving_player(role)
                        || min.references_resolving_player(role)
                        || max.references_resolving_player(role)
                }
            }
        };
        match instruction {
            Instruction::AdjustLife(spec) => {
                spec.players.references_resolving_player(role)
                    || match &spec.op {
                        crate::toolbox::LifeOp::Gain(e)
                        | crate::toolbox::LifeOp::Lose(e)
                        | crate::toolbox::LifeOp::GainHalfUnits(e)
                        | crate::toolbox::LifeOp::LoseHalfUnits(e)
                        | crate::toolbox::LifeOp::Set(e)
                        | crate::toolbox::LifeOp::Pay(e) => e.references_resolving_player(role),
                        crate::toolbox::LifeOp::Drain {
                            amount, gain_to, ..
                        } => {
                            amount.references_resolving_player(role)
                                || gain_to.references_resolving_player(role)
                        }
                        crate::toolbox::LifeOp::ExchangeTotals { other } => {
                            other.references_resolving_player(role)
                        }
                        crate::toolbox::LifeOp::ExchangeWithStat { object, .. } => {
                            object.references_resolving_player(role)
                        }
                        crate::toolbox::LifeOp::LoseHalf { .. }
                        | crate::toolbox::LifeOp::RedistributeTotals { .. } => false,
                    }
            }
            Instruction::DrawCards(spec) => {
                spec.players.references_resolving_player(role)
                    || spec.amount.references_resolving_player(role)
                    || spec
                        .library_owner
                        .as_ref()
                        .is_some_and(|p| p.references_resolving_player(role))
            }
            Instruction::DealDamage(spec) => {
                damage_target_uses(&spec.recipients, role)
                    || damage_amount_uses(&spec.amount)
                    || match &spec.source {
                        crate::toolbox::DamageSourceQuery::Objects(q) => {
                            q.references_resolving_player(role)
                        }
                        _ => false,
                    }
            }
            Instruction::ZoneOp(spec) => {
                spec.source.references_resolving_player(role)
                    || zone_selection_uses(&spec.selection)
                    || match &spec.destination {
                        crate::toolbox::ZoneDest::Battlefield {
                            controller,
                            entering_counters,
                            attach_to,
                            ..
                        } => {
                            matches!(
                                controller,
                                crate::toolbox::ZoneController::Player(c)
                                    if c.references_resolving_player(role)
                            ) || entering_counters
                                .iter()
                                .any(|(_, expr)| expr.references_resolving_player(role))
                                || attach_to
                                    .as_deref()
                                    .is_some_and(|q| q.references_resolving_player(role))
                        }
                        crate::toolbox::ZoneDest::Exile { viewer, .. } => viewer
                            .as_ref()
                            .is_some_and(|v| v.references_resolving_player(role)),
                        crate::toolbox::ZoneDest::ExileOnResolve { on_exiled } => {
                            on_exiled.as_ref().is_some_and(|b| {
                                b.instructions.iter().any(|i| {
                                    Self::instruction_references_resolving_player(i, role)
                                })
                            })
                        }
                        crate::toolbox::ZoneDest::Library { position } => match position {
                            crate::toolbox::LibraryOrderPos::NthFromTop(expr) => {
                                expr.references_resolving_player(role)
                            }
                            crate::toolbox::LibraryOrderPos::ChoiceTopOrBottom { chooser } => {
                                chooser.references_resolving_player(role)
                            }
                            _ => false,
                        },
                        crate::toolbox::ZoneDest::LookOnly { viewer } => {
                            viewer.references_resolving_player(role)
                        }
                        crate::toolbox::ZoneDest::SwapZones { other } => {
                            other.references_resolving_player(role)
                        }
                        _ => false,
                    }
            }
            Instruction::MutateObject(spec) => {
                spec.source.references_resolving_player(role)
                    || zone_selection_uses(&spec.selection)
                    || match &spec.op {
                        crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Add { amount, .. }
                            | crate::toolbox::CounterOp::Remove { amount, .. },
                        ) => amount.references_resolving_player(role),
                        crate::toolbox::ObjectMutation::Goad { by, .. } => {
                            by.references_resolving_player(role)
                        }
                        crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToPlayer { player },
                        ) => player.references_resolving_player(role),
                        crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToObject { host, .. },
                        ) => host.references_resolving_player(role),
                        _ => false,
                    }
            }
            Instruction::MutatePlayer(spec) => {
                spec.players.references_resolving_player(role)
                    || match &spec.op {
                        crate::toolbox::PlayerMutation::Counter { amount, .. }
                        | crate::toolbox::PlayerMutation::LibraryTop(
                            crate::toolbox::LibraryTopAction::Scry(amount)
                            | crate::toolbox::LibraryTopAction::Surveil(amount)
                            | crate::toolbox::LibraryTopAction::Mill(amount)
                            | crate::toolbox::LibraryTopAction::ManifestTop(amount),
                        )
                        | crate::toolbox::PlayerMutation::KeywordAction(
                            crate::toolbox::PlayerKeywordAction::Incubate { count: amount }
                            | crate::toolbox::PlayerKeywordAction::Blight { amount }
                            | crate::toolbox::PlayerKeywordAction::CollectEvidence {
                                minimum: amount,
                            }
                            | crate::toolbox::PlayerKeywordAction::Amass { amount, .. },
                        ) => amount.references_resolving_player(role),
                        crate::toolbox::PlayerMutation::Behold { filter, .. } => {
                            filter.has_resolving_player_role(role)
                        }
                        crate::toolbox::PlayerMutation::StealPhaseNextTurn {
                            target_player,
                            ..
                        } => target_player.references_resolving_player(role),
                        _ => false,
                    }
            }
            Instruction::ApplyContinuous(spec) => {
                spec.selector
                    .as_ref()
                    .is_some_and(|q| q.references_resolving_player(role))
                    || match &spec.duration {
                        crate::characteristics::ResolvedDuration::UntilPlayerSelectorNextTurn(
                            p,
                        )
                        | crate::characteristics::ResolvedDuration::DuringPlayerSelectorNextTurn(
                            p,
                        ) => p.references_resolving_player(role),
                        crate::characteristics::ResolvedDuration::WhileCondition(cond) => {
                            cond.left.references_resolving_player(role)
                                || cond.right.references_resolving_player(role)
                        }
                        _ => false,
                    }
                    || spec
                        .condition
                        .as_ref()
                        .is_some_and(|c| c.references_resolving_player(role))
                    || spec
                        .as_emblem
                        .as_ref()
                        .is_some_and(|p| p.references_resolving_player(role))
                    || match &spec.payload {
                        crate::toolbox::ContinuousPayload::ResolvedParts(parts) => {
                            parts.0.iter().any(|part| match part {
                                crate::characteristics::ResolvedPartSpec::ModifyPTExpr {
                                    power,
                                    toughness,
                                }
                                | crate::characteristics::ResolvedPartSpec::SetPTExpr {
                                    power,
                                    toughness,
                                } => {
                                    power.references_resolving_player(role)
                                        || toughness.references_resolving_player(role)
                                }
                                crate::characteristics::ResolvedPartSpec::SetPower(expr)
                                | crate::characteristics::ResolvedPartSpec::SetToughness(expr) => {
                                    expr.references_resolving_player(role)
                                }
                                crate::characteristics::ResolvedPartSpec::InheritAbilitiesFrom {
                                    donor,
                                    ..
                                } => donor.references_resolving_player(role),
                                crate::characteristics::ResolvedPartSpec::DynamicProtection(
                                    crate::characteristics::DynamicProtectionKind::ColorsOf(query),
                                ) => query.references_resolving_player(role),
                                crate::characteristics::ResolvedPartSpec::CannotAttackResolvingPlayer(
                                    rp,
                                ) => is_role(*rp),
                                _ => false,
                            })
                        }
                        crate::toolbox::ContinuousPayload::DynamicBoost {
                            power,
                            toughness,
                            ..
                        } => {
                            power.references_resolving_player(role)
                                || toughness.references_resolving_player(role)
                        }
                        crate::toolbox::ContinuousPayload::PlayPermission { player, .. }
                        | crate::toolbox::ContinuousPayload::SkipStep { player, .. } => {
                            player.references_resolving_player(role)
                        }
                        crate::toolbox::ContinuousPayload::SkipTurns { player, count } => {
                            player.references_resolving_player(role)
                                || count.references_resolving_player(role)
                        }
                        crate::toolbox::ContinuousPayload::ChosenColorProtection {
                            recipients: crate::program::ProtectionRecipients::Matching(f),
                        } => f.has_resolving_player_role(role),
                        crate::toolbox::ContinuousPayload::TemporaryRule(rule) => {
                            rule.references_resolving_player(role)
                        }
                        _ => false,
                    }
            }
            Instruction::PromptChoice(spec) => {
                spec.chooser.references_resolving_player(role)
                    || match &spec.domain {
                        crate::toolbox::PromptDomain::Objects {
                            query,
                            min,
                            max,
                            max_total_power,
                            min_total_power,
                            ..
                        } => {
                            query.references_resolving_player(role)
                                || min.references_resolving_player(role)
                                || max.references_resolving_player(role)
                                || max_total_power
                                    .as_deref()
                                    .is_some_and(|e| e.references_resolving_player(role))
                                || min_total_power
                                    .as_deref()
                                    .is_some_and(|e| e.references_resolving_player(role))
                        }
                        crate::toolbox::PromptDomain::Partition { query, .. }
                        | crate::toolbox::PromptDomain::CounterKindOn { query } => {
                            query.references_resolving_player(role)
                        }
                        crate::toolbox::PromptDomain::Players { selector, .. } => {
                            selector.references_resolving_player(role)
                        }
                        crate::toolbox::PromptDomain::CardName { filter, .. } => filter.as_ref()
                            .and_then(|f| f.mana_value.as_ref())
                            .is_some_and(|v| v.references_resolving_player(role)),
                        crate::toolbox::PromptDomain::Number { min, max } => {
                            min.references_resolving_player(role)
                                || max.references_resolving_player(role)
                        }
                        crate::toolbox::PromptDomain::ManaPayment {
                            extra_generic,
                            snow_required,
                            from_object,
                            scaled_mana,
                            ..
                        } => {
                            extra_generic.references_resolving_player(role)
                                || snow_required
                                    .as_deref()
                                    .is_some_and(|e| e.references_resolving_player(role))
                                || from_object
                                    .as_ref()
                                    .is_some_and(|q| q.references_resolving_player(role))
                                || scaled_mana
                                    .as_ref()
                                    .is_some_and(|(_, expr)| expr.references_resolving_player(role))
                        }
                        crate::toolbox::PromptDomain::SnowManaPayment { amount, .. } => {
                            amount.references_resolving_player(role)
                        }
                        crate::toolbox::PromptDomain::AttackedDefenders {
                            attacker_controller,
                        } => attacker_controller.references_resolving_player(role),
                        crate::toolbox::PromptDomain::YesNo { against, .. } => against
                            .as_ref()
                            .is_some_and(|p| p.references_resolving_player(role)),
                        _ => false,
                    }
                    || spec.option_branches.iter().any(|b| {
                        b.instructions
                            .iter()
                            .any(|i| Self::instruction_references_resolving_player(i, role))
                    })
            }
            Instruction::BranchCondition { condition, .. } => {
                condition.references_resolving_player(role)
            }
            Instruction::SearchLibrary { filter } => {
                is_role(filter.searcher)
                    || matches!(
                        filter.source,
                        crate::program::SearchSource::MultiZone { owner, .. } if is_role(owner)
                    )
                    || matches!(
                        &filter.count,
                        crate::program::SearchCount::UpToExpr(e)
                            | crate::program::SearchCount::ExactExpr(e)
                            if e.references_resolving_player(role)
                    )
                    || matches!(
                        &filter.matcher,
                        crate::program::SearchCardMatcher::Filtered(f)
                            if f.has_resolving_player_role(role)
                    )
            }
            Instruction::CreateTokens { creations } => creations.iter().any(|c| {
                matches!(
                    c.recipients,
                    crate::token::TokenRecipients::Player(r) if is_role(r)
                ) || matches!(
                    c.attacking_defender,
                    Some(
                        crate::token::AttackingDefenderScope::Player(r)
                            | crate::token::AttackingDefenderScope::PlayerOrTheirPlaneswalker(r)
                    ) if is_role(r)
                ) || c.amount.references_resolving_player(role)
                    || match &c.base_size {
                        Some(crate::token::TokenSize::AtCreation(e)) => {
                            e.references_resolving_player(role)
                        }
                        Some(crate::token::TokenSize::AtCreationPair { power, toughness }) => {
                            power.references_resolving_player(role)
                                || toughness.references_resolving_player(role)
                        }
                        _ => false,
                    }
            }),
            Instruction::OptionalSequence { chooser, .. } => is_role(*chooser),
            Instruction::ForEach { query, body, .. } => {
                query.references_resolving_player(role)
                    || body
                        .instructions
                        .iter()
                        .any(|i| Self::instruction_references_resolving_player(i, role))
            }
            Instruction::ForEachPlayerQuery { selector, body, .. } => {
                selector.references_resolving_player(role)
                    || body
                        .instructions
                        .iter()
                        .any(|i| Self::instruction_references_resolving_player(i, role))
            }
            Instruction::RepeatLoop(spec) => {
                spec.body
                    .instructions
                    .iter()
                    .any(|i| Self::instruction_references_resolving_player(i, role))
                    || spec
                        .count
                        .as_ref()
                        .is_some_and(|e| e.references_resolving_player(role))
                    || spec
                        .continue_if
                        .as_ref()
                        .is_some_and(|c| c.references_resolving_player(role))
                    || spec
                        .optional_repeat_by
                        .as_ref()
                        .is_some_and(|p| p.references_resolving_player(role))
            }
            Instruction::SetObjectTag { query, .. } => query.references_resolving_player(role),
            Instruction::UpdateStateTrack { key, .. } => match key.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => false,
                crate::toolbox::StateTrackScope::Player(p) => p.references_resolving_player(role),
                crate::toolbox::StateTrackScope::Object(q) => q.references_resolving_player(role),
            },
            _ => false,
        }
    }

    /// Keep the original cursor and accepted prefix while rebinding a pending choice.
    pub(super) fn refresh_resolution_choices_after_departure(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let resolving_id = self.window.resolving().map(|entry| entry.id());
        if let Some(PendingWork::Resolution(cursor)) = &mut self.pending_work
            && let Some(frame) = &mut cursor.pending_active_player_choice
        {
            if resolving_id != Some(frame.entry)
                || !self.window.participants().contains(&frame.chooser)
            {
                cursor.pending_active_player_choice = None;
            } else {
                frame.revision = self.revision;
                if let crate::toolbox::ResolvedPromptDomain::Players { candidates, .. } =
                    &mut frame.domain
                {
                    candidates.retain(|seat| self.window.participants().contains(seat));
                    if candidates.len() <= 1 {
                        cursor.chosen_active_player = candidates.first().copied();
                        cursor.pending_active_player_choice = None;
                    }
                }
            }
        }
        if let Some(PendingWork::Resolution(cursor)) = &mut self.pending_work
            && let Some(frame) = &mut cursor.pending_defending_player_choice
        {
            if resolving_id != Some(frame.entry)
                || !self.window.participants().contains(&frame.chooser)
            {
                cursor.pending_defending_player_choice = None;
            } else {
                frame.revision = self.revision;
                if let crate::toolbox::ResolvedPromptDomain::Players { candidates, .. } =
                    &mut frame.domain
                {
                    candidates.retain(|seat| self.window.participants().contains(seat));
                    if candidates.len() <= 1 {
                        cursor.chosen_defending_player = candidates.first().copied();
                        cursor.pending_defending_player_choice = None;
                    }
                }
            }
        }
        if let Some(PendingWork::OptionalEffect(work)) = &self.pending_work {
            if self.window.resolving().map(|entry| entry.id()) != Some(work.cursor.entry) {
                self.pending_work = None;
                return Ok(());
            }
            let general = matches!(
                self.optional_instruction(&work.cursor)?,
                Instruction::OptionalSequence { .. }
            );
            if !general && self.window.participants().contains(&work.chooser) {
                return Ok(());
            }
            if !general {
                return Err(EffectError::WrongPhase);
            }
            let seq_len = match self.optional_instruction(&work.cursor)? {
                Instruction::OptionalSequence { instructions, .. } => *instructions,
                _ => 1,
            };
            let available = self.optional_sequence_available(&work.cursor, seq_len)?;
            let Some(PendingWork::OptionalEffect(work)) = &mut self.pending_work else {
                return Err(EffectError::WrongOptionalEffectFrame);
            };
            work.options = [OptionalEffectChoice::Decline].into();
            if available {
                work.options.insert(OptionalEffectChoice::Take);
            }
            self.skip_unpayable_optional_after_departure()?;
            return Ok(());
        }
        if let Some(PendingWork::ManaColor(work)) = &mut self.pending_work {
            work.frame.revision = self.revision;
            let chooser_alive = self.window.participants().contains(&work.frame.chooser);
            if let ManaParent::Payment(parent) = &work.parent {
                let payment_survives =
                    self.window.resolving().map(|entry| entry.id()) == Some(parent.cursor.entry);
                if !chooser_alive {
                    self.pending_work = payment_survives
                        .then(|| PendingWork::ResolutionPayment(Box::new(parent.clone())));
                } else if !payment_survives {
                    work.parent = ManaParent::Priority;
                }
            } else if !chooser_alive && matches!(work.parent, ManaParent::Priority) {
                self.pending_work = None;
            } else if !chooser_alive {
                return Err(EffectError::WrongPhase);
            }
        }
        if matches!(&self.pending_work, Some(PendingWork::ResolutionPayment(work))
            if self.window.resolving().map(|entry| entry.id()) != Some(work.cursor.entry))
        {
            self.pending_work = None;
        }
        self.settle_departed_payer(append)?;
        Ok(())
    }

    fn optional_query_has_required_count(
        &self,
        controller: SeatId,
        entry: &crate::stack_window::StackEntry,
        query: &crate::toolbox::ObjectQuery,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<bool, EffectError> {
        match query {
            crate::toolbox::ObjectQuery::Take { source, count } => {
                let requested = self.resolve_value_expr_at(controller, count, cursor)?;
                if !requested.is_positive() {
                    return Ok(true);
                }
                let candidates =
                    self.eval_object_query_at(controller, Some(entry), source, cursor)?;
                Ok(RulesInteger::from_usize(candidates.len()) >= requested)
            }
            crate::toolbox::ObjectQuery::Union(parts) => {
                for part in parts {
                    if !self.optional_query_has_required_count(controller, entry, part, cursor)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(true),
        }
    }

    fn is_strict_cost_instruction(op: &Instruction) -> bool {
        matches!(
            op,
            Instruction::PromptChoice(spec) if spec.as_mana_payment_with_selector().is_some()
        ) || matches!(
            op,
            Instruction::AdjustLife(spec) if matches!(spec.op, crate::toolbox::LifeOp::Pay(_))
        ) || matches!(
            op,
            Instruction::ZoneOp(spec) if spec.require_exact_min
        ) || matches!(
            op,
            Instruction::MutateObject(spec)
                if matches!(spec.selection, crate::toolbox::ZoneSelection::Prompt { .. })
                    || matches!(
                        spec.op,
                        crate::toolbox::ObjectMutation::TapState(
                            crate::toolbox::TapStateOp::Set(_) | crate::toolbox::TapStateOp::Exert
                        ) | crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Remove { .. }
                                | crate::toolbox::CounterOp::RemoveExact { .. }
                        )
                    )
        ) || matches!(
            op,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::Counter { pay: true, .. }
                        | crate::toolbox::PlayerMutation::KeywordAction(
                            crate::toolbox::PlayerKeywordAction::CollectEvidence { .. }
                        )
                )
        )
    }

    fn is_compound_cost_slice(
        &self,
        entry: StackEntryId,
        start: usize,
        end: usize,
    ) -> Result<bool, EffectError> {
        let body = self
            .payloads
            .get(&entry)
            .and_then(StackPayload::instructions)
            .ok_or(EffectError::InconsistentProgram)?;
        let slice = body
            .get(start..end)
            .ok_or(EffectError::InconsistentProgram)?;
        Ok(slice.iter().all(|op| {
            matches!(
                op,
                Instruction::BranchCondition { .. } | Instruction::Jump { .. }
            ) || Self::is_strict_cost_instruction(op)
        }))
    }

    fn zone_op_required_min_expr(
        spec: &crate::toolbox::ZoneOpSpec,
    ) -> Option<&crate::program::ValueExpr> {
        match &spec.selection {
            crate::toolbox::ZoneSelection::Prompt { min, .. } => Some(min),
            crate::toolbox::ZoneSelection::Random { count, .. } if spec.require_exact_min => {
                Some(count)
            }
            _ => None,
        }
    }

    fn strip_tapped_from_object_filter(
        filter: &crate::program::ObjectFilter,
    ) -> crate::program::ObjectFilter {
        match *filter {
            crate::program::ObjectFilter::Clause(mut a) => {
                a.tapped = None;
                crate::program::ObjectFilter::Clause(a)
            }
            crate::program::ObjectFilter::Either(mut a, mut b) => {
                a.tapped = None;
                b.tapped = None;
                crate::program::ObjectFilter::Either(a, b)
            }
            crate::program::ObjectFilter::AnyOf { mut clauses, len } => {
                for c in &mut clauses[..usize::from(len)] {
                    c.tapped = None;
                }
                crate::program::ObjectFilter::AnyOf { clauses, len }
            }
        }
    }

    fn strip_tapped_from_object_query(
        query: &crate::toolbox::ObjectQuery,
    ) -> crate::toolbox::ObjectQuery {
        match query {
            crate::toolbox::ObjectQuery::ZoneScan {
                zone,
                filter,
                slice,
            } => crate::toolbox::ObjectQuery::ZoneScan {
                zone: zone.clone(),
                filter: Box::new(Self::strip_tapped_from_object_filter(filter)),
                slice: slice.clone(),
            },
            crate::toolbox::ObjectQuery::Filtered { source, filter } => {
                crate::toolbox::ObjectQuery::Filtered {
                    source: Box::new(Self::strip_tapped_from_object_query(source)),
                    filter: Box::new(Self::strip_tapped_from_object_filter(filter)),
                }
            }
            crate::toolbox::ObjectQuery::Union(parts) => crate::toolbox::ObjectQuery::Union(
                parts
                    .iter()
                    .map(Self::strip_tapped_from_object_query)
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn compile_zone_op_compound_steps(
        &self,
        entry: &crate::stack_window::StackEntry,
        spec: &crate::toolbox::ZoneOpSpec,
        cursor: Option<&ResolutionCursor>,
        strip_tapped: bool,
        out: &mut Vec<CompoundCostStep>,
    ) -> Result<(), EffectError> {
        if !spec.require_exact_min {
            return Ok(());
        }
        let is_reveal = matches!(spec.destination, crate::toolbox::ZoneDest::RevealOnly);
        let controller = entry.controller();
        let req_tapped = Self::object_query_requires_tapped_state(&spec.source);
        let query = if strip_tapped {
            Self::strip_tapped_from_object_query(&spec.source)
        } else {
            spec.source.clone()
        };
        let is_sacrifice = matches!(
            spec.destination,
            crate::toolbox::ZoneDest::Graveyard {
                semantics: crate::toolbox::GraveyardSemantics::Sacrifice
            }
        );
        let push_step = |cands: Vec<ObjectId>, need: usize, out: &mut Vec<CompoundCostStep>| {
            if is_reveal {
                out.push(CompoundCostStep::ZoneRequireLive {
                    candidates: cands,
                    need,
                    req_tapped,
                });
            } else {
                out.push(CompoundCostStep::ZoneRemove {
                    candidates: cands,
                    need,
                    req_tapped,
                });
            }
        };
        let Some(min_expr) = Self::zone_op_required_min_expr(spec) else {
            if matches!(spec.selection, crate::toolbox::ZoneSelection::All) {
                let mut cands =
                    self.eval_object_query_at(controller, Some(entry), &query, cursor)?;
                if is_sacrifice {
                    let evaluated = self.evaluated_characteristics()?;
                    cands.retain(|id| !evaluated.sacrifice_prohibited(*id));
                }
                if cands.is_empty() {
                    out.push(CompoundCostStep::Impossible);
                } else {
                    let need = cands.len();
                    push_step(cands, need, out);
                }
            }
            return Ok(());
        };
        let requested = self.resolve_value_expr_at(controller, min_expr, cursor)?;
        if !requested.is_positive() {
            return Ok(());
        }
        let Some(need) = requested.to_usize() else {
            out.push(CompoundCostStep::Impossible);
            return Ok(());
        };
        match &query {
            crate::toolbox::ObjectQuery::ZoneScan {
                zone: crate::toolbox::QueryZone::Hand(player_sel),
                filter,
                slice: qslice,
            } => {
                let seats =
                    self.eval_player_selector_at(controller, Some(entry), player_sel, cursor)?;
                for seat in seats {
                    let q = crate::toolbox::ObjectQuery::ZoneScan {
                        zone: crate::toolbox::QueryZone::Hand(Box::new(
                            crate::toolbox::PlayerSelector::Fixed(seat),
                        )),
                        filter: filter.clone(),
                        slice: qslice.clone(),
                    };
                    let cands = self.eval_object_query_at(controller, Some(entry), &q, cursor)?;
                    push_step(cands, need, out);
                }
            }
            crate::toolbox::ObjectQuery::ZoneScan {
                zone: crate::toolbox::QueryZone::BattlefieldControlledBy(player_sel),
                filter,
                slice: qslice,
            } => {
                let seats =
                    self.eval_player_selector_at(controller, Some(entry), player_sel, cursor)?;
                let evaluated = if is_sacrifice {
                    Some(self.evaluated_characteristics()?)
                } else {
                    None
                };
                for seat in seats {
                    let q = crate::toolbox::ObjectQuery::ZoneScan {
                        zone: crate::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                            crate::toolbox::PlayerSelector::Fixed(seat),
                        )),
                        filter: filter.clone(),
                        slice: qslice.clone(),
                    };
                    let mut cands =
                        self.eval_object_query_at(controller, Some(entry), &q, cursor)?;
                    if let Some(ev) = evaluated.as_ref() {
                        cands.retain(|id| !ev.sacrifice_prohibited(*id));
                    }
                    push_step(cands, need, out);
                }
            }
            _ => {
                let mut cands =
                    self.eval_object_query_at(controller, Some(entry), &query, cursor)?;
                if is_sacrifice {
                    let evaluated = self.evaluated_characteristics()?;
                    cands.retain(|id| !evaluated.sacrifice_prohibited(*id));
                }
                push_step(cands, need, out);
            }
        }
        Ok(())
    }

    fn object_filter_requires_tapped_state(filter: &crate::program::ObjectFilter) -> Option<bool> {
        let check_all = |slice: &[crate::program::ObjectClause]| -> Option<bool> {
            let first = slice.first()?.tapped?;
            slice
                .iter()
                .all(|c| c.tapped == Some(first))
                .then_some(first)
        };
        match filter {
            crate::program::ObjectFilter::Clause(a) => a.tapped,
            crate::program::ObjectFilter::Either(a, b) => check_all(&[*a, *b]),
            crate::program::ObjectFilter::AnyOf { clauses, len } => {
                check_all(&clauses[..usize::from(*len)])
            }
        }
    }

    fn object_query_requires_tapped_state(query: &crate::toolbox::ObjectQuery) -> Option<bool> {
        match query {
            crate::toolbox::ObjectQuery::ZoneScan { filter, .. } => {
                Self::object_filter_requires_tapped_state(filter)
            }
            crate::toolbox::ObjectQuery::Filtered { source, filter } => {
                Self::object_filter_requires_tapped_state(filter)
                    .or_else(|| Self::object_query_requires_tapped_state(source))
            }
            crate::toolbox::ObjectQuery::Union(parts) => {
                let first = parts
                    .first()
                    .and_then(Self::object_query_requires_tapped_state)?;
                parts
                    .iter()
                    .all(|p| Self::object_query_requires_tapped_state(p) == Some(first))
                    .then_some(first)
            }
            _ => None,
        }
    }

    pub(super) fn graveyard_cards_with_mv(
        &self,
        actor: SeatId,
        excluded: &BTreeSet<ObjectId>,
    ) -> Vec<(ObjectId, i64)> {
        self.window
            .cards()
            .iter()
            .filter(|c| {
                c.zone() == ObjectZone::Graveyard(actor)
                    && c.card_id().is_some()
                    && !excluded.contains(&c.id())
            })
            .map(|c| {
                let mv = self
                    .object_mana_value(c.id())
                    .to_usize()
                    .and_then(|v| i64::try_from(v).ok())
                    .unwrap_or(0);
                (c.id(), mv)
            })
            .collect()
    }

    /// Number of counters of `kind` (or total across all kinds if `None`) on `object` that can
    /// actually be removed, excluding kinds protected by `permanent_counter_removal_prevented`
    /// (CR 118.3 / 122.1).
    pub(super) fn removable_permanent_counters(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        kind: Option<CounterKind>,
    ) -> RulesInteger {
        match kind {
            Some(k) => {
                if self.permanent_counter_removal_prevented(evaluated, object, k) {
                    RulesInteger::from(0)
                } else {
                    self.counters_of_kind(object, k)
                }
            }
            None => self
                .characteristics
                .present_permanent_counter_kinds(object)
                .into_iter()
                .filter(|&k| !self.permanent_counter_removal_prevented(evaluated, object, k))
                .fold(RulesInteger::from(0), |acc, k| {
                    acc.plus(&self.counters_of_kind(object, k))
                }),
        }
    }

    fn compile_compound_cost_steps(
        &self,
        entry: &crate::stack_window::StackEntry,
        cursor: Option<&ResolutionCursor>,
        start_idx: usize,
        end_idx: usize,
        prior_tap_changes: (bool, bool),
    ) -> Result<Vec<CompoundCostStep>, EffectError> {
        if start_idx >= end_idx {
            return Ok(Vec::new());
        }
        let Some(body) = self
            .payloads
            .get(&entry.id())
            .and_then(StackPayload::instructions)
        else {
            return Ok(Vec::new());
        };
        let Some(slice) = body.get(start_idx..end_idx) else {
            return Ok(Vec::new());
        };
        let controller = entry.controller();
        let empty_excluded = BTreeSet::new();
        let (mut saw_set_tapped, mut saw_set_untapped) = prior_tap_changes;
        let mut steps = Vec::new();
        for op in slice {
            match op {
                Instruction::ZoneOp(spec) => {
                    let req_tapped = Self::object_query_requires_tapped_state(&spec.source);
                    let strip_tapped = (req_tapped == Some(true) && saw_set_tapped)
                        || (req_tapped == Some(false) && saw_set_untapped);
                    self.compile_zone_op_compound_steps(
                        entry,
                        spec,
                        cursor,
                        strip_tapped,
                        &mut steps,
                    )?;
                }
                Instruction::MutateObject(spec) => {
                    let req_tapped = Self::object_query_requires_tapped_state(&spec.source);
                    let needed_tapped = match &spec.op {
                        crate::toolbox::ObjectMutation::TapState(
                            crate::toolbox::TapStateOp::Set(set_to),
                        ) => Some(!*set_to),
                        _ => req_tapped,
                    };
                    let strip_tapped = (needed_tapped == Some(true) && saw_set_tapped)
                        || (needed_tapped == Some(false) && saw_set_untapped);
                    let query = if strip_tapped {
                        Self::strip_tapped_from_object_query(&spec.source)
                    } else {
                        spec.source.clone()
                    };
                    match &spec.selection {
                        crate::toolbox::ZoneSelection::Prompt { min, .. } => {
                            let requested = self.resolve_value_expr_at(controller, min, cursor)?;
                            if !requested.is_positive() {
                                continue;
                            }
                            let Some(need) = requested.to_usize() else {
                                steps.push(CompoundCostStep::Impossible);
                                continue;
                            };
                            let mut cands =
                                self.eval_object_query_at(controller, Some(entry), &query, cursor)?;
                            match &spec.op {
                                crate::toolbox::ObjectMutation::TapState(
                                    crate::toolbox::TapStateOp::Set(set_to),
                                ) => {
                                    if *set_to {
                                        saw_set_tapped = true;
                                    } else {
                                        saw_set_untapped = true;
                                    }
                                    let tap_eval = if *set_to {
                                        Some(self.evaluated_characteristics()?)
                                    } else {
                                        None
                                    };
                                    cands.retain(|id| {
                                        self.window
                                            .cards()
                                            .get(*id)
                                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                            && !tap_eval.as_ref().is_some_and(|ev| {
                                                ev.get(*id).is_some_and(|o| {
                                                    o.cant_become_tapped_except_attacking
                                                })
                                            })
                                    });
                                    steps.push(CompoundCostStep::TapSet {
                                        candidates: cands,
                                        need,
                                        set_to: *set_to,
                                    });
                                }
                                crate::toolbox::ObjectMutation::Counters(
                                    crate::toolbox::CounterOp::RemoveExact { kind, amount }
                                    | crate::toolbox::CounterOp::Remove { kind, amount },
                                ) => {
                                    let per_obj = self
                                        .resolve_value_expr_at(controller, amount, cursor)?
                                        .max(0.into());
                                    if !per_obj.is_positive() {
                                        continue;
                                    }
                                    let Some(per_obj_need) = per_obj.to_usize() else {
                                        steps.push(CompoundCostStep::Impossible);
                                        continue;
                                    };
                                    cands.retain(|id| {
                                        self.window
                                            .cards()
                                            .get(*id)
                                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                    });
                                    steps.push(CompoundCostStep::CounterRemoveSingular {
                                        candidates: cands,
                                        kind: *kind,
                                        per_obj_need,
                                        obj_count: need,
                                        req_tapped,
                                    });
                                }
                                _ => {
                                    cands.retain(|id| {
                                        self.window
                                            .cards()
                                            .get(*id)
                                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                    });
                                    steps.push(CompoundCostStep::ZoneRequireLive {
                                        candidates: cands,
                                        need,
                                        req_tapped,
                                    });
                                }
                            }
                        }
                        crate::toolbox::ZoneSelection::All => match &spec.op {
                            crate::toolbox::ObjectMutation::TapState(
                                crate::toolbox::TapStateOp::Set(set_to),
                            ) if spec.require_exact_min => {
                                if *set_to {
                                    saw_set_tapped = true;
                                } else {
                                    saw_set_untapped = true;
                                }
                                let tap_eval = if *set_to {
                                    Some(self.evaluated_characteristics()?)
                                } else {
                                    None
                                };
                                let mut cands = self.eval_object_query_at(
                                    controller,
                                    Some(entry),
                                    &query,
                                    cursor,
                                )?;
                                cands.retain(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                        && !tap_eval.as_ref().is_some_and(|ev| {
                                            ev.get(*id).is_some_and(|o| {
                                                o.cant_become_tapped_except_attacking
                                            })
                                        })
                                });
                                if !cands.is_empty() {
                                    let need = cands.len();
                                    steps.push(CompoundCostStep::TapSet {
                                        candidates: cands,
                                        need,
                                        set_to: *set_to,
                                    });
                                }
                            }
                            crate::toolbox::ObjectMutation::Counters(
                                crate::toolbox::CounterOp::RemoveExact { kind, amount }
                                | crate::toolbox::CounterOp::Remove { kind, amount },
                            ) => {
                                let needed = self
                                    .resolve_value_expr_at(controller, amount, cursor)?
                                    .max(0.into());
                                if needed.is_positive() {
                                    let Some(total_need) = needed.to_usize() else {
                                        steps.push(CompoundCostStep::Impossible);
                                        continue;
                                    };
                                    let mut selected = self.eval_object_query_at(
                                        controller,
                                        Some(entry),
                                        &query,
                                        cursor,
                                    )?;
                                    selected.retain(|id| {
                                        self.window
                                            .cards()
                                            .get(*id)
                                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                    });
                                    steps.push(CompoundCostStep::CounterRemovePool {
                                        candidates: selected,
                                        kind: *kind,
                                        total_need,
                                        req_tapped,
                                    });
                                }
                            }
                            _ => {}
                        },
                        crate::toolbox::ZoneSelection::Random { .. } => {}
                    }
                }
                Instruction::MutatePlayer(spec) => {
                    if let crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::CollectEvidence { minimum },
                    ) = &spec.op
                        && let Some(player) = spec.resolving_player()
                    {
                        let needed = self
                            .resolve_value_expr_at(controller, minimum, cursor)?
                            .max(0.into());
                        if needed.is_positive() {
                            let actor = self.resolving_player_identity_at(player, cursor)?;
                            let min_mv = needed
                                .to_usize()
                                .and_then(|v| i64::try_from(v).ok())
                                .unwrap_or(i64::MAX);
                            let graveyard_cards =
                                self.graveyard_cards_with_mv(actor, &empty_excluded);
                            steps.push(CompoundCostStep::CollectEvidence {
                                graveyard_cards,
                                min_mv,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(steps)
    }

    pub(super) fn remaining_compound_cost_steps(
        &self,
        entry: &crate::stack_window::StackEntry,
        cursor: Option<&ResolutionCursor>,
        current_index: usize,
        current_tap_change: Option<bool>,
    ) -> Result<Vec<CompoundCostStep>, EffectError> {
        let Some(cur) = cursor else {
            return Ok(Vec::new());
        };
        let Some(end_idx) = cur.compound_cost_end else {
            return Ok(Vec::new());
        };
        let next_idx = current_index.saturating_add(1);
        let prior_taps = (
            current_tap_change == Some(true),
            current_tap_change == Some(false),
        );
        self.compile_compound_cost_steps(entry, Some(cur), next_idx, end_idx, prior_taps)
    }

    fn build_compound_cost_state(
        &self,
        steps: &[CompoundCostStep],
        pre_removed: &BTreeSet<ObjectId>,
        pre_tapped: &[(ObjectId, bool)],
    ) -> Option<CompoundCostState> {
        let mut all_ids = BTreeSet::new();
        let mut kind_set = BTreeSet::new();
        let mut any_counter = false;
        for step in steps {
            match step {
                CompoundCostStep::ZoneRemove { candidates, .. }
                | CompoundCostStep::ZoneRequireLive { candidates, .. }
                | CompoundCostStep::TapSet { candidates, .. } => {
                    all_ids.extend(candidates.iter().copied());
                }
                CompoundCostStep::CounterRemoveSingular {
                    candidates, kind, ..
                }
                | CompoundCostStep::CounterRemovePool {
                    candidates, kind, ..
                } => {
                    any_counter = true;
                    all_ids.extend(candidates.iter().copied());
                    if let Some(k) = kind {
                        kind_set.insert(*k);
                    }
                }
                CompoundCostStep::CollectEvidence {
                    graveyard_cards, ..
                } => {
                    all_ids.extend(graveyard_cards.iter().map(|&(id, _)| id));
                }
                CompoundCostStep::Impossible => return None,
            }
        }
        all_ids.extend(pre_removed.iter().copied());
        all_ids.extend(pre_tapped.iter().map(|&(id, _)| id));
        let tracked_kinds: Vec<CounterKind> = kind_set.into_iter().collect();
        let evaluated = if any_counter {
            self.evaluated_characteristics().ok()
        } else {
            None
        };
        let mut tapped = BTreeMap::new();
        let mut specific_counters = BTreeMap::new();
        let mut other_counters = BTreeMap::new();
        for &id in &all_ids {
            if let Some(t) = self.window.cards().get(id).and_then(GameObject::tapped) {
                tapped.insert(id, t);
            }
            if any_counter {
                let mut spec_sum = 0usize;
                for &k in &tracked_kinds {
                    let count = match evaluated.as_ref() {
                        Some(ev) => self
                            .removable_permanent_counters(ev, id, Some(k))
                            .to_usize()
                            .unwrap_or(0),
                        None => self.counters_of_kind(id, k).to_usize().unwrap_or(0),
                    };
                    if count > 0 {
                        specific_counters.insert((id, k), count);
                        spec_sum = spec_sum.saturating_add(count);
                    }
                }
                let total = match evaluated.as_ref() {
                    Some(ev) => self
                        .removable_permanent_counters(ev, id, None)
                        .to_usize()
                        .unwrap_or(0),
                    None => self
                        .characteristics
                        .total_permanent_counters(id)
                        .to_usize()
                        .unwrap_or(0),
                };
                let other = total.saturating_sub(spec_sum);
                if other > 0 {
                    other_counters.insert(id, other);
                }
            }
        }
        for &(id, tap_state) in pre_tapped {
            tapped.insert(id, tap_state);
        }
        Some(CompoundCostState {
            removed: pre_removed.clone(),
            tapped,
            tracked_kinds,
            specific_counters,
            other_counters,
        })
    }

    pub(super) fn can_complete_compound_steps(
        &self,
        steps: &[CompoundCostStep],
        pre_removed: &BTreeSet<ObjectId>,
        pre_tapped: &[(ObjectId, bool)],
    ) -> bool {
        if steps.is_empty() {
            return true;
        }
        let Some(state) = self.build_compound_cost_state(steps, pre_removed, pre_tapped) else {
            return false;
        };
        solve_compound_steps(&state, steps, 0)
    }

    /// Materialize the exact `(ObjectId, CounterKind, usize)` deductions between `before` and
    /// `after` on `id` into concrete removable counter kinds present on `id`.
    fn materialize_counter_kind_delta(
        &self,
        evaluated: &EvaluatedCharacteristics,
        id: ObjectId,
        before: &CompoundCostState,
        after: &CompoundCostState,
        out: &mut Vec<(ObjectId, CounterKind, usize)>,
    ) {
        for &k in &before.tracked_kinds {
            let b = before.specific_counters.get(&(id, k)).copied().unwrap_or(0);
            let a = after.specific_counters.get(&(id, k)).copied().unwrap_or(0);
            let delta = b.saturating_sub(a);
            if delta > 0 {
                out.push((id, k, delta));
            }
        }
        let b_other = before.other_counters.get(&id).copied().unwrap_or(0);
        let a_other = after.other_counters.get(&id).copied().unwrap_or(0);
        let mut rem_other = b_other.saturating_sub(a_other);
        if rem_other > 0 {
            for k in self.characteristics.present_permanent_counter_kinds(id) {
                if rem_other == 0 {
                    break;
                }
                if before.tracked_kinds.contains(&k)
                    || self.permanent_counter_removal_prevented(evaluated, id, k)
                {
                    continue;
                }
                let avail = self.counters_of_kind(id, k).to_usize().unwrap_or(0);
                let take = rem_other.min(avail);
                if take > 0 {
                    out.push((id, k, take));
                    rem_other -= take;
                }
            }
        }
    }

    /// Find concrete `(ObjectId, CounterKind, usize)` deductions for a prompted per-object
    /// `RemoveExact` step that preserve feasibility for all `remaining_steps` in a compound cost
    /// (ensuring wildcard `kind: None` does not consume a specific kind required by a later step).
    pub(super) fn find_feasible_counter_kind_plan(
        &self,
        objects_and_needs: &[(ObjectId, usize)],
        kind: Option<CounterKind>,
        remaining_steps: &[CompoundCostStep],
    ) -> Option<Vec<(ObjectId, CounterKind, usize)>> {
        let mut all_steps = Vec::with_capacity(remaining_steps.len() + objects_and_needs.len());
        for &(id, need) in objects_and_needs {
            if need > 0 {
                all_steps.push(CompoundCostStep::CounterRemoveSingular {
                    candidates: vec![id],
                    kind,
                    per_obj_need: need,
                    obj_count: 1,
                    req_tapped: None,
                });
            }
        }
        let rem_start = all_steps.len();
        all_steps.extend(remaining_steps.iter().cloned());
        let state = self.build_compound_cost_state(&all_steps, &BTreeSet::new(), &[])?;
        let future = analyze_future_steps(&all_steps, rem_start);
        let evaluated = self.evaluated_characteristics().ok()?;
        #[allow(clippy::too_many_arguments)]
        fn dfs_singular(
            pos: usize,
            objects_and_needs: &[(ObjectId, usize)],
            kind: Option<CounterKind>,
            future_kinds: &BTreeSet<CounterKind>,
            cur: &CompoundCostState,
            all_steps: &[CompoundCostStep],
            rem_start: usize,
            transitions: &mut Vec<(ObjectId, CompoundCostState, CompoundCostState)>,
        ) -> bool {
            if pos == objects_and_needs.len() {
                return solve_compound_steps(cur, all_steps, rem_start);
            }
            let (id, need) = objects_and_needs[pos];
            if need == 0 {
                return dfs_singular(
                    pos + 1,
                    objects_and_needs,
                    kind,
                    future_kinds,
                    cur,
                    all_steps,
                    rem_start,
                    transitions,
                );
            }
            for next in cur.deduct_counters(id, kind, need, future_kinds) {
                transitions.push((id, cur.clone(), next.clone()));
                if dfs_singular(
                    pos + 1,
                    objects_and_needs,
                    kind,
                    future_kinds,
                    &next,
                    all_steps,
                    rem_start,
                    transitions,
                ) {
                    return true;
                }
                transitions.pop();
            }
            false
        }
        let mut transitions = Vec::new();
        if dfs_singular(
            0,
            objects_and_needs,
            kind,
            &future.specific_counter_kinds,
            &state,
            &all_steps,
            rem_start,
            &mut transitions,
        ) {
            let mut plan = Vec::new();
            for (id, before, after) in transitions {
                self.materialize_counter_kind_delta(&evaluated, id, &before, &after, &mut plan);
            }
            Some(plan)
        } else {
            None
        }
    }

    /// Find a concrete per-object, per-counter-kind removal plan for a pooled `RemoveExact` step
    /// that removes `total_need` removable counters while preserving feasibility for all
    /// `remaining_steps` in a compound cost.
    pub(super) fn find_feasible_pooled_counter_allocation(
        &self,
        candidates: &[ObjectId],
        kind: Option<CounterKind>,
        total_need: usize,
        remaining_steps: &[CompoundCostStep],
    ) -> Option<Vec<(ObjectId, CounterKind, usize)>> {
        if total_need == 0 {
            return Some(Vec::new());
        }
        let mut all_steps = Vec::with_capacity(remaining_steps.len() + 1);
        all_steps.push(CompoundCostStep::CounterRemovePool {
            candidates: candidates.to_vec(),
            kind,
            total_need,
            req_tapped: None,
        });
        all_steps.extend(remaining_steps.iter().cloned());
        let state = self.build_compound_cost_state(&all_steps, &BTreeSet::new(), &[])?;
        let evaluated = self.evaluated_characteristics().ok()?;
        let future = analyze_future_steps(&all_steps, 1);
        let mut seen = BTreeSet::new();
        let mut untouched: Vec<(ObjectId, usize)> = Vec::new();
        let mut shared: Vec<(ObjectEquivKey, ObjectId, usize)> = Vec::new();
        for &id in candidates {
            if !seen.insert(id) || !state.is_live(id) {
                continue;
            }
            let avail = state.available_counters(id, kind);
            if avail == 0 {
                continue;
            }
            let mask = future_mask_for_object(id, &all_steps, 1);
            if mask.is_empty() {
                untouched.push((id, avail));
            } else {
                let key = ObjectEquivKey {
                    future_mask: mask,
                    tapped: if future.needs_tap {
                        state.is_tapped(id)
                    } else {
                        None
                    },
                    gy_mv: future.gy_mv_by_id.get(&id).copied().unwrap_or(0),
                    counters: if future.needs_counters {
                        state.counter_signature(id)
                    } else {
                        Vec::new()
                    },
                };
                shared.push((key, id, avail));
            }
        }
        let mut base_transitions: Vec<(ObjectId, CompoundCostState, CompoundCostState)> =
            Vec::new();
        let mut cur_state = state.clone();
        let mut rem_need = total_need;
        for (id, avail) in untouched {
            if rem_need == 0 {
                break;
            }
            let take = avail.min(rem_need);
            if let Some(next) = cur_state
                .deduct_counters(id, kind, take, &future.specific_counter_kinds)
                .into_iter()
                .next()
            {
                base_transitions.push((id, cur_state, next.clone()));
                cur_state = next;
                rem_need -= take;
            }
        }
        if rem_need == 0 {
            if solve_compound_steps(&cur_state, &all_steps, 1) {
                let mut plan = Vec::new();
                for (id, before, after) in base_transitions {
                    self.materialize_counter_kind_delta(&evaluated, id, &before, &after, &mut plan);
                }
                return Some(plan);
            }
            return None;
        }
        shared.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.1.cmp(&b.1))
        });
        let mut suffix = vec![0usize; shared.len() + 1];
        for i in (0..shared.len()).rev() {
            suffix[i] = suffix[i + 1].saturating_add(shared[i].2);
        }
        if suffix[0] < rem_need {
            return None;
        }
        #[allow(clippy::too_many_arguments)]
        fn dfs_plan(
            pos: usize,
            rem: usize,
            prev_take: usize,
            shared: &[(ObjectEquivKey, ObjectId, usize)],
            suffix: &[usize],
            kind: Option<CounterKind>,
            future_kinds: &BTreeSet<CounterKind>,
            cur: &CompoundCostState,
            all_steps: &[CompoundCostStep],
            transitions: &mut Vec<(ObjectId, CompoundCostState, CompoundCostState)>,
        ) -> bool {
            if rem == 0 {
                return solve_compound_steps(cur, all_steps, 1);
            }
            if pos == shared.len() || suffix[pos] < rem {
                return false;
            }
            let (_, id, avail) = shared[pos];
            let same_as_prev =
                pos > 0 && shared[pos].0 == shared[pos - 1].0 && shared[pos].2 == shared[pos - 1].2;
            let max_take = if same_as_prev {
                avail.min(rem).min(prev_take)
            } else {
                avail.min(rem)
            };
            let min_take = rem.saturating_sub(suffix[pos + 1]);
            for take in (min_take..=max_take).rev() {
                if take == 0 {
                    if dfs_plan(
                        pos + 1,
                        rem,
                        0,
                        shared,
                        suffix,
                        kind,
                        future_kinds,
                        cur,
                        all_steps,
                        transitions,
                    ) {
                        return true;
                    }
                } else {
                    for next in cur.deduct_counters(id, kind, take, future_kinds) {
                        transitions.push((id, cur.clone(), next.clone()));
                        if dfs_plan(
                            pos + 1,
                            rem - take,
                            take,
                            shared,
                            suffix,
                            kind,
                            future_kinds,
                            &next,
                            all_steps,
                            transitions,
                        ) {
                            return true;
                        }
                        transitions.pop();
                    }
                }
            }
            false
        }
        if dfs_plan(
            0,
            rem_need,
            usize::MAX,
            &shared,
            &suffix,
            kind,
            &future.specific_counter_kinds,
            &cur_state,
            &all_steps,
            &mut base_transitions,
        ) {
            let mut plan = Vec::new();
            for (id, before, after) in base_transitions {
                self.materialize_counter_kind_delta(&evaluated, id, &before, &after, &mut plan);
            }
            Some(plan)
        } else {
            None
        }
    }

    /// CR 118.3: Evaluate availability for an `OptionalSequence`. When every non-control
    /// instruction inside a multi-instruction optional sequence is a strict cost-payment op
    /// (compound optional cost such as Ward / Echo / Recover), verify ALL cost ops are payable
    /// sequentially and jointly (including combined life, player-counter, collect-evidence,
    /// tap/untap state transitions, singular/pooled counter removals, and overlapping zone
    /// removals) before offering `Take`.
    fn optional_sequence_available(
        &self,
        cursor: &ResolutionCursor,
        instructions: usize,
    ) -> Result<bool, EffectError> {
        let is_sequence = instructions > 1;
        let first_op = self.optional_following_instruction(cursor)?;
        if !self.optional_effect_available(first_op, is_sequence, Some(cursor))? {
            return Ok(false);
        }
        if instructions <= 1 {
            return Ok(true);
        }
        let body = self
            .payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .ok_or(EffectError::InconsistentProgram)?;
        let start = cursor
            .instruction
            .checked_add(1)
            .ok_or(EffectError::InconsistentProgram)?;
        let end = start
            .checked_add(instructions)
            .ok_or(EffectError::InconsistentProgram)?;
        if !self.is_compound_cost_slice(cursor.entry, start, end)? {
            return Ok(true);
        }
        let slice = body
            .get(start..end)
            .ok_or(EffectError::InconsistentProgram)?;
        let mut combined_life_by_seat: BTreeMap<SeatId, RulesInteger> = BTreeMap::new();
        let mut combined_player_counters: BTreeMap<(SeatId, CounterKind), RulesInteger> =
            BTreeMap::new();
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let controller = entry.controller();
        let mut saw_set_tapped = matches!(
            first_op,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(true))
                )
        );
        let mut saw_set_untapped = matches!(
            first_op,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(false))
                )
        );
        for op in slice.iter().skip(1) {
            if matches!(
                op,
                Instruction::BranchCondition { .. } | Instruction::Jump { .. }
            ) {
                continue;
            }
            let skip_static_preflight = match op {
                Instruction::ZoneOp(spec) => {
                    let req = Self::object_query_requires_tapped_state(&spec.source);
                    (req == Some(true) && saw_set_tapped)
                        || (req == Some(false) && saw_set_untapped)
                }
                Instruction::MutateObject(spec) => {
                    let needed = match &spec.op {
                        crate::toolbox::ObjectMutation::TapState(
                            crate::toolbox::TapStateOp::Set(set_to),
                        ) => Some(!*set_to),
                        _ => Self::object_query_requires_tapped_state(&spec.source),
                    };
                    (needed == Some(true) && saw_set_tapped)
                        || (needed == Some(false) && saw_set_untapped)
                }
                _ => false,
            };
            if let Instruction::MutateObject(spec) = op {
                match spec.op {
                    crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(
                        true,
                    )) => saw_set_tapped = true,
                    crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(
                        false,
                    )) => saw_set_untapped = true,
                    _ => {}
                }
            }
            if !skip_static_preflight && !self.optional_effect_available(op, true, Some(cursor))? {
                return Ok(false);
            }
        }
        for op in slice {
            match op {
                Instruction::AdjustLife(spec) => {
                    if let crate::toolbox::LifeOp::Pay(amount) = &spec.op {
                        let cost = self
                            .resolve_value_expr_at(controller, amount, Some(cursor))?
                            .max(0.into());
                        if cost.is_positive() {
                            let seats = self.eval_player_selector_at(
                                controller,
                                Some(entry),
                                &spec.players,
                                Some(cursor),
                            )?;
                            for seat in seats {
                                let total = combined_life_by_seat
                                    .entry(seat)
                                    .or_insert_with(|| RulesInteger::from(0));
                                *total = total.plus(&cost);
                            }
                        }
                    }
                }
                Instruction::MutatePlayer(spec) => {
                    if let crate::toolbox::PlayerMutation::Counter {
                        kind,
                        amount,
                        pay: true,
                    } = &spec.op
                    {
                        let cost = self
                            .resolve_value_expr_at(controller, amount, Some(cursor))?
                            .max(0.into());
                        if cost.is_positive() {
                            let seats = self.eval_player_selector_at(
                                controller,
                                Some(entry),
                                &spec.players,
                                Some(cursor),
                            )?;
                            for seat in seats {
                                let total = combined_player_counters
                                    .entry((seat, *kind))
                                    .or_insert_with(|| RulesInteger::from(0));
                                *total = total.plus(&cost);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !combined_life_by_seat.is_empty() {
            let evaluated = self.evaluated_characteristics()?;
            for (seat, total_cost) in combined_life_by_seat {
                if !self.can_pay_life_at(&evaluated, seat, &total_cost) {
                    return Ok(false);
                }
            }
        }
        for ((seat, kind), total_cost) in combined_player_counters {
            if self.player_counters_of_kind(seat, kind) < total_cost {
                return Ok(false);
            }
        }
        let steps =
            self.compile_compound_cost_steps(entry, Some(cursor), start, end, (false, false))?;
        Ok(self.can_complete_compound_steps(&steps, &BTreeSet::new(), &[]))
    }

    fn mutate_object_cost_candidates(
        &self,
        entry: &crate::stack_window::StackEntry,
        spec: &crate::toolbox::MutateObjectSpec,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let controller = entry.controller();
        let mut candidates =
            self.eval_object_query_at(controller, Some(entry), &spec.source, cursor)?;
        match &spec.op {
            crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(true)) => {
                let evaluated = self.evaluated_characteristics()?;
                candidates.retain(|id| {
                    self.window.cards().get(*id).and_then(GameObject::tapped) == Some(false)
                        && !evaluated
                            .get(*id)
                            .is_some_and(|o| o.cant_become_tapped_except_attacking)
                });
            }
            crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(false)) => {
                candidates.retain(|id| {
                    self.window.cards().get(*id).and_then(GameObject::tapped) == Some(true)
                });
            }
            crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Exert) => {
                candidates.retain(|id| {
                    self.window
                        .cards()
                        .get(*id)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                });
            }
            crate::toolbox::ObjectMutation::Counters(
                crate::toolbox::CounterOp::Remove { kind, amount }
                | crate::toolbox::CounterOp::RemoveExact { kind, amount },
            ) => {
                let needed = self
                    .resolve_value_expr_at(controller, amount, cursor)?
                    .max(0.into());
                let evaluated = if needed.is_positive() {
                    Some(self.evaluated_characteristics()?)
                } else {
                    None
                };
                candidates.retain(|id| {
                    if !self
                        .window
                        .cards()
                        .get(*id)
                        .is_some_and(|v| v.zone() == ObjectZone::Battlefield)
                    {
                        return false;
                    }
                    if !needed.is_positive() {
                        return true;
                    }
                    match evaluated.as_ref() {
                        Some(ev) => self.removable_permanent_counters(ev, *id, *kind) >= needed,
                        None => true,
                    }
                });
            }
            _ => {}
        }
        Ok(candidates)
    }

    /// Availability is distinct from the driver's targeted-operation dispatch.
    fn optional_effect_available(
        &self,
        instruction: &Instruction,
        is_sequence: bool,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<bool, EffectError> {
        let allowed_sequence_head = matches!(
            instruction,
            Instruction::PromptChoice(spec) if spec.as_mana_payment_with_selector().is_some()
        ) || (is_sequence
            && matches!(
                instruction,
                Instruction::BranchCondition { .. } | Instruction::Jump { .. }
            ));
        if !instruction.is_optional_primitive() && !allowed_sequence_head {
            return Err(EffectError::InconsistentProgram);
        }
        match instruction {
            Instruction::AdjustLife(spec) => {
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let controller = entry.controller();
                match &spec.op {
                    crate::toolbox::LifeOp::Pay(amount) => {
                        let evaluated = self.evaluated_characteristics()?;
                        let cost = self
                            .resolve_value_expr_at(controller, amount, cursor)?
                            .max(0.into());
                        if !cost.is_positive() {
                            return Ok(true);
                        }
                        let seats = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            cursor,
                        )?;
                        Ok(!seats.is_empty()
                            && seats
                                .iter()
                                .all(|s| self.can_pay_life_at(&evaluated, *s, &cost)))
                    }
                    crate::toolbox::LifeOp::Lose(amount)
                    | crate::toolbox::LifeOp::LoseHalfUnits(amount) => {
                        let amt = self.resolve_value_expr_at(controller, amount, cursor)?;
                        let seats = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            cursor,
                        )?;
                        let active_seats: Vec<_> = seats
                            .into_iter()
                            .filter(|s| self.window.participants().contains(s))
                            .collect();
                        if !amt.is_positive() {
                            return Ok(!active_seats.is_empty()
                                || (!spec.players.uses_target()
                                    && !matches!(
                                        spec.players,
                                        crate::toolbox::PlayerSelector::Resolving(
                                            crate::program::ResolvingPlayer::UniqueRelatedPlayer
                                        ) | crate::toolbox::PlayerSelector::Group(
                                            crate::program::AffectedPlayers::One(
                                                crate::program::ResolvingPlayer::UniqueRelatedPlayer
                                            )
                                        )
                                    )));
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let cant_change = self.life_total_cant_change_players(&evaluated);
                        let cant_lose = self.life_loss_prohibitions();
                        Ok(!active_seats.is_empty()
                            && active_seats
                                .iter()
                                .all(|s| !cant_change.contains(s) && !cant_lose.contains(s)))
                    }
                    crate::toolbox::LifeOp::Gain(amount)
                    | crate::toolbox::LifeOp::GainHalfUnits(amount) => {
                        let amt = self.resolve_value_expr_at(controller, amount, cursor)?;
                        let seats = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            cursor,
                        )?;
                        let active_seats: Vec<_> = seats
                            .into_iter()
                            .filter(|s| self.window.participants().contains(s))
                            .collect();
                        if !amt.is_positive() {
                            return Ok(!active_seats.is_empty()
                                || (!spec.players.uses_target()
                                    && !matches!(
                                        spec.players,
                                        crate::toolbox::PlayerSelector::Resolving(
                                            crate::program::ResolvingPlayer::UniqueRelatedPlayer
                                        ) | crate::toolbox::PlayerSelector::Group(
                                            crate::program::AffectedPlayers::One(
                                                crate::program::ResolvingPlayer::UniqueRelatedPlayer
                                            )
                                        )
                                    )));
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let cant_change = self.life_total_cant_change_players(&evaluated);
                        let cant_gain = self.life_gain_prohibitions(&evaluated)?;
                        Ok(!active_seats.is_empty()
                            && active_seats
                                .iter()
                                .all(|s| !cant_change.contains(s) && !cant_gain.contains(s)))
                    }
                    _ if spec.players.uses_target() => {
                        let seats = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            cursor,
                        )?;
                        Ok(seats.iter().any(|s| self.window.participants().contains(s)))
                    }
                    _ if matches!(
                        spec.players,
                        crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::UniqueRelatedPlayer
                        ) | crate::toolbox::PlayerSelector::Group(
                            crate::program::AffectedPlayers::One(
                                crate::program::ResolvingPlayer::UniqueRelatedPlayer
                            )
                        )
                    ) =>
                    {
                        Ok(self
                            .window
                            .participants()
                            .contains(&self.captured_related_player()?))
                    }
                    _ => Ok(true),
                }
            }
            Instruction::MutatePlayer(spec) => match &spec.op {
                crate::toolbox::PlayerMutation::Counter {
                    kind,
                    amount,
                    pay: true,
                } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let cost = self
                        .resolve_value_expr_at(controller, amount, cursor)?
                        .max(0.into());
                    if !cost.is_positive() {
                        return Ok(true);
                    }
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        &spec.players,
                        cursor,
                    )?;
                    Ok(!seats.is_empty()
                        && seats
                            .iter()
                            .all(|s| self.player_counters_of_kind(*s, *kind) >= cost))
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::CollectEvidence { minimum },
                ) => {
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let player = spec
                        .resolving_player()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let actor = self.resolving_player_identity_at(player, cursor)?;
                    let needed = self
                        .resolve_value_expr_at(controller, minimum, cursor)?
                        .max(0.into());
                    let total_mv = self
                        .window
                        .cards()
                        .iter()
                        .filter(|c| {
                            c.zone() == ObjectZone::Graveyard(actor) && c.card_id().is_some()
                        })
                        .fold(RulesInteger::from(0), |acc, c| {
                            acc.plus(&self.object_mana_value(c.id()))
                        });
                    Ok(total_mv >= needed)
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::Blight { .. },
                ) => {
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let players = match &spec.players {
                        crate::toolbox::PlayerSelector::Resolving(p) => {
                            crate::program::AffectedPlayers::One(*p)
                        }
                        crate::toolbox::PlayerSelector::Group(group) => *group,
                        crate::toolbox::PlayerSelector::Bound(slot) => {
                            crate::program::AffectedPlayers::BoundSlot(*slot)
                        }
                        _ => return Err(EffectError::InconsistentProgram),
                    };
                    let actors = self.selection_players(players, controller, cursor)?;
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(actors.into_iter().any(|actor| {
                        evaluated.objects.values().any(|v| {
                            v.zone == ObjectZone::Battlefield
                                && v.controller == Some(actor)
                                && v.is_creature()
                                && self.window.cards().phased_out_under(v.object).is_none()
                        })
                    }))
                }
                crate::toolbox::PlayerMutation::LibraryTop(
                    crate::toolbox::LibraryTopAction::Mill(amount),
                ) => {
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let requested = self.resolve_value_expr_at(controller, amount, cursor)?;
                    let player = spec
                        .resolving_player()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let player = self.resolving_player_identity_at(player, cursor)?;
                    Ok(self.window.participants().contains(&player)
                        && (!requested.is_positive()
                            || !self.window.cards().library(player).is_empty()))
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::Populate,
                )
                | crate::toolbox::PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
                | crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                | crate::toolbox::PlayerMutation::OfferSourceCounters { .. } => {
                    Err(EffectError::InconsistentProgram)
                }
                crate::toolbox::PlayerMutation::LibraryTop(
                    crate::toolbox::LibraryTopAction::MayRevealTop,
                )
                | crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::ExtortDrain,
                )
                | crate::toolbox::PlayerMutation::ChooseRevealedHandCard { .. } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
                _ => Ok(true),
            },
            Instruction::FixedTargetClause(_) => Ok(true),
            Instruction::PromptChoice(spec) => match &spec.domain {
                crate::toolbox::PromptDomain::Subtype {
                    kind: crate::toolbox::SubtypeChoiceKind::Creature,
                    excluding,
                    ..
                } => Ok(excluding.len() < self.creature_vocabulary.len()),
                crate::toolbox::PromptDomain::Options { min, .. }
                    if *min > 0 && !spec.option_branches.is_empty() =>
                {
                    for branch in &spec.option_branches {
                        let first_op = branch
                            .instructions
                            .iter()
                            .find(|op| !matches!(op, Instruction::BindEnv { .. }));
                        let Some(op) = first_op else {
                            return Ok(true);
                        };
                        let branch_is_seq = branch.instructions.len() > 1;
                        let checkable = op.is_optional_primitive()
                            || matches!(
                                op,
                                Instruction::PromptChoice(inner)
                                    if inner.as_mana_payment_with_selector().is_some()
                            )
                            || (branch_is_seq
                                && matches!(
                                    op,
                                    Instruction::BranchCondition { .. } | Instruction::Jump { .. }
                                ));
                        if !checkable
                            || self.optional_effect_available(op, branch_is_seq, cursor)?
                        {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                _ => Ok(true),
            },
            Instruction::DrawCards(spec) => {
                let Some(entry) = self.window.resolving() else {
                    return Ok(true);
                };
                let count = self
                    .resolve_value_expr_at(entry.controller(), &spec.amount, cursor)?
                    .max(0.into());
                if !count.is_positive() {
                    return Ok(true);
                }
                let players = self.eval_player_selector_at(
                    entry.controller(),
                    Some(entry),
                    &spec.players,
                    cursor,
                )?;
                if players.is_empty() {
                    return Ok(true);
                }
                let current = self.evaluated_characteristics()?;
                for player in players {
                    let (_, prohibited) = self.draw_replacers(player)?;
                    if prohibited
                        || (count > 1.into() && self.player_draw_capped_at_one(&current, player)?)
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::RepeatLoop(_) => Ok(true),
            Instruction::ApplyContinuous(spec) => match &spec.payload {
                crate::toolbox::ContinuousPayload::DamageMultiplier { .. } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
                crate::toolbox::ContinuousPayload::ModifyAnyNumber { .. } => {
                    Ok(self.window.target_assessment().is_some()
                        && !self.legal_permanent_targets()?.is_empty())
                }
                crate::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                    let receiver_is_source = matches!(
                        spec.selector.as_ref(),
                        Some(crate::toolbox::ObjectQuery::Source)
                    ) || matches!(
                        spec.selector.as_ref(),
                        Some(crate::toolbox::ObjectQuery::EffectSubject(s))
                            if **s == crate::program::EffectSubject::AbilitySource
                    );
                    if receiver_is_source && **donor == crate::toolbox::ObjectQuery::Targets {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::InconsistentProgram)?;
                        let source_live = match entry.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => self
                                .window
                                .cards()
                                .get(source.id())
                                .is_some_and(|card| card.zone() == ObjectZone::Battlefield),
                            _ => false,
                        };
                        if !source_live {
                            return Ok(false);
                        }
                        let bound = self.instruction_target(entry)?;
                        let TargetRef::Object(donor_id) = bound.choice().target else {
                            return Ok(false);
                        };
                        return Ok(self
                            .window
                            .cards()
                            .get(donor_id)
                            .is_some_and(|card| card.zone() == ObjectZone::Battlefield));
                    }
                    Ok(true)
                }
                _ => Ok(true),
            },
            Instruction::StackOp(spec) => {
                if matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::ChooseFoundSpell
                        | crate::toolbox::StackOpKind::Encore
                        | crate::toolbox::StackOpKind::CastFoundSpell(_)
                ) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                } else if !spec.requires_stack_target()
                    || matches!(
                        spec.op,
                        crate::toolbox::StackOpKind::Retarget {
                            single_target_only: false,
                            ..
                        }
                    )
                {
                    Ok(true)
                } else {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
            }
            Instruction::ZoneOp(spec) => {
                if let Some((players, amount)) = spec.as_group_discard() {
                    let crate::program::AffectedPlayers::One(role) = players else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let player = self.resolving_player_identity_at(role, cursor)?;
                    let requested = self.resolve_value_expr_at(controller, amount, cursor)?;
                    let hand_count = self
                        .window
                        .cards()
                        .iter()
                        .filter(|card| {
                            card.zone() == ObjectZone::Hand(player) && card.card_id().is_some()
                        })
                        .count();
                    return Ok(!requested.is_positive()
                        || RulesInteger::from_usize(hand_count) >= requested);
                }
                if let Some((players, amount, primary, secondary)) = spec.as_group_sacrifice() {
                    let crate::program::AffectedPlayers::One(role) = players else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let player = self.resolving_player_identity_at(role, cursor)?;
                    let requested = self.resolve_value_expr_at(controller, amount, cursor)?;
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let matching_count = evaluated
                        .objects
                        .values()
                        .filter(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(player)
                                && self.window.cards().phased_out_under(view.object).is_none()
                                && primary.matches_static_characteristics(view, &excluded, || {
                                    self.permanent_mana_value(view.object)
                                })
                                && secondary.as_ref().is_none_or(|f| {
                                    f.matches_static_characteristics(view, &excluded, || {
                                        self.permanent_mana_value(view.object)
                                    })
                                })
                        })
                        .count();
                    return Ok(!requested.is_positive()
                        || RulesInteger::from_usize(matching_count) >= requested);
                }
                if let crate::toolbox::ZoneDest::Delayed(action) = &spec.destination {
                    return match action {
                        crate::toolbox::DelayedZoneAction::ReturnGraveyardToHand(_)
                        | crate::toolbox::DelayedZoneAction::ExileObjects(_)
                        | crate::toolbox::DelayedZoneAction::ReturnGraveyardCreatureWithCorpse(_)
                        | crate::toolbox::DelayedZoneAction::ReturnExiledTargetCohort { .. } => {
                            Err(EffectError::InconsistentProgram)
                        }
                        crate::toolbox::DelayedZoneAction::ReturnGraveyardCard(object) => {
                            Ok(self.delayed_graveyard_return_player(*object).is_some())
                        }
                        crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures => {
                            let entry = self
                                .window
                                .resolving()
                                .ok_or(EffectError::InconsistentProgram)?;
                            let bound = self.instruction_target(entry)?;
                            self.operation_available(instruction, bound.choice().target)
                        }
                        crate::toolbox::DelayedZoneAction::PutHandPermanentsOntoBattlefield {
                            ..
                        }
                        | crate::toolbox::DelayedZoneAction::SacrificeObjects(_)
                        | crate::toolbox::DelayedZoneAction::ReturnPermanentToHand(_)
                        | crate::toolbox::DelayedZoneAction::ReturnExileWithCounters { .. }
                        | crate::toolbox::DelayedZoneAction::ReturnExile(_) => Ok(true),
                    };
                }
                if matches!(spec.source, crate::toolbox::ObjectQuery::DestroyedThisWay) {
                    return Err(EffectError::InconsistentProgram);
                }
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Graveyard {
                        semantics: crate::toolbox::GraveyardSemantics::Sacrifice
                    }
                ) && let crate::toolbox::ObjectQuery::ZoneScan {
                    zone: crate::toolbox::QueryZone::BattlefieldControlledBy(player_sel),
                    filter,
                    ..
                } = &spec.source
                    && let Some(min) = Self::zone_op_required_min_expr(spec)
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr_at(controller, min, cursor)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let seats =
                        self.eval_player_selector_at(controller, Some(entry), player_sel, cursor)?;
                    let source = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        _ => None,
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    Ok(!seats.is_empty()
                        && seats.iter().all(|player| {
                            let matching_count = evaluated
                                .objects
                                .values()
                                .filter(|permanent| {
                                    permanent.zone == ObjectZone::Battlefield
                                        && permanent.controller == Some(*player)
                                        && self
                                            .window
                                            .cards()
                                            .phased_out_under(permanent.object)
                                            .is_none()
                                        && self.matches_object_filter(
                                            **filter, permanent, controller, source, &excluded,
                                            &evaluated,
                                        )
                                        && !evaluated.sacrifice_prohibited(permanent.object)
                                })
                                .count();
                            RulesInteger::from_usize(matching_count) >= requested
                        }))
                } else if let crate::toolbox::ObjectQuery::ZoneScan {
                    zone: crate::toolbox::QueryZone::Hand(player_sel),
                    filter,
                    slice,
                } = &spec.source
                    && let Some(min) = Self::zone_op_required_min_expr(spec)
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr_at(controller, min, cursor)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let seats =
                        self.eval_player_selector_at(controller, Some(entry), player_sel, cursor)?;
                    if seats.is_empty() {
                        return Ok(false);
                    }
                    for player in seats {
                        let hand_query = crate::toolbox::ObjectQuery::ZoneScan {
                            zone: crate::toolbox::QueryZone::Hand(Box::new(
                                crate::toolbox::PlayerSelector::Fixed(player),
                            )),
                            filter: filter.clone(),
                            slice: slice.clone(),
                        };
                        let matching = self.eval_object_query_at(
                            controller,
                            Some(entry),
                            &hand_query,
                            cursor,
                        )?;
                        if RulesInteger::from_usize(matching.len()) < requested {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                } else if let Some(min) = Self::zone_op_required_min_expr(spec)
                    && !matches!(
                        &spec.source,
                        crate::toolbox::ObjectQuery::ZoneScan {
                            zone: crate::toolbox::QueryZone::OutsideTheGame(_),
                            ..
                        }
                    )
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr_at(controller, min, cursor)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let mut candidates =
                        self.eval_object_query_at(controller, Some(entry), &spec.source, cursor)?;
                    if matches!(
                        spec.destination,
                        crate::toolbox::ZoneDest::Graveyard {
                            semantics: crate::toolbox::GraveyardSemantics::Sacrifice
                        }
                    ) {
                        let evaluated = self.evaluated_characteristics()?;
                        candidates.retain(|id| !evaluated.sacrifice_prohibited(*id));
                    }
                    Ok(RulesInteger::from_usize(candidates.len()) >= requested)
                } else {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    self.optional_query_has_required_count(
                        entry.controller(),
                        entry,
                        &spec.source,
                        cursor,
                    )
                }
            }
            Instruction::DealDamage(spec) => match &spec.recipients {
                crate::toolbox::DamageTargetQuery::FromGrantingPermanent => {
                    Err(EffectError::InconsistentProgram)
                }
                crate::toolbox::DamageTargetQuery::Targets => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(match self.instruction_target(entry)?.choice().target {
                        TargetRef::Player(player) => self.window.participants().contains(&player),
                        TargetRef::Object(card) => evaluated
                            .get(card)
                            .and_then(ObjectCharacteristics::damage_recipient)
                            .is_some(),
                        TargetRef::Stack(_) => false,
                    })
                }
                crate::toolbox::DamageTargetQuery::Relative(rel) => match rel.as_ref() {
                    crate::program::DamageRecipientsRef::Group(group) => {
                        let controller = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .controller();
                        Ok(!self.group_damage_recipients(*group, controller)?.is_empty())
                    }
                    _ => Ok(true),
                },
                crate::toolbox::DamageTargetQuery::TargetControllersCreatures { .. }
                | crate::toolbox::DamageTargetQuery::FromPower(_)
                | crate::toolbox::DamageTargetQuery::CreaturePowerToOther { .. }
                | crate::toolbox::DamageTargetQuery::DivideThree
                | crate::toolbox::DamageTargetQuery::OrderedTargets { .. } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
                _ => Ok(true),
            },
            Instruction::MutateObject(spec) => {
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::ReturnEarthbentCard
                    )
                ) {
                    Err(EffectError::InconsistentProgram)
                } else if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::Earthbend { .. }
                        | crate::toolbox::ObjectMutation::Combat(
                            crate::toolbox::ObjectCombatOp::SoulbondPair { .. }
                        )
                        | crate::toolbox::ObjectMutation::StateMarker(
                            crate::toolbox::ObjectStateMarkerOp::RememberPermanentTarget
                        )
                        | crate::toolbox::ObjectMutation::KeywordZoneAction(
                            crate::toolbox::KeywordZoneOp::ExileDefeatedSiege
                                | crate::toolbox::KeywordZoneOp::SacrificeEvoked
                        )
                        | crate::toolbox::ObjectMutation::ResolveGrowth(_)
                        | crate::toolbox::ObjectMutation::ResolveCounterKeyword(_)
                        | crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToObject {
                                ability: Some(_),
                                ..
                            }
                        )
                ) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                } else if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::StateMarker(
                        crate::toolbox::ObjectStateMarkerOp::AdvanceClassLevel(_)
                            | crate::toolbox::ObjectStateMarkerOp::SolveCase
                            | crate::toolbox::ObjectStateMarkerOp::SetPrepared
                            | crate::toolbox::ObjectStateMarkerOp::Harness
                            | crate::toolbox::ObjectStateMarkerOp::Motivate
                            | crate::toolbox::ObjectStateMarkerOp::BecomeMonstrous { .. }
                            | crate::toolbox::ObjectStateMarkerOp::UnlockDoor { .. }
                            | crate::toolbox::ObjectStateMarkerOp::PutSticker { .. }
                    ) | crate::toolbox::ObjectMutation::Counters(
                        crate::toolbox::CounterOp::Distribute { .. }
                    ) | crate::toolbox::ObjectMutation::Combat(
                        crate::toolbox::ObjectCombatOp::Enlist
                            | crate::toolbox::ObjectCombatOp::ReselectAttackDefender
                    ) | crate::toolbox::ObjectMutation::Explore
                        | crate::toolbox::ObjectMutation::Connive { .. }
                        | crate::toolbox::ObjectMutation::TokenAttach(_)
                        | crate::toolbox::ObjectMutation::ResolveKeywordTrigger(_)
                        | crate::toolbox::ObjectMutation::Ninjutsu
                        | crate::toolbox::ObjectMutation::Unearth
                        | crate::toolbox::ObjectMutation::Myriad
                        | crate::toolbox::ObjectMutation::KeywordZoneAction(
                            crate::toolbox::KeywordZoneOp::ScheduleArtifactReturn(_)
                                | crate::toolbox::KeywordZoneOp::ExileUnearthed(_)
                                | crate::toolbox::KeywordZoneOp::SacrificeStateTriggerSource
                                | crate::toolbox::KeywordZoneOp::ExileHauntingTarget
                                | crate::toolbox::KeywordZoneOp::AuraSwap
                        )
                        | crate::toolbox::ObjectMutation::ResolveTransfer(_)
                        | crate::toolbox::ObjectMutation::ResolvePowerAbility(_)
                ) {
                    Ok(true)
                } else if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let targets = self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        &spec.source,
                        cursor,
                    )?;
                    if targets.is_empty() {
                        return Ok(entry
                            .targets()
                            .targets()
                            .iter()
                            .any(|b| !matches!(b.choice().target, TargetRef::Object(_))));
                    }
                    let mut any_work = false;
                    for card in targets {
                        let card_ok = if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::Combat(
                                crate::toolbox::ObjectCombatOp::RemoveFromCombat
                            )
                        ) {
                            self.combat.as_ref().is_some_and(|combat| {
                                combat.attacker(card).is_some() || combat.blocker(card).is_some()
                            })
                        } else if let crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Remove { kind, amount }
                            | crate::toolbox::CounterOp::RemoveExact { kind, amount },
                        ) = &spec.op
                        {
                            let needed = self
                                .resolve_value_expr_at(entry.controller(), amount, cursor)?
                                .max(0.into());
                            let evaluated = if needed.is_positive() {
                                Some(self.evaluated_characteristics()?)
                            } else {
                                None
                            };
                            self.window
                                .cards()
                                .get(card)
                                .is_some_and(|v| v.zone() == ObjectZone::Battlefield)
                                && (!needed.is_positive()
                                    || evaluated.as_ref().is_some_and(|ev| {
                                        self.removable_permanent_counters(ev, card, *kind) >= needed
                                    }))
                        } else {
                            self.window
                                .cards()
                                .get(card)
                                .is_some_and(|v| v.zone() == ObjectZone::Battlefield)
                        };
                        if card_ok {
                            any_work = true;
                            break;
                        }
                    }
                    Ok(any_work)
                } else if let crate::toolbox::ZoneSelection::Prompt { min, .. } = &spec.selection {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr_at(controller, min, cursor)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let candidates = self.mutate_object_cost_candidates(entry, spec, cursor)?;
                    Ok(RulesInteger::from_usize(candidates.len()) >= requested)
                } else if let crate::toolbox::ObjectMutation::Counters(
                    crate::toolbox::CounterOp::RemoveExact { kind, amount },
                ) = &spec.op
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let needed = self
                        .resolve_value_expr_at(controller, amount, cursor)?
                        .max(0.into());
                    if !needed.is_positive() {
                        return Ok(true);
                    }
                    let selected =
                        self.eval_object_query_at(controller, Some(entry), &spec.source, cursor)?;
                    let evaluated = self.evaluated_characteristics()?;
                    let available = selected.into_iter().fold(RulesInteger::from(0), |acc, id| {
                        acc.plus(&self.removable_permanent_counters(&evaluated, id, *kind))
                    });
                    Ok(available >= needed)
                } else if matches!(spec.source, crate::toolbox::ObjectQuery::Source) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    Ok(matches!(
                        entry.kind(),
                        StackKind::TriggeredAbility { source }
                            | StackKind::ActivatedAbility { source }
                            if self
                                .window
                                .cards()
                                .get(source.id())
                                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    ))
                } else {
                    Ok(true)
                }
            }
            Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::CreateTokens { .. } => Ok(true),
            Instruction::SearchLibrary { filter } => {
                if self.resolving_player_at(filter.searcher, cursor).is_err() {
                    return Ok(false);
                }
                if let crate::program::SearchSource::MultiZone { owner, .. } = filter.source
                    && self.resolving_player_at(owner, cursor).is_err()
                {
                    return Ok(false);
                }
                if let Some(host) = filter.curse_host() {
                    Ok(self.searched_curse_host(host)?.is_some())
                } else {
                    Ok(true)
                }
            }
            Instruction::OptionalSequence { .. } => Err(EffectError::InconsistentProgram),
            Instruction::Jump { .. } => {
                if is_sequence {
                    Ok(true)
                } else {
                    Err(EffectError::InconsistentProgram)
                }
            }
        }
    }

    pub(super) fn begin_rebound_buyback_choice(
        &mut self,
        entry: &crate::stack_window::StackEntry,
    ) -> Result<Option<EffectDecision>, EffectError> {
        let StackKind::CardSpell(object) = entry.kind() else {
            return Ok(None);
        };
        if matches!(
            self.payloads.get(&entry.id()),
            Some(StackPayload::Instructions(payload))
                if payload.exile_on_resolve_optional == Some(false)
        ) {
            let cursor = self
                .resolution_cursor()
                .ok_or(EffectError::WrongResolutionFrame)?
                .clone();
            self.pending_work = Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
                rebound_or_buyback: false,
                cast: None,
                cursor,
                chooser: entry.controller(),
                options: BTreeSet::from([
                    OptionalEffectChoice::Take,
                    OptionalEffectChoice::Decline,
                ]),
            })));
            return Ok(self.pending_resolution_decision());
        }
        let payload_exile_if_gy = matches!(
            self.payloads.get(&entry.id()),
            Some(StackPayload::Instructions(p)) if p.exile_if_graveyard
        );
        let via_flashback = entry.cast_with_flashback()
            || entry.exiles_if_put_into_graveyard()
            || payload_exile_if_gy;
        let flashback_vs_adventure = via_flashback
            && self
                .stack_copiable_spell_subtypes(entry.id())
                .is_some_and(|types| types.contains(&crate::program::SpellSubtype::Adventure));
        // CR 702.34a: Flashback's "exile instead of putting anywhere else" always overrides Buyback
        // (unlike Buyback + Rebound or Buyback + non-Flashback graveyard-exile permissions).
        let buyback_competes = entry.bought_back() && !entry.cast_with_flashback();
        if (!buyback_competes && !flashback_vs_adventure)
            || (!via_flashback && !entry.cast_from_controllers_hand())
            || !matches!(
                self.payloads.get(&entry.id()),
                Some(StackPayload::Instructions(payload))
                    if payload.rebound_over_buyback.is_none()
                        && (!payload.exile_on_resolve || flashback_vs_adventure)
            )
            || (!via_flashback && {
                let eval = self.evaluated_characteristics()?;
                !eval.get(*object).is_some_and(|c| {
                    c.has_keyword(KeywordAbility::Rebound)
                        || self.spell_has_granted_keyword(
                            &eval,
                            c,
                            entry.controller(),
                            KeywordAbility::Rebound,
                        )
                })
            })
        {
            return Ok(None);
        }
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?
            .clone();
        self.pending_work = Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
            rebound_or_buyback: true,
            cast: None,
            cursor,
            chooser: entry.controller(),
            options: BTreeSet::from([OptionalEffectChoice::Take, OptionalEffectChoice::Decline]),
        })));
        Ok(self.pending_resolution_decision())
    }
    pub(super) fn begin_resolution_choice(
        &mut self,
        instruction: &Instruction,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        match instruction {
            op if matches!(op, Instruction::OptionalSequence { .. })
                || matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                                crate::program::CounterKeyword::SuspendLastCounter
                            )
                        )
                )
                || matches!(
                    op,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::Cascade
                                | crate::toolbox::StackOpKind::CascadeBottom
                                | crate::toolbox::StackOpKind::MadnessCast
                                | crate::toolbox::StackOpKind::MiracleCast(_)
                                | crate::toolbox::StackOpKind::CastFoundSpell(_)
                                | crate::toolbox::StackOpKind::CastDefeatedSiege
                                | crate::toolbox::StackOpKind::ReboundCast(_)
                        )
                )
                || matches!(
                    op,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::PlayerMutation::OfferSourceCounters { .. }
                        )
                ) =>
            {
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .clone();
                let (chooser, available, cast) = match instruction {
                    Instruction::OptionalSequence {
                        chooser,
                        instructions,
                    } => {
                        if (*chooser == ResolvingPlayer::CombatDamageSourceController
                            && self.combat_damage_source_controller()?.is_none())
                            || (*chooser == ResolvingPlayer::HighestEntrantController
                                && self.highest_entrant_controller()?.is_none())
                        {
                            let next = cursor
                                .instruction
                                .checked_add(1)
                                .and_then(|n| n.checked_add(*instructions))
                                .ok_or(EffectError::InconsistentProgram)?;
                            self.resolution_cursor_mut()
                                .ok_or(EffectError::WrongResolutionFrame)?
                                .instruction = next;
                            return Ok(true);
                        }

                        let player = self.resolving_player_identity_at(*chooser, Some(&cursor))?;
                        let available = self.optional_sequence_available(&cursor, *instructions)?;
                        (player, available, None)
                    }
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::PlayerMutation::OfferSourceCounters { .. }
                        ) =>
                    {
                        let source = self.trigger_source_for_counters()?;
                        let available = self
                            .window
                            .cards()
                            .get(source)
                            .is_some_and(|o| o.zone() == ObjectZone::Battlefield);
                        (
                            self.resolving_player(ResolvingPlayer::Controller)?,
                            available,
                            None,
                        )
                    }
                    _ => {
                        if matches!(
                            instruction,
                            Instruction::StackOp(spec)
                                if matches!(spec.op, crate::toolbox::StackOpKind::CascadeBottom)
                        ) {
                            let ids = self.cascade_remaining(cursor.entry)?;
                            if ids.len() <= 1 {
                                self.return_cascade_cards(&cursor, &ids, append)?;
                            } else {
                                let chooser = self.resolving_player(ResolvingPlayer::Controller)?;
                                self.pending_work = Some(PendingWork::OptionalEffect(Box::new(
                                    OptionalEffectWork {
                                        rebound_or_buyback: false,
                                        cast: None,
                                        cursor,
                                        chooser,
                                        options: BTreeSet::new(),
                                    },
                                )));
                            }
                            return Ok(true);
                        }
                        if matches!(
                            instruction,
                            Instruction::StackOp(spec)
                                if matches!(spec.op, crate::toolbox::StackOpKind::Cascade)
                        ) {
                            if self.cascade_batch(cursor.entry).is_none() {
                                self.exile_for_cascade(&cursor, append)?;
                            }
                            let actor = self.resolving_player(ResolvingPlayer::Controller)?;
                            if let Some(as_you_cascade_ops) =
                                self.next_as_you_cascade_body(cursor.entry, actor)?
                            {
                                let remaining = self.cascade_remaining(cursor.entry)?;
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_moved_objects = remaining;
                                }
                                self.splice_before_current(
                                    cursor.entry,
                                    cursor.instruction,
                                    &as_you_cascade_ops,
                                )?;
                                return Ok(true);
                            }
                        }
                        let Some(cast) = self.exiled_cast_offer(instruction)? else {
                            if matches!(
                                instruction,
                                Instruction::StackOp(spec)
                                    if matches!(spec.op, crate::toolbox::StackOpKind::MadnessCast)
                            ) {
                                self.finish_declined_madness(&cursor, append)?;
                            }
                            self.advance_instruction()?;
                            return Ok(true);
                        };
                        (self.resolving_cast_actor(instruction)?, true, Some(cast))
                    }
                };
                let mut options = BTreeSet::from([OptionalEffectChoice::Decline]);
                if available {
                    options.insert(OptionalEffectChoice::Take);
                }
                self.pending_work =
                    Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
                        rebound_or_buyback: false,
                        cast,
                        cursor,
                        chooser,
                        options,
                    })));
                self.skip_unpayable_optional_after_departure()?;
            }
            Instruction::PromptChoice(spec) if spec.as_mana_payment_with_selector().is_some() => {
                let Some((
                    payer_selector,
                    fixed,
                    extra_generic,
                    paid_destination,
                    declined_destination,
                )) = spec.as_mana_payment_with_selector()
                else {
                    unreachable!();
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .clone();
                let resolving = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let controller = resolving.controller();
                let x_already_bound = resolving.chosen_x().is_some();
                let (defines_x, x_factor) =
                    if !x_already_bound && *extra_generic == ValueExpr::chosen_x() {
                        (true, RulesInteger::from(1))
                    } else if !x_already_bound
                        && let ValueExpr::Scale { expr, factor } = extra_generic
                        && **expr == ValueExpr::chosen_x()
                        && factor.is_positive()
                    {
                        (true, factor.clone())
                    } else {
                        (false, RulesInteger::from(1))
                    };
                let mut cost = fixed.clone();
                if !defines_x {
                    let extra = self
                        .resolve_value_expr(controller, extra_generic)?
                        .max(0.into());
                    cost.generic = cost.generic.plus(&extra);
                }
                let snow_required = if let Some(snow_expr) = spec.mana_payment_snow_required() {
                    let snow = self
                        .resolve_value_expr(controller, snow_expr)?
                        .max(0.into());
                    cost.generic = cost.generic.plus(&snow);
                    snow
                } else {
                    RulesInteger::from(0)
                };
                let payer = match payer_selector {
                    crate::toolbox::PlayerSelector::Resolving(rp) => {
                        self.resolving_player_identity_at(*rp, Some(&cursor))?
                    }
                    sel => {
                        match self
                            .eval_player_selector_at(
                                controller,
                                Some(resolving),
                                sel,
                                Some(&cursor),
                            )?
                            .into_iter()
                            .next()
                        {
                            Some(seat) => seat,
                            None => {
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_action_succeeded = false;
                                }
                                self.set_instruction(declined_destination)?;
                                return Ok(true);
                            }
                        }
                    }
                };
                let restricted_colors = self
                    .payloads
                    .get(&cursor.entry)
                    .and_then(StackPayload::instructions)
                    .and_then(|ops| ops.get(cursor.instruction + 1))
                    .is_some_and(|op| {
                        matches!(
                            op,
                            Instruction::MutatePlayer(spec)
                                if matches!(
                                    spec.op,
                                    crate::toolbox::PlayerMutation::KeywordAction(
                                        crate::toolbox::PlayerKeywordAction::ExtortDrain
                                    )
                                )
                        )
                    })
                    .then_some([ManaType::White, ManaType::Black]);
                self.start_resolution_payment(
                    ResolutionPaymentWork {
                        variable: defines_x,
                        defines_x,
                        x_factor,
                        record_last_action: true,
                        restricted_colors,
                        snow_required,
                        cursor,
                        payer,
                        cost,
                        paid_destination,
                        declined_destination,
                    },
                    append,
                )?;
            }
            Instruction::Jump { .. }
            | Instruction::ZoneOp(_)
            | Instruction::DrawCards(_)
            | Instruction::MutateObject(_)
            | Instruction::AdjustLife(_)
            | Instruction::DealDamage(_)
            | Instruction::MutatePlayer(_)
            | Instruction::ApplyContinuous(_)
            | Instruction::PromptChoice(_)
            | Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::StackOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::RepeatLoop(_)
            | Instruction::CreateTokens { .. }
            | Instruction::FixedTargetClause(_)
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::SearchLibrary { .. }
            | Instruction::OptionalSequence { .. } => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn mana_activation_parent(&self, actor: SeatId) -> Result<ManaParent, EffectError> {
        if let Some(PendingWork::Combat(cursor)) = &self.pending_work
            && self.is_paying_attack_cost()
        {
            if !self.can_activate_mana_for_pending(actor, cursor.frame.chooser()) {
                return Err(EffectError::WrongChooser);
            }
            return Ok(ManaParent::CombatPayment(Box::new(cursor.clone())));
        }
        if let Some(PendingWork::CastRecovery(frame)) = &self.pending_work {
            if frame.payer() != actor {
                return Err(EffectError::WrongChooser);
            }
            let parent = self
                .deferred_mana_cast
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?
                .parent_entry;
            return Ok(ManaParent::Recovery(frame.as_ref().clone(), parent));
        }
        if let Some(PendingWork::ResolutionPayment(work)) = &self.pending_work {
            if self.window.resolving().map(|entry| entry.id()) != Some(work.cursor.entry) {
                return Err(EffectError::WrongResolutionPaymentFrame);
            }
            if work.payer != actor {
                return Err(EffectError::WrongChooser);
            }
            return Ok(ManaParent::Payment(work.as_ref().clone()));
        }
        self.ensure_resolution_or_idle()?;
        self.window.validate_action_actor(actor)?;
        Ok(ManaParent::Priority)
    }

    fn trigger_source_for_counters(&self) -> Result<ObjectId, EffectError> {
        match self.window.resolving().map(|entry| entry.kind()) {
            Some(StackKind::TriggeredAbility { source }) => Ok(source.id()),
            _ => Err(EffectError::InconsistentProgram),
        }
    }
    pub(super) fn add_source_counters(
        &mut self,
        source: ObjectId,
        entry: StackEntryId,
        instruction: usize,
        amount: RulesInteger,
        placement: CounterPlacement,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        let added = PowerToughnessCounters {
            plus_one: amount,
            minus_one: 0.into(),
        };
        let mut added = self.adjusted_pt_counters(&before.view().evaluated, source, added, None)?;
        if added.plus_one.is_positive() {
            let affected_player = before
                .view()
                .evaluated
                .get(source)
                .and_then(|p| p.controller)
                .or_else(|| self.window.cards().get(source).map(|c| c.owner()))
                .ok_or(EffectError::InconsistentProgram)?;
            let replaced = self.apply_put_counters_event_replacement_with_origin(
                &before.view().evaluated,
                Some(source),
                affected_player,
                CounterKind::PlusOne,
                &added.plus_one,
                placement == CounterPlacement::Modular,
                EventCause::Instruction { entry, instruction },
                append,
            )?;
            added.plus_one = replaced.unwrap_or_else(|| 0.into());
        }
        if added.plus_one.is_positive() {
            self.characteristics.place_counters(source, &added)?;
        }
        if placement == CounterPlacement::Renown {
            self.characteristics.renowned.insert(source);
        }
        self.emit_from(
            EventCause::Instruction { entry, instruction },
            &before,
            None,
            append,
            |old, new, _| {
                let mut changes = Vec::new();
                match placement {
                    CounterPlacement::Renown => {
                        changes.push(RulesOccurrence::BecameRenowned { object: source })
                    }
                    CounterPlacement::Evolve if added.plus_one.is_positive() => {
                        changes.push(RulesOccurrence::CreatureEvolved { object: source })
                    }
                    CounterPlacement::Training if added.plus_one.is_positive() => {
                        let ctrl = new
                            .evaluated
                            .get(source)
                            .and_then(|v| v.controller)
                            .or_else(|| new.window.cards().get(source).map(|c| c.owner()));
                        if let Some(controller) = ctrl {
                            changes.push(RulesOccurrence::CreatureTrained {
                                object: source,
                                controller,
                            });
                            changes.push(RulesOccurrence::KeywordActionPerformed {
                                player: controller,
                                action: crate::program::PlayerTriggerAction::Trained,
                            });
                        }
                    }
                    CounterPlacement::Mentor(mentor) => {
                        changes.push(RulesOccurrence::CreatureMentored {
                            source: mentor,
                            target: source,
                        })
                    }
                    _ => {}
                }
                if added.plus_one.is_positive() {
                    changes.push(RulesOccurrence::CountersPlaced {
                        object: source,
                        before: old.characteristics.counters(source),
                        after: new.characteristics.counters(source),
                        added,
                        before_appearance: Box::new(
                            old.appearance(source)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                        after_appearance: Box::new(
                            new.appearance(source)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                    });
                }
                Ok(changes)
            },
        )
    }
    pub(super) fn resume_optional_effect(
        &self,
        expected: u64,
        frame: &OptionalEffectFrame,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_resolution_decision() != Some(EffectDecision::OptionalEffect(frame.clone()))
        {
            return Err(EffectError::WrongOptionalEffectFrame);
        }
        if actor != frame.chooser {
            return Err(EffectError::WrongChooser);
        }
        let mut mana_abilities = vec![];
        let (choice, cast_payment) = match reply {
            DecisionReply::ImpulseCast {
                target,
                payment,
                mana_abilities: planned,
            } if frame.cast.as_ref().is_some_and(|offer| {
                matches!(
                    offer.ability,
                    ExileCastAbility::Miracle
                        | ExileCastAbility::Impulse
                        | ExileCastAbility::RevealedLibrary
                        | ExileCastAbility::Commander
                        | ExileCastAbility::FoundSpell
                        | ExileCastAbility::MatchingHand
                        | ExileCastAbility::Siege
                        | ExileCastAbility::TargetedGraveyard
                )
            }) =>
            {
                mana_abilities = planned;
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::CascadeCast { target, payment }
                if frame
                    .cast
                    .as_ref()
                    .is_some_and(|offer| offer.ability == ExileCastAbility::Cascade) =>
            {
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::MadnessCast {
                target,
                payment,
                mana_abilities: planned,
            } if frame
                .cast
                .as_ref()
                .is_some_and(|offer| offer.ability == ExileCastAbility::Madness) =>
            {
                mana_abilities = planned;
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::OptionalEffect(value) => (value, None),
            DecisionReply::ReboundCast { target, payment }
                if frame
                    .cast
                    .as_ref()
                    .is_some_and(|offer| offer.ability == ExileCastAbility::Rebound) =>
            {
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::SuspendCast { target, payment } if frame.suspended_cast().is_some() => {
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            _ => return Err(EffectError::WrongDecisionKind),
        };
        if !frame.options.contains(&choice) {
            return Err(EffectError::IllegalOptionalEffect);
        }
        let mut next = self.clone();
        let Some(PendingWork::OptionalEffect(mut work)) = next.pending_work.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        let mut append = RulesJournal::default();
        let mut continue_current_instruction = false;
        let destination = if frame.rebound_or_buyback {
            let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&frame.entry)
            else {
                return Err(EffectError::InconsistentProgram);
            };
            payload.rebound_over_buyback = Some(choice == OptionalEffectChoice::Take);
            frame.instruction
        } else if matches!(
            next.payloads.get(&frame.entry),
            Some(StackPayload::Instructions(payload))
                if payload.exile_on_resolve_optional == Some(false)
                    && frame.instruction == payload.body.instructions.len()
        ) {
            let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&frame.entry)
            else {
                return Err(EffectError::InconsistentProgram);
            };
            payload.exile_on_resolve_optional = Some(true);
            payload.exile_on_resolve = choice == OptionalEffectChoice::Take;
            continue_current_instruction = true;
            frame.instruction
        } else {
            let instruction = next
                .payloads
                .get(&frame.entry)
                .and_then(StackPayload::instructions)
                .and_then(|program| program.get(frame.instruction))
                .ok_or(EffectError::InconsistentProgram)?;
            let is_madness = matches!(
                instruction,
                Instruction::StackOp(spec)
                    if matches!(spec.op, crate::toolbox::StackOpKind::MadnessCast)
            );
            match instruction {
                op if matches!(
                    op,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::Cascade
                                | crate::toolbox::StackOpKind::MadnessCast
                                | crate::toolbox::StackOpKind::MiracleCast(_)
                                | crate::toolbox::StackOpKind::CastFoundSpell(_)
                                | crate::toolbox::StackOpKind::CastDefeatedSiege
                                | crate::toolbox::StackOpKind::ReboundCast(_)
                        )
                ) || matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                                crate::program::CounterKeyword::SuspendLastCounter
                            )
                        )
                ) =>
                {
                    if choice == OptionalEffectChoice::Take {
                        let offer = frame
                            .cast
                            .as_ref()
                            .ok_or(EffectError::IllegalOptionalEffect)?;
                        let (target, payment) = cast_payment.unwrap_or_default();
                        let offer = if payment.split_half == Some(crate::program::SplitHalf::Right)
                        {
                            offer.split_right.as_deref()
                        } else if payment.adventure {
                            offer.adventure.as_deref()
                        } else {
                            offer.normal_available.then_some(offer)
                        }
                        .ok_or(EffectError::IllegalOptionalEffect)?;
                        if !(if payment.use_alternative && offer.alternative_targetless {
                            target.is_none()
                                && payment.modes.is_empty()
                                && payment.permanent_targets.is_empty()
                                && payment.fixed_targets.is_empty()
                        } else {
                            match (&offer.targets, target) {
                                (None, None) => true,
                                (Some(choices), Some(target)) => choices.contains(&target),
                                _ => false,
                            }
                        }) {
                            return Err(EffectError::IllegalTarget);
                        }
                        let play_suspended_land = offer.ability
                            == crate::effects::ExileCastAbility::Suspend
                            && next.copiable_program(offer.spell).is_some_and(|program| {
                                program.has_type(CardType::Land)
                                    || (payment.modal_back
                                        && program
                                            .modal_back
                                            .as_deref()
                                            .is_some_and(|b| b.has_type(CardType::Land)))
                            });
                        if play_suspended_land {
                            // CR 702.62a / CR 305.2 / CR 305.3 / CR 305.9 / CR 712.12:
                            // A suspended land (or MDFC land back face) is played as a land
                            // during resolution of the suspend trigger, consuming a land play
                            // for the turn and never gaining suspend's haste.
                            if !next.is_active_seat(actor) {
                                return Err(EffectError::IllegalOptionalEffect);
                            }
                            let allowance = next.land_play_allowance(actor)?;
                            if let Some(t) = turn {
                                t.record_land_play_for(actor, &allowance)
                                    .map_err(|_| EffectError::IllegalOptionalEffect)?;
                            } else {
                                let played = next
                                    .characteristics
                                    .lands_played_this_turn
                                    .get(&actor)
                                    .copied()
                                    .unwrap_or(0);
                                if RulesInteger::from(i64::from(played)) >= allowance {
                                    return Err(EffectError::IllegalOptionalEffect);
                                }
                            }
                            let before_land = next.rules_snapshot(turn)?;
                            let (window, mut record) =
                                next.window.record_land_play_during_resolution(
                                    next.window.revision(),
                                    actor,
                                    offer.spell,
                                    ObjectDestination::Battlefield { controller: actor },
                                )?;
                            next.window = window;
                            let is_mdfc_land_back = payment.modal_back
                                && next.copiable_program(record.after.id()).is_some_and(|p| {
                                    p.modal_back
                                        .as_deref()
                                        .is_some_and(|b| b.has_type(CardType::Land))
                                });
                            if is_mdfc_land_back {
                                let _ =
                                    next.window.set_transformed_in_zone(record.after.id(), true);
                                if let Some(updated) =
                                    next.window.cards().get(record.after.id()).cloned()
                                {
                                    record.after = updated;
                                }
                            }
                            let count = next
                                .characteristics
                                .lands_played_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                            next.resolution_land_plays_consumed.push(actor);
                            let movement = crate::object_identity::ObjectMovement {
                                before: record.before.clone(),
                                after: record.after.clone(),
                            };
                            next.characteristics
                                .register_battlefield_entry(record.after.id())?;
                            next.emit_from(
                                crate::occurrence::EventCause::Instruction {
                                    entry: frame.entry,
                                    instruction: frame.instruction,
                                },
                                &before_land,
                                turn,
                                &mut append,
                                |previous, current, controllers| {
                                    Ok(vec![zone_occurrence_at(
                                        previous,
                                        current,
                                        &movement,
                                        crate::occurrence::ZoneReason::LandPlay,
                                        controllers,
                                    )?])
                                },
                            )?;
                        } else {
                            let (cast, _, journal) = next
                                .cast_in_context(
                                    next.revision,
                                    actor,
                                    offer.spell,
                                    target,
                                    payment,
                                    turn,
                                    Some(ResolvingCast {
                                        parent: frame.entry,
                                        kind: offer.ability,
                                        mana_abilities: &mana_abilities,
                                        immediate_override: None,
                                        chooser_override: None,
                                    }),
                                )?
                                .into_parts();
                            let cast_entry_id = cast.window.entries().last().map(|e| e.id());
                            next = cast;
                            if let Some(cast_entry_id) = cast_entry_id {
                                work.cursor
                                    .results
                                    .cast_stack_entries_this_resolution
                                    .push(cast_entry_id);
                            }
                            append.append(journal);
                        }
                    } else if is_madness {
                        next.finish_declined_madness(&work.cursor, &mut append)?;
                    }
                    frame
                        .instruction
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?
                }
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::PlayerMutation::OfferSourceCounters { .. }
                    ) =>
                {
                    let crate::toolbox::PlayerMutation::OfferSourceCounters {
                        amount,
                        placed_destination,
                        declined_destination,
                    } = &spec.op
                    else {
                        unreachable!();
                    };
                    let destination = if choice == OptionalEffectChoice::Take {
                        *placed_destination
                    } else {
                        *declined_destination
                    };
                    let amount = amount.clone();
                    if choice == OptionalEffectChoice::Take && amount.is_positive() {
                        next.add_source_counters(
                            next.trigger_source_for_counters()?,
                            frame.entry,
                            frame.instruction,
                            amount,
                            CounterPlacement::Ordinary,
                            &mut append,
                        )?;
                    }
                    destination
                }
                Instruction::StackOp(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::StackOpKind::CopyOnCast(
                            crate::program::CastCopyKeyword::OfferCopyToOtherPlayers
                        )
                    ) =>
                {
                    next.accept_copy_offer(
                        frame.entry,
                        actor,
                        choice == OptionalEffectChoice::Take,
                    )?;
                    continue_current_instruction = true;
                    frame.instruction
                }
                Instruction::OptionalSequence { instructions, .. } => {
                    let next_idx = work
                        .cursor
                        .instruction
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                    if choice == OptionalEffectChoice::Take {
                        let end_idx = next_idx
                            .checked_add(*instructions)
                            .ok_or(EffectError::InconsistentProgram)?;
                        if *instructions > 1
                            && next.is_compound_cost_slice(frame.entry, next_idx, end_idx)?
                        {
                            work.cursor.compound_cost_end = Some(end_idx);
                        }
                        next_idx
                    } else {
                        work.cursor.compound_cost_end = None;
                        work.cursor.results.last_action_succeeded = false;
                        work.cursor.results.last_action_count = Some(0.into());
                        next_idx
                            .checked_add(*instructions)
                            .ok_or(EffectError::InconsistentProgram)?
                    }
                }
                _ => return Err(EffectError::InconsistentProgram),
            }
        };
        next.revision = revision;
        if next.deferred_mana_cast.is_some() {
            if !frame.rebound_or_buyback {
                work.cursor.instruction = destination;
            }
            let deferred = next
                .deferred_mana_cast
                .as_mut()
                .ok_or(EffectError::InconsistentProgram)?;
            if deferred.kind == ExileCastAbility::Impulse {
                work.cursor.impulse.decided = false;
                work.cursor.impulse.cast = false;
            }
            deferred.parent_cursor = Some(work.cursor);
            let damage = std::mem::take(&mut deferred.damage_journal);
            append.records.insert(
                0,
                crate::occurrence::RulesRecord::OptionalEffectOutcome {
                    entry: frame.entry,
                    instruction: frame.instruction,
                    chooser: actor,
                    outcome: choice,
                    next: destination,
                },
            );
            return next.progress_rules(damage, vec![], vec![], DrawJournal::default(), append);
        }
        next.pending_work = Some(PendingWork::Resolution(work.cursor));
        if !frame.rebound_or_buyback && !continue_current_instruction {
            next.set_instruction(destination)?;
        }
        append.records.insert(
            0,
            crate::occurrence::RulesRecord::OptionalEffectOutcome {
                entry: frame.entry,
                instruction: frame.instruction,
                chooser: actor,
                outcome: choice,
                next: destination,
            },
        );
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )
    }

    pub(super) fn resume_resolution_payment(
        &self,
        expected: u64,
        frame: &ResolutionPaymentFrame,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_resolution_decision()
            != Some(EffectDecision::ResolutionPayment(frame.clone()))
        {
            return Err(EffectError::WrongResolutionPaymentFrame);
        }
        if actor != frame.payer {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::ResolutionPayment(reply) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        let mut next = self.clone();
        let Some(PendingWork::ResolutionPayment(mut work)) = next.pending_work.take() else {
            return Err(EffectError::WrongResolutionPaymentFrame);
        };
        let mut append = RulesJournal::default();
        let outcome = match reply {
            ResolutionPaymentReply::Pay(allocation) => {
                let spend_policy = self.general_mana_spend_policy(work.payer);
                if work.restricted_colors.is_some_and(|colors| {
                    allocation.spend.iter().any(|spend| {
                        !colors
                            .iter()
                            .any(|&req| spend_policy.can_pay_pip(spend.mana_type, req))
                    })
                }) {
                    return Err(EffectError::InvalidManaPayment(
                        crate::mana::ManaPaymentError::MissingRequired,
                    ));
                }
                let mut paid_x: Option<RulesInteger> = None;
                if work.defines_x {
                    let amount = allocation
                        .spend
                        .iter()
                        .fold(RulesInteger::from(0), |total, row| total.plus(&row.amount));
                    let fixed_total = work.cost.total();
                    if amount < fixed_total {
                        return Err(EffectError::InvalidManaPayment(
                            crate::mana::ManaPaymentError::WrongTotal,
                        ));
                    }
                    let extra = amount.minus(&fixed_total);
                    let x = if work.x_factor > 1.into() {
                        let factor =
                            work.x_factor
                                .to_usize()
                                .ok_or(EffectError::InvalidManaPayment(
                                    crate::mana::ManaPaymentError::WrongTotal,
                                ))?;
                        let extra_u = extra.to_usize().ok_or(EffectError::InvalidManaPayment(
                            crate::mana::ManaPaymentError::WrongTotal,
                        ))?;
                        if factor == 0 || extra_u % factor != 0 {
                            return Err(EffectError::InvalidManaPayment(
                                crate::mana::ManaPaymentError::WrongTotal,
                            ));
                        }
                        RulesInteger::from_usize(extra_u / factor)
                    } else {
                        extra.clone()
                    };
                    work.cost.generic = work.cost.generic.plus(&extra);
                    if work.record_last_action {
                        work.cursor.results.last_action_count = Some(x.clone());
                        work.cursor.results.last_action_succeeded = x.is_positive();
                    }
                    paid_x = Some(x);
                } else if work.variable {
                    let amount = allocation
                        .spend
                        .iter()
                        .fold(RulesInteger::from(0), |total, row| total.plus(&row.amount));
                    work.cost = ManaCost::generic(amount.clone());
                    work.cursor.impulse.contributions = Some(
                        work.cursor
                            .impulse
                            .contributions
                            .as_ref()
                            .map_or(amount.clone(), |total| total.plus(&amount)),
                    );
                } else if work.record_last_action {
                    work.cursor.results.last_action_count = Some(work.cost.total());
                    work.cursor.results.last_action_succeeded = true;
                }
                let mut effective_cost = work.cost.clone();
                if !spend_policy.is_default() {
                    crate::mana::apply_mana_spend_policy(
                        &mut effective_cost,
                        &spend_policy,
                        Some(&allocation),
                        |kind| self.unrestricted_mana(work.payer, kind),
                    )?;
                }
                let spend = prepare_payment(&effective_cost, Some(&allocation), |kind| {
                    self.unrestricted_mana(work.payer, kind)
                })
                .map_err(EffectError::InvalidManaPayment)?;
                if work.snow_required.is_positive() {
                    let mut snow_covered = RulesInteger::from(0);
                    for row in &spend {
                        let snow_avail = self
                            .floating_mana
                            .source_traits
                            .get(&(work.payer, row.mana_type))
                            .and_then(|traits| {
                                traits.counts.get(&crate::program::ManaSourceTrait::Snow)
                            })
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        snow_covered = snow_covered.plus(&row.amount.clone().min(snow_avail));
                    }
                    if snow_covered < work.snow_required {
                        return Err(EffectError::InvalidManaPayment(
                            crate::mana::ManaPaymentError::MissingRequired,
                        ));
                    }
                }
                let payment = ManaPaymentRecord {
                    from_lots: allocation.from_lots,
                    source: work.cursor.entry,
                    payer: work.payer,
                    cost: work.cost.clone(),
                    spend,
                    restricted_mana: Vec::new(),
                };
                next.debit_mana_at_cut(&payment, false, turn, &mut append)?;
                if let Some(x) = paid_x {
                    next.window.set_chosen_x(work.cursor.entry, x)?;
                }
                ResolutionPaymentOutcome::Paid(payment)
            }
            ResolutionPaymentReply::Decline => {
                if work.record_last_action {
                    work.cursor.results.last_action_count = Some(0.into());
                    work.cursor.results.last_action_succeeded = false;
                }
                ResolutionPaymentOutcome::Declined
            }
        };
        next.revision = revision;
        next.finish_resolution_payment(*work, outcome, &mut append)?;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )
    }

    fn finish_resolution_payment(
        &mut self,
        mut work: ResolutionPaymentWork,
        outcome: ResolutionPaymentOutcome,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let frame = work.frame(self.revision);
        if work.record_last_action && matches!(outcome, ResolutionPaymentOutcome::UnpaidDeparted) {
            work.cursor.results.last_action_count = Some(0.into());
            work.cursor.results.last_action_succeeded = false;
        }
        let mut destination = match outcome {
            ResolutionPaymentOutcome::Paid(_) => work.paid_destination,
            ResolutionPaymentOutcome::Declined | ResolutionPaymentOutcome::UnpaidDeparted => {
                work.declined_destination
            }
        };
        if work.variable && !work.defines_x {
            let seats = work
                .cursor
                .impulse
                .contribution_seats
                .as_mut()
                .ok_or(EffectError::WrongResolutionFrame)?;
            if seats.pop_front() != Some(work.payer) {
                return Err(EffectError::WrongResolutionFrame);
            }
            if !seats.is_empty() {
                destination = frame.instruction;
            }
        }
        self.pending_work = Some(PendingWork::Resolution(work.cursor));
        if destination != frame.instruction {
            self.set_instruction(destination)?;
        }
        let upkeep_info = self
            .execution_bindings(frame.entry)
            .and_then(|b| b.trigger.as_ref())
            .and_then(|t| t.upkeep_keyword.map(|kw| (t.source.object.id(), kw)));
        let paid_outcome = matches!(outcome, ResolutionPaymentOutcome::Paid(_));
        let body_len = self
            .payloads
            .get(&frame.entry)
            .and_then(StackPayload::body)
            .map_or(0, |b| b.instructions.len());
        if let Some((source, kw)) = upkeep_info
            && matches!(
                kw,
                crate::program::UpkeepKeyword::Echo
                    | crate::program::UpkeepKeyword::CumulativeUpkeep
            )
            && let ResolutionPaymentOutcome::Paid(ref payment) = outcome
        {
            let mut counts: [RulesInteger; 5] = [0.into(), 0.into(), 0.into(), 0.into(), 0.into()];
            let mut tally = |mt: ManaType, amt: &RulesInteger| match mt {
                ManaType::White => counts[0] = counts[0].plus(amt),
                ManaType::Blue => counts[1] = counts[1].plus(amt),
                ManaType::Black => counts[2] = counts[2].plus(amt),
                ManaType::Red => counts[3] = counts[3].plus(amt),
                ManaType::Green => counts[4] = counts[4].plus(amt),
                ManaType::Colourless => {}
            };
            for s in &payment.spend {
                tally(s.mana_type, &s.amount);
            }
            for s in &payment.restricted_mana {
                tally(s.mana_type, &s.amount);
            }
            const NAMES: [&str; 5] = [
                "upkeep_mana_W",
                "upkeep_mana_U",
                "upkeep_mana_B",
                "upkeep_mana_R",
                "upkeep_mana_G",
            ];
            for (name, count) in NAMES.iter().zip(counts) {
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Object(source, (*name).to_owned()),
                    crate::toolbox::StateTrackValue::Int(count),
                );
            }
        }
        append
            .records
            .push(crate::occurrence::RulesRecord::ResolutionPaymentOutcome {
                entry: frame.entry,
                instruction: frame.instruction,
                payer: frame.payer,
                cost: work.cost,
                restricted_colors: frame.restricted_colors,
                outcome,
                next: destination,
            });
        if let Some((source_id, keyword)) = upkeep_info
            && matches!(
                keyword,
                crate::program::UpkeepKeyword::Echo
                    | crate::program::UpkeepKeyword::CumulativeUpkeep
            )
            && (!paid_outcome || destination >= body_len)
        {
            let snapshot = self.rules_snapshot(None)?;
            self.emit_from(
                crate::occurrence::EventCause::Instruction {
                    entry: frame.entry,
                    instruction: frame.instruction,
                },
                &snapshot,
                None,
                append,
                |_, _, _| {
                    Ok(vec![
                        crate::occurrence::RulesOccurrence::UpkeepKeywordOutcome {
                            object: source_id,
                            player: frame.payer,
                            keyword,
                            paid: paid_outcome,
                        },
                    ])
                },
            )?;
        }
        Ok(())
    }
}
