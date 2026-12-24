//! CLI auditing tool for Spellwake's Stage 1 (Oracle Parser v2) + Stage 2 (Rules Engine
//! `v2_lowering` + `Program::validate`) coverage against `CataloguePolicy::canonical()`.
//!
//! Usage:
//! `spellwake-engine-audit --snapshot <cards.jsonl[.gz]> --vocab <creature-vocabulary.input.json> [--bucket engine|collectible|in-game-only] [--dump-failures <jsonl>] [--output <json>]`

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use spellwake_card_programs::catalog_support::{
    compile_card_program_for_audit, evaluate_single_card_support, vocabulary_with_extra_subtypes,
};
use spellwake_contracts::catalogue_policy::{CardBucket, CataloguePolicy};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_engine::{
    characteristics::StaticContinuousAbility,
    emblem::EmblemDefinition,
    program::{ExecutableBody, Instruction, Program, ProgramKind, TemporaryRuleKind},
    toolbox::ContinuousPayload,
};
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

fn bucket_label(bucket: CardBucket) -> &'static str {
    match bucket {
        CardBucket::Collectible => "collectible",
        CardBucket::InGameOnly => "in_game_only",
        CardBucket::Excluded => "excluded",
    }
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

    let corpus = spellwake_card_programs::audit::load(snapshot)?;
    let inventory = &corpus.inventory;
    let total_printings_scanned = corpus.source_rows;
    let summary = inventory.policy_bucket_summary();
    let unique_cards_by_bucket = BTreeMap::from([
        ("collectible".to_owned(), summary.collectible),
        ("in_game_only".to_owned(), summary.in_game_only),
        ("excluded".to_owned(), corpus.excluded_identities),
    ]);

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

    for (idx, card) in inventory.cards.iter().enumerate() {
        let bucket = inventory.bucket_at(idx).ok_or("missing policy bucket")?;
        if matches!(
            (filter, bucket),
            (AuditFilter::CollectibleOnly, CardBucket::InGameOnly)
                | (AuditFilter::InGameOnly, CardBucket::Collectible)
        ) {
            continue;
        }
        let subcat = corpus.subcategories[idx];
        let (set, set_type) = &corpus.printings[idx];
        let verdict = evaluate_single_card_support(
            card,
            inventory,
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
                serde_json::to_writer(&mut *w, &rec).map_err(|e| e.to_string())?;
                w.write_all(b"\n").map_err(|e| e.to_string())?;
            }
        }
    }

    if let Some(ref mut w) = failure_writer {
        w.flush().map_err(|e| e.to_string())?;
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

fn debug_variant_name<T: std::fmt::Debug>(val: &T) -> String {
    let s = format!("{val:?}");
    s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or("Unknown")
        .to_owned()
}

fn static_ability_tag(ability: &StaticContinuousAbility) -> String {
    match ability {
        StaticContinuousAbility::Modifier { rule, .. } => {
            format!("Modifier::{}", debug_variant_name(rule))
        }
        StaticContinuousAbility::Restriction { rule, .. } => {
            format!("Restriction::{}", debug_variant_name(rule))
        }
        StaticContinuousAbility::DamageRule { rule, .. } => {
            format!("DamageRule::{}", debug_variant_name(rule))
        }
        StaticContinuousAbility::DrawRule { rule, .. } => {
            format!("DrawRule::{}", debug_variant_name(rule))
        }
        StaticContinuousAbility::UntapRule { rule, .. } => {
            format!("UntapRule::{}", debug_variant_name(rule))
        }
        StaticContinuousAbility::CastPermission { permission, .. } => {
            format!("CastPermission::{}", debug_variant_name(permission))
        }
        StaticContinuousAbility::CostModifier { modifier, .. } => {
            format!("CostModifier::{}", debug_variant_name(modifier))
        }
        StaticContinuousAbility::EventReplacement { event, .. } => {
            format!("EventReplacement::{}", debug_variant_name(event))
        }
        other => debug_variant_name(other),
    }
}

fn collect_body_primitives(body: &ExecutableBody, out: &mut BTreeSet<String>) {
    for ins in &body.instructions {
        match ins {
            Instruction::ApplyContinuous(spec) => match &spec.payload {
                ContinuousPayload::Emblem(def) => match def.as_ref() {
                    EmblemDefinition::Authored { continuous, .. } => {
                        for ab in continuous {
                            out.insert(format!("Emblem::{}", static_ability_tag(ab)));
                        }
                    }
                    other => {
                        out.insert(format!("Emblem::Preset::{}", debug_variant_name(other)));
                    }
                },
                ContinuousPayload::TemporaryRule(kind) => match kind.as_ref() {
                    TemporaryRuleKind::TemporaryStatic { ability, .. } => {
                        out.insert(format!("TempStatic::{}", static_ability_tag(ability)));
                    }
                    other => {
                        out.insert(format!("TempRule::{}", debug_variant_name(other)));
                    }
                },
                other => {
                    out.insert(format!("ContinuousPayload::{}", debug_variant_name(other)));
                }
            },
            Instruction::MutatePlayer(spec) => {
                out.insert(format!("PlayerMutation::{}", debug_variant_name(&spec.op)));
            }
            Instruction::MutateObject(spec) => {
                out.insert(format!("ObjectMutation::{}", debug_variant_name(&spec.op)));
            }
            _ => {}
        }
    }
}

fn collect_program_primitives(program: &Program, out: &mut BTreeSet<String>) {
    for ab in program
        .continuous
        .as_deref()
        .into_iter()
        .chain(&program.additional_battlefield_abilities)
    {
        out.insert(format!("Static::{}", static_ability_tag(ab)));
    }
    for zr in &program.zone_replacements {
        out.insert(format!(
            "ZoneReplacement::{}",
            debug_variant_name(&zr.subject)
        ));
    }
    for tr in &program.triggered {
        out.insert(format!(
            "Trigger::{}",
            debug_variant_name(&tr.condition.event)
        ));
        collect_body_primitives(&tr.body, out);
    }
    for act in &program.activated {
        collect_body_primitives(&act.body, out);
    }
    match &program.kind {
        ProgramKind::Spell(spec) => {
            collect_body_primitives(&spec.body, out);
        }
        ProgramKind::Permanent(_) => {}
    }
    for sub in [
        program.nightbound_back.as_deref(),
        program.transform_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.auxiliary_back.as_deref(),
        program.prototype.as_deref(),
        program.adventure.as_deref(),
        program.prepare_spell.as_deref(),
        program.siege_back.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        collect_program_primitives(sub, out);
    }
    if let Some(split) = &program.split {
        collect_program_primitives(&split.left, out);
        collect_program_primitives(&split.right, out);
    }
    if let Some(disturb) = &program.disturb {
        collect_program_primitives(&disturb.back, out);
    }
}

#[derive(Debug, Serialize)]
struct PrimitiveBucket {
    count: usize,
    sample_cards: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PrimitiveIndexReport {
    total_cards: usize,
    compiled_cards: usize,
    failed_cards: usize,
    primitives: BTreeMap<String, PrimitiveBucket>,
}

fn run_primitive_index(
    snapshot: &Path,
    vocab_path: &Path,
    filter: AuditFilter,
    out_path: &Path,
    threads: usize,
) -> Result<ExitCode, String> {
    let vocabulary = load_creature_vocabulary(vocab_path)?;
    let corpus = spellwake_card_programs::audit::load(snapshot)?;
    let inventory = &corpus.inventory;
    let selected: Vec<usize> = (0..inventory.cards.len())
        .filter(|&idx| {
            let Some(bucket) = inventory.bucket_at(idx) else {
                return false;
            };
            !matches!(
                (filter, bucket),
                (AuditFilter::CollectibleOnly, CardBucket::InGameOnly)
                    | (AuditFilter::InGameOnly, CardBucket::Collectible)
            )
        })
        .collect();
    let total_cards = selected.len();
    let workers = threads.max(1).min(total_cards.max(1));
    let chunk_size = total_cards.div_ceil(workers);
    let partials: Vec<(usize, usize, BTreeMap<String, Vec<String>>)> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for chunk in selected.chunks(chunk_size) {
            let vocab_ref = &vocabulary;
            handles.push(
                std::thread::Builder::new()
                    .stack_size(32 * 1024 * 1024)
                    .spawn_scoped(s, move || {
                        let mut compiled = 0usize;
                        let mut failed = 0usize;
                        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
                        let mut tags = BTreeSet::new();
                        let mut nonland_names = None;
                        for &idx in chunk {
                            let card = &inventory.cards[idx];
                            match compile_card_program_for_audit(
                                card,
                                inventory,
                                vocab_ref,
                                &mut nonland_names,
                            ) {
                                Ok(program) => {
                                    compiled += 1;
                                    tags.clear();
                                    collect_program_primitives(&program, &mut tags);
                                    for tag in &tags {
                                        map.entry(tag.clone()).or_default().push(card.name.clone());
                                    }
                                }
                                Err(_) => {
                                    failed += 1;
                                }
                            }
                        }
                        (compiled, failed, map)
                    })
                    .expect("spawn primitive index worker"),
            );
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("worker panicked"))
            .collect()
    });
    let mut compiled_cards = 0usize;
    let mut failed_cards = 0usize;
    let mut merged: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (c, f, m) in partials {
        compiled_cards += c;
        failed_cards += f;
        for (k, mut v) in m {
            merged.entry(k).or_default().append(&mut v);
        }
    }
    let primitives: BTreeMap<String, PrimitiveBucket> = merged
        .into_iter()
        .map(|(k, mut cards)| {
            cards.sort();
            let count = cards.len();
            cards.truncate(15);
            (
                k,
                PrimitiveBucket {
                    count,
                    sample_cards: cards,
                },
            )
        })
        .collect();
    println!(
        "Primitive reverse index complete: {compiled_cards}/{total_cards} compiled ({failed_cards} failed), {} distinct primitives",
        primitives.len()
    );
    let report = PrimitiveIndexReport {
        total_cards,
        compiled_cards,
        failed_cards,
        primitives,
    };
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize primitive index: {e}"))?;
    std::fs::write(out_path, json)
        .map_err(|e| format!("failed to write {}: {e}", out_path.display()))?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut snapshot: Option<PathBuf> = None;
    let mut vocab: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut dump_failures: Option<PathBuf> = None;
    let mut primitive_index: Option<PathBuf> = None;
    let mut threads: usize = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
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
            "--primitive-index" if i + 1 < args.len() => {
                primitive_index = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--threads" if i + 1 < args.len() => {
                threads = args[i + 1].parse().unwrap_or(threads);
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
            "Usage: spellwake-engine-audit --snapshot <cards.jsonl[.gz]> --vocab <vocab.json> [--bucket engine|collectible|in-game-only] [--output <json>] [--dump-failures <jsonl>] [--primitive-index <json>] [--threads <N>]"
        );
        return ExitCode::FAILURE;
    };

    std::thread::Builder::new()
        .name("spellwake-engine-audit".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let res = if let Some(idx_path) = primitive_index.as_deref() {
                run_primitive_index(&snap, &voc, filter, idx_path, threads)
            } else {
                run_audit(
                    &snap,
                    &voc,
                    filter,
                    output.as_deref(),
                    dump_failures.as_deref(),
                )
            };
            match res {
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
