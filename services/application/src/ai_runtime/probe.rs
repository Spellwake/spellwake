//! Pure-Rust read-only dry-run legality probe types for Spellwake AI agents.
//!
//! Allows in-process AI runtimes to dry-run candidate `PlayerAction`s (either
//! native `n1.*` actions or compact handle plans) against the authoritative
//! `NativeGameRuntime` without mutating game state, writing to any journal, or
//! accessing controller custody secrets.

use crate::player_wire::{PlayerAction, PlayerBasis};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use uuid::Uuid;

/// Maximum candidates accepted in a single read-only dry-run probe request.
pub const MAX_PROBE_CANDIDATES: usize = 64;

/// Read-only dry-run probe request carrying typed `PlayerAction` candidates.
///
/// Deliberately implements a redacted `Debug` so issued `PlayerHandle` tokens
/// inside `candidates` are never formatted into diagnostics.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiProbeRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub basis: PlayerBasis,
    pub candidates: Vec<PlayerAction>,
}

impl fmt::Debug for AiProbeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiProbeRequest")
            .field("game_id", &self.game_id)
            .field("seat_id", &self.seat_id)
            .field("basis", &self.basis)
            .field("candidate_count", &self.candidates.len())
            .finish()
    }
}

impl AiProbeRequest {
    /// Validate probe request invariants before running dry-run legality checks.
    /// # Errors
    /// Returns a safe static error description if any invariant fails.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.game_id.is_nil()
            || self.seat_id.is_nil()
            || self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
        {
            return Err("probe request contains nil identifier");
        }
        if self.basis.game_id != self.game_id {
            return Err("probe request basis gameId must match gameId");
        }
        if self.candidates.is_empty() || self.candidates.len() > MAX_PROBE_CANDIDATES {
            return Err("probe request must contain between 1 and 64 candidates");
        }
        Ok(())
    }
}

/// Read-only dry-run probe request accepting raw JSON candidates with either
/// compact handles (`"h1"`, `"b1"`, `"opp"`, `"cast-batch"`) or native
/// `PlayerAction` objects (`n1.*` handles).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiRawProbeRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub basis: PlayerBasis,
    pub candidates: Vec<Value>,
}

impl fmt::Debug for AiRawProbeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiRawProbeRequest")
            .field("game_id", &self.game_id)
            .field("seat_id", &self.seat_id)
            .field("basis", &self.basis)
            .field("candidate_count", &self.candidates.len())
            .finish()
    }
}

impl AiRawProbeRequest {
    /// Validate probe request invariants before compact-handle expansion and dry-run checks.
    /// # Errors
    /// Returns a safe static error description if any invariant fails.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.game_id.is_nil()
            || self.seat_id.is_nil()
            || self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
        {
            return Err("probe request contains nil identifier");
        }
        if self.basis.game_id != self.game_id {
            return Err("probe request basis gameId must match gameId");
        }
        if self.candidates.is_empty() || self.candidates.len() > MAX_PROBE_CANDIDATES {
            return Err("probe request must contain between 1 and 64 candidates");
        }
        if !self.candidates.iter().all(Value::is_object) {
            return Err("probe candidates must be JSON objects");
        }
        Ok(())
    }
}

/// Per-candidate legality outcome returned by a dry-run probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiProbeResult {
    pub index: u32,
    pub legal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Read-only dry-run probe response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiProbeResponse {
    pub results: Vec<AiProbeResult>,
}

impl AiProbeResponse {
    /// Validate probe response invariants (result bounds and non-empty rejection reason).
    /// # Errors
    /// Returns a safe static error description if result bounds or non-empty reason fail.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.results.len() > MAX_PROBE_CANDIDATES {
            return Err("probe response exceeds maximum 64 results");
        }
        if self
            .results
            .iter()
            .any(|r| r.reason.as_deref().is_some_and(str::is_empty))
        {
            return Err("probe result reason cannot be empty");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        native_game::{NativeBinding, NativeScope, NativeSeatBinding, probe_candidates_on_scope},
        player_wire::{NativeRevision, PlayerHandle},
    };
    use serde_json::json;
    use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
    use spellwake_engine::{
        combat::CombatRules,
        game::{GameContext, GameId, GameState},
        priority::SeatId,
        setup::GameSeed,
    };
    use std::sync::Arc;

    #[test]
    fn validates_probe_request_and_response_invariants() {
        let game_id = Uuid::from_u128(1);
        let seat_id = Uuid::from_u128(2);
        let context_id = Uuid::from_u128(3);
        let probe_req: AiProbeRequest = serde_json::from_value(json!({
            "gameId": game_id,
            "seatId": seat_id,
            "basis": {
                "gameId": game_id,
                "contextId": context_id,
                "epoch": "0",
                "revision": "0"
            },
            "candidates": [{ "kind": "pass" }]
        }))
        .expect("valid probe request");
        probe_req.validate().expect("probe invariants pass");

        let probe_resp: AiProbeResponse = serde_json::from_value(json!({
            "results": [
                { "index": 0, "legal": true },
                { "index": 1, "legal": false, "reason": "insufficient mana" }
            ]
        }))
        .expect("valid probe response");
        probe_resp.validate().expect("probe response passes");

        let empty_reason = AiProbeResponse {
            results: vec![AiProbeResult {
                index: 0,
                legal: false,
                reason: Some(String::new()),
            }],
        };
        assert!(empty_reason.validate().is_err());

        let too_many = AiProbeResponse {
            results: (0..=MAX_PROBE_CANDIDATES)
                .map(|i| AiProbeResult {
                    index: u32::try_from(i).unwrap_or(u32::MAX),
                    legal: true,
                    reason: None,
                })
                .collect(),
        };
        assert!(too_many.validate().is_err());

        let raw_req = AiRawProbeRequest {
            game_id,
            seat_id,
            basis: PlayerBasis {
                game_id,
                context_id,
                epoch: NativeRevision::from(0_u64),
                revision: NativeRevision::from(0_u64),
            },
            candidates: vec![json!({"kind": "pass"})],
        };
        raw_req.validate().expect("raw probe valid");
    }

    #[test]
    fn native_ai_probe_dry_runs_legal_and_illegal_candidates_without_mutating_state() {
        let vocab = Arc::new(
            CreatureTypeVocabulary::new("probe-test-v1".into(), [7u8; 32], vec!["Bear".into()])
                .expect("valid vocabulary"),
        );
        let names = Arc::new(NameRules::literal_names());
        let context = GameContext::new(
            "ai-probe-test".into(),
            vocab.rules_revision().to_owned(),
            "ai-probe-fixture".into(),
            "private-probe-test".into(),
            "read-only-probe".into(),
            vocab.id(),
            names.id(),
        )
        .expect("valid game context");

        let seed = GameSeed::with_uniform_life(
            vec![SeatId(0), SeatId(1)],
            SeatId(0),
            vec![],
            vec![],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        );
        let game_id = Uuid::from_u128(0xaaaa_1111_1111_4111_8111_1111_1111_1111);
        let context_id = Uuid::from_u128(0xbbbb_2222_2222_4222_8222_2222_2222_2222);
        let seat_0 = Uuid::from_u128(0xcccc_3333_3333_4333_8333_3333_3333_3333);
        let seat_1 = Uuid::from_u128(0xdddd_4444_4444_4444_8444_4444_4444_4444);

        let state = GameState::initialize(GameId(game_id.as_u128()), context, seed)
            .expect("initialize game state")
            .into_state();

        let basis_before = state.basis().clone();
        let revision_before = state.basis().revision;
        let roster = vec![
            NativeSeatBinding {
                seat_id: seat_0,
                native_seat: SeatId(0),
            },
            NativeSeatBinding {
                seat_id: seat_1,
                native_seat: SeatId(1),
            },
        ];
        let binding =
            NativeBinding::new(context_id, state.basis().clone(), roster, seat_0).expect("binding");
        let scope = NativeScope::new(&state, binding).expect("scope");

        let bogus_handle = PlayerHandle::try_from(format!("n99.{}", Uuid::from_u128(999)))
            .expect("valid handle syntax");
        let candidates = vec![
            PlayerAction::Pass {},
            PlayerAction::PlayLand {
                source: bogus_handle,
            },
        ];

        let results = probe_candidates_on_scope(&scope, &candidates).unwrap();
        let response = AiProbeResponse { results };
        response.validate().expect("valid probe response");

        assert_eq!(response.results.len(), 2);
        assert_eq!(response.results[0].index, 0);
        assert!(response.results[0].legal);
        assert_eq!(response.results[0].reason, None);

        assert_eq!(response.results[1].index, 1);
        assert!(!response.results[1].legal);
        assert!(
            response.results[1]
                .reason
                .as_deref()
                .is_some_and(|r| !r.is_empty()),
            "illegal candidate must include a non-empty rejection reason"
        );

        // Verify zero state mutation: exact basis and revision are 100% unchanged.
        assert_eq!(state.basis(), &basis_before);
        assert_eq!(state.basis().revision, revision_before);
        assert_eq!(
            scope.basis(),
            &PlayerBasis {
                game_id,
                context_id,
                epoch: basis_before.epoch.into(),
                revision: basis_before.revision.into(),
            }
        );
    }
}
