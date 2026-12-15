//! First-Class Cube domain validation, exact bipartite tagged-slot collation math,
//! Cube Cobra link import, and Cube Cobra export.

pub mod link_import;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Minimum card count required to host a playable Cube event.
pub const MIN_PLAYABLE_CUBE_CARDS: usize = 180;

/// Cube draft method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CubeDraftMethod {
    BoosterDraft,
    Sealed,
}

/// Cube pack collation strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CubeCollationMode {
    Random,
    TaggedSlots,
}

/// One slot in a `TaggedSlots` pack recipe (`tag: None` = fallback/any remaining card).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CubeCollationSlot {
    pub tag: Option<String>,
    pub count: u8,
}

/// Cube draft, pack, and deckbuilding rules (wire-compatible with SQL `rules_snapshot` and Zod `cubeRulesSchema`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CubeRules {
    pub draft_method: CubeDraftMethod,
    pub pack_count: u8,
    pub pack_size: u8,
    pub picks_per_pass: u8,
    pub burns_per_pass: u8,
    pub collation_mode: CubeCollationMode,
    #[serde(default)]
    pub collation_slots: Option<Vec<CubeCollationSlot>>,
    pub is_commander_cube: bool,
    pub min_deck_size: u8,
    pub starting_life: u8,
    pub unlimited_basic_lands: bool,
}

/// A single card entry inside a Cube revision (expanded by `quantity` when dealing packs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CubeCardEntry {
    pub card_id: String,
    pub name: String,
    pub quantity: u16,
    pub tags: Vec<String>,
}

/// Validation errors for Cube playability and pack collation math.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CubeValidationError {
    TooFewCards {
        actual: usize,
        minimum: usize,
    },
    InsufficientCardsForPod {
        actual: usize,
        required: usize,
    },
    InvalidPackGeometry(&'static str),
    CollationSlotSumMismatch {
        slot_sum: usize,
        pack_size: usize,
    },
    InsufficientTaggedCards {
        tag: String,
        available: usize,
        required: usize,
    },
    OverlappingTaggedSlotsInfeasible {
        allocated: usize,
        required: usize,
    },
    InsufficientUntaggedCards {
        available: usize,
        required: usize,
    },
}

impl std::fmt::Display for CubeValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFewCards { actual, minimum } => {
                write!(
                    f,
                    "cube has {actual} cards; minimum {minimum} required to host"
                )
            }
            Self::InsufficientCardsForPod { actual, required } => {
                write!(
                    f,
                    "cube has {actual} cards, but this pod needs {required} cards"
                )
            }
            Self::InvalidPackGeometry(msg) => f.write_str(msg),
            Self::CollationSlotSumMismatch {
                slot_sum,
                pack_size,
            } => write!(
                f,
                "collation slot counts sum to {slot_sum}, expected pack size {pack_size}"
            ),
            Self::InsufficientTaggedCards {
                tag,
                available,
                required,
            } => write!(
                f,
                "tag '{tag}' has {available} cards, but {required} are needed for this pod"
            ),
            Self::OverlappingTaggedSlotsInfeasible {
                allocated,
                required,
            } => write!(
                f,
                "overlapping tagged slots can fill at most {allocated} of {required} required tagged cards"
            ),
            Self::InsufficientUntaggedCards {
                available,
                required,
            } => write!(
                f,
                "remaining fallback pool has {available} cards, but {required} are needed"
            ),
        }
    }
}

impl std::error::Error for CubeValidationError {}

/// Exact Edmonds-Karp max-flow on a small bipartite graph (signature buckets -> required tags)
/// using a sparse adjacency list so memory scales as O(V + E) rather than O(V^2).
#[derive(Clone, Copy)]
struct FlowEdge {
    to: usize,
    rev: usize,
    cap: usize,
}

fn max_bipartite_flow(
    bucket_caps: &[usize],
    tag_demands: &[usize],
    edges: &[(usize, usize)],
) -> usize {
    let b_len = bucket_caps.len();
    let t_len = tag_demands.len();
    let source = 0;
    let sink = 1 + b_len + t_len;
    let n = sink + 1;
    let mut adj: Vec<Vec<FlowEdge>> = vec![Vec::new(); n];

    let add_edge = |adj: &mut Vec<Vec<FlowEdge>>, u: usize, v: usize, cap: usize| {
        let rev_u = adj[v].len();
        let rev_v = adj[u].len();
        adj[u].push(FlowEdge {
            to: v,
            rev: rev_u,
            cap,
        });
        adj[v].push(FlowEdge {
            to: u,
            rev: rev_v,
            cap: 0,
        });
    };

    for (i, &c) in bucket_caps.iter().enumerate() {
        if c > 0 {
            add_edge(&mut adj, source, 1 + i, c);
        }
    }
    for (j, &d) in tag_demands.iter().enumerate() {
        if d > 0 {
            add_edge(&mut adj, 1 + b_len + j, sink, d);
        }
    }
    for &(bi, tj) in edges {
        let cap = bucket_caps[bi];
        if cap > 0 {
            add_edge(&mut adj, 1 + bi, 1 + b_len + tj, cap);
        }
    }

    let mut total_flow = 0usize;
    loop {
        let mut parent: Vec<Option<(usize, usize)>> = vec![None; n];
        let mut queue = VecDeque::new();
        queue.push_back(source);
        while let Some(u) = queue.pop_front() {
            for (ei, edge) in adj[u].iter().enumerate() {
                if edge.to != source && parent[edge.to].is_none() && edge.cap > 0 {
                    parent[edge.to] = Some((u, ei));
                    if edge.to == sink {
                        break;
                    }
                    queue.push_back(edge.to);
                }
            }
            if parent[sink].is_some() {
                break;
            }
        }
        if parent[sink].is_none() {
            break;
        }
        let mut push = usize::MAX;
        let mut v = sink;
        while let Some((u, ei)) = parent[v] {
            push = push.min(adj[u][ei].cap);
            v = u;
        }
        let mut v = sink;
        while let Some((u, ei)) = parent[v] {
            let rev = adj[u][ei].rev;
            adj[u][ei].cap -= push;
            adj[v][rev].cap += push;
            v = u;
        }
        total_flow += push;
    }
    total_flow
}

/// Hard safety bounds for Cube export/validation to prevent amplification DoS.
pub const MAX_CUBE_ENTRIES: usize = 2_000;
pub const MAX_EXPORT_ENTRY_NAME_BYTES: usize = 256;
pub const MAX_EXPORT_ENTRY_QUANTITY: u16 = 100;
pub const MAX_EXPORT_TOTAL_LINES: usize = 2_500;
pub const MAX_EXPORT_OUTPUT_BYTES: usize = 512 * 1024;
const MAX_SIGNATURE_BUCKETS: usize = 256;

/// Validate Cube export entries against memory-amplification bounds before expanding.
///
/// # Errors
/// Returns a static error reason if entry count, name length, quantity, total lines,
/// or expanded byte size exceeds bounds.
pub fn validate_export_entries(entries: &[CubeCardEntry]) -> Result<(), &'static str> {
    if entries.len() > MAX_CUBE_ENTRIES {
        return Err("too_many_entries");
    }
    let mut total_lines: usize = 0;
    let mut total_bytes: usize = 0;
    for entry in entries {
        let name = entry.name.trim();
        if name.len() > MAX_EXPORT_ENTRY_NAME_BYTES {
            return Err("entry_name_too_long");
        }
        if entry.quantity > MAX_EXPORT_ENTRY_QUANTITY {
            return Err("entry_quantity_too_large");
        }
        let qty = usize::from(entry.quantity);
        total_lines = total_lines.saturating_add(qty);
        if total_lines > MAX_EXPORT_TOTAL_LINES {
            return Err("too_many_cards");
        }
        // Account for each line plus newline separator.
        let line_bytes = name.len().saturating_add(1).saturating_mul(qty);
        total_bytes = total_bytes.saturating_add(line_bytes);
        if total_bytes > MAX_EXPORT_OUTPUT_BYTES {
            return Err("export_too_large");
        }
    }
    Ok(())
}

/// Validate that a Cube revision can cleanly deal packs for `seat_count` players
/// without ever exhausting a tagged slot (including overlapping multi-tagged cards)
/// or the overall card pool mid-draft.
///
/// # Errors
/// Returns `CubeValidationError` when total cards, rule bounds, pack geometry,
/// or exact bipartite tagged-slot pool math cannot satisfy `seat_count * pack_count * pack_size`.
pub fn validate_cube_for_event(
    entries: &[CubeCardEntry],
    rules: &CubeRules,
    seat_count: usize,
) -> Result<(), CubeValidationError> {
    if !(1..=12).contains(&rules.pack_count) {
        return Err(CubeValidationError::InvalidPackGeometry(
            "pack_count must be between 1 and 12",
        ));
    }
    if !(5..=30).contains(&rules.pack_size) {
        return Err(CubeValidationError::InvalidPackGeometry(
            "pack_size must be between 5 and 30",
        ));
    }
    if !(1..=4).contains(&rules.picks_per_pass) || rules.burns_per_pass > 4 {
        return Err(CubeValidationError::InvalidPackGeometry(
            "picks_per_pass must be 1..=4 and burns_per_pass must be 0..=4",
        ));
    }
    if usize::from(rules.picks_per_pass) + usize::from(rules.burns_per_pass)
        > usize::from(rules.pack_size)
    {
        return Err(CubeValidationError::InvalidPackGeometry(
            "picks_per_pass + burns_per_pass must not exceed pack_size",
        ));
    }
    if !(30..=100).contains(&rules.min_deck_size) || !(10..=60).contains(&rules.starting_life) {
        return Err(CubeValidationError::InvalidPackGeometry(
            "min_deck_size must be 30..=100 and starting_life must be 10..=60",
        ));
    }
    if !(2..=64).contains(&seat_count) {
        return Err(CubeValidationError::InvalidPackGeometry(
            "seat_count must be between 2 and 64",
        ));
    }
    if entries.len() > MAX_CUBE_ENTRIES {
        return Err(CubeValidationError::InvalidPackGeometry(
            "cube exceeds maximum allowed entry count",
        ));
    }

    let total_cards: usize = entries.iter().map(|e| usize::from(e.quantity)).sum();
    if total_cards < MIN_PLAYABLE_CUBE_CARDS {
        return Err(CubeValidationError::TooFewCards {
            actual: total_cards,
            minimum: MIN_PLAYABLE_CUBE_CARDS,
        });
    }

    let total_packs = seat_count.saturating_mul(usize::from(rules.pack_count));
    let required_cards = total_packs.saturating_mul(usize::from(rules.pack_size));
    if total_cards < required_cards {
        return Err(CubeValidationError::InsufficientCardsForPod {
            actual: total_cards,
            required: required_cards,
        });
    }

    if rules.collation_mode == CubeCollationMode::TaggedSlots {
        let slots = rules.collation_slots.as_deref().unwrap_or(&[]);
        if slots.is_empty() || slots.iter().any(|s| s.count == 0) {
            return Err(CubeValidationError::InvalidPackGeometry(
                "tagged_slots requires non-empty slots with count >= 1",
            ));
        }
        let slot_sum: usize = slots.iter().map(|s| usize::from(s.count)).sum();
        if slot_sum != usize::from(rules.pack_size) {
            return Err(CubeValidationError::CollationSlotSumMismatch {
                slot_sum,
                pack_size: usize::from(rules.pack_size),
            });
        }

        let mut required_by_tag: BTreeMap<String, usize> = BTreeMap::new();
        let mut fallback_required: usize = 0;
        for slot in slots {
            let need = total_packs.saturating_mul(usize::from(slot.count));
            match &slot.tag {
                Some(raw_tag) => {
                    let norm = raw_tag.trim().to_ascii_lowercase();
                    if norm.is_empty() {
                        fallback_required = fallback_required.saturating_add(need);
                    } else {
                        *required_by_tag.entry(norm).or_insert(0) += need;
                    }
                }
                None => fallback_required = fallback_required.saturating_add(need),
            }
        }

        // Deduplicate tags per entry and group entries by their exact subset of required tags.
        let required_tags: Vec<String> = required_by_tag.keys().cloned().collect();
        let mut available_by_tag: BTreeMap<String, usize> = BTreeMap::new();
        let mut signature_buckets: BTreeMap<Vec<usize>, usize> = BTreeMap::new();

        for entry in entries {
            let qty = usize::from(entry.quantity);
            let unique_tags: BTreeSet<String> = entry
                .tags
                .iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .filter(|t| !t.is_empty())
                .collect();

            let mut matched_indices = Vec::new();
            for (idx, req_tag) in required_tags.iter().enumerate() {
                if unique_tags.contains(req_tag) {
                    *available_by_tag.entry(req_tag.clone()).or_insert(0) += qty;
                    matched_indices.push(idx);
                }
            }
            if !matched_indices.is_empty() {
                *signature_buckets.entry(matched_indices).or_insert(0) += qty;
            }
        }

        // Fast per-tag check first for clear error messages.
        let mut total_tagged_required: usize = 0;
        let mut tag_demands = Vec::with_capacity(required_tags.len());
        for tag in &required_tags {
            let req = required_by_tag[tag];
            let avail = available_by_tag.get(tag).copied().unwrap_or(0);
            if avail < req {
                return Err(CubeValidationError::InsufficientTaggedCards {
                    tag: tag.clone(),
                    available: avail,
                    required: req,
                });
            }
            total_tagged_required = total_tagged_required.saturating_add(req);
            tag_demands.push(req);
        }

        if signature_buckets.len() > MAX_SIGNATURE_BUCKETS {
            return Err(CubeValidationError::InvalidPackGeometry(
                "too many distinct tag combinations for tagged_slots collation",
            ));
        }
        // Exact bipartite max-flow check prevents double-counting multi-tagged cards.
        let mut bucket_caps = Vec::with_capacity(signature_buckets.len());
        let mut edges = Vec::new();
        for (bi, (tag_indices, cap)) in signature_buckets.into_iter().enumerate() {
            bucket_caps.push(cap);
            for tj in tag_indices {
                edges.push((bi, tj));
            }
        }
        let max_allocated = max_bipartite_flow(&bucket_caps, &tag_demands, &edges);
        if max_allocated < total_tagged_required {
            return Err(CubeValidationError::OverlappingTaggedSlotsInfeasible {
                allocated: max_allocated,
                required: total_tagged_required,
            });
        }

        let remaining_after_tags = total_cards.saturating_sub(total_tagged_required);
        if remaining_after_tags < fallback_required {
            return Err(CubeValidationError::InsufficientUntaggedCards {
                available: remaining_after_tags,
                required: fallback_required,
            });
        }
    }

    Ok(())
}

/// Export a Cube card list in clean CubeCobra-compatible plain-text format.
#[must_use]
pub fn export_cubecobra_list(entries: &[CubeCardEntry]) -> String {
    let mut lines = Vec::new();
    for entry in entries {
        for _ in 0..entry.quantity {
            lines.push(entry.name.trim().to_owned());
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_commander_cube() -> (Vec<CubeCardEntry>, CubeRules) {
        let mut entries = Vec::new();
        for i in 0..40 {
            entries.push(CubeCardEntry {
                card_id: format!("cmdr-{i}"),
                name: format!("Commander {i}"),
                quantity: 1,
                tags: vec!["commander".to_owned()],
            });
        }
        for i in 0..30 {
            entries.push(CubeCardEntry {
                card_id: format!("land-{i}"),
                name: format!("Dual Land {i}"),
                quantity: 1,
                tags: vec!["land".to_owned()],
            });
        }
        for i in 0..290 {
            entries.push(CubeCardEntry {
                card_id: format!("spell-{i}"),
                name: format!("Spell {i}"),
                quantity: 1,
                tags: vec![],
            });
        }
        let rules = CubeRules {
            draft_method: CubeDraftMethod::BoosterDraft,
            pack_count: 3,
            pack_size: 20,
            picks_per_pass: 2,
            burns_per_pass: 0,
            collation_mode: CubeCollationMode::TaggedSlots,
            collation_slots: Some(vec![
                CubeCollationSlot {
                    tag: Some("commander".to_owned()),
                    count: 3,
                },
                CubeCollationSlot {
                    tag: Some("land".to_owned()),
                    count: 1,
                },
                CubeCollationSlot {
                    tag: None,
                    count: 16,
                },
            ]),
            is_commander_cube: true,
            min_deck_size: 60,
            starting_life: 40,
            unlimited_basic_lands: true,
        };
        (entries, rules)
    }

    #[test]
    fn commander_cube_collation_validates_for_4p_and_rejects_short_pool_for_8p() {
        let (entries, rules) = sample_commander_cube();
        assert!(validate_cube_for_event(&entries, &rules, 4).is_ok());
        assert_eq!(
            validate_cube_for_event(&entries, &rules, 8),
            Err(CubeValidationError::InsufficientCardsForPod {
                actual: 360,
                required: 480,
            })
        );
    }

    #[test]
    fn overlapping_multi_tagged_cards_cannot_be_double_counted() {
        // 24 cards tagged BOTH ["commander", "land"] + 156 untagged = 180 total.
        // 4p * 3 packs = 12 packs; recipe 2 commander + 2 land + 11 fallback needs 48 distinct tagged cards!
        let entries = vec![
            CubeCardEntry {
                card_id: "dual".to_owned(),
                name: "Dryad Arbor Commander".to_owned(),
                quantity: 24,
                tags: vec![
                    "commander".to_owned(),
                    "Commander".to_owned(),
                    "land".to_owned(),
                ],
            },
            CubeCardEntry {
                card_id: "filler".to_owned(),
                name: "Filler".to_owned(),
                quantity: 156,
                tags: vec![],
            },
        ];
        let rules = CubeRules {
            draft_method: CubeDraftMethod::BoosterDraft,
            pack_count: 3,
            pack_size: 15,
            picks_per_pass: 1,
            burns_per_pass: 0,
            collation_mode: CubeCollationMode::TaggedSlots,
            collation_slots: Some(vec![
                CubeCollationSlot {
                    tag: Some("commander".to_owned()),
                    count: 2,
                },
                CubeCollationSlot {
                    tag: Some("land".to_owned()),
                    count: 2,
                },
                CubeCollationSlot {
                    tag: None,
                    count: 11,
                },
            ]),
            is_commander_cube: false,
            min_deck_size: 40,
            starting_life: 20,
            unlimited_basic_lands: true,
        };
        assert_eq!(
            validate_cube_for_event(&entries, &rules, 4),
            Err(CubeValidationError::OverlappingTaggedSlotsInfeasible {
                allocated: 24,
                required: 48,
            })
        );
    }

    #[test]
    fn cube_rules_deserializes_null_collation_slots_from_sql_snapshot() {
        let json = serde_json::json!({
            "draftMethod": "booster_draft",
            "packCount": 3,
            "packSize": 15,
            "picksPerPass": 1,
            "burnsPerPass": 0,
            "collationMode": "random",
            "collationSlots": null,
            "isCommanderCube": false,
            "minDeckSize": 40,
            "startingLife": 20,
            "unlimitedBasicLands": true
        });
        let parsed: CubeRules = serde_json::from_value(json).expect("should parse SQL snapshot");
        assert_eq!(parsed.collation_slots, None);
    }
}
