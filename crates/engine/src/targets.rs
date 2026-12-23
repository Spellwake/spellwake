//! Resolution-time target identity and occurrence bookkeeping (CR 115.3, 115.5, 608.2b).
//! Full type/color/protection/range/hexproof legality is a mandatory trusted kernel
//! input, not computed here. No client may provide those legality assessments.
use crate::{
    TargetId,
    object_identity::{ObjectId, ObjectZone},
    priority::SeatId,
    stack_window::StackEntryId,
};
use std::collections::{BTreeMap, BTreeSet};

mod coverage;
pub use coverage::required_target_witness;

/// One occurrence of the word target in a compiled instruction, not one selected object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TargetClauseId(pub u32);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TargetRef {
    Object(ObjectId),
    Player(SeatId),
    Stack(StackEntryId),
}

/// Legal announcement domain for one expanded target slot of a [`crate::program::BodyTarget::MultiTarget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSlotDomain {
    pub slot_index: u8,
    pub minimum: usize,
    pub maximum: usize,
    pub targets: Vec<TargetRef>,
    pub per_player_seat: Option<SeatId>,
    pub relations: Vec<crate::program::TargetSlotRelation>,
    pub division_total: Option<spellwake_contracts::RulesInteger>,
}

/// Immutable, engine-priced power constraints. A partial choice may
/// still add negative-power creatures, even in an optional group.
#[derive(Clone, Debug)]
pub struct TargetPowerBounds {
    pub(crate) minimum: Option<spellwake_contracts::RulesInteger>,
    pub(crate) maximum: Option<spellwake_contracts::RulesInteger>,
    pub(crate) slots: Vec<TargetPowerSlot>,
}

#[derive(Clone, Debug)]
pub(crate) struct TargetPowerSlot {
    pub(crate) minimum: usize,
    pub(crate) maximum: usize,
    pub(crate) powers: Vec<spellwake_contracts::RulesInteger>,
    pub(crate) ascending: Vec<usize>,
}

impl TargetPowerBounds {
    /// Ignore other restrictions while computing the best and worst
    /// achievable totals. No legal extension can lie outside this interval.
    pub fn permits_prefix(&self, slot: usize, picks: &[Vec<usize>]) -> bool {
        use spellwake_contracts::RulesInteger;
        if picks.len() != self.slots.len() {
            return false;
        }
        let zero = RulesInteger::from(0);
        let mut low = zero.clone();
        let mut high = zero.clone();
        for (i, (row, chosen)) in self.slots.iter().zip(picks).enumerate() {
            for &index in chosen {
                let Some(power) = row.powers.get(index) else {
                    return false;
                };
                low = low.plus(power);
                high = high.plus(power);
            }
            if i < slot {
                continue;
            }
            let needed = row.minimum.saturating_sub(chosen.len());
            let room = row.maximum.saturating_sub(chosen.len());
            if self.maximum.is_some() {
                for (pos, &index) in row
                    .ascending
                    .iter()
                    .filter(|idx| !chosen.contains(idx))
                    .take(room)
                    .enumerate()
                {
                    let power = &row.powers[index];
                    if pos >= needed && *power >= zero {
                        break;
                    }
                    low = low.plus(power);
                }
            }
            if self.minimum.is_some() {
                for (pos, &index) in row
                    .ascending
                    .iter()
                    .rev()
                    .filter(|idx| !chosen.contains(idx))
                    .take(room)
                    .enumerate()
                {
                    let power = &row.powers[index];
                    if pos >= needed && *power <= zero {
                        break;
                    }
                    high = high.plus(power);
                }
            }
        }
        self.maximum.as_ref().is_none_or(|limit| low <= *limit)
            && self.minimum.as_ref().is_none_or(|limit| high >= *limit)
    }
}

/// One occurrence in a target search. Equivalent recipients in a single
/// occurrence are chosen once in domain order. Different occurrences retain
/// their own positions, so choosing A then B is different from B then A.
#[derive(Debug, Clone, Copy)]
pub struct TargetSearchSlot {
    pub minimum: usize,
    pub maximum: usize,
    pub candidates: usize,
}

#[derive(Clone, Debug)]
struct SearchFrame {
    slot: usize,
    next: usize,
    tried_end: bool,
    // Entering this frame either appended a pick or closed a group.
    appended: bool,
}

/// Result of a bounded unit of search. Only Exhausted proves absence of a
/// further completion. Pending preserves a resumable frontier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSearchStep {
    Pending,
    Assignment,
    Exhausted,
}

/// Resumable, deterministic traversal with storage proportional to the slots
/// and current picks. It neither materializes the product nor uses recursion.
/// A cursor belongs to one immutable set of domains and announcement facts.
#[derive(Clone, Debug)]
pub struct TargetSearch {
    domains: Vec<TargetSearchSlot>,
    picks: Vec<Vec<usize>>,
    stack: Vec<SearchFrame>,
    ordered: bool,
}

/// The current slot, its next candidate and whether closing it was tried.
pub type TargetSearchPosition = (usize, usize, bool);

impl TargetSearch {
    pub fn new(slots: impl IntoIterator<Item = TargetSearchSlot>) -> Self {
        let domains: Vec<_> = slots.into_iter().collect();
        let possible = domains
            .iter()
            .all(|d| d.minimum <= d.maximum.min(d.candidates));
        Self {
            picks: vec![Vec::new(); domains.len()],
            domains,
            ordered: false,
            stack: if possible {
                vec![SearchFrame {
                    slot: 0,
                    next: 0,
                    tried_end: false,
                    appended: false,
                }]
            } else {
                vec![]
            },
        }
    }

    /// Use this when a submitted list preserves the choice order within
    /// an occurrence. Separate occurrences always retain their order.
    pub fn ordered(slots: impl IntoIterator<Item = TargetSearchSlot>) -> Self {
        Self {
            ordered: true,
            ..Self::new(slots)
        }
    }

    /// The traversed prefix and the next edge suffice to restore a cursor
    /// against the original domains. These indices provide no proof of
    /// legality. A complete assignment must always be checked separately.
    pub fn position(&self) -> Option<TargetSearchPosition> {
        self.stack
            .last()
            .map(|frame| (frame.slot, frame.next, frame.tried_end))
    }

    /// Seek to a structurally valid continuation without replaying prior
    /// pages. Only use on a fresh cursor with the same domains and ordering.
    /// A bad position leaves the receiver untouched.
    pub fn seek(&mut self, picks: &[Vec<usize>], position: TargetSearchPosition) -> bool {
        let (slot, next, tried_end) = position;
        if self.stack.len() != 1 || slot > self.domains.len() || picks.len() != self.domains.len() {
            return false;
        }
        let mut stack = Vec::new();
        for (index, (items, d)) in picks.iter().zip(&self.domains).enumerate() {
            if index > slot {
                if !items.is_empty() {
                    return false;
                }
                continue;
            }
            if items.len() > d.maximum.min(d.candidates)
                || (index < slot && items.len() < d.minimum)
            {
                return false;
            }
            let mut minimum_next = 0;
            let mut seen = BTreeSet::new();
            for (count, &item) in items.iter().enumerate() {
                if item >= d.candidates || item < minimum_next || !seen.insert(item) {
                    return false;
                }
                stack.push(SearchFrame {
                    slot: index,
                    next: item + 1,
                    tried_end: count >= d.minimum,
                    appended: count > 0,
                });
                if !self.ordered {
                    minimum_next = item + 1;
                }
            }
            let mut frame = SearchFrame {
                slot: index,
                next: minimum_next,
                tried_end: true,
                appended: !items.is_empty(),
            };
            if index == slot {
                if next < minimum_next
                    || next > d.candidates
                    || (tried_end && items.len() < d.minimum)
                {
                    return false;
                }
                frame.next = next;
                frame.tried_end = tried_end;
            }
            stack.push(frame);
        }
        if slot == self.domains.len() {
            if next != 0 || tried_end {
                return false;
            }
            stack.push(SearchFrame {
                slot,
                next,
                tried_end,
                appended: false,
            });
        }
        self.stack = stack;
        self.picks.clone_from_slice(picks);
        true
    }

    /// Restrict a fresh search to a decision prefix. Every group except
    /// the last is closed. For a single unordered group the player may pick
    /// any member first, so visit each possible successor before ordering
    /// the remainder. A resumed position must still lie under this prefix.
    pub fn focus(
        &mut self,
        prefix: &[Vec<usize>],
        resume: Option<(&[Vec<usize>], TargetSearchPosition)>,
    ) -> bool {
        let Some(slot) = prefix.len().checked_sub(1) else {
            return false;
        };
        if slot >= self.domains.len() || self.stack.len() != 1 {
            return false;
        }
        let mut search = self.clone();
        if search.domains.len() == 1 {
            search.ordered = true;
        }
        let mut root = prefix.to_vec();
        root.resize(search.domains.len(), Vec::new());
        let next = if search.ordered {
            0
        } else {
            match prefix[slot].last() {
                Some(&i) if i >= search.domains[slot].candidates => return false,
                Some(&i) => i + 1,
                None => 0,
            }
        };
        let (picks, pos) = resume.unwrap_or((&root, (slot, next, false)));
        if pos.0 < slot
            || picks.len() != root.len()
            || picks[..slot] != prefix[..slot]
            || !picks[slot].starts_with(&prefix[slot])
            || !search.seek(picks, pos)
        {
            return false;
        }
        let depth = slot + prefix.iter().map(Vec::len).sum::<usize>();
        search.stack.drain(..depth);
        search.stack[0].appended = false;
        *self = search;
        true
    }

    /// Once a complete assignment has been accepted for the current next
    /// choice, its other completions add no new next choices. Return to the
    /// decision root, keeping the exact next edge (including group end).
    pub fn advance_choice(&mut self) {
        while self.stack.len() > 1 {
            let frame = self.stack.pop().expect("non-root frame");
            if frame.appended {
                self.picks[frame.slot].pop();
            }
        }
    }

    /// Valid until the next advance. The indices refer to the original
    /// candidates of each clause, never to a filtered or reordered subset.
    pub fn picks(&self) -> &[Vec<usize>] {
        &self.picks
    }

    /// Visit at most one search edge. The predicate may reject a partial
    /// assignment only when every extension is impossible. Aggregate and
    /// non-monotone restrictions still need checking at Assignment.
    pub fn step(&mut self, viable: impl FnOnce(usize, &[Vec<usize>]) -> bool) -> TargetSearchStep {
        let Some(frame) = self.stack.last_mut() else {
            return TargetSearchStep::Exhausted;
        };
        let slot = frame.slot;
        if slot == self.domains.len() {
            self.stack.pop();
            return TargetSearchStep::Assignment;
        }
        let domain = self.domains[slot];
        let count = self.picks[slot].len();
        if count >= domain.minimum && !frame.tried_end {
            frame.tried_end = true;
            self.stack.push(SearchFrame {
                slot: slot + 1,
                next: 0,
                tried_end: false,
                appended: false,
            });
        } else if count < domain.maximum
            && frame.next < domain.candidates
            && (self.ordered
                || domain.candidates - frame.next >= domain.minimum.saturating_sub(count))
        {
            let next = frame.next;
            frame.next += 1;
            if self.ordered && self.picks[slot].contains(&next) {
                return TargetSearchStep::Pending;
            }
            self.picks[slot].push(next);
            if viable(slot, &self.picks) {
                self.stack.push(SearchFrame {
                    slot,
                    next: if self.ordered { 0 } else { next + 1 },
                    tried_end: false,
                    appended: true,
                });
            } else {
                self.picks[slot].pop();
            }
        } else {
            if frame.appended {
                self.picks[slot].pop();
            }
            self.stack.pop();
        }
        TargetSearchStep::Pending
    }
}

#[cfg(test)]
mod search_tests {
    use super::{TargetSearch, TargetSearchSlot, TargetSearchStep};

    #[test]
    fn focused_search_resumes_and_skips_only_proven_siblings() {
        let slots = [TargetSearchSlot {
            minimum: 1,
            maximum: 1,
            candidates: 1000,
        }; 8];
        let mut search = TargetSearch::new(slots);
        let prefix = [vec![999], vec![777], vec![]];
        assert!(search.focus(&prefix, None));
        let mut seen = Vec::new();
        for step in 0..30000 {
            if step % 17 == 0 {
                let mut resumed = TargetSearch::new(slots);
                assert!(resumed.focus(&prefix, Some((search.picks(), search.position().unwrap()))));
                search = resumed;
            }
            match search.step(|_, _| true) {
                TargetSearchStep::Assignment => {
                    assert_eq!(&search.picks()[..2], &prefix[..2]);
                    seen.push(search.picks()[2][0]);
                    search.advance_choice();
                }
                TargetSearchStep::Pending => (),
                TargetSearchStep::Exhausted => break,
            }
            if search.position().is_none() {
                break;
            }
        }
        assert_eq!(seen, (0..1000).collect::<Vec<_>>());
        assert!(search.position().is_none());
        let mut bad = TargetSearch::new(slots);
        assert!(!bad.focus(&prefix, Some((&[], (0, 0, false)))));
        assert!(!bad.focus(&[vec![usize::MAX]], None));
    }

    #[test]
    fn focused_optional_groups_keep_end_and_late_witnesses_distinct() {
        let domain = TargetSearchSlot {
            minimum: 1,
            maximum: 3,
            candidates: 5,
        };
        let mut search = TargetSearch::new([domain]);
        assert!(search.focus(&[vec![4]], None));
        let mut found = Vec::new();
        loop {
            match search.step(|_, _| true) {
                TargetSearchStep::Assignment => {
                    let row = &search.picks()[0];
                    if row.len() == 1 || (row.len() == 3 && row[2] == 3) {
                        found.push(row.clone());
                        search.advance_choice();
                    }
                }
                TargetSearchStep::Pending => (),
                TargetSearchStep::Exhausted => break,
            }
        }
        assert_eq!(
            found,
            vec![vec![4], vec![4, 0, 3], vec![4, 1, 3], vec![4, 2, 3]]
        );
        let mut bad = TargetSearch::new([domain]);
        assert!(!bad.focus(&[vec![4, 4]], None));
    }

    #[test]
    fn seeking_after_every_edge_matches_uninterrupted_traversal() {
        let domains = [
            TargetSearchSlot {
                candidates: 4,
                minimum: 0,
                maximum: 3,
            },
            TargetSearchSlot {
                candidates: 3,
                minimum: 1,
                maximum: 2,
            },
        ];
        for ordered in [false, true] {
            let make = || {
                if ordered {
                    TargetSearch::ordered(domains)
                } else {
                    TargetSearch::new(domains)
                }
            };
            let mut uninterrupted = make();
            while let Some(position) = uninterrupted.position() {
                let mut resumed = make();
                assert!(resumed.seek(uninterrupted.picks(), position));
                assert_eq!(resumed.step(|_, _| true), uninterrupted.step(|_, _| true));
                assert_eq!(resumed.position(), uninterrupted.position());
                assert_eq!(resumed.picks(), uninterrupted.picks());
            }
            for bad in [vec![0, 0], vec![4], vec![usize::MAX]] {
                let mut cursor = make();
                assert!(!cursor.seek(&[bad, vec![]], (0, 0, false)));
                assert_eq!(cursor.position(), Some((0, 0, false)));
            }
        }
    }

    #[test]
    fn ordered_choices_resume_across_rejected_prefixes_and_group_boundaries() {
        let mut search = TargetSearch::ordered([
            TargetSearchSlot {
                candidates: 33,
                minimum: 0,
                maximum: 2,
            },
            TargetSearchSlot {
                candidates: 33,
                minimum: 1,
                maximum: 1,
            },
        ]);
        let mut found = std::collections::BTreeSet::new();
        'resume: loop {
            for _ in 0..113 {
                match search.step(|slot, picks| slot == 0 || picks[1][0] == 32) {
                    TargetSearchStep::Exhausted => break 'resume,
                    TargetSearchStep::Pending => (),
                    TargetSearchStep::Assignment => {
                        assert_eq!(search.picks()[1], [32]);
                        assert!(found.insert(search.picks()[0].clone()));
                    }
                }
            }
        }
        let mut expected = std::collections::BTreeSet::from([vec![]]);
        for i in 0..33 {
            expected.insert(vec![i]);
            for j in 0..33 {
                if i != j {
                    expected.insert(vec![i, j]);
                }
            }
        }
        assert_eq!(found, expected);
    }

    #[test]
    fn resumed_product_never_treats_a_partial_page_as_a_verdict() {
        let slot = TargetSearchSlot {
            minimum: 1,
            maximum: 1,
            candidates: 33,
        };
        let mut search = TargetSearch::new([slot; 3]);
        let mut complete = 0;
        let mut pauses = 0;
        let mut last = Vec::new();
        'pages: loop {
            // Resume at an arbitrary edge, including during backtracking.
            for _ in 0..127 {
                match search.step(|_, _| true) {
                    TargetSearchStep::Pending => {}
                    TargetSearchStep::Assignment => {
                        let pos: Vec<_> = search.picks().iter().flatten().copied().collect();
                        assert_eq!(pos, [complete / 1089, complete / 33 % 33, complete % 33]);
                        complete += 1;
                        last = pos;
                    }
                    TargetSearchStep::Exhausted => break 'pages,
                }
            }
            pauses += 1;
        }
        assert!(pauses > 256);
        assert_eq!(complete, 33 * 33 * 33);
        assert_eq!(last, [32, 32, 32]);
        assert_eq!(search.step(|_, _| true), TargetSearchStep::Exhausted);
    }

    #[test]
    fn target_cursor_visits_each_optional_set_and_resumes_after_a_rejection() {
        let mut search = TargetSearch::new([
            TargetSearchSlot {
                minimum: 0,
                maximum: usize::MAX,
                candidates: 10,
            },
            TargetSearchSlot {
                minimum: 1,
                maximum: 1,
                candidates: 2,
            },
        ]);
        let mut counts = [0; 11];
        let mut picks = std::collections::BTreeSet::new();
        loop {
            match search.step(|slot, p| slot == 0 || p[1][0] == 1) {
                TargetSearchStep::Pending => {}
                TargetSearchStep::Exhausted => break,
                TargetSearchStep::Assignment => {
                    assert_eq!(search.picks()[1], [1]);
                    assert!(picks.insert(search.picks()[0].clone()));
                    counts[search.picks()[0].len()] += 1;
                }
            }
        }
        assert_eq!(counts, [1, 10, 45, 120, 210, 252, 210, 120, 45, 10, 1]);
    }
}

/// Finite materialized choices only; symbolic large domains remain future work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetClause {
    pub id: TargetClauseId,
    pub minimum: usize,
    pub maximum: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetChoice {
    pub id: TargetId,
    pub clause: TargetClauseId,
    pub target: TargetRef,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundTarget {
    choice: TargetChoice,
    zone: Option<ObjectZone>,
}
impl BoundTarget {
    pub fn choice(&self) -> TargetChoice {
        self.choice
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TargetPlan {
    targets: Vec<BoundTarget>,
}

/// Same-window lookup owned by the native stack. Not a browser-supplied registry.
pub(crate) trait TargetWorld {
    fn object_zone(&self, card: ObjectId) -> Option<ObjectZone>;
    fn player_exists(&self, player: SeatId) -> bool;
    fn stack_exists(&self, entry: StackEntryId) -> bool;
    fn stack_precedes(&self, target: StackEntryId, source: StackEntryId) -> bool;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetError {
    InvalidClause,
    DuplicateClause,
    UnknownClause,
    TargetCount,
    DuplicateKey,
    RepeatedTarget,
    MissingTarget,
    UseStackReference,
    SelfTarget,
    TargetNotYetOnStack,
    MissingCheck,
    DuplicateCheck,
    UnknownCheck,
}
/// Additional CR 608.2b legality for one chosen occurrence, evaluated by the
/// enclosing kernel against this exact window revision and source/controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetCheck {
    pub target: TargetId,
    pub legal: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetLegality {
    Legal,
    ObjectGone,
    ZoneChanged,
    PlayerGone,
    StackEntryGone,
    AdditionalRulesIllegal,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetResult {
    pub choice: TargetChoice,
    pub legality: TargetLegality,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionPermission {
    NoTargets,
    SomeTargetsLegal,
    AllTargetsIllegal,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetAssessment {
    results: Vec<TargetResult>,
    permission: ResolutionPermission,
}
impl TargetAssessment {
    pub fn results(&self) -> &[TargetResult] {
        &self.results
    }
    pub fn permission(&self) -> ResolutionPermission {
        self.permission
    }
    pub fn get(&self, id: TargetId) -> Option<&TargetResult> {
        self.results.iter().find(|result| result.choice.id == id)
    }
    pub(crate) fn no_targets() -> Self {
        Self {
            results: Vec::new(),
            permission: ResolutionPermission::NoTargets,
        }
    }
}
impl TargetPlan {
    pub fn targets(&self) -> &[BoundTarget] {
        &self.targets
    }
    /// CR 115.9b: Returns the sole distinct target if the stack object has at least one target
    /// instance and every target instance points to that same single object or player.
    #[must_use]
    pub(crate) fn sole_distinct_target(&self) -> Option<TargetRef> {
        let first = self.targets.first()?.choice().target;
        self.targets
            .iter()
            .all(|t| t.choice().target == first)
            .then_some(first)
    }
    pub(crate) fn capture(
        world: &impl TargetWorld,
        source: StackEntryId,
        clauses: Vec<TargetClause>,
        choices: Vec<TargetChoice>,
    ) -> Result<Self, TargetError> {
        Self::capture_in_order(world, source, clauses, choices, true)
    }
    fn capture_in_order(
        world: &impl TargetWorld,
        source: StackEntryId,
        clauses: Vec<TargetClause>,
        choices: Vec<TargetChoice>,
        announcement: bool,
    ) -> Result<Self, TargetError> {
        let mut definitions = BTreeMap::new();
        for clause in clauses {
            if clause.minimum > clause.maximum {
                return Err(TargetError::InvalidClause);
            }
            if definitions.insert(clause.id, clause).is_some() {
                return Err(TargetError::DuplicateClause);
            }
        }
        let mut keys = BTreeSet::new();
        let mut selected = BTreeSet::new();
        let mut counts = BTreeMap::<TargetClauseId, usize>::new();
        let mut targets = Vec::new();
        for choice in choices {
            if !definitions.contains_key(&choice.clause) {
                return Err(TargetError::UnknownClause);
            }
            if !keys.insert(choice.id) {
                return Err(TargetError::DuplicateKey);
            }
            if !selected.insert((choice.clause, choice.target)) {
                return Err(TargetError::RepeatedTarget);
            }
            let zone = match choice.target {
                TargetRef::Object(card) => {
                    let zone = world.object_zone(card).ok_or(TargetError::MissingTarget)?;
                    if zone == ObjectZone::Stack {
                        return Err(TargetError::UseStackReference);
                    }
                    Some(zone)
                }
                TargetRef::Player(player) => {
                    if !world.player_exists(player) {
                        return Err(TargetError::MissingTarget);
                    }
                    None
                }
                TargetRef::Stack(entry) => {
                    if entry == source {
                        return Err(TargetError::SelfTarget);
                    }
                    if !world.stack_exists(entry) {
                        return Err(TargetError::MissingTarget);
                    }
                    if announcement && !world.stack_precedes(entry, source) {
                        return Err(TargetError::TargetNotYetOnStack);
                    }
                    None
                }
            };
            *counts.entry(choice.clause).or_default() += 1;
            targets.push(BoundTarget { choice, zone });
        }
        for clause in definitions.values() {
            if !(clause.minimum..=clause.maximum).contains(counts.get(&clause.id).unwrap_or(&0)) {
                return Err(TargetError::TargetCount);
            }
        }
        Ok(Self { targets })
    }
    /// CR 707.10c: unchanged targets retain their captured identity/zone even when
    /// already illegal. Only explicitly changed occurrences undergo fresh capture.
    pub(crate) fn copy_with_changes(
        &self,
        world: &impl TargetWorld,
        source: StackEntryId,
        changes: Vec<TargetChoice>,
    ) -> Result<Self, TargetError> {
        self.with_changes(world, source, changes, true)
    }
    /// An existing spell or ability may gain a target that entered the stack above it.
    pub(crate) fn retarget(
        &self,
        world: &impl TargetWorld,
        source: StackEntryId,
        changes: Vec<TargetChoice>,
    ) -> Result<Self, TargetError> {
        self.with_changes(world, source, changes, false)
    }
    fn with_changes(
        &self,
        world: &impl TargetWorld,
        source: StackEntryId,
        changes: Vec<TargetChoice>,
        announcement: bool,
    ) -> Result<Self, TargetError> {
        let mut next = self.clone();
        let mut keys = BTreeSet::new();
        for choice in changes {
            if !keys.insert(choice.id) {
                return Err(TargetError::DuplicateKey);
            }
            let bound = next
                .targets
                .iter_mut()
                .find(|bound| bound.choice.id == choice.id)
                .ok_or(TargetError::UnknownCheck)?;
            if choice.clause != bound.choice.clause {
                return Err(TargetError::UnknownClause);
            }
            let captured = Self::capture_in_order(
                world,
                source,
                vec![TargetClause {
                    id: choice.clause,
                    minimum: 1,
                    maximum: 1,
                }],
                vec![choice],
                announcement,
            )?;
            *bound = captured
                .targets
                .into_iter()
                .next()
                .ok_or(TargetError::MissingTarget)?;
        }
        let mut selected = BTreeSet::new();
        for bound in &next.targets {
            if !selected.insert((bound.choice.clause, bound.choice.target)) {
                return Err(TargetError::RepeatedTarget);
            }
        }
        Ok(next)
    }
    pub(crate) fn assess(
        &self,
        world: &impl TargetWorld,
        checks: Vec<TargetCheck>,
    ) -> Result<TargetAssessment, TargetError> {
        let mut supplied = BTreeMap::new();
        for check in checks {
            if !self
                .targets
                .iter()
                .any(|target| target.choice.id == check.target)
            {
                return Err(TargetError::UnknownCheck);
            }
            if supplied.insert(check.target, check.legal).is_some() {
                return Err(TargetError::DuplicateCheck);
            }
        }
        if supplied.len() != self.targets.len() {
            return Err(TargetError::MissingCheck);
        }
        let mut results = Vec::new();
        for target in &self.targets {
            let identity = match target.choice.target {
                TargetRef::Object(card) => match world.object_zone(card) {
                    None => TargetLegality::ObjectGone,
                    Some(zone) if Some(zone) != target.zone => TargetLegality::ZoneChanged,
                    _ => TargetLegality::Legal,
                },
                TargetRef::Player(player) => {
                    if world.player_exists(player) {
                        TargetLegality::Legal
                    } else {
                        TargetLegality::PlayerGone
                    }
                }
                TargetRef::Stack(entry) => {
                    if world.stack_exists(entry) {
                        TargetLegality::Legal
                    } else {
                        TargetLegality::StackEntryGone
                    }
                }
            };
            let legality = if identity != TargetLegality::Legal {
                identity
            } else if supplied[&target.choice.id] {
                TargetLegality::Legal
            } else {
                TargetLegality::AdditionalRulesIllegal
            };
            results.push(TargetResult {
                choice: target.choice,
                legality,
            });
        }
        let permission = if results.is_empty() {
            ResolutionPermission::NoTargets
        } else if results
            .iter()
            .any(|result| result.legality == TargetLegality::Legal)
        {
            ResolutionPermission::SomeTargetsLegal
        } else {
            ResolutionPermission::AllTargetsIllegal
        };
        Ok(TargetAssessment {
            results,
            permission,
        })
    }
}
