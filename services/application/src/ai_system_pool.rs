//! Strictly hidden AI `system_pool` deck admission gate and server-side random selector.
//!
//! Boundary & design rules:
//! - Every synced deck (MTGJSON v5 Precons, EDHREC bracket average decks, MTGGoldfish /
//!   MTGTop8 competitive lists) MUST pass 100% Stage 2 engine compilation AND 100% active
//!   format legality before entering `app.ai_system_pool_entry`.
//! - Open Play: if the host assigns a deck, the AI plays it; otherwise picks randomly from
//!   the hidden pool (for Commander, matches the rounded average bracket of human seats).
//! - Collection Play: while a player is completing Welcome Milestones, AI draws from
//!   `AiDeckTier::Starter` (MTGJSON starter/precon pool); post-Welcome, 60-card formats
//!   draw from `AiDeckTier::Competitive` and Commander matches the rounded average bracket.
//! - Multi-AI tables never assign the same deck or commander twice in the same pod.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

/// Play mode governing AI `system_pool` selection behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiSelectionMode {
    Open,
    Collection,
}

/// Power/onboarding tier of a hidden `system_pool` deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiDeckTier {
    Starter,
    Competitive,
}

/// External source of truth that produced a `system_pool` deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiDeckSourceProvider {
    MtgjsonPrecon,
    EdhrecBracket,
    Mtggoldfish,
    Mtgtop8,
    Archidekt,
    CuratedSeed,
}

/// Typed wire contract for `app.select_ai_pool_deck(p_query jsonb)`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPoolQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_mode: Option<AiSelectionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legality_revision_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<AiDeckTier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_bracket: Option<u8>,
    #[serde(default)]
    pub exact_bracket: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_universes_beyond: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_identity: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_deck_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_revision_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_commander_definition_ids: Vec<Uuid>,
}

/// Typed wire response returned by `app.select_ai_pool_deck(p_query jsonb)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPoolSelection {
    pub found: bool,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub deck_id: Option<Uuid>,
    #[serde(default)]
    pub deck_revision_id: Option<Uuid>,
    #[serde(default)]
    pub format_key: Option<String>,
    #[serde(default)]
    pub tier: Option<AiDeckTier>,
    #[serde(default)]
    pub commander_bracket: Option<u8>,
    #[serde(default)]
    pub commander_names: Vec<String>,
    #[serde(default)]
    pub color_identity: Vec<String>,
    #[serde(default)]
    pub includes_ub: bool,
    #[serde(default)]
    pub source_provider: Option<AiDeckSourceProvider>,
}

/// Server-only metadata for a single hidden AI `system_pool` deck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPoolDeckCandidate {
    pub deck_id: Uuid,
    pub format_key: String,
    pub source_provider: AiDeckSourceProvider,
    pub tier: AiDeckTier,
    pub commander_bracket: Option<u8>,
    pub commander_name: Option<String>,
    #[serde(default)]
    pub commander_names: Vec<String>,
    pub stage2_verified: bool,
    pub active: bool,
    pub legality_revision_id: Option<Uuid>,
}

/// Card-level verification record checked before admitting a synced deck into `system_pool`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateCardCheck {
    pub card_name: String,
    pub stage2_compiled: bool,
    pub format_legal: bool,
}

/// Fail-closed rejection reasons when vetting a synced AI deck candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemPoolAdmissionError {
    EmptyDeck,
    UnsupportedEngineCards(Vec<String>),
    IllegalFormatCards(Vec<String>),
    InvalidCommanderBracket(u8),
}

/// Verify that 100% of cards in a synced deck are both Stage 2 compiled and format-legal.
///
/// # Errors
/// Returns `SystemPoolAdmissionError` when the deck is empty, contains any card lacking
/// Stage 2 compilation, contains any card illegal in the active legality revision, or
/// carries an out-of-range Commander bracket.
pub fn validate_system_pool_candidate(
    cards: &[CandidateCardCheck],
    commander_bracket: Option<u8>,
) -> Result<(), SystemPoolAdmissionError> {
    if cards.is_empty() {
        return Err(SystemPoolAdmissionError::EmptyDeck);
    }
    if let Some(bracket) = commander_bracket
        && !(1..=5).contains(&bracket)
    {
        return Err(SystemPoolAdmissionError::InvalidCommanderBracket(bracket));
    }
    let illegal: Vec<String> = cards
        .iter()
        .filter(|c| !c.format_legal)
        .map(|c| c.card_name.clone())
        .collect();
    if !illegal.is_empty() {
        return Err(SystemPoolAdmissionError::IllegalFormatCards(illegal));
    }
    let unsupported: Vec<String> = cards
        .iter()
        .filter(|c| !c.stage2_compiled)
        .map(|c| c.card_name.clone())
        .collect();
    if !unsupported.is_empty() {
        return Err(SystemPoolAdmissionError::UnsupportedEngineCards(
            unsupported,
        ));
    }
    Ok(())
}

/// Compute the target Commander bracket (`1..=5`) for an AI seat:
/// explicit host table bracket wins if set; otherwise the rounded average of all human
/// seats' brackets (defaulting to Bracket 2 Battlecruiser when no human brackets are provided).
#[must_use]
pub fn compute_target_commander_bracket(
    human_brackets: &[u8],
    explicit_target_bracket: Option<u8>,
) -> u8 {
    if let Some(explicit) = explicit_target_bracket {
        return explicit.clamp(1, 5);
    }
    let valid: Vec<u32> = human_brackets
        .iter()
        .copied()
        .filter(|b| (1..=5).contains(b))
        .map(u32::from)
        .collect();
    if valid.is_empty() {
        return 2;
    }
    let sum: u32 = valid.iter().sum();
    let count = valid.len() as u32;
    // Standard half-up rounding: `(sum * 2 + count) / (2 * count)`.
    let rounded = (sum * 2 + count) / (2 * count);
    (rounded as u8).clamp(1, 5)
}

/// Returns `true` for Commander-family formats that match AI decks by Commander Bracket.
#[must_use]
pub fn is_commander_bracket_format(format_key: &str) -> bool {
    matches!(
        format_key.trim().to_ascii_lowercase().as_str(),
        "commander" | "edh" | "predh" | "paupercommander" | "duel" | "oathbreaker" | "tlr"
    )
}

/// Input request for server-side hidden AI deck selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiDeckSelectionRequest<'a> {
    pub mode: AiSelectionMode,
    pub format_key: &'a str,
    pub active_legality_revision_id: Uuid,
    pub welcome_milestones_active: bool,
    pub host_assigned_deck_id: Option<Uuid>,
    pub human_commander_brackets: &'a [u8],
    pub explicit_target_bracket: Option<u8>,
    pub already_picked_deck_ids: &'a [Uuid],
    pub already_picked_commanders: &'a [String],
    /// Uniform CSPRNG draw supplied by the server runtime.
    pub entropy_seed: u64,
}

/// Selected deck result (never exposes the rest of `system_pool`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiDeckSelection {
    pub deck_id: Uuid,
    pub from_host_assignment: bool,
    pub resolved_target_bracket: Option<u8>,
    pub resolved_tier: Option<AiDeckTier>,
}

/// Select a hidden `system_pool` deck deterministically from server-supplied CSPRNG entropy.
///
/// Returns `None` if no active, Stage 2 verified, currently-legal deck exists in the pool.
#[must_use]
pub fn select_hidden_system_pool_deck(
    pool: &[SystemPoolDeckCandidate],
    req: &AiDeckSelectionRequest<'_>,
) -> Option<AiDeckSelection> {
    if req.mode == AiSelectionMode::Open
        && let Some(assigned) = req.host_assigned_deck_id
    {
        return Some(AiDeckSelection {
            deck_id: assigned,
            from_host_assignment: true,
            resolved_target_bracket: None,
            resolved_tier: None,
        });
    }

    let fmt_lower = req.format_key.trim().to_ascii_lowercase();
    let excluded_decks: BTreeSet<Uuid> = req.already_picked_deck_ids.iter().copied().collect();
    let excluded_commanders: BTreeSet<String> = req
        .already_picked_commanders
        .iter()
        .map(|c| crate::commander_brackets::normalize_card_lookup_name(c))
        .collect();

    // Base eligibility: active, Stage 2 verified, exact format match, exact active legality revision.
    let base: Vec<&SystemPoolDeckCandidate> = pool
        .iter()
        .filter(|d| {
            let commander_conflict = if !d.commander_names.is_empty() {
                d.commander_names.iter().any(|n| {
                    excluded_commanders
                        .contains(&crate::commander_brackets::normalize_card_lookup_name(n))
                })
            } else {
                d.commander_name.as_deref().is_some_and(|n| {
                    let full = crate::commander_brackets::normalize_card_lookup_name(n);
                    excluded_commanders.contains(&full)
                        || n.split(" // ").any(|part| {
                            excluded_commanders.contains(
                                &crate::commander_brackets::normalize_card_lookup_name(part),
                            )
                        })
                })
            };
            d.active
                && d.stage2_verified
                && d.legality_revision_id == Some(req.active_legality_revision_id)
                && d.format_key.eq_ignore_ascii_case(&fmt_lower)
                && !excluded_decks.contains(&d.deck_id)
                && !commander_conflict
        })
        .collect();

    if base.is_empty() {
        return None;
    }

    let is_commander = is_commander_bracket_format(&fmt_lower);

    // Collection Play Welcome Milestones strictly use Starter / casual (Bracket <= 2) decks;
    // fail closed rather than exposing a new player to cEDH or Tier-1 competitive meta.
    if req.mode == AiSelectionMode::Collection && req.welcome_milestones_active {
        let starters: Vec<&SystemPoolDeckCandidate> = base
            .iter()
            .copied()
            .filter(|d| {
                d.tier == AiDeckTier::Starter
                    && (!is_commander || d.commander_bracket.unwrap_or(2) <= 2)
            })
            .collect();
        let chosen = pick_by_entropy(&starters, req.entropy_seed)?;
        return Some(AiDeckSelection {
            deck_id: chosen.deck_id,
            from_host_assignment: false,
            resolved_target_bracket: if is_commander {
                Some(chosen.commander_bracket.unwrap_or(2))
            } else {
                None
            },
            resolved_tier: Some(AiDeckTier::Starter),
        });
    }

    if is_commander {
        let target = compute_target_commander_bracket(
            req.human_commander_brackets,
            req.explicit_target_bracket,
        );
        // Exact bracket match first; otherwise minimum absolute distance to target bracket.
        let mut exact: Vec<&SystemPoolDeckCandidate> = base
            .iter()
            .copied()
            .filter(|d| d.commander_bracket == Some(target))
            .collect();
        if exact.is_empty() {
            let min_dist = base
                .iter()
                .map(|d| d.commander_bracket.unwrap_or(2).abs_diff(target))
                .min()
                .unwrap_or(0);
            exact = base
                .iter()
                .copied()
                .filter(|d| d.commander_bracket.unwrap_or(2).abs_diff(target) == min_dist)
                .collect();
        }
        let chosen = pick_by_entropy(&exact, req.entropy_seed)?;
        return Some(AiDeckSelection {
            deck_id: chosen.deck_id,
            from_host_assignment: false,
            resolved_target_bracket: Some(target),
            resolved_tier: Some(chosen.tier),
        });
    }

    // 60-card Constructed: post-Welcome Collection Play draws across both starter and
    // competitive pool decks (matching migration 20261212001500_post_welcome_ai_pool_all_tiers.sql).
    // Welcome Milestones remain strictly starter-only (filtered in `base` above).
    let chosen = pick_by_entropy(&base, req.entropy_seed)?;
    Some(AiDeckSelection {
        deck_id: chosen.deck_id,
        from_host_assignment: false,
        resolved_target_bracket: None,
        resolved_tier: Some(chosen.tier),
    })
}

fn pick_by_entropy<'a>(
    candidates: &[&'a SystemPoolDeckCandidate],
    entropy_seed: u64,
) -> Option<&'a SystemPoolDeckCandidate> {
    if candidates.is_empty() {
        return None;
    }
    let idx = (entropy_seed as usize) % candidates.len();
    candidates.get(idx).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_deck(
        format_key: &str,
        tier: AiDeckTier,
        bracket: Option<u8>,
        commander: Option<&str>,
        rev: Uuid,
    ) -> SystemPoolDeckCandidate {
        SystemPoolDeckCandidate {
            deck_id: Uuid::new_v4(),
            format_key: format_key.to_owned(),
            source_provider: match tier {
                AiDeckTier::Starter => AiDeckSourceProvider::MtgjsonPrecon,
                AiDeckTier::Competitive => AiDeckSourceProvider::Mtggoldfish,
            },
            tier,
            commander_bracket: bracket,
            commander_name: commander.map(str::to_owned),
            commander_names: commander.map(|c| vec![c.to_owned()]).unwrap_or_default(),
            stage2_verified: true,
            active: true,
            legality_revision_id: Some(rev),
        }
    }

    #[test]
    fn admission_gate_rejects_banned_or_uncompiled_cards() {
        assert_eq!(
            validate_system_pool_candidate(&[], None),
            Err(SystemPoolAdmissionError::EmptyDeck)
        );
        let banned = vec![
            CandidateCardCheck {
                card_name: "Sol Ring".into(),
                stage2_compiled: true,
                format_legal: true,
            },
            CandidateCardCheck {
                card_name: "Mana Crypt".into(),
                stage2_compiled: true,
                format_legal: false,
            },
        ];
        assert_eq!(
            validate_system_pool_candidate(&banned, Some(4)),
            Err(SystemPoolAdmissionError::IllegalFormatCards(vec![
                "Mana Crypt".into()
            ]))
        );
        let uncompiled = vec![CandidateCardCheck {
            card_name: "Brand New Spoiler".into(),
            stage2_compiled: false,
            format_legal: true,
        }];
        assert_eq!(
            validate_system_pool_candidate(&uncompiled, Some(3)),
            Err(SystemPoolAdmissionError::UnsupportedEngineCards(vec![
                "Brand New Spoiler".into()
            ]))
        );
    }

    #[test]
    fn welcome_milestones_forces_starter_tier_in_collection_play() {
        let rev = Uuid::new_v4();
        let starter = mk_deck("standard", AiDeckTier::Starter, None, None, rev);
        let comp = mk_deck("standard", AiDeckTier::Competitive, None, None, rev);
        let pool = vec![starter.clone(), comp.clone()];

        let welcome_pick = select_hidden_system_pool_deck(
            &pool,
            &AiDeckSelectionRequest {
                mode: AiSelectionMode::Collection,
                format_key: "standard",
                active_legality_revision_id: rev,
                welcome_milestones_active: true,
                host_assigned_deck_id: None,
                human_commander_brackets: &[],
                explicit_target_bracket: None,
                already_picked_deck_ids: &[],
                already_picked_commanders: &[],
                entropy_seed: 1,
            },
        )
        .expect("starter pick");
        assert_eq!(welcome_pick.deck_id, starter.deck_id);
        assert_eq!(welcome_pick.resolved_tier, Some(AiDeckTier::Starter));

        let post_welcome_picks: Vec<_> = (0..2)
            .map(|seed| {
                select_hidden_system_pool_deck(
                    &pool,
                    &AiDeckSelectionRequest {
                        mode: AiSelectionMode::Collection,
                        format_key: "standard",
                        active_legality_revision_id: rev,
                        welcome_milestones_active: false,
                        host_assigned_deck_id: None,
                        human_commander_brackets: &[],
                        explicit_target_bracket: None,
                        already_picked_deck_ids: &[],
                        already_picked_commanders: &[],
                        entropy_seed: seed,
                    },
                )
                .expect("post-welcome collection pick")
            })
            .collect();
        assert!(
            post_welcome_picks
                .iter()
                .any(|p| p.deck_id == comp.deck_id
                    && p.resolved_tier == Some(AiDeckTier::Competitive))
                && post_welcome_picks
                    .iter()
                    .any(|p| p.deck_id == starter.deck_id
                        && p.resolved_tier == Some(AiDeckTier::Starter)),
            "post-welcome Collection selection should span both starter and competitive tiers (matching 20261212001500)"
        );
    }

    #[test]
    fn commander_matches_rounded_average_bracket_and_avoids_duplicate_commanders() {
        let rev = Uuid::new_v4();
        let b2 = mk_deck(
            "commander",
            AiDeckTier::Starter,
            Some(2),
            Some("Lathril"),
            rev,
        );
        let b3_a = mk_deck(
            "commander",
            AiDeckTier::Competitive,
            Some(3),
            Some("Atraxa"),
            rev,
        );
        let b3_b = mk_deck(
            "commander",
            AiDeckTier::Competitive,
            Some(3),
            Some("Isshin"),
            rev,
        );
        let b5 = mk_deck(
            "commander",
            AiDeckTier::Competitive,
            Some(5),
            Some("Kinnan"),
            rev,
        );
        let pool = vec![b2, b3_a.clone(), b3_b.clone(), b5];

        // Human brackets [2, 3, 4] -> average = 3.
        assert_eq!(compute_target_commander_bracket(&[2, 3, 4], None), 3);
        let pick = select_hidden_system_pool_deck(
            &pool,
            &AiDeckSelectionRequest {
                mode: AiSelectionMode::Open,
                format_key: "commander",
                active_legality_revision_id: rev,
                welcome_milestones_active: false,
                host_assigned_deck_id: None,
                human_commander_brackets: &[2, 3, 4],
                explicit_target_bracket: None,
                already_picked_deck_ids: &[],
                already_picked_commanders: &["Atraxa".to_owned()],
                entropy_seed: 0,
            },
        )
        .expect("b3 pick");
        assert_eq!(pick.deck_id, b3_b.deck_id);
        assert_eq!(pick.resolved_target_bracket, Some(3));
    }

    #[test]
    fn stale_legality_revision_decks_are_never_selected() {
        let old_rev = Uuid::new_v4();
        let new_rev = Uuid::new_v4();
        let stale = mk_deck("modern", AiDeckTier::Competitive, None, None, old_rev);
        let pick = select_hidden_system_pool_deck(
            &[stale],
            &AiDeckSelectionRequest {
                mode: AiSelectionMode::Collection,
                format_key: "modern",
                active_legality_revision_id: new_rev,
                welcome_milestones_active: false,
                host_assigned_deck_id: None,
                human_commander_brackets: &[],
                explicit_target_bracket: None,
                already_picked_deck_ids: &[],
                already_picked_commanders: &[],
                entropy_seed: 0,
            },
        );
        assert!(pick.is_none());
    }

    #[test]
    fn collection_post_welcome_draws_all_tiers_and_welcome_never_picks_cedh() {
        let rev = Uuid::new_v4();
        let starter = mk_deck("standard", AiDeckTier::Starter, None, None, rev);
        let post_welcome = select_hidden_system_pool_deck(
            std::slice::from_ref(&starter),
            &AiDeckSelectionRequest {
                mode: AiSelectionMode::Collection,
                format_key: "standard",
                active_legality_revision_id: rev,
                welcome_milestones_active: false,
                host_assigned_deck_id: None,
                human_commander_brackets: &[],
                explicit_target_bracket: None,
                already_picked_deck_ids: &[],
                already_picked_commanders: &[],
                entropy_seed: 0,
            },
        );
        assert_eq!(post_welcome.map(|pick| pick.deck_id), Some(starter.deck_id));

        let cedh = mk_deck(
            "commander",
            AiDeckTier::Competitive,
            Some(5),
            Some("Kinnan"),
            rev,
        );
        let welcome_cmd = select_hidden_system_pool_deck(
            &[cedh],
            &AiDeckSelectionRequest {
                mode: AiSelectionMode::Collection,
                format_key: "commander",
                active_legality_revision_id: rev,
                welcome_milestones_active: true,
                host_assigned_deck_id: None,
                human_commander_brackets: &[2],
                explicit_target_bracket: None,
                already_picked_deck_ids: &[],
                already_picked_commanders: &[],
                entropy_seed: 0,
            },
        );
        assert!(welcome_cmd.is_none());
    }

    #[test]
    fn partner_commander_overlap_is_excluded_even_when_only_one_partner_matches() {
        let rev = Uuid::new_v4();
        let mut partner_deck = mk_deck(
            "commander",
            AiDeckTier::Competitive,
            Some(5),
            Some("Kraum, Ludevic's Opus // Tymna the Weaver"),
            rev,
        );
        partner_deck.commander_names = vec![
            "Kraum, Ludevic's Opus".to_owned(),
            "Tymna the Weaver".to_owned(),
        ];
        let alt_deck = mk_deck(
            "commander",
            AiDeckTier::Competitive,
            Some(5),
            Some("Kinnan, Bonder Prodigy"),
            rev,
        );
        let pick = select_hidden_system_pool_deck(
            &[partner_deck, alt_deck.clone()],
            &AiDeckSelectionRequest {
                mode: AiSelectionMode::Open,
                format_key: "commander",
                active_legality_revision_id: rev,
                welcome_milestones_active: false,
                host_assigned_deck_id: None,
                human_commander_brackets: &[5],
                explicit_target_bracket: None,
                already_picked_deck_ids: &[],
                already_picked_commanders: &["Tymna the Weaver".to_owned()],
                entropy_seed: 0,
            },
        )
        .expect("must skip overlapping partner pair and choose non-overlapping commander");
        assert_eq!(pick.deck_id, alt_deck.deck_id);
    }
}
