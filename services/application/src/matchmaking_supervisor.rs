//! Background matchmaking supervisor that pairs queued players and claims rooms
//! atomically through `app.read_native_queue_work`, `app.read_native_queue_intent_source`,
//! and `app.claim_matchmaking`.
use crate::backend::{BackendClient, BackendConfig};
use crate::supervisor_lease::SupervisorLease;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;
use uuid::Uuid;

const MAX_WORK_PAGES: usize = 8;
const WORK_PAGE_LIMIT: i32 = 100;
const SOURCE_CHUNK_LIMIT: i32 = 8;
const MAX_SOURCE_BYTES: usize = 512 * 1024;
const DEFAULT_COMPETITIVE_REMATCH_COOLDOWN: Duration = Duration::from_secs(300);
const DEFAULT_INITIAL_RATING: i64 = 1000;
const MAX_RECENT_PAIR_ENTRIES: usize = 16_384;

fn competitive_rematch_cooldown() -> Duration {
    std::env::var("SPELLWAKE_COMPETITIVE_REMATCH_COOLDOWN_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&secs| secs <= 3600)
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_COMPETITIVE_REMATCH_COOLDOWN)
}

fn ordered_account_pair(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Runtime configuration for the background matchmaking supervisor loop.
#[derive(Clone)]
pub struct MatchmakingSupervisorConfig {
    pub supabase_base: String,
    pub supabase_secret_key: String,
    pub poll_interval: Duration,
}

/// Pure candidate record extracted from a queued intent's verified normalized source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueCandidate {
    pub intent_id: Uuid,
    pub account_id: Uuid,
    pub queue_entry_id: Uuid,
    pub mode: String,
    pub competitive: bool,
    pub format_id: Uuid,
    pub profile_id: Uuid,
    pub configuration_key: String,
    pub seat_count: usize,
    pub maximum_ai_seats: usize,
    pub maximum_sponsored_ai_seats: usize,
}

/// Concrete selection payload accepted by `app.claim_matchmaking(p_selection, p_request)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimSelection {
    pub profile_id: Uuid,
    pub configuration_key: String,
    pub host_entry_id: Uuid,
    pub human_seats: Vec<HumanSeatSelection>,
    pub ai_seats: Vec<AiSeatSelection>,
}

/// One human seat inside a `ClaimSelection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanSeatSelection {
    pub queue_entry_id: Uuid,
    pub seat_index: String,
}

/// One AI-filled seat inside a `ClaimSelection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSeatSelection {
    pub sponsor_entry_id: Uuid,
    pub seat_index: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueWorkPage {
    items: Vec<QueueWorkIntent>,
    next_after: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueWorkIntent {
    id: Uuid,
    account_id: Uuid,
    mode: String,
    competitive: bool,
    alternatives: Vec<QueueWorkAlternative>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueWorkAlternative {
    entry_id: Uuid,
    alternative_index: String,
    format_id: Uuid,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueIntentSourcePage {
    items: Vec<QueueSourceChunk>,
    next_offset: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueSourceChunk {
    base64: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NormalizedQueueSource {
    alternatives: Vec<NormalizedAlternative>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NormalizedAlternative {
    choices: Vec<NormalizedChoice>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NormalizedChoice {
    profile_id: Uuid,
    configuration_key: String,
    configuration: NormalizedConfiguration,
    maximum_ai_seats: String,
    maximum_sponsored_ai_seats: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NormalizedConfiguration {
    seat_count: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct BucketKey {
    mode: String,
    competitive: bool,
    format_id: Uuid,
    profile_id: Uuid,
    configuration_key: String,
    seat_count: usize,
}

/// Deterministically groups compatible queued candidates into atomic `ClaimSelection`s.
///
/// Human-vs-human matches are always formed first. Each account and intent can appear
/// in at most one claim per pass. If a casual (non-competitive) intent explicitly allows
/// filling all remaining seats with sponsored AI and no human group formed for it, a
/// human-plus-AI claim is formed cleanly.
#[must_use]
pub fn select_matchmaking_claims(candidates: &[QueueCandidate]) -> Vec<ClaimSelection> {
    select_matchmaking_claims_with_cooldown(candidates, &BTreeSet::new())
}

/// Like [`select_matchmaking_claims`], but avoids pairing any two accounts present in
/// `blocked_competitive_pairs` (ordered `(min, max)`) within a competitive bucket to
/// deter back-to-back win-trading.
#[must_use]
pub fn select_matchmaking_claims_with_cooldown(
    candidates: &[QueueCandidate],
    blocked_competitive_pairs: &BTreeSet<(Uuid, Uuid)>,
) -> Vec<ClaimSelection> {
    select_matchmaking_claims_ranked(candidates, blocked_competitive_pairs, &HashMap::new())
}

/// Like [`select_matchmaking_claims_with_cooldown`], and orders competitive buckets by
/// pure season rating (`(account_id, format_id) -> rating`, defaulting to `1000`) so
/// closest-rated players pair first without inspecting deck contents.
#[must_use]
pub fn select_matchmaking_claims_ranked(
    candidates: &[QueueCandidate],
    blocked_competitive_pairs: &BTreeSet<(Uuid, Uuid)>,
    ratings: &HashMap<(Uuid, Uuid), i64>,
) -> Vec<ClaimSelection> {
    let mut buckets: BTreeMap<BucketKey, Vec<&QueueCandidate>> = BTreeMap::new();
    for candidate in candidates {
        if !(2..=6).contains(&candidate.seat_count) {
            continue;
        }
        let key = BucketKey {
            mode: candidate.mode.clone(),
            competitive: candidate.competitive,
            format_id: candidate.format_id,
            profile_id: candidate.profile_id,
            configuration_key: candidate.configuration_key.clone(),
            seat_count: candidate.seat_count,
        };
        buckets.entry(key).or_default().push(candidate);
    }

    let mut used_accounts: BTreeSet<Uuid> = BTreeSet::new();
    let mut used_intents: BTreeSet<Uuid> = BTreeSet::new();
    let mut claims = Vec::new();

    // Pass 1: pair full human tables. Competitive buckets sort by pure rating first
    // (closest rating neighbors pair together) with deterministic intent/entry tie-break.
    for (bucket, mut entries) in buckets.clone() {
        if bucket.competitive {
            entries.sort_by_key(|c| {
                (
                    ratings
                        .get(&(c.account_id, c.format_id))
                        .copied()
                        .unwrap_or(DEFAULT_INITIAL_RATING),
                    c.intent_id,
                    c.queue_entry_id,
                )
            });
        } else {
            entries.sort_by_key(|c| (c.intent_id, c.queue_entry_id));
        }
        for anchor_idx in 0..entries.len() {
            let anchor = entries[anchor_idx];
            if used_accounts.contains(&anchor.account_id)
                || used_intents.contains(&anchor.intent_id)
            {
                continue;
            }
            let mut chosen: Vec<&QueueCandidate> = Vec::with_capacity(bucket.seat_count);
            let mut seen_accounts: BTreeSet<Uuid> = BTreeSet::new();
            let mut seen_intents: BTreeSet<Uuid> = BTreeSet::new();
            seen_accounts.insert(anchor.account_id);
            seen_intents.insert(anchor.intent_id);
            chosen.push(anchor);
            for candidate in &entries[(anchor_idx + 1)..] {
                if used_accounts.contains(&candidate.account_id)
                    || used_intents.contains(&candidate.intent_id)
                    || seen_accounts.contains(&candidate.account_id)
                    || seen_intents.contains(&candidate.intent_id)
                {
                    continue;
                }
                if bucket.competitive
                    && !blocked_competitive_pairs.is_empty()
                    && chosen.iter().any(|existing| {
                        blocked_competitive_pairs.contains(&ordered_account_pair(
                            existing.account_id,
                            candidate.account_id,
                        ))
                    })
                {
                    continue;
                }
                seen_accounts.insert(candidate.account_id);
                seen_intents.insert(candidate.intent_id);
                chosen.push(candidate);
                if chosen.len() == bucket.seat_count {
                    break;
                }
            }
            if chosen.len() < bucket.seat_count {
                continue;
            }
            let host_entry_id = chosen[0].queue_entry_id;
            let human_seats = chosen
                .iter()
                .enumerate()
                .map(|(index, c)| {
                    used_accounts.insert(c.account_id);
                    used_intents.insert(c.intent_id);
                    HumanSeatSelection {
                        queue_entry_id: c.queue_entry_id,
                        seat_index: index.to_string(),
                    }
                })
                .collect();
            claims.push(ClaimSelection {
                profile_id: bucket.profile_id,
                configuration_key: bucket.configuration_key.clone(),
                host_entry_id,
                human_seats,
                ai_seats: Vec::new(),
            });
        }
    }

    // Pass 2: honor explicit casual AI-fill consent when no full human group matched.
    for (bucket, mut entries) in buckets {
        if bucket.competitive {
            continue;
        }
        entries.sort_by_key(|c| (c.intent_id, c.queue_entry_id));
        let needed_ai = bucket.seat_count.saturating_sub(1);
        for candidate in entries {
            if used_accounts.contains(&candidate.account_id)
                || used_intents.contains(&candidate.intent_id)
            {
                continue;
            }
            if candidate.maximum_ai_seats < needed_ai
                || candidate.maximum_sponsored_ai_seats < needed_ai
            {
                continue;
            }
            used_accounts.insert(candidate.account_id);
            used_intents.insert(candidate.intent_id);
            let ai_seats = (1..bucket.seat_count)
                .map(|index| AiSeatSelection {
                    sponsor_entry_id: candidate.queue_entry_id,
                    seat_index: index.to_string(),
                })
                .collect();
            claims.push(ClaimSelection {
                profile_id: bucket.profile_id,
                configuration_key: bucket.configuration_key.clone(),
                host_entry_id: candidate.queue_entry_id,
                human_seats: vec![HumanSeatSelection {
                    queue_entry_id: candidate.queue_entry_id,
                    seat_index: "0".to_owned(),
                }],
                ai_seats,
            });
        }
    }

    claims
}

/// Shared background matchmaking supervisor spawned by `application_api`.
pub struct MatchmakingSupervisor {
    lease: SupervisorLease,
    config: MatchmakingSupervisorConfig,
    recent_competitive_pairs: Mutex<HashMap<(Uuid, Uuid), Instant>>,
    intent_source_cache: Mutex<HashMap<Uuid, Arc<NormalizedQueueSource>>>,
}

impl MatchmakingSupervisor {
    /// Construct a new matchmaking supervisor from verified Supabase backend config.
    #[must_use]
    pub fn new(config: MatchmakingSupervisorConfig) -> Self {
        Self {
            lease: SupervisorLease::new("matchmaking"),
            config,
            recent_competitive_pairs: Mutex::new(HashMap::new()),
            intent_source_cache: Mutex::new(HashMap::new()),
        }
    }

    fn active_competitive_cooldowns(&self, now: Instant) -> BTreeSet<(Uuid, Uuid)> {
        let cooldown = competitive_rematch_cooldown();
        if cooldown.is_zero() {
            return BTreeSet::new();
        }
        let Ok(mut guard) = self.recent_competitive_pairs.lock() else {
            return BTreeSet::new();
        };
        guard.retain(|_, ts| now.saturating_duration_since(*ts) < cooldown);
        guard.keys().copied().collect()
    }

    fn record_competitive_pairs(&self, accounts: &[Uuid], now: Instant) {
        let cooldown = competitive_rematch_cooldown();
        if cooldown.is_zero() {
            return;
        }
        let Ok(mut guard) = self.recent_competitive_pairs.lock() else {
            return;
        };
        if guard.len() > MAX_RECENT_PAIR_ENTRIES {
            guard.retain(|_, ts| now.saturating_duration_since(*ts) < cooldown);
        }
        for i in 0..accounts.len() {
            for j in (i + 1)..accounts.len() {
                guard.insert(ordered_account_pair(accounts[i], accounts[j]), now);
            }
        }
    }

    /// Poll waiting queue entries until `shutdown` signals `true`.
    pub async fn run_supervisor(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let base_interval = self.config.poll_interval;
        let idle_interval = base_interval
            .saturating_mul(3)
            .min(Duration::from_secs(6))
            .max(base_interval);
        tracing::info!(
            poll_ms = base_interval.as_millis() as u64,
            idle_poll_ms = idle_interval.as_millis() as u64,
            "matchmaking supervisor started"
        );
        let mut idle_streak: u32 = 0;
        loop {
            let delay = if idle_streak >= 5 {
                idle_interval
            } else {
                base_interval
            };
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                () = tokio::time::sleep(delay) => {
                    let svc = Arc::clone(&self);
                    let had_intents = tokio::task::spawn_blocking(move || match svc.match_once() {
                        Ok(had_work) => had_work,
                        Err(err) => {
                            tracing::warn!(error = %err, "matchmaking poll cycle failed");
                            false
                        }
                    })
                    .await
                    .unwrap_or(false);
                    if had_intents {
                        idle_streak = 0;
                    } else {
                        idle_streak = idle_streak.saturating_add(1);
                    }
                }
            }
        }
        tracing::info!("matchmaking supervisor stopped");
    }

    fn match_once(&self) -> Result<bool, String> {
        let backend_cfg =
            BackendConfig::new(&self.config.supabase_base, &self.config.supabase_secret_key)
                .map_err(|_| "invalid matchmaking backend config".to_owned())?;
        let client = BackendClient::new(
            backend_cfg,
            "spellwake-matchmaking-supervisor",
            Duration::from_secs(15),
        )
        .map_err(|_| "failed to construct matchmaking HTTP client".to_owned())?;

        if !self.lease.allows(&client) {
            return Ok(false);
        }
        let intents = read_all_queue_work(&client)?;
        if intents.is_empty() {
            if let Ok(mut cache) = self.intent_source_cache.lock() {
                cache.clear();
            }
            return Ok(false);
        }

        let active_ids: BTreeSet<Uuid> = intents.iter().map(|i| i.id).collect();
        if let Ok(mut cache) = self.intent_source_cache.lock() {
            cache.retain(|id, _| active_ids.contains(id));
        }

        let mut candidates = Vec::new();
        for intent in &intents {
            let cached = self
                .intent_source_cache
                .lock()
                .ok()
                .and_then(|cache| cache.get(&intent.id).cloned());
            let source = match cached {
                Some(src) => src,
                None => match read_queue_intent_source(&client, intent.id) {
                    Ok(src) => {
                        let shared = Arc::new(src);
                        if let Ok(mut cache) = self.intent_source_cache.lock() {
                            cache.insert(intent.id, Arc::clone(&shared));
                        }
                        shared
                    }
                    Err(err) => {
                        tracing::warn!(
                            intent_id = %intent.id,
                            error = %err,
                            "skipping queue intent whose normalized source could not be read"
                        );
                        continue;
                    }
                },
            };
            for alt in &intent.alternatives {
                let Ok(alt_idx) = alt.alternative_index.parse::<usize>() else {
                    continue;
                };
                let Some(norm_alt) = source.alternatives.get(alt_idx) else {
                    continue;
                };
                for choice in &norm_alt.choices {
                    let Ok(seat_count) = choice.configuration.seat_count.parse::<usize>() else {
                        continue;
                    };
                    let max_ai = choice.maximum_ai_seats.parse::<usize>().unwrap_or(0);
                    let max_sponsored = choice
                        .maximum_sponsored_ai_seats
                        .parse::<usize>()
                        .unwrap_or(0);
                    candidates.push(QueueCandidate {
                        intent_id: intent.id,
                        account_id: intent.account_id,
                        queue_entry_id: alt.entry_id,
                        mode: intent.mode.clone(),
                        competitive: intent.competitive,
                        format_id: alt.format_id,
                        profile_id: choice.profile_id,
                        configuration_key: choice.configuration_key.clone(),
                        seat_count,
                        maximum_ai_seats: max_ai,
                        maximum_sponsored_ai_seats: max_sponsored,
                    });
                }
            }
        }

        let now = Instant::now();
        let entry_to_account: HashMap<Uuid, (Uuid, bool)> = candidates
            .iter()
            .map(|c| (c.queue_entry_id, (c.account_id, c.competitive)))
            .collect();
        let blocked_pairs = self.active_competitive_cooldowns(now);
        let ratings = read_active_season_ratings(&client, &candidates);
        let claims = select_matchmaking_claims_ranked(&candidates, &blocked_pairs, &ratings);
        for selection in claims {
            let request_id = Uuid::new_v4();
            let payload = json!({
                "p_selection": selection,
                "p_request": request_id,
            });
            match client.rpc::<Value>("claim_matchmaking", &payload) {
                Ok(resp) => {
                    let status = resp.get("status").and_then(Value::as_str);
                    if status == Some("success") {
                        let comp_accounts: Vec<Uuid> = selection
                            .human_seats
                            .iter()
                            .filter_map(|seat| entry_to_account.get(&seat.queue_entry_id))
                            .filter(|(_, competitive)| *competitive)
                            .map(|(account_id, _)| *account_id)
                            .collect();
                        if comp_accounts.len() >= 2 {
                            self.record_competitive_pairs(&comp_accounts, Instant::now());
                        }
                        tracing::info!(
                            request_id = %request_id,
                            profile_id = %selection.profile_id,
                            humans = selection.human_seats.len(),
                            ai = selection.ai_seats.len(),
                            "matchmaking claim committed"
                        );
                    } else {
                        tracing::warn!(
                            request_id = %request_id,
                            profile_id = %selection.profile_id,
                            status = ?status,
                            data = ?resp.get("data"),
                            "matchmaking claim returned non-success status"
                        );
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        request_id = %request_id,
                        error = %err,
                        "matchmaking claim rejected or failed"
                    );
                }
            }
        }
        Ok(true)
    }
}

#[derive(Deserialize)]
struct ActiveSeasonRow {
    id: Uuid,
}

#[derive(Deserialize)]
struct ActiveRankRow {
    account_id: Uuid,
    format_id: Uuid,
    rating: Value,
}

fn read_active_season_ratings(
    client: &BackendClient,
    candidates: &[QueueCandidate],
) -> HashMap<(Uuid, Uuid), i64> {
    let mut ratings = HashMap::new();
    let accounts: BTreeSet<Uuid> = candidates
        .iter()
        .filter(|c| c.competitive)
        .map(|c| c.account_id)
        .collect();
    let formats: BTreeSet<Uuid> = candidates
        .iter()
        .filter(|c| c.competitive)
        .map(|c| c.format_id)
        .collect();
    if accounts.is_empty() || formats.is_empty() {
        return ratings;
    }
    let Ok(season_bytes) = client.select_bytes_bounded(
        "season",
        &[
            ("select", "id".to_owned()),
            ("state", "eq.active".to_owned()),
            ("order", "start_at.desc".to_owned()),
            ("limit", "1".to_owned()),
        ],
        4096,
    ) else {
        return ratings;
    };
    let Ok(seasons) = serde_json::from_slice::<Vec<ActiveSeasonRow>>(&season_bytes) else {
        return ratings;
    };
    let Some(season) = seasons.first() else {
        return ratings;
    };
    let format_filter = format!(
        "in.({})",
        formats
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(",")
    );
    let account_list: Vec<Uuid> = accounts.into_iter().collect();
    for chunk in account_list.chunks(25) {
        let in_list = format!(
            "in.({})",
            chunk
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        let Ok(rank_bytes) = client.select_bytes_bounded(
            "rank",
            &[
                ("select", "account_id,format_id,rating".to_owned()),
                ("season_id", format!("eq.{}", season.id)),
                ("format_id", format_filter.clone()),
                ("account_id", in_list),
            ],
            262_144,
        ) else {
            continue;
        };
        if let Ok(rows) = serde_json::from_slice::<Vec<ActiveRankRow>>(&rank_bytes) {
            for row in rows {
                let parsed = row
                    .rating
                    .as_i64()
                    .or_else(|| row.rating.as_str().and_then(|s| s.parse::<i64>().ok()));
                if let Some(value) = parsed {
                    ratings.insert((row.account_id, row.format_id), value);
                }
            }
        }
    }
    ratings
}

fn read_all_queue_work(client: &BackendClient) -> Result<Vec<QueueWorkIntent>, String> {
    let mut all = Vec::new();
    let mut after: Option<Uuid> = None;
    for _ in 0..MAX_WORK_PAGES {
        let page: QueueWorkPage = client
            .rpc(
                "read_native_queue_work",
                &json!({ "p_after": after, "p_limit": WORK_PAGE_LIMIT }),
            )
            .map_err(|err| format!("read_native_queue_work failed: {err}"))?;
        all.extend(page.items);
        match page.next_after {
            Some(cursor) => after = Some(cursor),
            None => break,
        }
    }
    Ok(all)
}

fn read_queue_intent_source(
    client: &BackendClient,
    intent_id: Uuid,
) -> Result<NormalizedQueueSource, String> {
    let mut raw = Vec::new();
    let mut offset: Option<u64> = None;
    loop {
        let page: QueueIntentSourcePage = client
            .rpc(
                "read_native_queue_intent_source",
                &json!({
                    "p_intent": intent_id,
                    "p_after_offset": offset,
                    "p_limit": SOURCE_CHUNK_LIMIT,
                }),
            )
            .map_err(|err| format!("read_native_queue_intent_source failed: {err}"))?;
        for chunk in &page.items {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&chunk.base64)
                .map_err(|_| "invalid base64 in queue intent source".to_owned())?;
            if raw.len().saturating_add(bytes.len()) > MAX_SOURCE_BYTES {
                return Err("queue intent source exceeded byte limit".to_owned());
            }
            raw.extend_from_slice(&bytes);
        }
        match page.next_offset.and_then(|s| s.parse::<u64>().ok()) {
            Some(next) => offset = Some(next),
            None => break,
        }
    }
    serde_json::from_slice(&raw).map_err(|err| format!("invalid queue intent JSON: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(
        account: u128,
        intent: u128,
        entry: u128,
        competitive: bool,
        seat_count: usize,
        max_ai: usize,
    ) -> QueueCandidate {
        QueueCandidate {
            intent_id: Uuid::from_u128(intent),
            account_id: Uuid::from_u128(account),
            queue_entry_id: Uuid::from_u128(entry),
            mode: "collection".to_owned(),
            competitive,
            format_id: Uuid::from_u128(100),
            profile_id: Uuid::from_u128(200),
            configuration_key: "bo1-1v1".to_owned(),
            seat_count,
            maximum_ai_seats: max_ai,
            maximum_sponsored_ai_seats: max_ai,
        }
    }

    #[test]
    fn pairs_two_distinct_humans_for_ranked_1v1() {
        let a = candidate(1, 10, 101, true, 2, 0);
        let b = candidate(2, 20, 102, true, 2, 0);
        let claims = select_matchmaking_claims(&[b, a]);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].human_seats.len(), 2);
        assert!(claims[0].ai_seats.is_empty());
        assert_eq!(claims[0].host_entry_id, Uuid::from_u128(101));
    }

    #[test]
    fn never_pairs_same_account_with_itself() {
        let a1 = candidate(1, 10, 101, true, 2, 0);
        let a2 = candidate(1, 11, 102, true, 2, 0);
        let claims = select_matchmaking_claims(&[a1, a2]);
        assert!(claims.is_empty());
    }

    #[test]
    fn fills_casual_ai_only_when_non_competitive_and_consented() {
        let casual = candidate(1, 10, 101, false, 2, 1);
        let ranked = candidate(2, 20, 102, true, 2, 1);
        let claims = select_matchmaking_claims(&[casual, ranked]);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].human_seats.len(), 1);
        assert_eq!(claims[0].ai_seats.len(), 1);
        assert_eq!(claims[0].ai_seats[0].sponsor_entry_id, Uuid::from_u128(101));
    }

    #[test]
    fn respects_competitive_rematch_cooldown_pairs() {
        let a = candidate(1, 10, 101, true, 2, 0);
        let b = candidate(2, 20, 102, true, 2, 0);
        let c = candidate(3, 30, 103, true, 2, 0);
        let mut blocked = BTreeSet::new();
        blocked.insert(ordered_account_pair(a.account_id, b.account_id));
        let claims = select_matchmaking_claims_with_cooldown(&[a, b, c], &blocked);
        assert_eq!(claims.len(), 1);
        let entries: Vec<Uuid> = claims[0]
            .human_seats
            .iter()
            .map(|s| s.queue_entry_id)
            .collect();
        assert_eq!(entries, vec![Uuid::from_u128(101), Uuid::from_u128(103)]);
    }

    #[test]
    fn pairs_four_distinct_humans_for_cedh_ranked_by_rating() {
        let p1 = candidate(1, 10, 101, true, 4, 0);
        let p2 = candidate(2, 20, 102, true, 4, 0);
        let p3 = candidate(3, 30, 103, true, 4, 0);
        let p4 = candidate(4, 40, 104, true, 4, 0);
        let p5 = candidate(5, 50, 105, true, 4, 0);
        let fmt = Uuid::from_u128(100);
        let ratings = HashMap::from([
            ((p1.account_id, fmt), 1800),
            ((p2.account_id, fmt), 1100),
            ((p3.account_id, fmt), 1150),
            ((p4.account_id, fmt), 1200),
            ((p5.account_id, fmt), 900),
        ]);
        let claims =
            select_matchmaking_claims_ranked(&[p1, p2, p3, p4, p5], &BTreeSet::new(), &ratings);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].human_seats.len(), 4);
        assert!(claims[0].ai_seats.is_empty());
        let entries: Vec<Uuid> = claims[0]
            .human_seats
            .iter()
            .map(|s| s.queue_entry_id)
            .collect();
        // Pure rating ascending: 900 (105), 1100 (102), 1150 (103), 1200 (104); 1800 (101) waits.
        assert_eq!(
            entries,
            vec![
                Uuid::from_u128(105),
                Uuid::from_u128(102),
                Uuid::from_u128(103),
                Uuid::from_u128(104),
            ]
        );
    }

    #[test]
    fn cedh_ranked_never_backfills_ai_with_three_humans() {
        let p1 = candidate(1, 10, 101, true, 4, 3);
        let p2 = candidate(2, 20, 102, true, 4, 3);
        let p3 = candidate(3, 30, 103, true, 4, 3);
        let claims = select_matchmaking_claims(&[p1, p2, p3]);
        assert!(claims.is_empty());
    }

    #[test]
    fn cedh_ranked_rematch_cooldown_blocks_all_pod_pairs() {
        let sup = MatchmakingSupervisor::new(MatchmakingSupervisorConfig {
            supabase_base: "http://127.0.0.1:55431".to_owned(),
            supabase_secret_key: "test".to_owned(),
            poll_interval: Duration::from_secs(1),
        });
        let accounts = [
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        ];
        let now = Instant::now();
        sup.record_competitive_pairs(&accounts, now);
        let blocked = sup.active_competitive_cooldowns(now);
        // C(4, 2) = 6 distinct pairs blocked in a 4-player cEDH pod.
        assert_eq!(blocked.len(), 6);
        let p1 = candidate(1, 10, 101, true, 4, 0);
        let p2 = candidate(2, 20, 102, true, 4, 0);
        let p5 = candidate(5, 50, 105, true, 4, 0);
        let p6 = candidate(6, 60, 106, true, 4, 0);
        let p7 = candidate(7, 70, 107, true, 4, 0);
        // p1 and p2 are on cooldown with each other, so p1 pairs with p5, p6, p7 instead of p2.
        let claims = select_matchmaking_claims_with_cooldown(&[p1, p2, p5, p6, p7], &blocked);
        assert_eq!(claims.len(), 1);
        let entries: Vec<Uuid> = claims[0]
            .human_seats
            .iter()
            .map(|s| s.queue_entry_id)
            .collect();
        assert_eq!(
            entries,
            vec![
                Uuid::from_u128(101),
                Uuid::from_u128(105),
                Uuid::from_u128(106),
                Uuid::from_u128(107),
            ]
        );
    }

    #[test]
    fn cooldown_blocked_anchor_does_not_starve_other_four_player_pod() {
        let p1 = candidate(1, 10, 101, true, 4, 0);
        let p2 = candidate(2, 20, 102, true, 4, 0);
        let p3 = candidate(3, 30, 103, true, 4, 0);
        let p4 = candidate(4, 40, 104, true, 4, 0);
        let p5 = candidate(5, 50, 105, true, 4, 0);
        let mut blocked = BTreeSet::new();
        // Lowest-rated anchor p1 is on cooldown with everyone else, while p2..p5 are all eligible.
        for other in [p2.account_id, p3.account_id, p4.account_id, p5.account_id] {
            blocked.insert(ordered_account_pair(p1.account_id, other));
        }
        let claims = select_matchmaking_claims_with_cooldown(&[p1, p2, p3, p4, p5], &blocked);
        assert_eq!(claims.len(), 1);
        let entries: Vec<Uuid> = claims[0]
            .human_seats
            .iter()
            .map(|s| s.queue_entry_id)
            .collect();
        assert_eq!(
            entries,
            vec![
                Uuid::from_u128(102),
                Uuid::from_u128(103),
                Uuid::from_u128(104),
                Uuid::from_u128(105),
            ]
        );
    }
}
