//! Ordinary creature declarations, damage assignments and current relationships.
//! Block decisions expose current blocker-to-attacker restrictions and group minima.
mod attack_requirements;
mod banding;
mod block_requirements;
pub use banding::BandQuality;
pub(crate) use banding::controls_opposing_assignment;
#[cfg(test)]
mod tests;
use crate::{
    damage::DamageRecipient,
    object_identity::{ControlEpoch, GameObject, ObjectId},
    priority::SeatId,
    turn::TurnPosition,
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

/// Explicit native table policy. Unimplemented policies cannot be silently chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatRules {
    UnrestrictedFreeForAll,
}
impl CombatRules {
    /// Query the canonical validated participants in order after this player.
    /// This helper does not authorize a caller-supplied participant list.
    pub fn opponents(
        &self,
        participants: &[SeatId],
        player: SeatId,
    ) -> Result<Vec<SeatId>, CombatError> {
        let start = participants
            .iter()
            .position(|&seat| seat == player)
            .ok_or(CombatError::UnknownPlayer)?;
        match self {
            Self::UnrestrictedFreeForAll => Ok(participants
                .iter()
                .cycle()
                .skip(start + 1)
                .take(participants.len() - 1)
                .copied()
                .collect()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttackDeclaration {
    pub attacker: ObjectId,
    /// Defending player, including the controller of an attacked permanent.
    pub defender: SeatId,
    /// The attacked permanent (planeswalker or battle), or None for a direct attack.
    pub defending_planeswalker: Option<ObjectId>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockDeclaration {
    pub blocker: ObjectId,
    pub attacker: ObjectId,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclarationOrigin {
    PlayerReply,
    ForcedEmpty,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackTap {
    pub before: GameObject,
    pub after: GameObject,
}
/// Current-operation native facts, not a public projection or a full event journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatDeclarationRecord {
    Attackers {
        player: SeatId,
        origin: DeclarationOrigin,
        attackers: Vec<AttackDeclaration>,
        taps: Vec<AttackTap>,
    },
    Blockers {
        player: SeatId,
        origin: DeclarationOrigin,
        blockers: Vec<BlockDeclaration>,
    },
}

/// One positive contribution selected by the source's actual controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatDamageAssignment {
    pub source: ObjectId,
    pub target: DamageRecipient,
    pub amount: RulesInteger,
}

/// A forced assignment is kernel work, not a fabricated player submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignmentOrigin {
    PlayerReply,
    Forced,
}

/// Assignment evidence emitted only by the current successful operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatAssignmentRecord {
    pub player: SeatId,
    pub origin: AssignmentOrigin,
    pub assignments: Vec<CombatDamageAssignment>,
}

/// A blocked attacker may assign normally or as if no blockers existed.
/// These are complete alternatives, not an unrestricted union of targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnblockedAssignment {
    pub ordinary: Vec<DamageRecipient>,
    pub unblocked: Vec<DamageRecipient>,
    pub loyalty: Option<RulesInteger>,
}

/// Exact current power and recipient domain for one positive assignable source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageAssignmentDomain {
    source: ObjectId,
    power: RulesInteger,
    recipients: Vec<DamageRecipient>,
    trample_lethal: BTreeMap<ObjectId, RulesInteger>,
    single_recipient_only: bool,
    alternative: Option<UnblockedAssignment>,
}
impl DamageAssignmentDomain {
    pub(crate) fn new(
        source: ObjectId,
        power: RulesInteger,
        mut recipients: Vec<DamageRecipient>,
    ) -> Self {
        // A single permanent can be both the attacked planeswalker and a
        // creature eligible for assignment. Preserve its first combat role.
        let mut seen = BTreeSet::new();
        recipients.retain(|target| match *target {
            DamageRecipient::Battle(id)
            | DamageRecipient::Planeswalker(id)
            | DamageRecipient::Creature(id) => seen.insert(id),
            DamageRecipient::Player(_) => true,
        });
        Self {
            source,
            power,
            recipients,
            trample_lethal: BTreeMap::new(),
            single_recipient_only: false,
            alternative: None,
        }
    }
    pub(crate) fn with_unblocked(mut self, alternative: Self) -> Self {
        if self.recipients.is_empty() {
            return alternative;
        }
        let ordinary = self.recipients.clone();
        let mut unblocked = Vec::new();
        for recipient in alternative.recipients {
            let identity = match recipient {
                DamageRecipient::Creature(id)
                | DamageRecipient::Planeswalker(id)
                | DamageRecipient::Battle(id) => crate::damage::DamageEffectTarget::Permanent(id),
                DamageRecipient::Player(seat) => crate::damage::DamageEffectTarget::Player(seat),
            };
            let canonical = if let Some(&existing) = self
                .recipients
                .iter()
                .find(|&&other| identity.matches(other))
            {
                existing
            } else {
                self.recipients.push(recipient);
                recipient
            };
            unblocked.push(canonical);
        }
        self.alternative = Some(UnblockedAssignment {
            ordinary,
            unblocked,
            loyalty: alternative.trample_lethal.into_values().next(),
        });
        self
    }

    pub fn alternative(&self) -> Option<&UnblockedAssignment> {
        self.alternative.as_ref()
    }

    pub(crate) fn with_single_recipient_only(mut self) -> Self {
        self.single_recipient_only = true;
        self
    }
    /// Whether all combat damage from this source must go to a single chosen recipient (e.g. Cunning Giant).
    pub fn single_recipient_only(&self) -> bool {
        self.single_recipient_only
    }
    pub fn source(&self) -> ObjectId {
        self.source
    }
    pub fn power(&self) -> &RulesInteger {
        &self.power
    }
    pub(crate) fn with_trample_lethal(mut self, lethal: BTreeMap<ObjectId, RulesInteger>) -> Self {
        // If every reachable recipient is a blocker, no assignment can
        // reach a defender. There is no minimum to enforce in this domain.
        if self
            .recipients
            .iter()
            .any(|target| !matches!(target, DamageRecipient::Creature(_)))
        {
            self.trample_lethal = lethal;
        }
        self
    }
    /// Damage required on each blocker before assigning trample damage to the defender.
    pub fn trample_lethal(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.trample_lethal
    }
    pub fn recipients(&self) -> &[DamageRecipient] {
        &self.recipients
    }
}

/// Whole-actor assignment domain reconstructed from the current owned world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageAssignmentsDecision {
    revision: u64,
    chooser: SeatId,
    position: TurnPosition,
    domains: Vec<DamageAssignmentDomain>,
}
impl DamageAssignmentsDecision {
    pub(crate) fn new(
        revision: u64,
        chooser: SeatId,
        position: TurnPosition,
        domains: Vec<DamageAssignmentDomain>,
    ) -> Self {
        Self {
            revision,
            chooser,
            position,
            domains,
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn position(&self) -> TurnPosition {
        self.position
    }
    pub fn domains(&self) -> &[DamageAssignmentDomain] {
        &self.domains
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatError {
    UnknownPlayer,
    WrongFrame,
    InvalidContext,
    DuplicateAttacker,
    IllegalAttacker,
    IllegalDefender,
    DuplicateBlocker,
    IllegalBlocker,
    IllegalBlockTarget,
    AlreadyDeclared,
    DuplicateAssignment,
    IllegalDamageSource,
    IllegalDamageRecipient,
    InvalidDamageAmount,
    IncorrectDamageTotal,
    InsufficientTrampleAssignment,
}

/// Choices available to the current payer after applying the team's staged costs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatPaymentOptions {
    pub candidates: Vec<Vec<ObjectId>>,
    /// Only populated for prices with a life component or alternative.
    pub life_budget: Option<RulesInteger>,
}

/// Accumulated costs for creatures declared as attackers or blockers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackCost {
    pub generic: RulesInteger,
    pub white_phyrexian: RulesInteger,
    pub life: RulesInteger,
    pub extra_costs: Vec<crate::activated::ExtraActivationCost>,
}
impl Default for AttackCost {
    fn default() -> Self {
        Self {
            generic: 0.into(),
            white_phyrexian: 0.into(),
            life: 0.into(),
            extra_costs: Vec::new(),
        }
    }
}
impl AttackCost {
    pub(crate) fn add(&mut self, other: &Self) {
        self.generic = self.generic.plus(&other.generic);
        self.white_phyrexian = self.white_phyrexian.plus(&other.white_phyrexian);
        self.life = self.life.plus(&other.life);
        self.extra_costs.extend(other.extra_costs.iter().cloned());
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct AttackResource {
    pub(crate) object: ObjectId,
    pub(crate) tap: bool,
    pub(crate) must_stay_back: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CombatObjectSlot {
    pub count: usize,
    pub candidates: Vec<AttackResource>,
}

/// Each object can be tapped once and can leave once. Use sparse
/// augmenting paths so even large, overlapping prices are checked exactly.
/// Walking the path iteratively keeps stack usage independent of board size.
pub(crate) fn can_assign_combat_objects<'a>(
    costs: impl Iterator<Item = (usize, &'a CombatObjectSlot)>,
    declared: &BTreeSet<ObjectId>,
) -> bool {
    let mut rows = Vec::new();
    let mut available = BTreeSet::new();
    let eligible = |candidate: &&AttackResource| {
        !candidate.must_stay_back || !declared.contains(&candidate.object)
    };
    for (copies, slot) in costs {
        let needed = copies.saturating_mul(slot.count);
        if needed > slot.candidates.len() {
            return false;
        }
        available.extend(
            slot.candidates
                .iter()
                .filter(eligible)
                .map(|r| (r.tap, r.object)),
        );
        rows.extend(std::iter::repeat_n(slot, needed));
        if rows.len() > available.len() {
            return false;
        }
    }
    rows.sort_by_key(|slot| slot.candidates.len());
    crate::activated::assign_distinct(rows.len(), |index| {
        rows[index]
            .candidates
            .iter()
            .filter(eligible)
            .map(|r| (r.tap, r.object))
    })
    .is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackersDecision {
    pub(crate) banding_attackers: BTreeSet<ObjectId>,
    band_qualities: BTreeMap<BandQuality, (BTreeSet<ObjectId>, BTreeSet<ObjectId>)>,
    pub(crate) capped_defenders: BTreeSet<SeatId>,
    pub(crate) defender_target_caps: BTreeMap<crate::targets::TargetRef, usize>,
    // Keep a teammate's rows distinct even when the same destinations and
    // scores are available. Each opponent may owe a separate attack.
    // A simultaneous declaration cannot use the same permanent for
    // two taps or two zone changes. Distinguish these payment channels.
    pub(crate) missing_attack_payment: bool,
    pub(crate) attack_resources: BTreeMap<ObjectId, Vec<AttackResource>>,
    pub(crate) attack_slots: BTreeMap<(ObjectId, crate::targets::TargetRef), Vec<CombatObjectSlot>>,
    pub(crate) team_parity: BTreeMap<SeatId, bool>,
    pub(crate) team_controllers: BTreeMap<ObjectId, SeatId>,
    pub(crate) scores_with_caps: BTreeMap<ObjectId, Vec<(crate::targets::TargetRef, usize)>>,
    pub(crate) free_attacks: BTreeSet<(ObjectId, crate::targets::TargetRef)>,
    pub(crate) defender_costs: BTreeMap<crate::targets::TargetRef, AttackCost>,
    pub(crate) attacker_costs: BTreeMap<(ObjectId, crate::targets::TargetRef), AttackCost>,
    pub(crate) payment: Option<AttackCost>,
    single_attacker: bool,
    pub(crate) max_attackers: Option<usize>,
    pub(crate) staged_targets: BTreeMap<crate::targets::TargetRef, usize>,
    forbidden: BTreeMap<ObjectId, BTreeSet<crate::targets::TargetRef>>,
    required: BTreeMap<ObjectId, BTreeSet<crate::targets::TargetRef>>,
    /// Per-rule requirement that at least one creature must attack (`None` = any legal defender,
    /// `Some(seat)` = `seat` or a planeswalker controlled by `seat`) if able (CR 508.1d).
    pub(crate) must_attack_with_at_least_one: Vec<(SeatId, Option<SeatId>)>,
    /// If `Some(true)`, player cannot attack with an odd number of creatures; if `Some(false)`, cannot attack with an even nonzero number (Rule with an Even Hand).
    pub(crate) forbid_attacker_count_parity: Option<bool>,
    revision: u64,
    chooser: SeatId,
    attacking_player: SeatId,
    attackers: Vec<ObjectId>,
    defenders: Vec<SeatId>,
    planeswalkers: Vec<ObjectId>,
    battles: Vec<ObjectId>,
}
impl AttackersDecision {
    pub(crate) fn new(
        revision: u64,
        chooser: SeatId,
        attackers: Vec<ObjectId>,
        defenders: Vec<SeatId>,
    ) -> Self {
        Self {
            revision,
            chooser,
            attacking_player: chooser,
            attackers,
            defenders,
            capped_defenders: BTreeSet::new(),
            defender_target_caps: BTreeMap::new(),
            banding_attackers: BTreeSet::new(),
            band_qualities: BTreeMap::new(),
            missing_attack_payment: false,
            attack_resources: BTreeMap::new(),
            attack_slots: BTreeMap::new(),
            team_parity: BTreeMap::new(),
            team_controllers: BTreeMap::new(),
            scores_with_caps: BTreeMap::new(),
            free_attacks: BTreeSet::new(),
            defender_costs: BTreeMap::new(),
            attacker_costs: BTreeMap::new(),
            payment: None,
            single_attacker: false,
            max_attackers: None,
            staged_targets: BTreeMap::new(),
            forbidden: BTreeMap::new(),
            required: BTreeMap::new(),
            must_attack_with_at_least_one: Vec::new(),
            forbid_attacker_count_parity: None,
            planeswalkers: Vec::new(),
            battles: Vec::new(),
        }
    }
    pub(crate) fn with_attacking_player(mut self, attacking_player: SeatId) -> Self {
        self.attacking_player = attacking_player;
        self
    }
    /// The seat whose creatures are being declared as attackers (may differ from `chooser`
    /// under Master Warcraft or Odric, Master Tactician).
    pub fn attacking_player(&self) -> SeatId {
        self.attacking_player
    }
    pub(crate) fn with_planeswalkers(mut self, planeswalkers: Vec<ObjectId>) -> Self {
        self.planeswalkers = planeswalkers;
        self
    }
    pub(crate) fn with_battles(mut self, battles: Vec<ObjectId>) -> Self {
        self.battles = battles;
        self
    }
    /// Battles protected by defending opponents.
    pub fn battles(&self) -> &[ObjectId] {
        &self.battles
    }
    /// Players that at most one creature may attack directly.
    pub fn capped_defenders(&self) -> &BTreeSet<SeatId> {
        &self.capped_defenders
    }
    /// Unit cost to assign one creature to a particular defender.
    pub fn defender_costs(&self) -> &BTreeMap<crate::targets::TargetRef, AttackCost> {
        &self.defender_costs
    }
    /// Additional cost for this specific creature and destination, before
    /// declaration taps. The payment decision supplies the locked total.
    pub fn attacker_cost(
        &self,
        attacker: ObjectId,
        defender: crate::targets::TargetRef,
    ) -> Option<&AttackCost> {
        self.attacker_costs.get(&(attacker, defender))
    }
    /// Locked total while the active player may activate mana abilities and pay.
    pub fn payment(&self) -> Option<&AttackCost> {
        self.payment.as_ref()
    }
    pub(crate) fn at_revision(&self, revision: u64) -> Self {
        let mut frame = self.clone();
        frame.revision = revision;
        frame
    }
    /// Opponent-controlled planeswalker incarnations eligible to be attacked.
    pub fn planeswalkers(&self) -> &[ObjectId] {
        &self.planeswalkers
    }
    /// Whether one creature at most may be declared.
    pub fn single_attacker(&self) -> bool {
        self.single_attacker
    }
    /// Remaining declaration places after previously staged teammates.
    pub fn remaining_attack_limit(&self) -> Option<usize> {
        // Each paid attacker needs at least one distinct tap or zone
        // change. Leave mixed drafts to the full payment validator.
        let mut resources = BTreeSet::new();
        let paid_limit = (!self.attackers.is_empty()
            && self.attackers.iter().all(|id| {
                self.attack_resources.get(id).is_some_and(|options| {
                    resources.extend(options.iter().map(|slot| (slot.object, slot.tap)));
                    !options.is_empty()
                })
            })
            && resources.len() < self.attackers.len())
        .then_some(resources.len());
        self.max_attackers
            .map(|limit| limit.saturating_sub(self.staged_targets.values().sum()))
            .into_iter()
            .chain(paid_limit)
            .chain(self.shared_helper_limit(self.eligible_attackers().iter().copied()))
            .min()
    }
    /// Preserve the combined caps for final validation. The acting player
    /// can only assign the places still available after teammates declared.
    pub fn remaining_defender_limits(
        &self,
    ) -> impl Iterator<Item = (crate::targets::TargetRef, usize)> + '_ {
        self.defender_target_caps.iter().map(|(&target, &limit)| {
            (
                target,
                limit.saturating_sub(
                    self.staged_targets
                        .get(&target)
                        .copied()
                        .unwrap_or_default(),
                ),
            )
        })
    }
    /// The restricted player's own nonzero attack count must avoid this parity.
    pub fn forbidden_attack_parity(&self) -> Option<bool> {
        self.forbid_attacker_count_parity
    }
    pub(crate) fn limit_to_one_attacker(&mut self, strongest: &BTreeSet<ObjectId>) {
        self.single_attacker = true;
        if !strongest.is_empty() {
            self.attackers.retain(|id| strongest.contains(id));
            self.required.retain(|id, _| strongest.contains(id));
        }
    }
    /// Defenders this particular creature is prohibited from attacking.
    pub fn forbidden_defenders(&self) -> &BTreeMap<ObjectId, BTreeSet<crate::targets::TargetRef>> {
        &self.forbidden
    }
    pub(crate) fn forbid_defender(
        &mut self,
        attacker: ObjectId,
        target: crate::targets::TargetRef,
    ) {
        self.forbidden.entry(attacker).or_default().insert(target);
    }
    pub(crate) fn require_attack(
        &mut self,
        attacker: ObjectId,
        targets: BTreeSet<crate::targets::TargetRef>,
    ) {
        self.required.insert(attacker, targets);
    }
    // Keep the declaration and its pass action when every destination
    // was removed because an object payment was unavailable.
    pub(crate) fn has_attack_prompt(&self) -> bool {
        self.missing_attack_payment || !self.eligible_attackers().is_empty()
    }
    pub(crate) fn exclude_attacker(&mut self, attacker: ObjectId) {
        self.attackers.retain(|id| *id != attacker);
    }
    /// Each required attacker and the destinations maximizing its applicable attack requirements.
    pub fn required_attacks(&self) -> &BTreeMap<ObjectId, BTreeSet<crate::targets::TargetRef>> {
        &self.required
    }
    /// A declaration may have an obligation. Whether any attack is compulsory
    /// depends on how many requirements can be met for free under the restrictions.
    pub fn has_attack_requirements(&self) -> bool {
        !self.must_attack_with_at_least_one.is_empty()
            || !self.required.is_empty()
            || !self.scores_with_caps.is_empty()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn chooser(&self) -> SeatId {
        if self.payment.is_some() {
            self.attacking_player
        } else {
            self.chooser
        }
    }
    pub fn eligible_attackers(&self) -> &[ObjectId] {
        &self.attackers
    }
    pub fn defenders(&self) -> &[SeatId] {
        &self.defenders
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockersDecision {
    defending_player: SeatId,
    single_blocker: bool,
    max_blockers: Option<usize>,
    revision: u64,
    chooser: SeatId,
    blockers: Vec<ObjectId>,
    attackers: Vec<ObjectId>,
    restricted_targets: BTreeMap<ObjectId, Vec<ObjectId>>,
    block_minimums: BTreeMap<ObjectId, usize>,
    staged_minimums: BTreeSet<ObjectId>,
    pub(crate) needs_companion: bool,
    pub(crate) staged_plan: Vec<BlockDeclaration>,
    blocker_limits: BTreeMap<ObjectId, usize>,
    additional_blockers: BTreeMap<ObjectId, usize>,
    block_requirements: BTreeMap<ObjectId, usize>,
    blocked_attacker_requirements: BTreeMap<ObjectId, usize>,
    must_block_pairs: BTreeMap<(ObjectId, ObjectId), usize>,
    require_at_least_one_block: BTreeSet<ObjectId>,
    require_min_blockers: BTreeMap<ObjectId, usize>,
    require_at_least_one_filtered_block: Vec<(ObjectId, BTreeSet<ObjectId>)>,
    block_requirement_score: usize,
    team_score: Option<Box<block_requirements::TeamBlockScore>>,
    pub(crate) free_single_block: Option<BlockDeclaration>,
    pub(crate) payment: Option<AttackCost>,
}
impl BlockersDecision {
    pub(crate) fn new(
        revision: u64,
        chooser: SeatId,
        attackers: Vec<ObjectId>,
        choices: BTreeMap<ObjectId, Vec<ObjectId>>,
        block_minimums: BTreeMap<ObjectId, usize>,
    ) -> Self {
        let blockers = choices.keys().copied().collect();
        let restricted_targets = choices
            .into_iter()
            .filter(|(_, targets)| targets != &attackers)
            .collect();
        Self {
            defending_player: chooser,
            revision,
            chooser,
            blockers,
            attackers,
            restricted_targets,
            block_minimums,
            staged_minimums: BTreeSet::new(),
            needs_companion: false,
            staged_plan: Vec::new(),
            blocker_limits: BTreeMap::new(),
            additional_blockers: BTreeMap::new(),
            block_requirements: BTreeMap::new(),
            blocked_attacker_requirements: BTreeMap::new(),
            must_block_pairs: BTreeMap::new(),
            require_at_least_one_block: BTreeSet::new(),
            require_min_blockers: BTreeMap::new(),
            require_at_least_one_filtered_block: Vec::new(),
            block_requirement_score: 0,
            team_score: None,
            free_single_block: None,
            single_blocker: false,
            max_blockers: None,
            payment: None,
        }
    }
    /// Player whose creatures are declaring blocks. An effect can give this decision to another player.
    pub fn defending_player(&self) -> SeatId {
        self.defending_player
    }
    /// A free choice satisfying a collective obligation with one blocker,
    /// when one exists. Other valid declarations remain available.
    pub fn free_single_block(&self) -> Option<BlockDeclaration> {
        self.free_single_block
    }
    /// Pending blocking declaration cost owed before blocks are finalized.
    pub fn payment(&self) -> Option<&AttackCost> {
        self.payment.as_ref()
    }
    pub(crate) fn at_revision(&self, revision: u64) -> Self {
        Self {
            revision,
            ..self.clone()
        }
    }
    pub(crate) fn chosen_by(mut self, player: SeatId) -> Self {
        self.chooser = player;
        self
    }
    /// Whether this defending player may declare only one distinct blocker.
    pub fn single_blocker(&self) -> bool {
        self.single_blocker
    }
    pub(crate) fn with_single_blocker(mut self, single: bool) -> Self {
        self.single_blocker = single;
        self
    }
    /// Distinct creatures still permitted after earlier teammates' blocks.
    pub fn remaining_block_limit(&self) -> Option<usize> {
        self.max_blockers
    }
    /// Already blocked attackers whose remaining minimum this seat must meet.
    pub fn staged_attackers(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.staged_minimums.iter().copied()
    }
    /// One completion for mandatory or staged groups, restricted to this
    /// player's domain. Other valid assignments remain selectable.
    pub fn staged_plan(&self) -> &[BlockDeclaration] {
        &self.staged_plan
    }
    pub(crate) fn with_max_blockers(mut self, max: Option<usize>) -> Self {
        self.max_blockers = max;
        self
    }
    pub(crate) fn with_staged_minimums(mut self, attackers: BTreeSet<ObjectId>) -> Self {
        self.staged_minimums = attackers;
        self
    }
    pub(crate) fn with_blocker_limits(mut self, limits: BTreeMap<ObjectId, usize>) -> Self {
        self.blocker_limits = limits;
        self
    }
    pub(crate) fn with_additional_blockers(mut self, blockers: BTreeMap<ObjectId, usize>) -> Self {
        self.additional_blockers = blockers;
        self
    }
    pub(crate) fn with_block_requirements(
        mut self,
        requirements: &BTreeMap<ObjectId, usize>,
        blocked_attackers: &BTreeMap<ObjectId, usize>,
        require_at_least_one_block: BTreeSet<ObjectId>,
    ) -> Self {
        self.block_requirements = self
            .blockers
            .iter()
            .filter_map(|blocker| requirements.get(blocker).map(|score| (*blocker, *score)))
            .collect();
        self.blocked_attacker_requirements = self
            .attackers
            .iter()
            .filter_map(|attacker| {
                blocked_attackers
                    .get(attacker)
                    .map(|score| (*attacker, *score))
            })
            .collect();
        self.require_at_least_one_block = require_at_least_one_block;
        self.block_requirement_score = self.maximum_block_requirement_score();
        self
    }
    pub(crate) fn with_require_min_blockers(
        mut self,
        require_min_blockers: BTreeMap<ObjectId, usize>,
    ) -> Self {
        self.require_min_blockers = require_min_blockers
            .into_iter()
            .filter(|(_, needed)| *needed > 0)
            .collect();
        self.block_requirement_score = self.maximum_block_requirement_score();
        self
    }
    pub(crate) fn with_must_block_pairs(
        mut self,
        pairs: BTreeMap<(ObjectId, ObjectId), usize>,
    ) -> Self {
        self.must_block_pairs = pairs
            .into_iter()
            .filter(|((blocker, attacker), count)| {
                *count > 0 && self.legal_attackers(*blocker).contains(attacker)
            })
            .collect();
        self.block_requirement_score = self.maximum_block_requirement_score();
        self
    }
    pub(crate) fn with_require_at_least_one_filtered_block(
        mut self,
        filtered: Vec<(ObjectId, BTreeSet<ObjectId>)>,
    ) -> Self {
        self.require_at_least_one_filtered_block = filtered
            .into_iter()
            .filter_map(|(attacker, blockers)| {
                let legal: BTreeSet<ObjectId> = blockers
                    .into_iter()
                    .filter(|b| self.legal_attackers(*b).contains(&attacker))
                    .collect();
                (!legal.is_empty()).then_some((attacker, legal))
            })
            .collect();
        self.block_requirement_score = self.maximum_block_requirement_score();
        self
    }
    /// Maximum number of distinct attackers this blocker may be assigned to.
    pub fn maximum_blocks(&self, blocker: ObjectId) -> usize {
        1 + self
            .additional_blockers
            .get(&blocker)
            .copied()
            .unwrap_or_default()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn chooser(&self) -> SeatId {
        if self.payment.is_some() {
            self.defending_player
        } else {
            self.chooser
        }
    }
    pub fn eligible_blockers(&self) -> &[ObjectId] {
        &self.blockers
    }
    pub fn attackers(&self) -> &[ObjectId] {
        &self.attackers
    }

    /// Attacking creatures this blocker can be assigned to in a legal declaration.
    pub fn legal_attackers(&self, blocker: ObjectId) -> &[ObjectId] {
        if self.blockers.binary_search(&blocker).is_err() {
            return &[];
        }
        self.restricted_targets
            .get(&blocker)
            .map_or(&self.attackers, Vec::as_slice)
    }

    /// Blocker rows that differ from the full attack list.
    pub fn restricted_blockers(&self) -> impl Iterator<Item = (ObjectId, &[ObjectId])> {
        self.restricted_targets
            .iter()
            .map(|(id, targets)| (*id, targets.as_slice()))
    }

    /// A limit on an attacker's blockers is independent of each blocker's capacity.
    pub fn allows_only_one_blocker(&self, attacker: ObjectId) -> bool {
        self.blocker_limit(attacker) == Some(1)
    }

    /// Remaining capacity on one attacker after earlier teammates' assignments.
    pub fn blocker_limit(&self, attacker: ObjectId) -> Option<usize> {
        self.blocker_limits.get(&attacker).copied()
    }

    /// Offered attackers whose assignments require more than one blocker when blocked.
    pub fn group_minimums(&self) -> impl Iterator<Item = (ObjectId, usize)> + '_ {
        self.block_minimums
            .iter()
            .map(|(id, minimum)| (*id, *minimum))
    }

    pub(crate) fn validate(&self, selected: &[BlockDeclaration]) -> Result<(), CombatError> {
        let mut seen = BTreeSet::new();
        let mut block_counts = BTreeMap::new();
        let mut counts = BTreeMap::new();
        for row in selected {
            if !seen.insert((row.blocker, row.attacker)) {
                return Err(CombatError::DuplicateBlocker);
            }
            let count = block_counts.entry(row.blocker).or_insert(0usize);
            *count += 1;
            if *count > self.maximum_blocks(row.blocker) {
                return Err(CombatError::DuplicateBlocker);
            }
            if self.blockers.binary_search(&row.blocker).is_err() {
                return Err(CombatError::IllegalBlocker);
            }
            if !self.legal_attackers(row.blocker).contains(&row.attacker) {
                return Err(CombatError::IllegalBlockTarget);
            }
            *counts.entry(row.attacker).or_insert(0usize) += 1;
        }
        if self.needs_companion && selected.is_empty() {
            return Err(CombatError::IllegalBlocker);
        }
        if self.single_blocker && block_counts.len() > 1 {
            return Err(CombatError::IllegalBlocker);
        }
        if self
            .max_blockers
            .is_some_and(|max| block_counts.len() > max)
        {
            return Err(CombatError::IllegalBlocker);
        }
        if self
            .staged_minimums
            .iter()
            .any(|id| !counts.contains_key(id))
            || self
                .block_minimums
                .iter()
                .any(|(target, min)| counts.get(target).is_some_and(|count| count < min))
        {
            return Err(CombatError::IllegalBlockTarget);
        }
        if self
            .blocker_limits
            .iter()
            .any(|(target, cap)| counts.get(target).is_some_and(|count| count > cap))
        {
            return Err(CombatError::IllegalBlockTarget);
        }
        if let Some(team) = &self.team_score {
            return if team.can_complete(selected, self.block_requirement_score) {
                Ok(())
            } else {
                Err(CombatError::IllegalBlocker)
            };
        }
        let satisfied = block_counts
            .keys()
            .map(|blocker| self.block_requirement(*blocker))
            .sum::<usize>()
            + selected
                .iter()
                .map(|row| {
                    self.blocked_attacker_requirement(row.attacker)
                        + self.must_block_pair(row.blocker, row.attacker)
                })
                .sum::<usize>()
            + counts
                .keys()
                .filter(|attacker| self.require_at_least_one_block.contains(attacker))
                .count()
            + self
                .require_min_blockers
                .iter()
                .filter(|&(attacker, needed)| counts.get(attacker).copied().unwrap_or(0) >= *needed)
                .count()
            + self
                .require_at_least_one_filtered_block
                .iter()
                .filter(|(attacker, matching)| {
                    selected
                        .iter()
                        .any(|row| row.attacker == *attacker && matching.contains(&row.blocker))
                })
                .count();
        if satisfied < self.block_requirement_score {
            return Err(CombatError::IllegalBlocker);
        }
        Ok(())
    }
}
/// Privileged readonly domains derived by the executor; replies contain choices only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatDecision {
    Attackers(AttackersDecision),
    Blockers(BlockersDecision),
    DamageAssignments(DamageAssignmentsDecision),
}
impl CombatDecision {
    pub fn revision(&self) -> u64 {
        match self {
            Self::Attackers(f) => f.revision(),
            Self::Blockers(f) => f.revision(),
            Self::DamageAssignments(f) => f.revision(),
        }
    }
    pub fn chooser(&self) -> SeatId {
        match self {
            Self::Attackers(f) => f.chooser(),
            Self::Blockers(f) => f.chooser(),
            Self::DamageAssignments(f) => f.chooser(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StagedTeamAttack {
    pub player: SeatId,
    pub selected: Vec<AttackDeclaration>,
    pub bands: Vec<Vec<ObjectId>>,
    pub taps: Vec<AttackTap>,
    pub locked_cost: AttackCost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StagedTeamBlock {
    pub player: SeatId,
    pub selected: Vec<BlockDeclaration>,
    pub participants: Vec<(Combatant, ObjectId)>,
    pub locked_cost: AttackCost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CombatCursor {
    pub attack_payment: Option<Box<AttackPaymentWork>>,
    pub block_payment: Option<Box<BlockPaymentWork>>,
    pub frame: CombatDecision,
    pub remaining_actors: Vec<SeatId>,
    pub staged_attacks: Vec<StagedTeamAttack>,
    pub staged_blocks: Vec<StagedTeamBlock>,
    pub attack_before: Option<std::sync::Arc<crate::effects::EffectWindow>>,
    pub assignments: Vec<CombatDamageAssignment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StagedCombatTaxPayment {
    pub turn: crate::turn::TurnScheduler,
    pub player: SeatId,
    pub cost: AttackCost,
    pub life_symbols: RulesInteger,
    pub mana: crate::mana::ManaPayment,
    pub spend: Vec<crate::mana::ManaSpend>,
    pub selected_objects: Vec<ObjectId>,
    pub declared_objects: BTreeSet<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlockPaymentWork {
    pub defender: SeatId,
    pub selected: Vec<BlockDeclaration>,
    pub participants: Vec<(Combatant, ObjectId)>,
    pub remaining_actors: Vec<SeatId>,
    pub staged_blocks: Vec<StagedTeamBlock>,
    pub team_blocks: Vec<StagedTeamBlock>,
    pub current_index: usize,
    pub staged_payments: Vec<StagedCombatTaxPayment>,
    pub before: std::sync::Arc<crate::effects::EffectWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AttackPaymentWork {
    pub attacking_player: SeatId,
    pub bands: Vec<Vec<ObjectId>>,
    pub selected: Vec<AttackDeclaration>,
    pub taps: Vec<AttackTap>,
    pub remaining_actors: Vec<SeatId>,
    pub staged_attacks: Vec<StagedTeamAttack>,
    pub current_index: usize,
    pub staged_payments: Vec<StagedCombatTaxPayment>,
    pub before: std::sync::Arc<crate::effects::EffectWindow>,
    pub tap_triggers: BTreeSet<crate::occurrence::TriggerInstanceId>,
}
/// Current incarnation and interval of control, not another mutable card snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combatant {
    object: ObjectId,
    controller: SeatId,
    control_epoch: ControlEpoch,
}
impl Combatant {
    pub(crate) fn from_object(object: &GameObject) -> Option<Self> {
        Some(Self {
            object: object.id(),
            controller: object.controller()?,
            control_epoch: object.control_epoch()?,
        })
    }
    pub(crate) fn from_object_with_controller(
        object: &GameObject,
        controller: SeatId,
    ) -> Option<Self> {
        Some(Self {
            object: object.id(),
            controller,
            control_epoch: object.control_epoch()?,
        })
    }
    pub fn object(&self) -> ObjectId {
        self.object
    }
    pub fn controller(&self) -> SeatId {
        self.controller
    }
    pub fn control_epoch(&self) -> ControlEpoch {
        self.control_epoch
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockStatus {
    NotDeclared,
    Unblocked,
    Blocked,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackingCreature {
    combatant: Combatant,
    defender: SeatId,
    defending_planeswalker: Option<ObjectId>,
    /// Controller and control epoch of the attacked permanent (planeswalker or battle) when
    /// it entered combat as an attacked permanent (CR 506.4 / 506.4c).
    attacked_permanent_control: Option<(SeatId, ControlEpoch)>,
    /// True if `defending_planeswalker` was a Battle when attacked (CR 702.19e distinguishes
    /// planeswalkers from battles for trample over planeswalkers and combat filters).
    attacked_permanent_is_battle: bool,
    /// CR 506.4c: True when an attacked planeswalker or battle left the battlefield, stopped being
    /// a planeswalker/battle, or changed controller/protector. The creature remains attacking and
    /// blockable, but has no live attacked recipient (CR 510.1b).
    attacked_permanent_removed: bool,
    block_status: BlockStatus,
}
impl AttackingCreature {
    pub fn combatant(&self) -> Combatant {
        self.combatant
    }
    pub fn defender(&self) -> SeatId {
        self.defender
    }
    /// The attacked planeswalker, if any; defender() remains its controller.
    pub fn defending_planeswalker(&self) -> Option<ObjectId> {
        self.defending_planeswalker
    }
    /// Controller and control epoch of the attacked permanent when it became the attacked target.
    pub fn attacked_permanent_control(&self) -> Option<(SeatId, ControlEpoch)> {
        self.attacked_permanent_control
    }
    /// Whether the attacked permanent was a battle rather than a planeswalker.
    pub fn attacked_permanent_is_battle(&self) -> bool {
        self.attacked_permanent_is_battle
    }
    /// Whether this attacker still has a live attacked player, planeswalker, or battle (CR 506.4c).
    pub fn has_live_attacked_recipient(&self) -> bool {
        !self.attacked_permanent_removed
    }
    pub fn block_status(&self) -> BlockStatus {
        self.block_status
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockingCreature {
    combatant: Combatant,
    attackers: BTreeSet<ObjectId>,
}
impl BlockingCreature {
    pub fn combatant(&self) -> Combatant {
        self.combatant
    }
    pub fn attacker(&self) -> Option<ObjectId> {
        self.attackers.iter().next().copied()
    }
    pub fn attackers(&self) -> &BTreeSet<ObjectId> {
        &self.attackers
    }
}

/// One executor-owned current combat. Historical attack presence and established
/// blocked status intentionally survive removal of their former counterparts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatState {
    attacking_bands: Vec<BTreeSet<ObjectId>>,
    pub(crate) one_blocker_for: BTreeSet<SeatId>,
    pub(crate) blocking_chooser: Option<SeatId>,
    attackers: BTreeMap<ObjectId, AttackingCreature>,
    /// Last-known defending player for every attacker that has been in this combat (CR 508.5 / 802.2),
    /// preserved even after the attacker leaves combat so triggers/abilities still resolve their defender.
    attacker_defenders: BTreeMap<ObjectId, SeatId>,
    /// Last-known attacked recipient (player, planeswalker, or battle) for every attacker in this
    /// combat (CR 508.7a / 608.2h), updated on attack declaration, redirection, and entering attacking.
    attacker_targets: BTreeMap<ObjectId, crate::targets::TargetRef>,
    /// Attackers that were removed from combat while remaining on the battlefield (CR 506.4 / 608.2h).
    /// Even if they later leave the battlefield, their last battlefield state was non-attacking.
    removed_from_combat: BTreeSet<ObjectId>,
    /// Attackers whose attacked planeswalker or battle ceased to be a valid attacked permanent
    /// (CR 506.4c). They remain attacking, but no longer have an attacked recipient even if they
    /// later leave the battlefield.
    attacked_target_cleared: BTreeSet<ObjectId>,
    blockers: BTreeMap<ObjectId, BlockingCreature>,
    /// Last-known attacker blocked by each blocker during this combat phase,
    /// preserved even if the blocker leaves combat before triggers resolve.
    blocker_attackers: BTreeMap<ObjectId, ObjectId>,
    attacked_player_count: usize,
    had_attackers: bool,
    blockers_started: bool,
    declared_defenders: BTreeSet<SeatId>,
    first_strike_participants: BTreeMap<ObjectId, Combatant>,
    last_strike_participants: BTreeMap<ObjectId, Combatant>,
}
impl CombatState {
    pub(crate) fn new(attackers: Vec<(Combatant, SeatId)>) -> Result<Self, CombatError> {
        let mut current = BTreeMap::new();
        let mut attacker_defenders = BTreeMap::new();
        let mut attacker_targets = BTreeMap::new();
        for (combatant, defender) in attackers {
            attacker_defenders.insert(combatant.object(), defender);
            attacker_targets.insert(
                combatant.object(),
                crate::targets::TargetRef::Player(defender),
            );
            if current
                .insert(
                    combatant.object(),
                    AttackingCreature {
                        combatant,
                        defender,
                        defending_planeswalker: None,
                        attacked_permanent_control: None,
                        attacked_permanent_is_battle: false,
                        attacked_permanent_removed: false,
                        block_status: BlockStatus::NotDeclared,
                    },
                )
                .is_some()
            {
                return Err(CombatError::DuplicateAttacker);
            }
        }
        Ok(Self {
            one_blocker_for: BTreeSet::new(),
            blocking_chooser: None,
            had_attackers: !current.is_empty(),
            attacked_player_count: current
                .values()
                .map(AttackingCreature::defender)
                .collect::<BTreeSet<_>>()
                .len(),
            blockers_started: false,
            declared_defenders: BTreeSet::new(),
            attacking_bands: Vec::new(),
            attackers: current,
            attacker_defenders,
            attacker_targets,
            removed_from_combat: BTreeSet::new(),
            attacked_target_cleared: BTreeSet::new(),
            blockers: BTreeMap::new(),
            blocker_attackers: BTreeMap::new(),
            first_strike_participants: BTreeMap::new(),
            last_strike_participants: BTreeMap::new(),
        })
    }
    pub(crate) fn set_planeswalker_targets(
        &mut self,
        declarations: &[AttackDeclaration],
    ) -> Result<(), CombatError> {
        for declaration in declarations {
            let entry = self
                .attackers
                .get_mut(&declaration.attacker)
                .ok_or(CombatError::IllegalAttacker)?;
            entry.defending_planeswalker = declaration.defending_planeswalker;
            entry.attacked_permanent_control = None;
            entry.attacked_permanent_is_battle = false;
            entry.attacked_permanent_removed = false;
            self.attacked_target_cleared.remove(&declaration.attacker);
            self.attacker_targets.insert(
                declaration.attacker,
                declaration.defending_planeswalker.map_or(
                    crate::targets::TargetRef::Player(declaration.defender),
                    crate::targets::TargetRef::Object,
                ),
            );
        }
        self.attacked_player_count = self
            .attackers
            .values()
            .filter(|attacker| attacker.defending_planeswalker.is_none())
            .map(AttackingCreature::defender)
            .collect::<BTreeSet<_>>()
            .len();
        Ok(())
    }
    /// Change only current combat membership. This never declares another attack.
    pub(crate) fn reselect_defender(
        &mut self,
        attacker: ObjectId,
        player: SeatId,
        walker: Option<ObjectId>,
    ) -> Result<(), CombatError> {
        let membership = self
            .attackers
            .get_mut(&attacker)
            .ok_or(CombatError::IllegalAttacker)?;
        membership.defender = player;
        membership.defending_planeswalker = walker;
        membership.attacked_permanent_control = None;
        membership.attacked_permanent_is_battle = false;
        membership.attacked_permanent_removed = false;
        self.attacked_target_cleared.remove(&attacker);
        self.attacker_defenders.insert(attacker, player);
        self.attacker_targets.insert(
            attacker,
            walker.map_or(
                crate::targets::TargetRef::Player(player),
                crate::targets::TargetRef::Object,
            ),
        );
        Ok(())
    }
    /// After blockers have been declared, a creature put into combat starts unblocked.
    pub(crate) fn enter_attacking(&mut self, combatant: Combatant, defender: SeatId) {
        self.enter_attacking_target(combatant, defender, None);
    }
    /// Put a creature into combat attacking `defender` or `defending_planeswalker` (CR 508.4).
    pub(crate) fn enter_attacking_target(
        &mut self,
        combatant: Combatant,
        defender: SeatId,
        defending_planeswalker: Option<ObjectId>,
    ) {
        self.removed_from_combat.remove(&combatant.object());
        self.attacked_target_cleared.remove(&combatant.object());
        self.attacker_defenders.insert(combatant.object(), defender);
        self.attacker_targets.insert(
            combatant.object(),
            defending_planeswalker.map_or(
                crate::targets::TargetRef::Player(defender),
                crate::targets::TargetRef::Object,
            ),
        );
        self.attackers.insert(
            combatant.object(),
            AttackingCreature {
                combatant,
                defender,
                defending_planeswalker,
                attacked_permanent_control: None,
                attacked_permanent_is_battle: false,
                attacked_permanent_removed: false,
                block_status: if self.blockers_started {
                    BlockStatus::Unblocked
                } else {
                    BlockStatus::NotDeclared
                },
            },
        );
        self.had_attackers = true;
    }
    /// Record the attacked permanent's initial controller/epoch and battle classification
    /// for CR 506.4 / 506.4c / 702.19e reconciliation.
    pub(crate) fn set_attacked_permanent_meta(
        &mut self,
        attacker: ObjectId,
        control: Option<(SeatId, ControlEpoch)>,
        is_battle: bool,
    ) {
        if let Some(entry) = self.attackers.get_mut(&attacker) {
            entry.attacked_permanent_control = control;
            entry.attacked_permanent_is_battle = is_battle;
        }
    }
    /// Current or last-known defending player for `attacker` during this combat phase.
    #[must_use]
    pub fn last_known_defender(&self, attacker: ObjectId) -> Option<SeatId> {
        self.attackers
            .get(&attacker)
            .map(AttackingCreature::defender)
            .or_else(|| self.attacker_defenders.get(&attacker).copied())
    }
    /// Mark an attacker as having been removed from combat while remaining on the battlefield
    /// (CR 506.4 / 608.2h), clearing its cached attacked recipient so subsequent departure does
    /// not resurrect stale attacking information.
    pub(crate) fn mark_removed_from_combat(&mut self, attacker: ObjectId) {
        self.removed_from_combat.insert(attacker);
        self.attacker_targets.remove(&attacker);
    }
    /// Whether `attacker` was removed from combat while remaining on the battlefield (CR 506.4).
    #[must_use]
    pub(crate) fn was_removed_from_combat(&self, attacker: ObjectId) -> bool {
        self.removed_from_combat.contains(&attacker)
    }
    /// Mark that `attacker`'s attacked planeswalker or battle ceased to be a valid attacked
    /// permanent (CR 506.4c). The attacker stays in combat and remains blockable, but has no
    /// live attacked recipient.
    pub(crate) fn mark_attacked_permanent_removed(&mut self, attacker: ObjectId) {
        if let Some(entry) = self.attackers.get_mut(&attacker) {
            entry.attacked_permanent_removed = true;
        }
        self.attacked_target_cleared.insert(attacker);
        self.attacker_targets.remove(&attacker);
    }
    /// Whether `attacker`'s attacked planeswalker or battle ceased to be valid (CR 506.4c).
    #[must_use]
    pub(crate) fn has_cleared_attacked_target(&self, attacker: ObjectId) -> bool {
        self.attacked_target_cleared.contains(&attacker)
    }
    /// Remove matching combatants from combat while they remain on the battlefield (CR 506.4).
    pub(crate) fn remove_from_combat(&mut self, mut should_remove: impl FnMut(ObjectId) -> bool) {
        let mut removed_attackers = Vec::new();
        for &id in self.attackers.keys() {
            if should_remove(id) {
                removed_attackers.push(id);
            }
        }
        let mut removed_blockers = Vec::new();
        for &id in self.blockers.keys() {
            if should_remove(id) {
                removed_blockers.push(id);
            }
        }
        let removed_set: BTreeSet<ObjectId> = removed_attackers
            .iter()
            .chain(removed_blockers.iter())
            .copied()
            .collect();
        if !removed_set.is_empty() {
            self.reconcile(|combatant, _| !removed_set.contains(&combatant.object()));
            for id in removed_attackers {
                self.mark_removed_from_combat(id);
            }
        }
    }
    /// Current or last-known attacked recipient (`TargetRef::Player` or `TargetRef::Object` for
    /// planeswalker/battle) for `attacker` during this combat phase (CR 508.7a / 608.2h).
    #[must_use]
    pub(crate) fn last_known_attacked_target(
        &self,
        attacker: ObjectId,
    ) -> Option<crate::targets::TargetRef> {
        if self.removed_from_combat.contains(&attacker)
            || self.attacked_target_cleared.contains(&attacker)
        {
            return None;
        }
        self.attackers
            .get(&attacker)
            .and_then(|a| {
                if a.attacked_permanent_removed {
                    return None;
                }
                Some(a.defending_planeswalker.map_or(
                    crate::targets::TargetRef::Player(a.defender),
                    crate::targets::TargetRef::Object,
                ))
            })
            .or_else(|| self.attacker_targets.get(&attacker).copied())
    }
    /// Current or last-known attacker blocked by `blocker` during this combat phase.
    #[must_use]
    pub fn last_known_blocker_attacker(&self, blocker: ObjectId) -> Option<ObjectId> {
        self.blockers
            .get(&blocker)
            .and_then(|b| b.attacker())
            .or_else(|| self.blocker_attackers.get(&blocker).copied())
    }
    pub(crate) fn begin_blockers(&mut self) {
        self.blockers_started = true;
    }
    /// Mark an attacking creature as blocked without adding a blocking creature (CR 509.1h).
    pub(crate) fn mark_attacker_blocked(&mut self, attacker: ObjectId) {
        if let Some(entry) = self.attackers.get_mut(&attacker) {
            entry.block_status = BlockStatus::Blocked;
        }
    }
    /// Mark an attacking creature as unblocked (CR 509.1h, e.g., False Orders / Balduvian Warlord).
    pub(crate) fn mark_attacker_unblocked(&mut self, attacker: ObjectId) {
        if let Some(entry) = self.attackers.get_mut(&attacker) {
            entry.block_status = BlockStatus::Unblocked;
        }
    }
    /// Put a creature onto the battlefield blocking `attacker` (CR 509.5g).
    /// Only succeeds when `attacker` is currently attacking the blocker's controller (CR 506.3c).
    /// Does not declare a blocker, so "whenever a creature blocks" triggers do not fire.
    pub(crate) fn enter_blocking(&mut self, combatant: Combatant, attacker: ObjectId) -> bool {
        let Some(target) = self.attackers.get_mut(&attacker) else {
            return false;
        };
        if target.defender != combatant.controller() {
            return false;
        }
        target.block_status = BlockStatus::Blocked;
        self.blocker_attackers.insert(combatant.object(), attacker);
        self.blockers
            .entry(combatant.object())
            .or_insert_with(|| BlockingCreature {
                combatant,
                attackers: BTreeSet::new(),
            })
            .attackers
            .insert(attacker);
        true
    }
    pub fn attackers(&self) -> impl Iterator<Item = &AttackingCreature> {
        self.attackers.values()
    }
    pub fn blockers(&self) -> impl Iterator<Item = &BlockingCreature> {
        self.blockers.values()
    }
    pub fn attacker(&self, object: ObjectId) -> Option<&AttackingCreature> {
        self.attackers.get(&object)
    }
    pub fn blocker(&self, object: ObjectId) -> Option<&BlockingCreature> {
        self.blockers.get(&object)
    }
    /// Reassign `blocker` so it stops blocking `from` and instead blocks `to` (e.g. General Jarkeld).
    pub(crate) fn swap_blocker_between_attackers(
        &mut self,
        blocker: ObjectId,
        from: ObjectId,
        to: ObjectId,
    ) -> bool {
        if !self.attackers.contains_key(&to) {
            return false;
        }
        let Some(entry) = self.blockers.get_mut(&blocker) else {
            return false;
        };
        if !entry.attackers.remove(&from) {
            return false;
        }
        entry.attackers.insert(to);
        self.blocker_attackers.insert(blocker, to);
        if let Some(target) = self.attackers.get_mut(&to) {
            target.block_status = BlockStatus::Blocked;
        }
        true
    }
    /// Combatants with first, double, or triple strike when the first combat damage step began.
    pub fn first_strike_participants(&self) -> &BTreeMap<ObjectId, Combatant> {
        &self.first_strike_participants
    }
    pub(crate) fn begin_first_strike(&mut self, participants: BTreeMap<ObjectId, Combatant>) {
        self.first_strike_participants = participants;
    }
    /// Combatants with last strike or triple strike participating in the trailing last-strike combat damage step.
    pub fn last_strike_participants(&self) -> &BTreeMap<ObjectId, Combatant> {
        &self.last_strike_participants
    }
    pub(crate) fn begin_last_strike(&mut self, participants: BTreeMap<ObjectId, Combatant>) {
        self.last_strike_participants = participants;
    }

    /// Distinct players attacked during declarations, including those whose attackers subsequently left.
    pub fn attacked_player_count(&self) -> usize {
        self.attacked_player_count
    }
    pub fn had_attackers(&self) -> bool {
        self.had_attackers
    }

    #[cfg(test)]
    pub(crate) fn declare_blocks(
        &mut self,
        defender: SeatId,
        blockers: Vec<(Combatant, ObjectId)>,
    ) -> Result<Vec<BlockDeclaration>, CombatError> {
        self.declare_blocks_with_team(defender, blockers, None, true)
    }

    /// Declare blockers for `defender`, optionally sharing defense with `team_defenders` (CR 810.7b
    /// Two-Headed Giant / Three-Headed Giant). When `finalize_unblocked` is `false`, attackers
    /// targeting this team that are not yet blocked remain `NotDeclared` until the final teammate
    /// finishes declaring blockers.
    pub(crate) fn declare_blocks_with_team(
        &mut self,
        defender: SeatId,
        blockers: Vec<(Combatant, ObjectId)>,
        team_defenders: Option<&BTreeSet<SeatId>>,
        finalize_unblocked: bool,
    ) -> Result<Vec<BlockDeclaration>, CombatError> {
        let is_team_defender = |seat: SeatId| -> bool {
            team_defenders.map_or(seat == defender, |team| team.contains(&seat))
        };
        if self.declared_defenders.contains(&defender)
            || (team_defenders.is_none()
                && self
                    .attackers
                    .values()
                    .any(|a| a.defender == defender && a.block_status != BlockStatus::NotDeclared))
        {
            return Err(CombatError::AlreadyDeclared);
        }
        let mut selected = BTreeSet::new();
        for &(blocker, attacker) in &blockers {
            if blocker.controller() != defender {
                return Err(CombatError::IllegalBlocker);
            }
            if !selected.insert((blocker.object(), attacker))
                || self.blockers.contains_key(&blocker.object())
            {
                return Err(CombatError::DuplicateBlocker);
            }
            if !self
                .attackers
                .get(&attacker)
                .is_some_and(|a| is_team_defender(a.defender))
            {
                return Err(CombatError::IllegalBlockTarget);
            }
        }
        self.declared_defenders.insert(defender);
        if finalize_unblocked {
            for attacker in self
                .attackers
                .values_mut()
                .filter(|a| is_team_defender(a.defender))
            {
                if attacker.block_status == BlockStatus::NotDeclared {
                    attacker.block_status = BlockStatus::Unblocked;
                }
            }
        }
        let mut relationships = Vec::with_capacity(blockers.len());
        for (combatant, attacker) in self.expand_band_blocks(blockers) {
            relationships.push(BlockDeclaration {
                blocker: combatant.object(),
                attacker,
            });
            if let Some(target) = self.attackers.get_mut(&attacker) {
                target.block_status = BlockStatus::Blocked;
            }
            self.blocker_attackers.insert(combatant.object(), attacker);
            self.blockers
                .entry(combatant.object())
                .or_insert_with(|| BlockingCreature {
                    combatant,
                    attackers: BTreeSet::new(),
                })
                .attackers
                .insert(attacker);
        }
        Ok(relationships)
    }

    /// Finalize any attackers targeting a living player that remain `BlockStatus::NotDeclared`
    /// (for example when the last defending teammate in 2HG/3HG departs mid-declaration).
    pub(crate) fn finalize_remaining_unblocked(
        &mut self,
        living: &[SeatId],
    ) -> Vec<(ObjectId, BlockStatus, BlockStatus)> {
        let mut transitions = Vec::new();
        for attacker in self.attackers.values_mut() {
            if attacker.block_status == BlockStatus::NotDeclared
                && living.contains(&attacker.defender)
            {
                attacker.block_status = BlockStatus::Unblocked;
                transitions.push((
                    attacker.combatant.object(),
                    BlockStatus::NotDeclared,
                    BlockStatus::Unblocked,
                ));
            }
        }
        transitions
    }
    /// The executor supplies its canonical current creature/controller/epoch check.
    /// Opposite membership and historical status are not recomputed from link count.
    pub(crate) fn reconcile(
        &mut self,
        mut current: impl FnMut(
            Combatant,
            Option<(ObjectId, SeatId, Option<(SeatId, ControlEpoch)>)>,
        ) -> bool,
    ) {
        self.attackers.retain(|_, a| {
            current(
                a.combatant,
                if a.attacked_permanent_removed {
                    None
                } else {
                    a.defending_planeswalker
                        .map(|id| (id, a.defender, a.attacked_permanent_control))
                },
            )
        });
        self.attacking_bands.retain_mut(|band| {
            band.retain(|id| self.attackers.contains_key(id));
            !band.is_empty()
        });
        self.blockers.retain(|_, b| current(b.combatant, None));
        for blocker in self.blockers.values_mut() {
            blocker
                .attackers
                .retain(|id| self.attackers.contains_key(id));
        }
    }
}
