//! CLI auditing tool for Spellwake's Stage 1 (Oracle Parser v2) + Stage 2 (Rules Engine
//! `v2_lowering` + `Program::validate`) coverage against `CataloguePolicy::canonical()`.
//!
//! Usage:
//! `spellwake-engine-audit --snapshot <cards.jsonl[.gz]> --vocab <creature-vocabulary.input.json> [--bucket engine|collectible|in-game-only] [--dump-failures <jsonl>] [--output <json>]`

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde::{Deserialize, Serialize};
use spellwake_card_programs::catalog_support::{
    evaluate_single_card_support, vocabulary_with_extra_subtypes,
};
use spellwake_content::{BulkMetadata, inventory as build_inventory};
use spellwake_contracts::catalogue_policy::{CardBucket, CataloguePolicy};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_oracle_compiler::Vocabulary as OracleVocabulary;

#[derive(Deserialize)]
struct VocabEntry {
    canonical_label: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum VocabInputFile {
    Members { members: Vec<String> },
    Entries { entries: Vec<VocabEntry> },
}

fn load_creature_vocabulary(path: &Path) -> Result<CreatureTypeVocabulary, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let parsed: VocabInputFile = serde_json::from_str(&raw)
        .map_err(|e| format!("failed to parse {}: {e}", path.display()))?;
    let mut members: Vec<String> = match parsed {
        VocabInputFile::Members { members } => members,
        VocabInputFile::Entries { entries } => {
            entries.into_iter().map(|e| e.canonical_label).collect()
        }
    };
    members.sort();
    members.dedup();
    let base = CreatureTypeVocabulary::new("policy-audit-vocab".to_owned(), [0u8; 32], members)
        .map_err(|e| format!("invalid creature vocabulary: {e:?}"))?;
    Ok(vocabulary_with_extra_subtypes(&base))
}

#[derive(Deserialize)]
struct RawFaceKey {
    #[serde(default)]
    oracle_id: Option<String>,
}

#[derive(Deserialize)]
struct RawCardHeader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    card_faces: Option<Vec<RawFaceKey>>,
    #[serde(default)]
    legalities: BTreeMap<String, String>,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    digital: Option<bool>,
    #[serde(default)]
    games: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuditFilter {
    EngineSupported,
    CollectibleOnly,
    InGameOnly,
}

#[derive(Debug, Clone, Default, Serialize)]
struct StageStats {
    total: usize,
    stage1_parsed: usize,
    stage2_playable: usize,
    stage1_failed: usize,
    stage2_only_failed: usize,
}

impl StageStats {
    fn pct(n: usize, d: usize) -> f64 {
        if d == 0 {
            0.0
        } else {
            (n as f64 / d as f64) * 100.0
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
struct EnginePolicyAuditReport {
    policy_version: String,
    total_printings_scanned: usize,
    unique_cards_by_bucket: BTreeMap<String, usize>,
    overall: StageStats,
    by_bucket: BTreeMap<String, StageStats>,
    by_subcategory: BTreeMap<String, StageStats>,
    top_stage2_blockers: Vec<(String, usize)>,
    top_stage2_only_blockers: Vec<(String, usize)>,
}

fn bucket_rank(bucket: CardBucket) -> u8 {
    match bucket {
        CardBucket::Collectible => 2,
        CardBucket::InGameOnly => 1,
        CardBucket::Excluded => 0,
    }
}

fn bucket_label(bucket: CardBucket) -> &'static str {
    match bucket {
        CardBucket::Collectible => "collectible",
        CardBucket::InGameOnly => "in_game_only",
        CardBucket::Excluded => "excluded",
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

fn classify_header(policy: &CataloguePolicy, raw: &RawCardHeader) -> CardBucket {
    let has_paper = raw
        .games
        .as_ref()
        .is_none_or(|games| games.iter().any(|g| g.eq_ignore_ascii_case("paper")));
    policy.classify_printing_full(
        raw.set.as_deref().unwrap_or(""),
        raw.set_name.as_deref().unwrap_or(""),
        raw.set_type.as_deref(),
        raw.digital.unwrap_or(false),
        has_paper,
        &raw.layout,
        &raw.name,
        raw.type_line.as_deref(),
    )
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
    if let Some(oid) = raw.oracle_id.as_deref()
        && !oid.trim().is_empty()
    {
        return oid.to_owned();
    }
    if let Some(faces) = raw.card_faces.as_ref() {
        let face_oids: Vec<&str> = faces
            .iter()
            .filter_map(|f| f.oracle_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(&first_oid) = face_oids.first() {
            if raw.layout == "reversible_card" && face_oids.iter().all(|oid| *oid == first_oid) {
                return first_oid.to_owned();
            }
            return format!("face-oracle:{first_oid}");
        }
    }
    if !raw.id.trim().is_empty() {
        return format!("id:{}", raw.id);
    }
    format!("seq:{seq}")
}

struct DedupRecord {
    bucket: CardBucket,
    subcategory: &'static str,
    set: Option<String>,
    set_type: Option<String>,
    is_base: bool,
    is_reversible: bool,
    line: String,
}

fn run_audit(
    snapshot: &Path,
    vocab_path: &Path,
    filter: AuditFilter,
    output: Option<&Path>,
    dump_failures: Option<&Path>,
) -> Result<ExitCode, String> {
    let vocabulary = load_creature_vocabulary(vocab_path)?;
    let oracle_vocab = OracleVocabulary::load_from_file(vocab_path)
        .map_err(|e| format!("failed to load oracle vocabulary: {e}"))?;
    let policy = CataloguePolicy::canonical();

    let mut total_printings_scanned = 0usize;
    let mut deduped: BTreeMap<String, DedupRecord> = BTreeMap::new();
    let mut seq = 0usize;

    let mut handle_line = |line: String, line_num: usize| -> Result<(), String> {
        if line.trim().is_empty() {
            return Ok(());
        }
        seq += 1;
        total_printings_scanned += 1;
        let header: RawCardHeader = serde_json::from_str(&line)
            .map_err(|e| format!("malformed JSONL card at line {line_num}: {e}"))?;
        let bucket = classify_header(policy, &header);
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
                } else if is_base != existing.is_base {
                    is_base && !existing.is_base
                } else {
                    !is_reversible && existing.is_reversible
                };
                if replace {
                    *existing = DedupRecord {
                        bucket,
                        subcategory,
                        set: header.set,
                        set_type: header.set_type,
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
                        set: header.set,
                        set_type: header.set_type,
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
    if is_gz {
        let mut child = Command::new("gzip")
            .args(["-dc"])
            .arg(snapshot)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn gzip -dc {}: {e}", snapshot.display()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "gzip child missing stdout".to_string())?;
        let reader = BufReader::new(stdout);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
        let status = child
            .wait()
            .map_err(|e| format!("failed waiting on gzip: {e}"))?;
        if !status.success() {
            return Err(format!("gzip exited with status {status}"));
        }
    } else {
        let file = File::open(snapshot)
            .map_err(|e| format!("failed to open {}: {e}", snapshot.display()))?;
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    }

    let mut unique_cards_by_bucket: BTreeMap<String, usize> = BTreeMap::new();
    let mut selected_meta: Vec<(CardBucket, &'static str, Option<String>, Option<String>)> =
        Vec::new();
    let mut jsonl_buf = String::new();

    for rec in deduped.into_values() {
        *unique_cards_by_bucket
            .entry(bucket_label(rec.bucket).to_owned())
            .or_insert(0) += 1;
        let include = match filter {
            AuditFilter::EngineSupported => rec.bucket.is_engine_supported(),
            AuditFilter::CollectibleOnly => rec.bucket == CardBucket::Collectible,
            AuditFilter::InGameOnly => rec.bucket == CardBucket::InGameOnly,
        };
        if include {
            jsonl_buf.push_str(&rec.line);
            jsonl_buf.push('\n');
            selected_meta.push((rec.bucket, rec.subcategory, rec.set, rec.set_type));
        }
    }

    let metadata = BulkMetadata {
        object: "bulk_data".to_owned(),
        id: "policy-audit-snapshot".to_owned(),
        kind: "oracle_cards".to_owned(),
        updated_at: "2026-12-04T00:00:00Z".to_owned(),
        jsonl_download_uri: "https://data.scryfall.io/oracle-cards/policy-audit.jsonl.gz"
            .to_owned(),
        compressed_size: jsonl_buf.len().max(1) as u64,
    };
    let inventory = build_inventory(Cursor::new(jsonl_buf.as_bytes()), metadata, "0".repeat(64))
        .map_err(|e| format!("failed to build inventory from deduplicated snapshot: {e}"))?;

    let mut failure_writer = match dump_failures {
        Some(p) => {
            let f =
                File::create(p).map_err(|e| format!("failed to create {}: {e}", p.display()))?;
            Some(BufWriter::new(f))
        }
        None => None,
    };

    let mut overall = StageStats::default();
    let mut by_bucket: BTreeMap<String, StageStats> = BTreeMap::new();
    let mut by_subcategory: BTreeMap<String, StageStats> = BTreeMap::new();
    let mut all_blockers: BTreeMap<String, usize> = BTreeMap::new();
    let mut stage2_only_blockers: BTreeMap<String, usize> = BTreeMap::new();
    let mut nonland_names = None;

    for (card, (bucket, subcat, set, set_type)) in inventory.cards.iter().zip(selected_meta) {
        let verdict = evaluate_single_card_support(
            card,
            &inventory,
            &vocabulary,
            &oracle_vocab,
            &mut nonland_names,
        );

        let record_stats = |stats: &mut StageStats| {
            stats.total += 1;
            if verdict.stage1_parsed {
                stats.stage1_parsed += 1;
            } else {
                stats.stage1_failed += 1;
            }
            if verdict.stage2_playable {
                stats.stage2_playable += 1;
            } else if verdict.stage1_parsed {
                stats.stage2_only_failed += 1;
            }
        };

        record_stats(&mut overall);
        record_stats(
            by_bucket
                .entry(bucket_label(bucket).to_owned())
                .or_default(),
        );
        record_stats(by_subcategory.entry(subcat.to_owned()).or_default());

        if !verdict.stage2_playable {
            let reason = verdict
                .blocker_reason
                .clone()
                .unwrap_or_else(|| "unknown-blocker".to_owned());
            *all_blockers.entry(reason.clone()).or_insert(0) += 1;
            if verdict.stage1_parsed {
                *stage2_only_blockers.entry(reason.clone()).or_insert(0) += 1;
            }
            if let Some(ref mut w) = failure_writer {
                let rec = serde_json::json!({
                    "name": card.name,
                    "oracle_id": card.oracle_id,
                    "bucket": bucket_label(bucket),
                    "subcategory": subcat,
                    "set": set,
                    "set_type": set_type,
                    "layout": card.layout,
                    "stage1_parsed": verdict.stage1_parsed,
                    "stage2_playable": verdict.stage2_playable,
                    "blocker_reason": reason,
                });
                let _ = serde_json::to_writer(&mut *w, &rec);
                let _ = w.write_all(b"\n");
            }
        }
    }

    if let Some(ref mut w) = failure_writer {
        let _ = w.flush();
    }

    let mut top_stage2_blockers: Vec<(String, usize)> = all_blockers.into_iter().collect();
    top_stage2_blockers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut top_stage2_only_blockers: Vec<(String, usize)> =
        stage2_only_blockers.into_iter().collect();
    top_stage2_only_blockers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    println!(
        "Canonical policy ({}) engine audit: {} printings -> {} unique cards (collectible={}, in_game_only={}, excluded={})",
        policy.version,
        total_printings_scanned,
        unique_cards_by_bucket.values().sum::<usize>(),
        unique_cards_by_bucket
            .get("collectible")
            .copied()
            .unwrap_or(0),
        unique_cards_by_bucket
            .get("in_game_only")
            .copied()
            .unwrap_or(0),
        unique_cards_by_bucket.get("excluded").copied().unwrap_or(0),
    );
    println!(
        "Overall Engine-Supported: Stage1={}/{} ({:.2}%) | Stage2={}/{} ({:.2}%) | Stage2-only delta={}",
        overall.stage1_parsed,
        overall.total,
        StageStats::pct(overall.stage1_parsed, overall.total),
        overall.stage2_playable,
        overall.total,
        StageStats::pct(overall.stage2_playable, overall.total),
        overall.stage2_only_failed,
    );
    println!("By canonical bucket:");
    for (bucket, stats) in &by_bucket {
        println!(
            "  {:<15} S1={:>6}/{:<6} ({:>6.2}%) | S2={:>6}/{:<6} ({:>6.2}%) | S2-only-gap={}",
            bucket,
            stats.stage1_parsed,
            stats.total,
            StageStats::pct(stats.stage1_parsed, stats.total),
            stats.stage2_playable,
            stats.total,
            StageStats::pct(stats.stage2_playable, stats.total),
            stats.stage2_only_failed,
        );
    }
    println!("By subcategory:");
    for (subcat, stats) in &by_subcategory {
        println!(
            "  {:<40} S1={:>6}/{:<6} ({:>6.2}%) | S2={:>6}/{:<6} ({:>6.2}%) | S2-only-gap={}",
            subcat,
            stats.stage1_parsed,
            stats.total,
            StageStats::pct(stats.stage1_parsed, stats.total),
            stats.stage2_playable,
            stats.total,
            StageStats::pct(stats.stage2_playable, stats.total),
            stats.stage2_only_failed,
        );
    }
    println!("Top Stage 2 blockers (among Stage1-parsed cards):");
    for (reason, count) in top_stage2_only_blockers.iter().take(30) {
        println!("  {count:>5}  {reason}");
    }

    if let Some(out_path) = output {
        let report = EnginePolicyAuditReport {
            policy_version: policy.version.clone(),
            total_printings_scanned,
            unique_cards_by_bucket,
            overall,
            by_bucket,
            by_subcategory,
            top_stage2_blockers,
            top_stage2_only_blockers,
        };
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed to serialize report: {e}"))?;
        std::fs::write(out_path, json)
            .map_err(|e| format!("failed to write {}: {e}", out_path.display()))?;
    }

    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut snapshot: Option<PathBuf> = None;
    let mut vocab: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut dump_failures: Option<PathBuf> = None;
    let mut filter = AuditFilter::EngineSupported;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--snapshot" if i + 1 < args.len() => {
                snapshot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--vocab" if i + 1 < args.len() => {
                vocab = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--output" if i + 1 < args.len() => {
                output = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--dump-failures" if i + 1 < args.len() => {
                dump_failures = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--bucket" if i + 1 < args.len() => {
                filter = match args[i + 1].as_str() {
                    "engine" => AuditFilter::EngineSupported,
                    "collectible" => AuditFilter::CollectibleOnly,
                    "in-game-only" | "in_game_only" => AuditFilter::InGameOnly,
                    other => {
                        eprintln!("Unknown --bucket value '{other}'");
                        return ExitCode::FAILURE;
                    }
                };
                i += 2;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                return ExitCode::FAILURE;
            }
        }
    }

    let (Some(snap), Some(voc)) = (snapshot, vocab) else {
        eprintln!(
            "Usage: spellwake-engine-audit --snapshot <cards.jsonl[.gz]> --vocab <vocab.json> [--bucket engine|collectible|in-game-only] [--output <json>] [--dump-failures <jsonl>]"
        );
        return ExitCode::FAILURE;
    };

    std::thread::Builder::new()
        .name("spellwake-engine-audit".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            match run_audit(
                &snap,
                &voc,
                filter,
                output.as_deref(),
                dump_failures.as_deref(),
            ) {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("Error: {err}");
                    ExitCode::FAILURE
                }
            }
        })
        .expect("spawn engine audit thread")
        .join()
        .expect("engine audit thread panicked")
}
