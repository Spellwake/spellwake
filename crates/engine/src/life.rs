//! Exact life totals and ordinary life adjustments. Damage uses the same owner;
//! life payment, replacement effects and shared team totals remain separate work.
use crate::{
    damage::{AppliedDamage, DamageAttemptId, DamageBatchId, DamageSourceId},
    priority::SeatId,
    setup::StartingLife,
};
use spellwake_contracts::RulesInteger;
use std::collections::BTreeMap;

/// Authored life instruction. Gain/loss amounts must be nonnegative; a set total
/// may be any rules integer (CR 119.3, 119.5). Zero changes create no occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifeAdjustment {
    /// Increase the total by a nonnegative amount.
    Gain(RulesInteger),
    /// Decrease the total by a nonnegative amount, without treating it as damage.
    Lose(RulesInteger),
    /// Set a signed total; the resulting difference is a gain or loss.
    Set(RulesInteger),
}
impl LifeAdjustment {
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Gain(amount) | Self::Lose(amount) => *amount >= 0.into(),
            Self::Set(_) => true,
        }
    }
}

/// Whether an actual change increased or decreased the total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeChangeKind {
    /// The total increased.
    Gain,
    /// The total decreased.
    Loss,
}

/// Positive damage components from one simultaneous lifelink source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifelinkOrigin {
    /// Actual batch of simultaneous damage.
    pub batch: DamageBatchId,
    /// Physical object incarnation or spell copy that dealt the damage.
    pub source: DamageSourceId,
    /// Contributing attempts after effects have modified or prevented damage.
    pub attempts: Vec<DamageAttemptId>,
}

/// One actual positive gain or loss, including changes caused by setting a total.
/// Resolution entry/instruction or damage origin belongs to the enclosing event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifeChange {
    /// Participant whose total changed.
    pub player: SeatId,
    /// Direction of the actual change, independent of the authored operation.
    pub kind: LifeChangeKind,
    /// Damage source responsible for this lifelink gain.
    pub lifelink: Option<LifelinkOrigin>,
    /// Positive magnitude of this gain or loss. Simultaneous events can offset it.
    pub amount: RulesInteger,
    /// Common total before the simultaneous event.
    pub before: RulesInteger,
    /// Common total after every simultaneous gain and loss.
    pub after: RulesInteger,
}

/// One current total per already-validated participant. Loss is adjudicated by
/// the shared state-based checks, not by setup or an observation of this map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LifeState {
    current: BTreeMap<SeatId, RulesInteger>,
    /// Un-set fractional ½-life remainder per seat (`false` for all black-border games).
    half_life: BTreeMap<SeatId, bool>,
    starting: BTreeMap<SeatId, RulesInteger>,
    /// When present (Two-Headed Giant), teammates share one synchronized life total.
    shared_teams: Option<BTreeMap<SeatId, crate::variants::TeamId>>,
}
impl LifeState {
    #[cfg(test)]
    pub(crate) fn new(players: &[SeatId], supplied: Vec<StartingLife>) -> Option<Self> {
        Self::new_with_shared_teams(players, supplied, None)
    }

    pub(crate) fn has_shared_team_life(&self) -> bool {
        self.shared_teams.is_some()
    }

    // Multiple players may name the same shared total in one set-life event.
    // Keep a single assignment before converting the set to a gain or loss.
    pub(crate) fn coalesce_shared_sets(&self, changes: &mut BTreeMap<SeatId, LifeAdjustment>) {
        let Some(teams) = &self.shared_teams else {
            return;
        };
        let mut seen = std::collections::BTreeSet::new();
        changes.retain(|seat, change| {
            !matches!(change, LifeAdjustment::Set(_))
                || teams.get(seat).is_none_or(|team| seen.insert(*team))
        });
    }

    pub(crate) fn new_with_shared_teams(
        players: &[SeatId],
        supplied: Vec<StartingLife>,
        shared_teams: Option<BTreeMap<SeatId, crate::variants::TeamId>>,
    ) -> Option<Self> {
        if supplied.len() != players.len() {
            return None;
        }
        let mut totals = BTreeMap::new();
        for input in supplied {
            if !players.contains(&input.player)
                || totals.insert(input.player, input.total).is_some()
            {
                return None;
            }
        }
        if let Some(teams) = &shared_teams {
            let mut team_totals: BTreeMap<crate::variants::TeamId, &RulesInteger> = BTreeMap::new();
            for &player in players {
                let team = *teams.get(&player)?;
                let total = totals.get(&player)?;
                if let Some(existing) = team_totals.insert(team, total)
                    && existing != total
                {
                    return None;
                }
            }
        }
        Some(Self {
            starting: totals.clone(),
            current: totals,
            half_life: BTreeMap::new(),
            shared_teams,
        })
    }
    pub(crate) fn get(&self, player: SeatId) -> Option<&RulesInteger> {
        self.current.get(&player)
    }
    /// Restore `player`'s life total directly (used by `TurnFlowOp::RestartTurn`).
    pub(crate) fn restore_total(&mut self, player: SeatId, total: RulesInteger) {
        if let Some(slot) = self.current.get_mut(&player) {
            *slot = total;
            self.half_life.remove(&player);
        }
    }
    /// Whether `player` currently has an extra `½` life (Unhinged/Un-set fractional life).
    pub(crate) fn half_life(&self, player: SeatId) -> bool {
        self.half_life.get(&player).copied().unwrap_or(false)
    }
    /// Adjust `player`'s life total by `delta_halves` exact half-units (e.g. `+5` = `+2½`, `-1` = `-½`).
    /// Returns `(before_whole, after_whole)` if `player` exists.
    pub(crate) fn adjust_half_units(
        &mut self,
        player: SeatId,
        delta_halves: &RulesInteger,
    ) -> Option<(RulesInteger, RulesInteger)> {
        let before = self.current.get(&player)?.clone();
        let cur_half = i64::from(self.half_life(player));
        let cur_halves = before.times(&2.into()).plus(&cur_half.into());
        let new_halves = cur_halves.plus(delta_halves);
        let (new_whole, is_odd) = new_halves.div_rem_euclid_two();
        let seats: Vec<SeatId> = if let Some(teams) = &self.shared_teams
            && let Some(&team) = teams.get(&player)
        {
            teams
                .iter()
                .filter_map(|(&s, &t)| (t == team).then_some(s))
                .collect()
        } else {
            vec![player]
        };
        for s in seats {
            self.current.insert(s, new_whole.clone());
            if is_odd {
                self.half_life.insert(s, true);
            } else {
                self.half_life.remove(&s);
            }
        }
        Some((before, new_whole))
    }
    /// CR 725.2: Reset every player's life total back to their starting life total.
    pub(crate) fn reset_to_starting(&mut self) {
        self.current = self.starting.clone();
        self.half_life.clear();
    }
    pub(crate) fn starting_total(&self, player: SeatId) -> Option<&RulesInteger> {
        self.starting.get(&player)
    }

    pub(crate) fn nonpositive_players(&self) -> impl Iterator<Item = SeatId> + '_ {
        self.current
            .iter()
            .filter(|&(&player, total)| {
                *total < 0.into() || (*total == 0.into() && !self.half_life(player))
            })
            .map(|(&player, _)| player)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_losses_validate_every_recipient_and_quantity_before_any_write() {
        let a = SeatId(4);
        let b = SeatId(90);
        let mut state = LifeState::new(
            &[a, b],
            vec![
                StartingLife {
                    player: a,
                    total: 19.into(),
                },
                StartingLife {
                    player: b,
                    total: 7.into(),
                },
            ],
        )
        .unwrap();
        let before = state.clone();
        for (losses, error) in [
            (
                BTreeMap::from([(a, 2.into()), (SeatId(100), 3.into())]),
                LifeError::UnknownPlayer,
            ),
            (
                BTreeMap::from([(a, 2.into()), (b, 0.into())]),
                LifeError::InvalidLoss,
            ),
            (
                BTreeMap::from([(a, 2.into()), (b, (-1).into())]),
                LifeError::InvalidLoss,
            ),
        ] {
            assert_eq!(state.apply_losses(&losses), Err(error));
            assert_eq!(state, before);
        }
        let huge: RulesInteger = "900719925474099312345678901234567890"
            .to_owned()
            .try_into()
            .unwrap();
        state
            .apply_losses(&BTreeMap::from([(a, huge.clone()), (b, 8.into())]))
            .unwrap();
        assert_eq!(state.get(a), Some(&RulesInteger::from(19).minus(&huge)));
        assert_eq!(state.get(b), Some(&(-1).into()));
        assert_eq!(state.nonpositive_players().collect::<Vec<_>>(), vec![a, b]);
    }

    #[test]
    fn adjustment_batches_reject_unknown_or_invalid_members_atomically() {
        let a = SeatId(0);
        let b = SeatId(1);
        let mut state = LifeState::new(
            &[a, b],
            vec![
                StartingLife {
                    player: a,
                    total: 20.into(),
                },
                StartingLife {
                    player: b,
                    total: 20.into(),
                },
            ],
        )
        .unwrap();
        let saved = state.clone();
        for (adjustments, expected) in [
            (
                BTreeMap::from([
                    (a, LifeAdjustment::Gain(5.into())),
                    (SeatId(2), LifeAdjustment::Lose(1.into())),
                ]),
                LifeError::UnknownPlayer,
            ),
            (
                BTreeMap::from([
                    (a, LifeAdjustment::Gain(5.into())),
                    (b, LifeAdjustment::Gain((-1).into())),
                ]),
                LifeError::InvalidAdjustment,
            ),
            (
                BTreeMap::from([
                    (a, LifeAdjustment::Gain(5.into())),
                    (b, LifeAdjustment::Lose((-1).into())),
                ]),
                LifeError::InvalidAdjustment,
            ),
        ] {
            assert_eq!(state.apply_adjustments(&adjustments), Err(expected));
            assert_eq!(state, saved);
        }
        assert!(
            state
                .apply_adjustments(&BTreeMap::from([
                    (a, LifeAdjustment::Gain(0.into())),
                    (b, LifeAdjustment::Set(20.into()))
                ]))
                .unwrap()
                .is_empty()
        );
        assert_eq!(state, saved);
    }

    #[test]
    fn setting_signed_totals_records_the_exact_gain_or_loss_without_clamping() {
        let player = SeatId(0);
        let mut state = LifeState::new(
            &[player],
            vec![StartingLife {
                player,
                total: 20.into(),
            }],
        )
        .unwrap();
        let huge: RulesInteger = "900719925474099312345678901234567890"
            .to_owned()
            .try_into()
            .unwrap();
        let negative = RulesInteger::from(0).minus(&huge);
        let changes = state
            .apply_adjustments(&BTreeMap::from([(
                player,
                LifeAdjustment::Set(negative.clone()),
            )]))
            .unwrap();
        assert_eq!(
            changes,
            vec![LifeChange {
                lifelink: None,
                player,
                kind: LifeChangeKind::Loss,
                amount: huge.plus(&20.into()),
                before: 20.into(),
                after: negative.clone()
            }]
        );
        let gain = LifeAdjustment::Gain(huge.plus(&7.into()));
        let changes = state
            .apply_adjustments(&BTreeMap::from([(player, gain)]))
            .unwrap();
        assert_eq!(state.get(player), Some(&7.into()));
        assert_eq!(changes[0].kind, LifeChangeKind::Gain);
        assert_eq!(changes[0].before, negative);
        assert_eq!(changes[0].amount, huge.plus(&7.into()));
    }

    #[test]
    fn shared_team_life_synchronizes_teammates_in_two_headed_giant() {
        use crate::variants::TeamId;
        let (a, b, c, d) = (SeatId(0), SeatId(1), SeatId(2), SeatId(3));
        let teams = BTreeMap::from([
            (a, TeamId(0)),
            (b, TeamId(0)),
            (c, TeamId(1)),
            (d, TeamId(1)),
        ]);
        let mut state = LifeState::new_with_shared_teams(
            &[a, b, c, d],
            vec![
                StartingLife {
                    player: a,
                    total: 30.into(),
                },
                StartingLife {
                    player: b,
                    total: 30.into(),
                },
                StartingLife {
                    player: c,
                    total: 30.into(),
                },
                StartingLife {
                    player: d,
                    total: 30.into(),
                },
            ],
            Some(teams),
        )
        .unwrap();

        let mut sets = BTreeMap::from([
            (a, LifeAdjustment::Set(10.into())),
            (b, LifeAdjustment::Set(10.into())),
            (c, LifeAdjustment::Lose(3.into())),
            (d, LifeAdjustment::Lose(3.into())),
        ]);
        state.coalesce_shared_sets(&mut sets);
        assert_eq!(sets.keys().copied().collect::<Vec<_>>(), vec![a, c, d]);

        // Damage to seat A reduces both A and B to 24; C and D remain 30.
        state
            .apply_losses(&BTreeMap::from([(a, 6.into())]))
            .unwrap();
        assert_eq!(state.get(a), Some(&24.into()));
        assert_eq!(state.get(b), Some(&24.into()));
        assert_eq!(state.get(c), Some(&30.into()));
        assert_eq!(state.get(d), Some(&30.into()));

        // Simultaneous loss to A (-4) and gain by B (+1) nets to -3 (24 -> 21) for both.
        state
            .apply_life_components([
                (a, LifeChangeKind::Loss, None, 4.into()),
                (b, LifeChangeKind::Gain, None, 1.into()),
            ])
            .unwrap();
        assert_eq!(state.get(a), Some(&21.into()));
        assert_eq!(state.get(b), Some(&21.into()));

        // Lethal loss to B puts both A and B in nonpositive_players.
        state
            .apply_losses(&BTreeMap::from([(b, 21.into())]))
            .unwrap();
        assert_eq!(state.nonpositive_players().collect::<Vec<_>>(), vec![a, b]);

        // Simultaneous per-player losses on Team 1 emit individual amounts (2 each, not 4 each)
        // with common before (30) and after (26) totals.
        let both_lose = state
            .apply_adjustments(&BTreeMap::from([
                (c, LifeAdjustment::Lose(2.into())),
                (d, LifeAdjustment::Lose(2.into())),
            ]))
            .unwrap();
        assert_eq!(
            both_lose,
            vec![
                LifeChange {
                    lifelink: None,
                    player: c,
                    kind: LifeChangeKind::Loss,
                    amount: 2.into(),
                    before: 30.into(),
                    after: 26.into(),
                },
                LifeChange {
                    lifelink: None,
                    player: d,
                    kind: LifeChangeKind::Loss,
                    amount: 2.into(),
                    before: 30.into(),
                    after: 26.into(),
                },
            ]
        );

        // Offsetting gain (+2) and loss (-2) on Team 1 still emits both individual events
        // even though the net team total stays 26.
        let offset = state
            .apply_adjustments(&BTreeMap::from([
                (c, LifeAdjustment::Gain(2.into())),
                (d, LifeAdjustment::Lose(2.into())),
            ]))
            .unwrap();
        assert_eq!(
            offset,
            vec![
                LifeChange {
                    lifelink: None,
                    player: c,
                    kind: LifeChangeKind::Gain,
                    amount: 2.into(),
                    before: 26.into(),
                    after: 26.into(),
                },
                LifeChange {
                    lifelink: None,
                    player: d,
                    kind: LifeChangeKind::Loss,
                    amount: 2.into(),
                    before: 26.into(),
                    after: 26.into(),
                },
            ]
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LifeError {
    UnknownPlayer,
    InvalidLoss,
    InvalidAdjustment,
}
impl LifeState {
    /// The enclosing executor commits this exact set with all creature results.
    pub(crate) fn apply_losses(
        &mut self,
        losses: &BTreeMap<SeatId, RulesInteger>,
    ) -> Result<Vec<LifeChange>, LifeError> {
        for (&player, amount) in losses {
            if !amount.is_positive() {
                return Err(LifeError::InvalidLoss);
            }
            if self.get(player).is_none() {
                return Err(LifeError::UnknownPlayer);
            }
        }
        let adjustments = losses
            .iter()
            .map(|(&player, amount)| (player, LifeAdjustment::Lose(amount.clone())))
            .collect();
        self.apply_adjustments(&adjustments)
    }

    /// Commit all CR 120.3 losses and source-grouped lifelink gains at the same physical cut.
    pub(crate) fn apply_damage_changes(
        &mut self,
        losses: &BTreeMap<SeatId, RulesInteger>,
        batch: DamageBatchId,
        gains: &BTreeMap<(DamageSourceId, SeatId), Vec<&AppliedDamage>>,
    ) -> Result<Vec<LifeChange>, LifeError> {
        if gains.is_empty() {
            return self.apply_losses(losses);
        }
        let losses = losses
            .iter()
            .map(|(&player, amount)| (player, LifeChangeKind::Loss, None, amount.clone()));
        let gains = gains.iter().map(|(&(source, player), members)| {
            let origin = LifelinkOrigin {
                batch,
                source,
                attempts: members.iter().map(|member| member.attempt).collect(),
            };
            let amount = members.iter().fold(RulesInteger::from(0), |sum, member| {
                sum.plus(&member.amount)
            });
            (player, LifeChangeKind::Gain, Some(origin), amount)
        });
        self.apply_life_components(gains.chain(losses))
    }

    /// Apply simultaneous losses and gains, including gain and loss by the same player.
    pub(crate) fn apply_life_components(
        &mut self,
        components: impl IntoIterator<
            Item = (SeatId, LifeChangeKind, Option<LifelinkOrigin>, RulesInteger),
        >,
    ) -> Result<Vec<LifeChange>, LifeError> {
        let mut totals = self.current.clone();
        let mut changes = Vec::new();
        for (player, kind, lifelink, amount) in components {
            if !amount.is_positive() {
                return Err(LifeError::InvalidAdjustment);
            }
            if !totals.contains_key(&player) {
                return Err(LifeError::UnknownPlayer);
            }
            if let Some(teams) = &self.shared_teams
                && let Some(&team) = teams.get(&player)
            {
                for (&member, &member_team) in teams {
                    if member_team == team
                        && let Some(total) = totals.get_mut(&member)
                    {
                        *total = match kind {
                            LifeChangeKind::Gain => total.plus(&amount),
                            LifeChangeKind::Loss => total.minus(&amount),
                        };
                    }
                }
            } else {
                let total = totals.get_mut(&player).ok_or(LifeError::UnknownPlayer)?;
                *total = match kind {
                    LifeChangeKind::Gain => total.plus(&amount),
                    LifeChangeKind::Loss => total.minus(&amount),
                };
            }
            changes.push((player, kind, lifelink, amount));
        }
        let records = changes
            .into_iter()
            .map(|(player, kind, lifelink, amount)| LifeChange {
                player,
                kind,
                lifelink,
                amount,
                before: self.current[&player].clone(),
                after: totals[&player].clone(),
            })
            .collect();
        self.current = totals;
        Ok(records)
    }

    /// Prepare the complete batch before writing any total. An operational or
    /// validation error cannot expose a partially applied batch.
    pub(crate) fn apply_adjustments(
        &mut self,
        adjustments: &BTreeMap<SeatId, LifeAdjustment>,
    ) -> Result<Vec<LifeChange>, LifeError> {
        if let Some(teams) = &self.shared_teams {
            let mut totals = self.current.clone();
            let mut individual = Vec::with_capacity(adjustments.len());
            let mut teams_with_set = std::collections::BTreeSet::new();
            for (&player, adjustment) in adjustments {
                if !adjustment.valid() {
                    return Err(LifeError::InvalidAdjustment);
                }
                let before = self.current.get(&player).ok_or(LifeError::UnknownPlayer)?;
                let team = *teams.get(&player).ok_or(LifeError::UnknownPlayer)?;
                // CR 810.9d: If an effect would set the life total of each player on a team to
                // a number, that team chooses one of its members; only that player is affected.
                if matches!(adjustment, LifeAdjustment::Set(_)) && !teams_with_set.insert(team) {
                    continue;
                }
                let delta = match adjustment {
                    LifeAdjustment::Gain(amount) if amount.is_positive() => {
                        Some((LifeChangeKind::Gain, amount.clone()))
                    }
                    LifeAdjustment::Lose(amount) if amount.is_positive() => {
                        Some((LifeChangeKind::Loss, amount.clone()))
                    }
                    LifeAdjustment::Set(target) if target != before => {
                        if target > before {
                            Some((LifeChangeKind::Gain, target.minus(before)))
                        } else {
                            Some((LifeChangeKind::Loss, before.minus(target)))
                        }
                    }
                    LifeAdjustment::Gain(_) | LifeAdjustment::Lose(_) | LifeAdjustment::Set(_) => {
                        None
                    }
                };
                if let Some((kind, amount)) = delta {
                    for (&member, &member_team) in teams {
                        if member_team == team
                            && let Some(total) = totals.get_mut(&member)
                        {
                            *total = match kind {
                                LifeChangeKind::Gain => total.plus(&amount),
                                LifeChangeKind::Loss => total.minus(&amount),
                            };
                        }
                    }
                    individual.push((player, kind, amount));
                }
            }
            let changes = individual
                .into_iter()
                .map(|(player, kind, amount)| LifeChange {
                    lifelink: None,
                    player,
                    kind,
                    amount,
                    before: self.current[&player].clone(),
                    after: totals[&player].clone(),
                })
                .collect();
            self.current = totals;
            return Ok(changes);
        }
        let mut changes = Vec::with_capacity(adjustments.len());
        for (&player, adjustment) in adjustments {
            if !adjustment.valid() {
                return Err(LifeError::InvalidAdjustment);
            }
            let before = self.get(player).ok_or(LifeError::UnknownPlayer)?;
            let after = match adjustment {
                LifeAdjustment::Gain(amount) => before.plus(amount),
                LifeAdjustment::Lose(amount) => before.minus(amount),
                LifeAdjustment::Set(total) => total.clone(),
            };
            if after == *before {
                continue;
            }
            let (kind, amount) = if after > *before {
                (LifeChangeKind::Gain, after.minus(before))
            } else {
                (LifeChangeKind::Loss, before.minus(&after))
            };
            changes.push(LifeChange {
                lifelink: None,
                player,
                kind,
                amount,
                before: before.clone(),
                after,
            });
        }
        for change in &changes {
            self.current.insert(change.player, change.after.clone());
        }
        Ok(changes)
    }
}
