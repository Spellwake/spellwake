//! Canonical audit input shared by the live engine and application projection checks.
use flate2::read::MultiGzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use spellwake_content::{
    BulkMetadata, CardBucket, CataloguePolicy, Inventory, inventory as build_inventory,
};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Cursor},
    path::Path,
};

#[derive(Deserialize)]
struct RawCardFace {
    #[serde(default)]
    oracle_id: Option<String>,
}

#[derive(Deserialize)]
struct RawCardHeader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    digital: Option<bool>,
    #[serde(default)]
    games: Option<Vec<String>>,
    #[serde(default)]
    legalities: BTreeMap<String, String>,
    #[serde(default)]
    card_faces: Option<Vec<RawCardFace>>,
}

struct DedupRecord {
    bucket: CardBucket,
    subcategory: &'static str,
    printing: (Option<String>, Option<String>),
    is_direct_paper: bool,
    is_base: bool,
    is_reversible: bool,
    line: String,
}

fn bucket_rank(bucket: CardBucket) -> u8 {
    match bucket {
        CardBucket::Collectible => 2,
        CardBucket::InGameOnly => 1,
        CardBucket::Excluded => 0,
    }
}

fn is_ordinary_base_format(legalities: &BTreeMap<String, String>) -> bool {
    CataloguePolicy::canonical().base_formats.iter().any(|fmt| {
        matches!(
            legalities.get(fmt.as_str()).map(String::as_str),
            Some("legal" | "restricted")
        )
    })
}

fn classify_header(policy: &CataloguePolicy, raw: &RawCardHeader) -> (CardBucket, bool) {
    let has_paper = raw
        .games
        .as_ref()
        .is_none_or(|games| games.iter().any(|g| g.eq_ignore_ascii_case("paper")));
    let has_paper_legality = CataloguePolicy::has_paper_format_legality(
        raw.legalities
            .iter()
            .map(|(fmt, status)| (fmt.as_str(), status.as_str())),
    );
    let direct = policy.classify_printing_full(
        raw.set.as_deref().unwrap_or(""),
        raw.set_name.as_deref().unwrap_or(""),
        raw.set_type.as_deref(),
        raw.digital.unwrap_or(false),
        has_paper,
        &raw.layout,
        &raw.name,
        raw.type_line.as_deref(),
    );
    let bucket = policy.classify_oracle_representative(
        raw.set.as_deref().unwrap_or(""),
        raw.set_name.as_deref().unwrap_or(""),
        raw.set_type.as_deref(),
        raw.digital.unwrap_or(false),
        has_paper,
        &raw.layout,
        &raw.name,
        raw.type_line.as_deref(),
        has_paper_legality,
    );
    (bucket, direct.is_engine_supported())
}

fn classify_subcategory(
    policy: &CataloguePolicy,
    bucket: CardBucket,
    raw: &RawCardHeader,
) -> &'static str {
    let set_code = raw.set.as_deref().unwrap_or("").trim();
    let layout = raw.layout.trim();
    let contains_ci =
        |list: &[String], needle: &str| list.iter().any(|entry| entry.eq_ignore_ascii_case(needle));

    match bucket {
        CardBucket::Collectible => {
            if contains_ci(&policy.sticker_sheet_set_codes, set_code) {
                "collectible:sticker_sheets"
            } else if contains_ci(&policy.playtest_set_codes, set_code) {
                "collectible:playtest"
            } else if contains_ci(&policy.official_un_set_codes, set_code) {
                "collectible:un_sets"
            } else if contains_ci(&policy.included_collector_memorabilia_set_codes, set_code) {
                "collectible:collector_memorabilia"
            } else if is_ordinary_base_format(&raw.legalities) {
                "collectible:black_border_base_formats"
            } else {
                "collectible:black_border_other_or_banned"
            }
        }
        CardBucket::InGameOnly => {
            let g = &policy.in_game_only;
            if contains_ci(&g.planechase_layouts, layout)
                || contains_ci(&g.planechase_set_codes, set_code)
                || raw
                    .set_type
                    .as_deref()
                    .is_some_and(|st| contains_ci(&g.planechase_set_types, st))
            {
                "in_game_only:planechase"
            } else if contains_ci(&g.archenemy_layouts, layout)
                || contains_ci(&g.archenemy_set_codes, set_code)
                || raw
                    .set_type
                    .as_deref()
                    .is_some_and(|st| contains_ci(&g.archenemy_set_types, st))
            {
                "in_game_only:archenemy"
            } else if contains_ci(&g.pve_challenge_set_codes, set_code) {
                "in_game_only:pve_challenge"
            } else if layout.eq_ignore_ascii_case("emblem") {
                "in_game_only:emblem"
            } else if contains_ci(&g.token_and_emblem_layouts, layout)
                || raw
                    .set_type
                    .as_deref()
                    .is_some_and(|st| contains_ci(&g.token_set_types, st))
            {
                "in_game_only:token"
            } else {
                "in_game_only:other"
            }
        }
        CardBucket::Excluded => "excluded",
    }
}

fn canonical_card_key(raw: &RawCardHeader, seq: usize) -> String {
    spellwake_contracts::catalogue_policy::audit_card_key(
        raw.oracle_id.as_deref(),
        &raw.layout,
        raw.card_faces
            .iter()
            .flatten()
            .filter_map(|face| face.oracle_id.as_deref()),
        &raw.id,
        seq,
    )
}

/// Results are ordered by canonical identity, independent of the number of workers.
pub struct Corpus {
    pub inventory: Inventory,
    pub subcategories: Vec<&'static str>,
    pub printings: Vec<(Option<String>, Option<String>)>,
    pub source_rows: usize,
    pub excluded_identities: usize,
}

/// Read JSONL or concatenated gzip members. Select a paper printing whenever one exists.
/// # Errors
/// Reject malformed, unreadable, empty or inconsistent inventories.
pub fn load(snapshot: &Path) -> Result<Corpus, String> {
    let policy = CataloguePolicy::canonical();

    let mut deduped: BTreeMap<String, DedupRecord> = BTreeMap::new();
    let mut seq = 0usize;
    let mut handle_line = |line: String, line_num: usize| -> Result<(), String> {
        if line.trim().is_empty() {
            return Ok(());
        }
        seq += 1;
        let header: RawCardHeader = serde_json::from_str(&line)
            .map_err(|e| format!("malformed JSONL at line {line_num}: {e}"))?;
        let (bucket, is_direct_paper) = classify_header(policy, &header);
        let is_base = is_ordinary_base_format(&header.legalities);
        let is_reversible = header.layout == "reversible_card";
        let key = canonical_card_key(&header, seq);
        let subcategory = classify_subcategory(policy, bucket, &header);
        match deduped.get_mut(&key) {
            Some(existing) => {
                let new_rank = bucket_rank(bucket);
                let old_rank = bucket_rank(existing.bucket);
                let replace = if new_rank != old_rank {
                    new_rank > old_rank
                } else if is_direct_paper != existing.is_direct_paper {
                    is_direct_paper && !existing.is_direct_paper
                } else if is_base != existing.is_base {
                    is_base && !existing.is_base
                } else {
                    !is_reversible && existing.is_reversible
                };
                if replace {
                    *existing = DedupRecord {
                        bucket,
                        subcategory,
                        printing: (header.set, header.set_type),
                        is_direct_paper,
                        is_base,
                        is_reversible,
                        line,
                    };
                }
            }
            None => {
                deduped.insert(
                    key,
                    DedupRecord {
                        bucket,
                        subcategory,
                        printing: (header.set, header.set_type),
                        is_direct_paper,
                        is_base,
                        is_reversible,
                        line,
                    },
                );
            }
        }
        Ok(())
    };

    let is_gz = snapshot
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let bytes = std::fs::read(snapshot).map_err(|e| format!("{}: {e}", snapshot.display()))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let compressed_size = bytes.len() as u64;
    let file = Cursor::new(bytes);
    if is_gz {
        let reader = BufReader::new(MultiGzDecoder::new(file));
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    } else {
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    }

    let unique = deduped.len();
    let mut jsonl_buf = String::new();
    let mut printings = Vec::new();
    let mut subcats: Vec<&'static str> = Vec::new();
    for rec in deduped.into_values() {
        if !rec.bucket.is_engine_supported() {
            continue;
        }
        jsonl_buf.push_str(&rec.line);
        jsonl_buf.push('\n');
        printings.push(rec.printing);
        subcats.push(rec.subcategory);
    }

    let metadata = BulkMetadata {
        object: "bulk_data".to_owned(),
        id: "live-audit-snapshot".to_owned(),
        kind: "oracle_cards".to_owned(),
        updated_at: "derived-audit-input".to_owned(),
        jsonl_download_uri: "https://data.scryfall.io/oracle-cards/live-audit.jsonl.gz".to_owned(),
        compressed_size,
    };
    let inventory = build_inventory(Cursor::new(jsonl_buf.as_bytes()), metadata, digest)
        .map_err(|e| format!("build_inventory failed: {e}"))?;

    if inventory.cards.is_empty()
        || inventory.policy_bucket_summary().engine_supported != subcats.len()
        || inventory.cards.len() != subcats.len()
    {
        return Err("empty or inconsistent policy-selected audit inventory".into());
    }
    Ok(Corpus {
        excluded_identities: unique - subcats.len(),
        inventory,
        subcategories: subcats,
        printings,
        source_rows: seq,
    })
}

use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs, io,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Resume complete chunks only when the exact executable, inputs, options and
/// ordered selection match. A checkpoint is published only after every row ran.
pub fn run<T, F, W>(
    out: &Path,
    inputs: &impl Serialize,
    indices: &[usize],
    threads: usize,
    worker: F,
) -> io::Result<Vec<T>>
where
    T: Send + Serialize + DeserializeOwned,
    F: Fn() -> W + Sync,
    W: FnMut(usize) -> T,
{
    if threads == 0 || indices.is_empty() {
        return Err(io::Error::other(
            "audit requires workers and a nonempty selection",
        ));
    }
    let mut hash = Sha256::new();
    io::copy(
        &mut std::fs::File::open(std::env::current_exe()?)?,
        &mut hash,
    )?;
    serde_json::to_writer(&mut hash, &(inputs, indices))?;
    let root = out
        .join("checkpoints")
        .join(format!("{:x}", hash.finalize()));
    fs::create_dir_all(&root)?;
    // Small work units limit lost work and keep slower cards from stranding other workers.
    const CHUNK: usize = 32;
    let cursor = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    let count = indices.len();
    let mut parts = std::thread::scope(|scope| -> io::Result<Vec<(usize, Vec<T>)>> {
        let mut handles = Vec::new();
        for _ in 0..threads.min(count.div_ceil(CHUNK)) {
            handles.push(
                std::thread::Builder::new()
                    .stack_size(64 * 1024 * 1024)
                    .spawn_scoped(scope, || -> io::Result<_> {
                        let mut audit = worker();
                        let mut parts = Vec::new();
                        loop {
                            let start = cursor.fetch_add(CHUNK, Ordering::Relaxed);
                            if start >= count {
                                break;
                            }
                            let chunk = &indices[start..count.min(start + CHUNK)];
                            let file = root.join(format!("{start}.json"));
                            let rows: Vec<T> = if file.try_exists()? {
                                let (saved, rows): (Vec<usize>, Vec<T>) =
                                    serde_json::from_slice(&fs::read(&file)?)?;
                                if saved != chunk || rows.len() != chunk.len() {
                                    return Err(io::Error::other("incomplete audit checkpoint"));
                                }
                                rows
                            } else {
                                let rows: Vec<_> = chunk.iter().copied().map(&mut audit).collect();
                                let tmp =
                                    file.with_extension(format!("{}.tmp", std::process::id()));
                                fs::write(&tmp, serde_json::to_vec(&(chunk, &rows))?)?;
                                fs::rename(tmp, file)?;
                                rows
                            };
                            parts.push((start, rows));
                            let n =
                                completed.fetch_add(chunk.len(), Ordering::Relaxed) + chunk.len();
                            if n == count || n.is_multiple_of(512) || n == chunk.len() {
                                eprintln!("Completed {n}/{count} cards");
                            }
                        }
                        Ok(parts)
                    })?,
            );
        }
        let mut parts = Vec::new();
        for h in handles {
            parts.extend(
                h.join()
                    .map_err(|_| io::Error::other("audit worker panicked"))??,
            );
        }
        Ok(parts)
    })?;
    parts.sort_unstable_by_key(|(start, _)| *start);
    Ok(parts.into_iter().flat_map(|(_, rows)| rows).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_retains_order_and_invalidates_changed_inputs() {
        let dir = std::env::temp_dir().join(format!("audit-resume-{}", std::process::id()));
        let selected: Vec<_> = (0..120).rev().collect();
        let run_once = |key, delta| run(&dir, &key, &selected, 3, || |i| i + delta).unwrap();
        assert_eq!(run_once("first", 0), selected);
        assert_eq!(run_once("first", 1), selected);
        assert_eq!(run_once("changed", 1)[0], selected[0] + 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn named_card_survives_a_distinct_token_identity_in_either_order() {
        let path =
            std::env::temp_dir().join(format!("audit-collision-{}.jsonl", std::process::id()));
        let vocabulary = spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
            "name-fixture".to_owned(),
            [0; 32],
            vec!["Human".to_owned()],
        )
        .unwrap();
        let first = "00000000-0000-0000-0000-000000000001";
        let last = "ffffffff-ffff-ffff-ffff-ffffffffffff";
        for (physical, token) in [(first, last), (last, first)] {
            let line = |key: &str, layout: &str, ty: &str, cost: &str| {
                serde_json::json!({
                    "object":"card", "name":"Shared Face", "id":key, "oracle_id":key,
                    "layout":layout, "type_line":ty, "mana_cost":cost, "oracle_text":"",
                    "power":"1", "toughness":"1", "games":["paper"],
                    "digital":false, "legalities":{}, "set":"tst", "set_name":"Test"
                })
                .to_string()
            };
            fs::write(
                &path,
                [
                    line(physical, "normal", "Creature — Human", "{G}"),
                    line(token, "token", "Token Creature — Human", ""),
                ]
                .join("\n"),
            )
            .unwrap();
            let corpus = load(&path).unwrap();
            let registry =
                crate::Registry::from_dynamic_inventory(&corpus.inventory, &vocabulary).unwrap();
            let parallel =
                crate::Registry::compile_dynamic_inventory(&corpus.inventory, &vocabulary, 2)
                    .unwrap();
            assert_eq!(
                serde_json::to_vec(registry.coverage()).unwrap(),
                serde_json::to_vec(parallel.coverage()).unwrap()
            );
            for (id, bound) in &registry.bindings {
                assert_eq!(bound.program(), parallel.resolve(id).unwrap().program());
            }
            let get = |id: &str| {
                registry
                    .resolve(&crate::OracleId::try_from(id.to_owned()).unwrap())
                    .unwrap()
                    .program()
            };
            assert_ne!(get(physical), get(token));
            assert_eq!(
                registry.conjure_catalog()["shared face"].as_ref(),
                get(physical)
            );
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn named_card_catalogue_binds_each_modal_face_without_inventing_an_identity() {
        let path = std::env::temp_dir().join(format!("audit-faces-{}.jsonl", std::process::id()));
        let vocabulary = spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
            "named-faces".to_owned(),
            [0; 32],
            vec!["Bird".to_owned(), "Human".to_owned()],
        )
        .unwrap();
        let key = "00000000-0000-0000-0000-000000000002";
        let row = serde_json::json!({
            "object":"card","name":"Guide // Raven","id":key,"oracle_id":key,
            "layout":"modal_dfc","type_line":"Creature — Human // Legendary Creature — Bird",
            "card_faces":[
                {"name":"Guide","type_line":"Creature — Human","mana_cost":"{4}{U}","power":"4","toughness":"4","oracle_text":""},
                {"name":"Raven","type_line":"Legendary Creature — Bird","mana_cost":"{1}{U}","power":"2","toughness":"3","oracle_text":"Flying"}
            ],
            "games":["paper"],"digital":false,"legalities":{},"set":"tst","set_name":"Test"
        });
        fs::write(&path, row.to_string()).unwrap();
        let corpus = load(&path).unwrap();
        fs::remove_file(path).unwrap();
        let registry =
            crate::Registry::from_dynamic_inventory(&corpus.inventory, &vocabulary).unwrap();
        let primary = registry
            .resolve(&crate::OracleId::try_from(key.to_owned()).unwrap())
            .unwrap()
            .program();
        let catalog = registry.conjure_catalog();
        assert_eq!(catalog["guide"].as_ref(), primary);
        assert_eq!(
            catalog["raven"].as_ref(),
            primary.modal_back.as_deref().unwrap()
        );
        assert!(!catalog["guide"].same_printed_mana_cost(&catalog["raven"]));
        assert!(!catalog.contains_key("guide // raven"));
        assert_eq!(registry.coverage().cards.len(), 1);
        let names = crate::card_name_vocabulary(&corpus.inventory.cards);
        assert!(names.permits("Guide", false));
        assert!(names.permits("Raven", false));
        assert!(!names.permits("Guide // Raven", false));
    }

    #[test]
    fn catalogue_growth_includes_supplements_and_prefers_eligible_printings() {
        let path = std::env::temp_dir().join(format!("audit-rows-{}.jsonl", std::process::id()));
        let row = |id: &str, oid: &str, layout: &str, digital: bool| {
            serde_json::json!({
                "object":"card","name":id,"id":id,"oracle_id":oid,"layout":layout,
                "games":["paper"],"digital":digital,"legalities":{},"set":"tst","set_name":"Test"
            })
            .to_string()
        };
        let first = row("first", "a", "normal", false);
        fs::write(&path, &first).unwrap();
        assert_eq!(load(&path).unwrap().inventory.cards.len(), 1);
        let added = ["planar", "scheme", "emblem", "token"];
        let mut lines = vec![
            first,
            row("other", "a", "normal", false),
            row("digital", "b", "normal", true),
        ];
        lines.extend(added.iter().map(|name| row(name, name, name, false)));
        lines.push(row("hidden", "planar", "planar", true));
        fs::write(&path, lines.join("\n")).unwrap();
        let corpus = load(&path).unwrap();
        assert_eq!(corpus.inventory.cards.len(), 1 + added.len());
        assert_eq!(corpus.excluded_identities, 1);
        assert_eq!(
            corpus.inventory.policy_bucket_summary().in_game_only,
            added.len()
        );
        let vocabulary = spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
            "audit-fixture".to_owned(),
            [0; 32],
            vec!["Human".to_owned()],
        )
        .unwrap();
        let registry =
            crate::Registry::from_dynamic_inventory(&corpus.inventory, &vocabulary).unwrap();
        let coverage = registry.coverage();
        assert_eq!(coverage.required_records, corpus.inventory.cards.len());
        assert_eq!(
            coverage.cards.iter().filter(|card| card.required).count(),
            coverage.required_records
        );
        assert_eq!(
            coverage.required_partial_bindings + coverage.required_without_binding,
            coverage.required_records
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn paper_legal_cards_with_digital_or_excluded_representative_enter_denominator() {
        let path =
            std::env::temp_dir().join(format!("audit-digital-rep-{}.jsonl", std::process::id()));
        let lotus_vma = serde_json::json!({
            "object": "card",
            "id": "lotus-vma",
            "oracle_id": "oracle-lotus",
            "name": "Black Lotus",
            "layout": "normal",
            "type_line": "Artifact",
            "oracle_text": "{T}, Sacrifice Black Lotus: Add three mana of any one color.",
            "games": ["mtgo"],
            "digital": true,
            "legalities": { "vintage": "restricted", "commander": "banned" },
            "set": "vma",
            "set_name": "Vintage Masters",
            "set_type": "masters"
        });
        let recall_ovnt = serde_json::json!({
            "object": "card",
            "id": "recall-ovnt",
            "oracle_id": "oracle-recall",
            "name": "Uncompilable Trophy Classic",
            "layout": "normal",
            "type_line": "Instant",
            "oracle_text": "Synthesize a nonexistent rules clause that fails compilation.",
            "games": ["paper"],
            "digital": false,
            "legalities": { "vintage": "restricted" },
            "set": "ovnt",
            "set_name": "Vintage Championship",
            "set_type": "memorabilia"
        });
        let alchemy_only = serde_json::json!({
            "object": "card",
            "id": "alch-1",
            "oracle_id": "oracle-alchemy",
            "name": "A-Digital Only",
            "layout": "normal",
            "type_line": "Creature — Human",
            "games": ["arena"],
            "digital": true,
            "legalities": { "alchemy": "legal", "historic": "legal", "vintage": "not_legal" },
            "set": "ymkm",
            "set_name": "Alchemy: MKM",
            "set_type": "alchemy"
        });

        // Oracle-only feed where the sole representative printing is digital (`vma`) or
        // excluded memorabilia (`ovnt`): both paper-legal identities MUST enter the denominator
        // even when compilation fails, while the true Alchemy card stays excluded.
        fs::write(
            &path,
            [
                lotus_vma.to_string(),
                recall_ovnt.to_string(),
                alchemy_only.to_string(),
            ]
            .join("\n"),
        )
        .unwrap();
        let corpus = load(&path).unwrap();
        assert_eq!(corpus.inventory.cards.len(), 2);
        assert_eq!(corpus.excluded_identities, 1);
        assert_eq!(corpus.inventory.policy_bucket_summary().collectible, 2);

        // When a combined snapshot also includes the physical paper printing (`lea`),
        // deduplication keeps 1 identity per oracle and prefers the physical paper printing.
        let lotus_lea = serde_json::json!({
            "object": "card",
            "id": "lotus-lea",
            "oracle_id": "oracle-lotus",
            "name": "Black Lotus",
            "layout": "normal",
            "type_line": "Artifact",
            "oracle_text": "{T}, Sacrifice Black Lotus: Add three mana of any one color.",
            "games": ["paper"],
            "digital": false,
            "legalities": { "vintage": "restricted", "commander": "banned" },
            "set": "lea",
            "set_name": "Limited Edition Alpha",
            "set_type": "core"
        });
        fs::write(
            &path,
            [
                lotus_vma.to_string(),
                lotus_lea.to_string(),
                recall_ovnt.to_string(),
                alchemy_only.to_string(),
            ]
            .join("\n"),
        )
        .unwrap();
        let combined = load(&path).unwrap();
        assert_eq!(combined.inventory.cards.len(), 2);
        assert_eq!(combined.excluded_identities, 1);
        let lotus_idx = combined
            .inventory
            .cards
            .iter()
            .position(|c| c.oracle_id.as_deref() == Some("oracle-lotus"))
            .unwrap();
        assert_eq!(combined.printings[lotus_idx].0.as_deref(), Some("lea"));

        fs::remove_file(path).unwrap();
    }
}
