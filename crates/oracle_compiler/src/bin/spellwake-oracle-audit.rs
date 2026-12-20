//! CLI auditing tool for Spellwake's Stage 1 Compositional Oracle Parser (`v2`).
//!
//! Subcommands:
//! - `audit-v2-corpus --snapshot <cards.jsonl[.gz]> --vocab <vocab.json> [--bucket engine|collectible|in-game-only] [--base-formats-only] [--all-cards] [--no-dedup] [--output <json>] [--dump-failures <jsonl>]`
//! - `audit-corpus` (alias for `audit-v2-corpus`)
//! - `inspect --vocab <vocab.json> --name <name> --type-line <tl> --oracle-text <text>`

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde::{Deserialize, Serialize};
use spellwake_contracts::catalogue_policy::{CardBucket, CataloguePolicy};
use spellwake_contracts::digital_tabletop_errata;
use spellwake_oracle_compiler::v2::{V2CorpusSummary, compile_card_v2};
use spellwake_oracle_compiler::{CardInput, FaceInput, Vocabulary};

#[derive(Deserialize)]
struct RawFace {
    name: String,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
}

#[derive(Deserialize)]
struct RawCard {
    #[serde(default)]
    id: String,
    #[serde(default)]
    oracle_id: Option<String>,
    name: String,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default, alias = "faces")]
    card_faces: Option<Vec<RawFace>>,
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
    /// Canonical `CataloguePolicy`: `Collectible` + `InGameOnly` (`is_engine_supported()`).
    EngineSupported,
    /// Canonical `CataloguePolicy`: `Collectible` only.
    CollectibleOnly,
    /// Canonical `CataloguePolicy`: `InGameOnly` only.
    InGameOnly,
    /// Legacy 6-base-format filter (commander, standard, pioneer, modern, legacy, vintage).
    BaseFormatsOnly,
    /// Every record in the snapshot regardless of policy.
    AllCards,
}

#[derive(Debug, Clone, Default, Serialize)]
struct BucketStats {
    total: usize,
    compiled: usize,
    failed: usize,
}

impl BucketStats {
    fn pct(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.compiled as f64 / self.total as f64) * 100.0
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
struct PolicyAuditReport {
    policy_version: String,
    total_printings_scanned: usize,
    printings_by_bucket: BTreeMap<String, usize>,
    unique_cards_by_bucket: BTreeMap<String, usize>,
    summary: V2CorpusSummary,
    by_bucket: BTreeMap<String, BucketStats>,
    by_subcategory: BTreeMap<String, BucketStats>,
}

fn is_ordinary_base_format(legalities: &BTreeMap<String, String>) -> bool {
    CataloguePolicy::canonical().base_formats.iter().any(|fmt| {
        matches!(
            legalities.get(fmt.as_str()).map(String::as_str),
            Some("legal" | "restricted")
        )
    })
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

fn classify_raw_card(policy: &CataloguePolicy, raw: &RawCard) -> (CardBucket, bool) {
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
    raw: &RawCard,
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

fn canonical_card_key(raw: &RawCard, seq: usize) -> String {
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

fn matches_filter(filter: AuditFilter, bucket: CardBucket, raw: &RawCard) -> bool {
    match filter {
        AuditFilter::EngineSupported => bucket.is_engine_supported(),
        AuditFilter::CollectibleOnly => bucket == CardBucket::Collectible,
        AuditFilter::InGameOnly => bucket == CardBucket::InGameOnly,
        AuditFilter::BaseFormatsOnly => {
            raw.legalities.is_empty() || is_ordinary_base_format(&raw.legalities)
        }
        AuditFilter::AllCards => true,
    }
}

fn run_v2_corpus_audit(
    snapshot: &Path,
    vocab_path: &Path,
    output: Option<&Path>,
    dump_failures: Option<&Path>,
    filter: AuditFilter,
    dedup_oracle: bool,
) -> Result<ExitCode, String> {
    let vocab = Vocabulary::load_from_file(vocab_path).map_err(|e| {
        format!(
            "failed to load creature vocabulary {}: {e}",
            vocab_path.display()
        )
    })?;
    let policy = CataloguePolicy::canonical();
    let mut report = PolicyAuditReport {
        policy_version: policy.version.clone(),
        ..PolicyAuditReport::default()
    };

    let mut deduped: BTreeMap<String, (CardBucket, bool, RawCard)> = BTreeMap::new();
    let mut undeduped: Vec<(CardBucket, RawCard)> = Vec::new();
    let mut seq = 0usize;

    let mut ingest_raw = |raw: RawCard| {
        seq += 1;
        report.total_printings_scanned += 1;
        let (bucket, is_direct_paper) = classify_raw_card(policy, &raw);
        *report
            .printings_by_bucket
            .entry(bucket_label(bucket).to_owned())
            .or_insert(0) += 1;
        if dedup_oracle {
            let key = canonical_card_key(&raw, seq);
            match deduped.get_mut(&key) {
                Some((existing_bucket, existing_direct, existing_card)) => {
                    // Prefer higher-priority bucket (Collectible > InGameOnly > Excluded).
                    // Within the same bucket, prefer a genuine paper printing over a digital/
                    // excluded representative, then base-format legality, then non-reversible.
                    let new_rank = bucket_rank(bucket);
                    let old_rank = bucket_rank(*existing_bucket);
                    let replace = if new_rank != old_rank {
                        new_rank > old_rank
                    } else if is_direct_paper != *existing_direct {
                        is_direct_paper && !*existing_direct
                    } else {
                        let old_base = is_ordinary_base_format(&existing_card.legalities);
                        let new_base = is_ordinary_base_format(&raw.legalities);
                        if new_base != old_base {
                            new_base
                        } else {
                            raw.layout != "reversible_card"
                                && existing_card.layout == "reversible_card"
                        }
                    };
                    if replace {
                        *existing_bucket = bucket;
                        *existing_direct = is_direct_paper;
                        *existing_card = raw;
                    }
                }
                None => {
                    deduped.insert(key, (bucket, is_direct_paper, raw));
                }
            }
        } else {
            undeduped.push((bucket, raw));
        }
    };

    let mut handle_line = |line: &str, line_num: usize| -> Result<(), String> {
        if line.trim().is_empty() {
            return Ok(());
        }
        let raw = serde_json::from_str::<RawCard>(line)
            .map_err(|e| format!("malformed JSONL card at line {line_num}: {e}"))?;
        ingest_raw(raw);
        Ok(())
    };

    let is_gz = snapshot
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let is_json_array = snapshot
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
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
            handle_line(&line, idx + 1)?;
        }
        let status = child
            .wait()
            .map_err(|e| format!("failed waiting on gzip: {e}"))?;
        if !status.success() {
            return Err(format!("gzip exited with status {status}"));
        }
    } else if is_json_array {
        let file = File::open(snapshot)
            .map_err(|e| format!("failed to open snapshot {}: {e}", snapshot.display()))?;
        let reader = BufReader::new(file);
        let cards: Vec<RawCard> = serde_json::from_reader(reader)
            .map_err(|e| format!("malformed JSON array snapshot {}: {e}", snapshot.display()))?;
        for raw in cards {
            ingest_raw(raw);
        }
    } else {
        let file = File::open(snapshot)
            .map_err(|e| format!("failed to open snapshot {}: {e}", snapshot.display()))?;
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(&line, idx + 1)?;
        }
    }

    let records: Vec<(CardBucket, RawCard)> = if dedup_oracle {
        deduped
            .into_values()
            .map(|(bucket, _, raw)| (bucket, raw))
            .collect()
    } else {
        undeduped
    };

    for (bucket, _) in &records {
        *report
            .unique_cards_by_bucket
            .entry(bucket_label(*bucket).to_owned())
            .or_insert(0) += 1;
    }

    let mut failure_writer = match dump_failures {
        Some(p) => {
            let f =
                File::create(p).map_err(|e| format!("failed to create {}: {e}", p.display()))?;
            Some(BufWriter::new(f))
        }
        None => None,
    };

    for (bucket, raw) in records {
        if !matches_filter(filter, bucket, &raw) {
            continue;
        }
        let subcat = classify_subcategory(policy, bucket, &raw);
        let errata = raw
            .oracle_id
            .as_deref()
            .and_then(digital_tabletop_errata::lookup_by_oracle_id);
        let owned_faces: Vec<(String, String, String)> = if let Some(override_card) = errata {
            vec![(
                raw.name.clone(),
                override_card.type_line.to_owned(),
                override_card.oracle_text.to_owned(),
            )]
        } else {
            match raw.card_faces {
                Some(fs) if !fs.is_empty() => fs
                    .into_iter()
                    .map(|f| {
                        (
                            f.name,
                            f.type_line.unwrap_or_default(),
                            f.oracle_text.unwrap_or_default(),
                        )
                    })
                    .collect(),
                _ => vec![(
                    raw.name.clone(),
                    raw.type_line.unwrap_or_default(),
                    raw.oracle_text.unwrap_or_default(),
                )],
            }
        };
        let face_inputs: Vec<FaceInput<'_>> = owned_faces
            .iter()
            .map(|(n, tl, ot)| FaceInput {
                name: n.as_str(),
                type_line: tl.as_str(),
                oracle_text: ot.as_str(),
            })
            .collect();
        let input = CardInput {
            oracle_id: raw.oracle_id.as_deref().unwrap_or(""),
            name: &raw.name,
            layout: &raw.layout,
            faces: face_inputs,
        };
        let compiled = compile_card_v2(&input, &vocab);

        let b_stats = report
            .by_bucket
            .entry(bucket_label(bucket).to_owned())
            .or_default();
        b_stats.total += 1;
        let s_stats = report.by_subcategory.entry(subcat.to_owned()).or_default();
        s_stats.total += 1;
        if compiled.strictly_compiled {
            b_stats.compiled += 1;
            s_stats.compiled += 1;
        } else {
            b_stats.failed += 1;
            s_stats.failed += 1;
            if let Some(ref mut w) = failure_writer {
                let errs: Vec<_> = compiled
                    .faces
                    .iter()
                    .flat_map(|f| f.errors.iter())
                    .collect();
                let rec = serde_json::json!({
                    "name": compiled.name,
                    "oracle_id": raw.oracle_id,
                    "bucket": bucket_label(bucket),
                    "subcategory": subcat,
                    "set": raw.set,
                    "set_type": raw.set_type,
                    "layout": compiled.layout,
                    "error_count": errs.len(),
                    "errors": errs,
                });
                let _ = serde_json::to_writer(&mut *w, &rec);
                let _ = w.write_all(b"\n");
            }
        }
        report.summary.record(&compiled);
    }

    if let Some(ref mut w) = failure_writer {
        let _ = w.flush();
    }

    let pct = if report.summary.total_cards == 0 {
        0.0
    } else {
        (report.summary.strictly_compiled_cards as f64 / report.summary.total_cards as f64) * 100.0
    };
    println!(
        "Canonical policy ({}) scan: {} printings -> {} unique cards (collectible={}, in_game_only={}, excluded={})",
        report.policy_version,
        report.total_printings_scanned,
        report.unique_cards_by_bucket.values().sum::<usize>(),
        report
            .unique_cards_by_bucket
            .get("collectible")
            .copied()
            .unwrap_or(0),
        report
            .unique_cards_by_bucket
            .get("in_game_only")
            .copied()
            .unwrap_or(0),
        report
            .unique_cards_by_bucket
            .get("excluded")
            .copied()
            .unwrap_or(0),
    );
    println!(
        "v2 strictly-typed corpus audit: {}/{} ({:.2}%) strictly compiled, {} failed",
        report.summary.strictly_compiled_cards,
        report.summary.total_cards,
        pct,
        report.summary.failed_cards
    );
    if !report.by_bucket.is_empty() {
        println!("By canonical bucket:");
        for (bucket, stats) in &report.by_bucket {
            println!(
                "  {:<15} {:>6}/{:<6} ({:>6.2}%)  failed={}",
                bucket,
                stats.compiled,
                stats.total,
                stats.pct(),
                stats.failed
            );
        }
    }
    if !report.by_subcategory.is_empty() {
        println!("By subcategory:");
        for (subcat, stats) in &report.by_subcategory {
            println!(
                "  {:<40} {:>6}/{:<6} ({:>6.2}%)  failed={}",
                subcat,
                stats.compiled,
                stats.total,
                stats.pct(),
                stats.failed
            );
        }
    }
    if !report.summary.error_stage_counts.is_empty() {
        println!("Error stage counts:");
        for (stage, count) in &report.summary.error_stage_counts {
            println!("  {count:>5}  {stage}");
        }
    }
    if !report.summary.error_message_counts.is_empty() {
        let mut buckets: Vec<(&String, &usize)> =
            report.summary.error_message_counts.iter().collect();
        buckets.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        println!("Top failure buckets:");
        for (bucket, count) in buckets.into_iter().take(25) {
            println!("  {count:>5}  {bucket}");
        }
    }
    if !report.summary.sample_failures.is_empty() {
        println!("Sample failures:");
        for sample in report.summary.sample_failures.iter().take(25) {
            println!("  - {sample}");
        }
    }
    if let Some(out_path) = output {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed to serialize v2 policy audit report: {e}"))?;
        std::fs::write(out_path, json)
            .map_err(|e| format!("failed to write {}: {e}", out_path.display()))?;
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(subcmd) = args.first().map(String::as_str) else {
        eprintln!(
            "Usage:\n  spellwake-oracle-audit audit-v2-corpus --snapshot <jsonl[.gz]> --vocab <vocab.json> [--bucket engine|collectible|in-game-only] [--base-formats-only] [--all-cards] [--no-dedup] [--output <json>] [--dump-failures <jsonl>]\n  spellwake-oracle-audit inspect --vocab <vocab.json> --name <name> --type-line <tl> --oracle-text <text>"
        );
        return ExitCode::FAILURE;
    };

    match subcmd {
        "audit-v2-corpus" | "audit-corpus" => {
            let mut snapshot: Option<PathBuf> = None;
            let mut vocab: Option<PathBuf> = None;
            let mut output: Option<PathBuf> = None;
            let mut dump_failures: Option<PathBuf> = None;
            let mut filter = AuditFilter::EngineSupported;
            let mut dedup_oracle = true;
            let mut i = 1;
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
                                eprintln!(
                                    "Unknown --bucket value '{other}' (expected engine, collectible, or in-game-only)"
                                );
                                return ExitCode::FAILURE;
                            }
                        };
                        i += 2;
                    }
                    "--base-formats-only" => {
                        filter = AuditFilter::BaseFormatsOnly;
                        i += 1;
                    }
                    "--all-cards" => {
                        filter = AuditFilter::AllCards;
                        i += 1;
                    }
                    "--no-dedup" => {
                        dedup_oracle = false;
                        i += 1;
                    }
                    other => {
                        eprintln!("Unknown argument: {other}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let (Some(snap), Some(voc)) = (snapshot, vocab) else {
                eprintln!("--snapshot and --vocab are required");
                return ExitCode::FAILURE;
            };
            match run_v2_corpus_audit(
                &snap,
                &voc,
                output.as_deref(),
                dump_failures.as_deref(),
                filter,
                dedup_oracle,
            ) {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("Error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        "inspect" => {
            let mut vocab: Option<PathBuf> = None;
            let mut name = String::new();
            let mut type_line = String::new();
            let mut oracle_text = String::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--vocab" if i + 1 < args.len() => {
                        vocab = Some(PathBuf::from(&args[i + 1]));
                        i += 2;
                    }
                    "--name" if i + 1 < args.len() => {
                        name = args[i + 1].clone();
                        i += 2;
                    }
                    "--type-line" if i + 1 < args.len() => {
                        type_line = args[i + 1].clone();
                        i += 2;
                    }
                    "--oracle-text" if i + 1 < args.len() => {
                        oracle_text = args[i + 1].clone();
                        i += 2;
                    }
                    other => {
                        eprintln!("Unknown argument: {other}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let Some(voc) = vocab else {
                eprintln!("--vocab is required");
                return ExitCode::FAILURE;
            };
            let Ok(v) = Vocabulary::load_from_file(&voc) else {
                eprintln!("failed to load vocabulary {}", voc.display());
                return ExitCode::FAILURE;
            };
            let input = CardInput {
                oracle_id: "inspect",
                name: &name,
                layout: "normal",
                faces: vec![FaceInput {
                    name: &name,
                    type_line: &type_line,
                    oracle_text: &oracle_text,
                }],
            };
            let compiled = compile_card_v2(&input, &v);
            println!(
                "{}",
                serde_json::to_string_pretty(&compiled).unwrap_or_default()
            );
            if compiled.strictly_compiled {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        other => {
            eprintln!("Unknown subcommand: {other}");
            ExitCode::FAILURE
        }
    }
}
