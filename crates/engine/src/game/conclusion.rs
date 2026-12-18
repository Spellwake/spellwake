//! One root result owner; terminal publication never resumes child rules work.
use super::*;

/// Provenance of the restricted root result, distinct from prospective SBA work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameConclusionCause {
    /// Actual committed checked losses, preserving their original occurrences.
    CheckedLosses { players: BTreeSet<SeatId> },
    /// The acting player conceded, leaving one participant.
    Conceded { player: SeatId },
    /// A rules effect ended the game with an immediate winner.
    WonByEffect {
        winner: SeatId,
        source: crate::object_identity::ObjectId,
        other_players: BTreeSet<SeatId>,
    },
}

/// Exact rules-engine classification of how a winner won a concluded game.
///
/// Used by milestone and activity emitters so concessions never masquerade as
/// skill finishes (`zero_life`, `deck_out`, `poison`, `alt_win_effect`, or
/// `commander_damage`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WinCause {
    /// Opponent(s) reached 0 or less life (CR 704.5a).
    ZeroLife,
    /// Opponent conceded (CR 104.3a).
    Concession,
    /// Opponent attempted to draw from an empty library (CR 704.5b).
    DeckOut,
    /// Opponent reached 10 or more poison counters (CR 704.5c).
    Poison,
    /// A card's win-the-game or opponent-loses-the-game effect ended the game.
    AltWinEffect {
        /// Primary English card name of the winning effect source, when known.
        source_card_name: Option<String>,
    },
    /// Opponent reached 21+ combat damage from a single commander (CR 704.6c).
    CommanderDamage,
}

impl WinCause {
    /// Stable wire/fact label for this win cause.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::ZeroLife => "zero_life",
            Self::Concession => "concession",
            Self::DeckOut => "deck_out",
            Self::Poison => "poison",
            Self::AltWinEffect { .. } => "alt_win_effect",
            Self::CommanderDamage => "commander_damage",
        }
    }

    /// True for every legitimate rules finish except concession.
    pub const fn is_non_concession(&self) -> bool {
        !matches!(self, Self::Concession)
    }

    /// Classify a set of committed `PlayerLossReason` values into the highest-signal `WinCause`.
    pub fn from_loss_reasons(reasons: &BTreeSet<crate::occurrence::PlayerLossReason>) -> Self {
        use crate::occurrence::PlayerLossReason;
        if reasons.contains(&PlayerLossReason::Conceded) {
            return Self::Concession;
        }
        if reasons.contains(&PlayerLossReason::Effect) {
            return Self::AltWinEffect {
                source_card_name: None,
            };
        }
        if reasons
            .iter()
            .any(|r| matches!(r, PlayerLossReason::CommanderCombatDamage(_)))
        {
            return Self::CommanderDamage;
        }
        if reasons.contains(&PlayerLossReason::TenPoisonCounters) {
            return Self::Poison;
        }
        if reasons.contains(&PlayerLossReason::FailedDraw) {
            return Self::DeckOut;
        }
        Self::ZeroLife
    }
}

/// Privately constructed terminal result owned by one accepted root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameConclusion {
    face_down_reveals: Vec<crate::object_identity::GameObject>,
    outcome: GameOutcome,
    cause: GameConclusionCause,
    earlier_departures: BTreeSet<SeatId>,
}
impl GameConclusion {
    /// Exact face-down spells and permanents revealed to all players at game end (CR 708.9).
    pub fn face_down_reveals(&self) -> &[crate::object_identity::GameObject] {
        &self.face_down_reveals
    }

    /// Existing restricted winner/draw vocabulary, derived by the root owner.
    pub fn outcome(&self) -> GameOutcome {
        self.outcome
    }
    /// Actual terminal cause; checked losses are never inferred from raw life.
    pub fn cause(&self) -> &GameConclusionCause {
        &self.cause
    }
    /// Deterministic losing seats without another stored loss set.
    pub fn losing_players(&self) -> impl Iterator<Item = SeatId> + '_ {
        let checked = match &self.cause {
            GameConclusionCause::CheckedLosses { players }
            | GameConclusionCause::WonByEffect {
                other_players: players,
                ..
            } => Some(players),
            GameConclusionCause::Conceded { .. } => None,
        };
        let conceded = match self.cause {
            GameConclusionCause::Conceded { player } => Some(player),
            GameConclusionCause::CheckedLosses { .. } | GameConclusionCause::WonByEffect { .. } => {
                None
            }
        };
        self.earlier_departures.iter().copied().chain(
            checked
                .into_iter()
                .flat_map(|players| players.iter().copied())
                .chain(conceded),
        )
    }
}

impl GameState {
    fn terminal_face_down_reveals(&self) -> Vec<crate::object_identity::GameObject> {
        self.execution
            .window()
            .cards()
            .iter()
            .filter(|o| {
                (o.face_down().is_some()
                    && matches!(o.zone(), ObjectZone::Stack | ObjectZone::Battlefield))
                    || self.execution.foretold_on(o.id()).is_some()
            })
            .cloned()
            .collect()
    }

    /// Publish a win at the cut that created it, before further work or state checks.
    pub(super) fn finalize_effect_win(&mut self, facts: &mut TransitionFacts) -> bool {
        let Some((winner, source)) = self.execution.won_by_effect else {
            return false;
        };
        let other_players = self
            .execution
            .window()
            .original_participants()
            .iter()
            .copied()
            .filter(|&player| {
                if self.execution.table_variant().uses_shared_team_turns()
                    && !self.execution.seat_teams().is_empty()
                {
                    !crate::variants::are_teammates(self.execution.seat_teams(), player, winner)
                } else {
                    player != winner
                }
            })
            .collect();
        let conclusion = GameConclusion {
            face_down_reveals: self.terminal_face_down_reveals(),
            outcome: GameOutcome::Winner(winner),
            cause: GameConclusionCause::WonByEffect {
                winner,
                source,
                other_players,
            },
            earlier_departures: BTreeSet::new(),
        };
        self.pending = None;
        self.conclusion = Some(conclusion.clone());
        facts
            .rules_journal
            .records
            .push(crate::occurrence::RulesRecord::GameConcluded { conclusion });
        true
    }

    /// CR 104.4b / 733.4: Conclude the game in a draw when a mandatory loop repeats without
    /// player intervention or bound (e.g. Endangered Armodon + Assault Suit, Transcendence +
    /// Lich's Mastery, or an uninterruptible triggered mana ability loop).
    pub(super) fn finalize_mandatory_loop_draw(&mut self, facts: &mut TransitionFacts) {
        if self.conclusion.is_some() {
            return;
        }
        let conclusion = GameConclusion {
            face_down_reveals: self.terminal_face_down_reveals(),
            outcome: GameOutcome::Draw,
            cause: GameConclusionCause::CheckedLosses {
                players: BTreeSet::new(),
            },
            earlier_departures: BTreeSet::new(),
        };
        self.pending = None;
        self.conclusion = Some(conclusion.clone());
        facts
            .rules_journal
            .records
            .push(crate::occurrence::RulesRecord::GameConcluded { conclusion });
    }

    /// A checked loss ends the game once at most one participant (or one team / winning role) survives.
    pub(super) fn finalize_checked_losses(&mut self) {
        if self.conclusion.is_some() {
            return;
        }
        let order = self.execution.window().participants();
        let raw_losses = self.execution.state_based_losses();
        if raw_losses.is_empty() {
            return;
        }
        let all_eliminated = self.execution.all_eliminated_with(raw_losses);
        match self.execution.table_variant() {
            crate::variants::TableVariant::Emperor => {
                if let Some(emperor) = self.execution.emperor()
                    && let Some(outcome) = emperor.evaluate_outcome(&all_eliminated)
                {
                    let (game_outcome, losing_players) = match outcome {
                        crate::variants::EmperorOutcome::Draw => (
                            GameOutcome::Draw,
                            self.execution
                                .window()
                                .original_participants()
                                .iter()
                                .copied()
                                .collect(),
                        ),
                        crate::variants::EmperorOutcome::TeamWins {
                            winning_team,
                            losing_team,
                        } => {
                            let winner = emperor
                                .teams()
                                .iter()
                                .find(|t| t.team_id == winning_team)
                                .map(|t| t.emperor);
                            let losers = emperor
                                .seat_teams()
                                .into_iter()
                                .filter_map(|(seat, team)| (team == losing_team).then_some(seat))
                                .collect();
                            (
                                winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                                losers,
                            )
                        }
                    };
                    self.conclusion = Some(GameConclusion {
                        face_down_reveals: self.terminal_face_down_reveals(),
                        outcome: game_outcome,
                        cause: GameConclusionCause::CheckedLosses {
                            players: losing_players,
                        },
                        earlier_departures: BTreeSet::new(),
                    });
                }
                return;
            }
            crate::variants::TableVariant::Kingdoms => {
                if let Some(kingdoms) = self.execution.kingdoms()
                    && let Some(outcome) = kingdoms.evaluate_outcome(&all_eliminated)
                {
                    let (winner, winners_set): (Option<SeatId>, BTreeSet<SeatId>) = match outcome {
                        crate::variants::KingdomsOutcome::KingAndKnightWin { king, knight } => {
                            (Some(king), BTreeSet::from([king, knight]))
                        }
                        crate::variants::KingdomsOutcome::BanditsWin { bandits } => {
                            let first = bandits.first().copied();
                            (first, bandits.into_iter().collect())
                        }
                        crate::variants::KingdomsOutcome::AssassinWins { assassin } => {
                            (Some(assassin), BTreeSet::from([assassin]))
                        }
                        crate::variants::KingdomsOutcome::Draw => (None, BTreeSet::new()),
                    };
                    let losing_players = self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| !winners_set.contains(seat))
                        .collect();
                    self.conclusion = Some(GameConclusion {
                        face_down_reveals: self.terminal_face_down_reveals(),
                        outcome: winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                        cause: GameConclusionCause::CheckedLosses {
                            players: losing_players,
                        },
                        earlier_departures: BTreeSet::new(),
                    });
                }
                return;
            }
            crate::variants::TableVariant::TwoHeadedGiant
            | crate::variants::TableVariant::ThreeHeadedGiant
                if !self.execution.seat_teams().is_empty() =>
            {
                let teams = self.execution.seat_teams();
                let expanded = crate::variants::expand_team_losses(teams, &all_eliminated);
                let surviving_teams: BTreeSet<crate::variants::TeamId> = self
                    .execution
                    .window()
                    .original_participants()
                    .iter()
                    .filter(|seat| !expanded.contains(seat))
                    .filter_map(|seat| teams.get(seat).copied())
                    .collect();
                if surviving_teams.len() <= 1 {
                    let winning_team = surviving_teams.iter().next().copied();
                    let winner = winning_team.and_then(|team| {
                        order
                            .iter()
                            .copied()
                            .find(|seat| teams.get(seat) == Some(&team) && !expanded.contains(seat))
                    });
                    let losing_players = self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| {
                            winning_team.is_none_or(|team| teams.get(seat) != Some(&team))
                        })
                        .collect();
                    self.conclusion = Some(GameConclusion {
                        face_down_reveals: self.terminal_face_down_reveals(),
                        outcome: winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                        cause: GameConclusionCause::CheckedLosses {
                            players: losing_players,
                        },
                        earlier_departures: BTreeSet::new(),
                    });
                }
                return;
            }
            crate::variants::TableVariant::Archenemy if !self.execution.seat_teams().is_empty() => {
                // CR 904.4b: losing one ally does not eliminate the remaining allies.
                let teams = self.execution.seat_teams();
                let surviving_teams: BTreeSet<crate::variants::TeamId> = self
                    .execution
                    .window()
                    .original_participants()
                    .iter()
                    .filter(|seat| !all_eliminated.contains(seat))
                    .filter_map(|seat| teams.get(seat).copied())
                    .collect();
                if surviving_teams.len() <= 1 {
                    let winning_team = surviving_teams.iter().next().copied();
                    let winner = winning_team.and_then(|team| {
                        order.iter().copied().find(|seat| {
                            teams.get(seat) == Some(&team) && !all_eliminated.contains(seat)
                        })
                    });
                    let losing_players = self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| {
                            winning_team.is_none_or(|team| teams.get(seat) != Some(&team))
                        })
                        .collect();
                    self.conclusion = Some(GameConclusion {
                        face_down_reveals: self.terminal_face_down_reveals(),
                        outcome: winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                        cause: GameConclusionCause::CheckedLosses {
                            players: losing_players,
                        },
                        earlier_departures: BTreeSet::new(),
                    });
                }
                return;
            }
            crate::variants::TableVariant::StandardFfa
            | crate::variants::TableVariant::TwoHeadedGiant
            | crate::variants::TableVariant::ThreeHeadedGiant
            | crate::variants::TableVariant::Archenemy => {}
        }
        if self
            .execution
            .window()
            .original_participants()
            .iter()
            .filter(|seat| !all_eliminated.contains(seat))
            .count()
            <= 1
        {
            let winner = self
                .execution
                .window()
                .original_participants()
                .iter()
                .copied()
                .find(|seat| !all_eliminated.contains(seat));
            let outcome = winner.map_or(GameOutcome::Draw, GameOutcome::Winner);
            self.conclusion = Some(GameConclusion {
                face_down_reveals: self.terminal_face_down_reveals(),
                outcome,
                cause: GameConclusionCause::CheckedLosses {
                    players: self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| Some(*seat) != winner)
                        .collect(),
                },
                earlier_departures: BTreeSet::new(),
            });
        }
    }

    /// Called only after exact basis, actor and terminal authentication.
    pub(super) fn concede(&self, player: SeatId) -> Result<NativeCandidate, GameError> {
        let revision = self
            .basis
            .revision
            .checked_add(1)
            .ok_or(GameError::RevisionExhausted)?;
        let conclude_from_concession =
            |outcome: GameOutcome, earlier_departures: BTreeSet<SeatId>| -> NativeCandidate {
                let conclusion = GameConclusion {
                    face_down_reveals: self.terminal_face_down_reveals(),
                    outcome,
                    cause: GameConclusionCause::Conceded { player },
                    earlier_departures,
                };
                let mut next = self.clone();
                next.basis.revision = revision;
                next.face_down_reveals.clear();
                next.cascade_reveals.clear();
                next.conclusion = Some(conclusion.clone());
                let mut facts = TransitionFacts::default();
                facts
                    .rules_journal
                    .records
                    .push(crate::occurrence::RulesRecord::GameConcluded { conclusion });
                NativeCandidate {
                    base: CandidateBase::Advance(self.basis.clone()),
                    next,
                    facts,
                }
            };
        let mut all_eliminated_after: BTreeSet<SeatId> = self
            .execution
            .window()
            .original_participants()
            .iter()
            .copied()
            .filter(|seat| !self.execution.window().participants().contains(seat))
            .collect();
        all_eliminated_after.insert(player);
        match self.execution.table_variant() {
            crate::variants::TableVariant::TwoHeadedGiant
            | crate::variants::TableVariant::ThreeHeadedGiant
                if !self.execution.seat_teams().is_empty() =>
            {
                // CR 810.8a / 810.8b: If any player on a team concedes, the entire team loses.
                let teams = self.execution.seat_teams();
                let expanded = crate::variants::expand_team_losses(teams, &all_eliminated_after);
                let surviving_teams: BTreeSet<crate::variants::TeamId> = self
                    .execution
                    .window()
                    .original_participants()
                    .iter()
                    .filter(|seat| !expanded.contains(seat))
                    .filter_map(|seat| teams.get(seat).copied())
                    .collect();
                if surviving_teams.len() <= 1 {
                    let winning_team = surviving_teams.iter().next().copied();
                    let winner = winning_team.and_then(|team| {
                        self.execution
                            .window()
                            .participants()
                            .iter()
                            .copied()
                            .find(|seat| teams.get(seat) == Some(&team) && !expanded.contains(seat))
                    });
                    let mut other_losers: BTreeSet<SeatId> = self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| {
                            winning_team.is_none_or(|team| teams.get(seat) != Some(&team))
                        })
                        .collect();
                    other_losers.remove(&player);
                    return Ok(conclude_from_concession(
                        winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                        other_losers,
                    ));
                }
            }
            crate::variants::TableVariant::Archenemy if !self.execution.seat_teams().is_empty() => {
                // CR 904.4b: An ally conceding leaves the remaining allies in play; if the
                // Archenemy or the last surviving ally concedes, the opposing side wins.
                let teams = self.execution.seat_teams();
                let surviving_teams: BTreeSet<crate::variants::TeamId> = self
                    .execution
                    .window()
                    .original_participants()
                    .iter()
                    .filter(|seat| !all_eliminated_after.contains(seat))
                    .filter_map(|seat| teams.get(seat).copied())
                    .collect();
                if surviving_teams.len() <= 1 {
                    let winning_team = surviving_teams.iter().next().copied();
                    let winner = winning_team.and_then(|team| {
                        self.execution
                            .window()
                            .participants()
                            .iter()
                            .copied()
                            .find(|seat| {
                                teams.get(seat) == Some(&team)
                                    && !all_eliminated_after.contains(seat)
                            })
                    });
                    let mut other_losers: BTreeSet<SeatId> = self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| {
                            winning_team.is_none_or(|team| teams.get(seat) != Some(&team))
                        })
                        .collect();
                    other_losers.remove(&player);
                    return Ok(conclude_from_concession(
                        winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                        other_losers,
                    ));
                }
            }
            crate::variants::TableVariant::Emperor => {
                if let Some(emperor) = self.execution.emperor()
                    && let Some(outcome) = emperor.evaluate_outcome(&all_eliminated_after)
                {
                    let (game_outcome, mut other_losers) = match outcome {
                        crate::variants::EmperorOutcome::Draw => (
                            GameOutcome::Draw,
                            self.execution
                                .window()
                                .original_participants()
                                .iter()
                                .copied()
                                .collect::<BTreeSet<_>>(),
                        ),
                        crate::variants::EmperorOutcome::TeamWins {
                            winning_team,
                            losing_team,
                        } => {
                            let winner = emperor
                                .teams()
                                .iter()
                                .find(|t| t.team_id == winning_team)
                                .map(|t| t.emperor);
                            let losers = emperor
                                .seat_teams()
                                .into_iter()
                                .filter_map(|(seat, team)| (team == losing_team).then_some(seat))
                                .collect();
                            (
                                winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                                losers,
                            )
                        }
                    };
                    other_losers.remove(&player);
                    return Ok(conclude_from_concession(game_outcome, other_losers));
                }
            }
            crate::variants::TableVariant::Kingdoms => {
                if let Some(kingdoms) = self.execution.kingdoms()
                    && let Some(outcome) = kingdoms.evaluate_outcome(&all_eliminated_after)
                {
                    let (winner, winners_set): (Option<SeatId>, BTreeSet<SeatId>) = match outcome {
                        crate::variants::KingdomsOutcome::KingAndKnightWin { king, knight } => {
                            (Some(king), BTreeSet::from([king, knight]))
                        }
                        crate::variants::KingdomsOutcome::BanditsWin { bandits } => {
                            let first = bandits.first().copied();
                            (first, bandits.into_iter().collect())
                        }
                        crate::variants::KingdomsOutcome::AssassinWins { assassin } => {
                            (Some(assassin), BTreeSet::from([assassin]))
                        }
                        crate::variants::KingdomsOutcome::Draw => (None, BTreeSet::new()),
                    };
                    let mut other_losers: BTreeSet<SeatId> = self
                        .execution
                        .window()
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|seat| !winners_set.contains(seat))
                        .collect();
                    other_losers.remove(&player);
                    return Ok(conclude_from_concession(
                        winner.map_or(GameOutcome::Draw, GameOutcome::Winner),
                        other_losers,
                    ));
                }
            }
            crate::variants::TableVariant::StandardFfa
            | crate::variants::TableVariant::TwoHeadedGiant
            | crate::variants::TableVariant::ThreeHeadedGiant
            | crate::variants::TableVariant::Archenemy => {}
        }
        let [first, second] = self.execution.window().participants() else {
            if self.counter_replacement.is_some() {
                return Err(GameError::UnsupportedConcessionScope);
            }
            let issued = self
                .pending
                .as_ref()
                .and_then(|pending| pending.frame.effect_decision());
            let mut next = self.clone();
            next.basis.revision = revision;
            next.pending = None;
            next.face_down_reveals.clear();
            next.cascade_reveals.clear();
            if let Some(opening) = next.opening.as_mut().filter(|opening| !opening.complete()) {
                opening.remove_player(&self.opening_order()?, player)?;
            }
            let mut facts = TransitionFacts::default();
            next.execution
                .concede_with_continuation(
                    &self.execution,
                    player,
                    issued.as_ref(),
                    next.turn.as_ref(),
                    &mut facts.rules_journal,
                )
                .map_err(|error| match error {
                    EffectError::WrongPhase => GameError::UnsupportedConcessionScope,
                    error => error.into(),
                })?;
            if let Some(progress) = next
                .execution
                .progress_departure_continuation(next.turn.as_ref())?
            {
                next.accept_rule_progress(progress, &mut facts)?;
            }
            let mut next = next.drive(&mut facts)?;
            if next.pending_decision().is_some_and(|decision| {
                !next
                    .execution
                    .window()
                    .participants()
                    .contains(&decision.chooser())
            }) {
                return Err(GameError::UnsupportedConcessionScope);
            }
            next.capture_face_down_reveals(&facts.rules_journal);
            return Ok(NativeCandidate {
                base: CandidateBase::Advance(self.basis.clone()),
                next,
                facts,
            });
        };
        let winner = if player == *first { *second } else { *first };
        let conclusion = GameConclusion {
            face_down_reveals: self.terminal_face_down_reveals(),
            outcome: GameOutcome::Winner(winner),
            cause: GameConclusionCause::Conceded { player },
            earlier_departures: self
                .execution
                .window()
                .original_participants()
                .iter()
                .copied()
                .filter(|seat| !self.execution.window().participants().contains(seat))
                .collect(),
        };
        let mut next = self.clone();
        next.basis.revision = revision;
        next.face_down_reveals.clear();
        next.cascade_reveals.clear();
        next.conclusion = Some(conclusion.clone());
        let mut facts = TransitionFacts::default();
        facts
            .rules_journal
            .records
            .push(crate::occurrence::RulesRecord::GameConcluded { conclusion });
        Ok(NativeCandidate {
            base: CandidateBase::Advance(self.basis.clone()),
            next,
            facts,
        })
    }

    /// Classify the exact rules-engine `WinCause` for a concluded game with a winner.
    ///
    /// Returns `None` if the game has not concluded or ended in a draw.
    pub fn classify_win_cause(&self, journal: &RulesJournal) -> Option<(SeatId, WinCause)> {
        let conclusion = self.conclusion.as_ref()?;
        let GameOutcome::Winner(winner) = conclusion.outcome() else {
            return None;
        };
        let cause = match conclusion.cause() {
            GameConclusionCause::Conceded { .. } => WinCause::Concession,
            GameConclusionCause::WonByEffect { source, .. } => {
                let source_card_name = self
                    .execution
                    .current_characteristics(*source)
                    .ok()
                    .flatten()
                    .and_then(|chars| {
                        let names: Vec<&str> =
                            chars.current_names.iter().map(|n| n.as_str()).collect();
                        if names.is_empty() {
                            None
                        } else {
                            Some(names.join(" // "))
                        }
                    })
                    .or_else(|| {
                        for record in &journal.records {
                            if let crate::occurrence::RulesRecord::Event(event) = record {
                                for occurrence in &event.occurrences {
                                    if let crate::occurrence::RulesOccurrence::ZoneChange(zone) =
                                        &occurrence.value
                                        && zone.before.object.id() == *source
                                    {
                                        let names: Vec<&str> = zone
                                            .before
                                            .current_names
                                            .iter()
                                            .map(|n| n.as_str())
                                            .collect();
                                        if !names.is_empty() {
                                            return Some(names.join(" // "));
                                        }
                                    }
                                }
                            }
                        }
                        None
                    });
                WinCause::AltWinEffect { source_card_name }
            }
            GameConclusionCause::CheckedLosses { players } => {
                let mut combined = BTreeSet::new();
                for record in &journal.records {
                    if let crate::occurrence::RulesRecord::Event(event) = record {
                        for occurrence in &event.occurrences {
                            if let crate::occurrence::RulesOccurrence::PlayerLost {
                                player,
                                reasons,
                            } = &occurrence.value
                                && players.contains(player)
                            {
                                combined.extend(reasons.iter().copied());
                            }
                        }
                    }
                }
                WinCause::from_loss_reasons(&combined)
            }
        };
        Some((winner, cause))
    }
}

#[cfg(test)]
mod win_cause_tests {
    use super::*;
    use crate::occurrence::PlayerLossReason;

    #[test]
    fn loss_reason_priority_distinguishes_all_six_causes() {
        let mut reasons = BTreeSet::new();
        reasons.insert(PlayerLossReason::NonpositiveLife);
        assert_eq!(WinCause::from_loss_reasons(&reasons), WinCause::ZeroLife);
        assert!(WinCause::from_loss_reasons(&reasons).is_non_concession());

        reasons.insert(PlayerLossReason::FailedDraw);
        assert_eq!(WinCause::from_loss_reasons(&reasons), WinCause::DeckOut);

        reasons.insert(PlayerLossReason::TenPoisonCounters);
        assert_eq!(WinCause::from_loss_reasons(&reasons), WinCause::Poison);

        reasons.insert(PlayerLossReason::Effect);
        assert_eq!(
            WinCause::from_loss_reasons(&reasons),
            WinCause::AltWinEffect {
                source_card_name: None
            }
        );

        reasons.insert(PlayerLossReason::Conceded);
        let concession = WinCause::from_loss_reasons(&reasons);
        assert_eq!(concession, WinCause::Concession);
        assert!(!concession.is_non_concession());
    }
}
