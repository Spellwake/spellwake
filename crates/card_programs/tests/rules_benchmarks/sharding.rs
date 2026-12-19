use super::*;

#[derive(serde::Deserialize)]
struct PackHeaderOnly {
    id: String,
    execution_status: Option<String>,
    #[serde(default)]
    strict_mode: bool,
    cases: Vec<serde::de::IgnoredAny>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PackMeta {
    pub(super) path: PathBuf,
    pub(super) bench_id: String,
    pub(super) strict_mode: bool,
    pub(super) case_count: usize,
}

#[derive(serde::Serialize)]
struct ShardReceipt {
    shard: usize,
    total_shards: usize,
    executed_packs: usize,
    executed_cases: usize,
    total_passing_cases: usize,
    all_packs_fnv1a64: String,
    shard_packs_fnv1a64: String,
    executed_pack_keys: Vec<String>,
    reused_from_staging: bool,
}

pub(super) fn fnv1a64_strings(items: &[String]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for item in items {
        for b in item.as_bytes() {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub(super) fn parse_benchmark_shard_str(raw: &str) -> Result<Option<(usize, usize)>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let (idx_s, total_s) = trimmed.split_once('/').ok_or_else(|| {
        format!("invalid SPELLWAKE_BENCHMARK_SHARD='{trimmed}': expected '<1-based-index>/<total>' (e.g. '1/8')")
    })?;
    if total_s.contains('/') {
        return Err(format!(
            "invalid SPELLWAKE_BENCHMARK_SHARD='{trimmed}': expected '<1-based-index>/<total>'"
        ));
    }
    let idx: usize = idx_s
        .trim()
        .parse()
        .map_err(|_| format!("invalid shard index in SPELLWAKE_BENCHMARK_SHARD='{trimmed}'"))?;
    let total: usize = total_s
        .trim()
        .parse()
        .map_err(|_| format!("invalid shard total in SPELLWAKE_BENCHMARK_SHARD='{trimmed}'"))?;
    if total == 0 || idx == 0 || idx > total {
        return Err(format!(
            "SPELLWAKE_BENCHMARK_SHARD='{trimmed}' out of bounds: require 1 <= idx <= total"
        ));
    }
    Ok(Some((idx, total)))
}

fn parse_benchmark_shard() -> Option<(usize, usize)> {
    let raw = std::env::var("SPELLWAKE_BENCHMARK_SHARD").ok()?;
    parse_benchmark_shard_str(&raw).unwrap_or_else(|err| panic!("{err}"))
}

pub(super) fn discover_passing_pack_headers() -> Vec<PackMeta> {
    let mut passing_packs = Vec::new();
    for path in discover_benchmark_files() {
        let raw = std::fs::read_to_string(&path).expect("read benchmark json");
        let hdr: PackHeaderOnly = serde_json::from_str(&raw).expect("parse benchmark header");
        if hdr.execution_status.as_deref() != Some("passing") {
            continue;
        }
        passing_packs.push(PackMeta {
            path,
            bench_id: hdr.id,
            strict_mode: hdr.strict_mode,
            case_count: hdr.cases.len(),
        });
    }
    passing_packs.sort_by(|a, b| a.bench_id.cmp(&b.bench_id));
    for pair in passing_packs.windows(2) {
        assert!(
            pair[0].bench_id != pair[1].bench_id,
            "duplicate passing benchmark pack id: {}",
            pair[0].bench_id
        );
    }
    passing_packs
}

/// Deterministic Longest-Processing-Time (LPT) pack-level bin-packing across `total_shards`.
/// Sorts packs by `(-case_count, bench_id)` and places each onto the lightest `(load, bin_idx)`.
pub(super) fn assign_packs_lpt(
    passing_packs: &[PackMeta],
    shard_idx: usize,
    total_shards: usize,
) -> Vec<usize> {
    assert!(
        total_shards >= 1 && shard_idx >= 1 && shard_idx <= total_shards,
        "invalid shard {shard_idx}/{total_shards}"
    );
    let mut lpt_order: Vec<usize> = (0..passing_packs.len()).collect();
    lpt_order.sort_by(|&a, &b| {
        passing_packs[b]
            .case_count
            .cmp(&passing_packs[a].case_count)
            .then_with(|| passing_packs[a].bench_id.cmp(&passing_packs[b].bench_id))
    });
    let mut bin_loads = vec![0usize; total_shards];
    let mut selected_indices = Vec::new();
    for pack_i in lpt_order {
        let (best_bin, _) = bin_loads
            .iter()
            .enumerate()
            .min_by_key(|&(b, &load)| (load, b))
            .expect("non-empty bins");
        bin_loads[best_bin] += passing_packs[pack_i].case_count;
        if best_bin == shard_idx - 1 {
            selected_indices.push(pack_i);
        }
    }
    selected_indices
}

fn write_receipt_atomic(path: &Path, receipt: &ShardReceipt) {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).expect("create shard receipt parent directory");
    }
    let payload = serde_json::to_string_pretty(receipt).expect("serialize shard receipt") + "\n";
    let tmp = path.with_extension(format!("tmp.{}.json", std::process::id()));
    std::fs::write(&tmp, &payload).expect("write temporary shard receipt");
    if std::fs::rename(&tmp, path).is_err() {
        std::fs::write(path, &payload).expect("write shard receipt");
        let _ = std::fs::remove_file(&tmp);
    }
}

pub(crate) fn run_passing_declarative_benchmarks_sharded() {
    // Pass 1 (Lightweight header scan — skips full DOM allocation for unassigned shards):
    let passing_packs = discover_passing_pack_headers();
    assert!(
        !passing_packs.is_empty(),
        "expected at least one passing declarative benchmark pack"
    );
    let total_passing_cases: usize = passing_packs.iter().map(|p| p.case_count).sum();
    assert!(
        total_passing_cases > 0,
        "expected at least one passing declarative benchmark case"
    );
    let all_pack_keys: Vec<String> = passing_packs
        .iter()
        .map(|p| format!("{}#{}", p.bench_id, p.case_count))
        .collect();
    let all_packs_fnv1a64 = format!("{:016x}", fnv1a64_strings(&all_pack_keys));

    let (shard_idx, total_shards) = parse_benchmark_shard().unwrap_or((1, 1));
    let selected_indices = assign_packs_lpt(&passing_packs, shard_idx, total_shards);
    if total_shards <= passing_packs.len() {
        assert!(
            !selected_indices.is_empty(),
            "benchmark shard {shard_idx}/{total_shards} received 0 packs"
        );
    }

    // Pass 2 (Lazy full JSON parse ONLY for packs assigned to this shard):
    let mut tasks = Vec::new();
    let mut shard_pack_keys = Vec::with_capacity(selected_indices.len());
    let executed_packs = selected_indices.len();
    for (file_idx, pack_i) in selected_indices.into_iter().enumerate() {
        let meta = &passing_packs[pack_i];
        shard_pack_keys.push(format!("{}#{}", meta.bench_id, meta.case_count));
        let raw = std::fs::read_to_string(&meta.path).expect("read assigned benchmark pack");
        let doc: Value = serde_json::from_str(&raw).expect("parse assigned benchmark pack");
        let cards_map = Arc::new(
            doc.get("cards")
                .and_then(Value::as_object)
                .expect("cards object")
                .clone(),
        );
        let cases = doc
            .get("cases")
            .and_then(Value::as_array)
            .expect("cases array");
        assert_eq!(
            cases.len(),
            meta.case_count,
            "pack {} case count drifted between header scan and full parse",
            meta.bench_id
        );
        for (case_idx, case) in cases.iter().enumerate() {
            let case_id = case
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            tasks.push(ParallelCaseTask {
                file_idx,
                case_idx,
                bench_id: meta.bench_id.clone(),
                case_id,
                strict_mode: meta.strict_mode,
                cards_map: Arc::clone(&cards_map),
                case: case.clone(),
            });
        }
    }
    shard_pack_keys.sort();
    let shard_packs_fnv1a64 = format!("{:016x}", fnv1a64_strings(&shard_pack_keys));
    let executed_cases = tasks.len();

    let results = run_parallel_benchmark_tasks(tasks, false);
    let failures: Vec<String> = results
        .into_iter()
        .filter_map(|(_, _, bench_id, cid, res)| {
            res.err().map(|err| format!("{bench_id}::{cid}: {err}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "Passing declarative benchmarks failed on shard {shard_idx}/{total_shards} ({}/{} cases):\n{}",
        failures.len(),
        executed_cases,
        failures.join("\n")
    );

    if let Ok(receipt_path) = std::env::var("SPELLWAKE_BENCHMARK_SHARD_RECEIPT") {
        let trimmed = receipt_path.trim();
        if !trimmed.is_empty() {
            let receipt = ShardReceipt {
                shard: shard_idx,
                total_shards,
                executed_packs,
                executed_cases,
                total_passing_cases,
                all_packs_fnv1a64: all_packs_fnv1a64.clone(),
                shard_packs_fnv1a64: shard_packs_fnv1a64.clone(),
                executed_pack_keys: shard_pack_keys.clone(),
                reused_from_staging: false,
            };
            write_receipt_atomic(Path::new(trimmed), &receipt);
        }
    }
    eprintln!(
        "passing_declarative_benchmarks_pass_live_engine: shard {shard_idx}/{total_shards} passed {executed_packs} packs / {executed_cases} cases (total={total_passing_cases}, all_packs_fnv1a64={all_packs_fnv1a64})"
    );
}

pub(crate) fn run_audit_all_declarative_benchmarks() {
    let files = discover_benchmark_files();
    let bench_filter = std::env::var("BENCH_FILTER").ok();
    let mut file_meta: Vec<(String, usize)> = Vec::new();
    let mut tasks = Vec::new();
    for path in &files {
        if let Some(ref flt) = bench_filter {
            let pstr = path.to_string_lossy();
            if !flt.split(',').any(|tok| pstr.contains(tok.trim())) {
                continue;
            }
        }
        let raw = std::fs::read_to_string(path).expect("read benchmark json");
        let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
        let bench_id = doc
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let strict_mode = doc
            .get("strict_mode")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cards_map = Arc::new(
            doc.get("cards")
                .and_then(Value::as_object)
                .expect("cards object")
                .clone(),
        );
        let cases = doc
            .get("cases")
            .and_then(Value::as_array)
            .expect("cases array");
        let file_idx = file_meta.len();
        file_meta.push((bench_id.clone(), cases.len()));
        for (case_idx, case) in cases.iter().enumerate() {
            let case_id = case
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            tasks.push(ParallelCaseTask {
                file_idx,
                case_idx,
                bench_id: bench_id.clone(),
                case_id,
                strict_mode,
                cards_map: Arc::clone(&cards_map),
                case: case.clone(),
            });
        }
    }

    let cases_total = tasks.len();
    let results = run_parallel_benchmark_tasks(tasks, true);
    let mut per_file_pass = vec![0usize; file_meta.len()];
    let mut per_file_fails: Vec<Vec<String>> = vec![Vec::new(); file_meta.len()];
    let mut cases_pass = 0usize;
    let mut reason_buckets: BTreeMap<String, usize> = BTreeMap::new();

    for (file_idx, _, _, cid, outcome) in results {
        match outcome {
            Ok(()) => {
                cases_pass += 1;
                per_file_pass[file_idx] += 1;
            }
            Err(err) if err == "PANIC" => {
                *reason_buckets.entry("PANIC".to_owned()).or_insert(0) += 1;
                per_file_fails[file_idx].push(format!("  PANIC {cid}"));
            }
            Err(err) => {
                let bucket = err
                    .split(':')
                    .nth(1)
                    .unwrap_or(&err)
                    .trim()
                    .chars()
                    .take(72)
                    .collect::<String>();
                *reason_buckets.entry(bucket).or_insert(0) += 1;
                per_file_fails[file_idx].push(format!("  FAIL {cid}: {err}"));
            }
        }
    }

    let mut files_all_pass = 0usize;
    let mut passing_file_ids = Vec::new();
    let mut partial_files = Vec::new();
    for (file_idx, (bench_id, total)) in file_meta.iter().enumerate() {
        let file_pass = per_file_pass[file_idx];
        let file_fails = &per_file_fails[file_idx];
        if file_pass == *total {
            files_all_pass += 1;
            passing_file_ids.push(format!("{bench_id} ({file_pass}/{total})"));
        } else {
            partial_files.push(format!(
                "{bench_id} ({file_pass}/{total})\n{}",
                file_fails.join("\n")
            ));
        }
    }

    eprintln!("=== DECLARATIVE BENCHMARK AUDIT ===");
    eprintln!("Files 100% passing: {files_all_pass}/{}", file_meta.len());
    eprintln!("Cases passing:      {cases_pass}/{cases_total}");
    eprintln!("\n--- 100% PASSING FILES ---");
    for f in &passing_file_ids {
        eprintln!("  PASS {f}");
    }
    eprintln!("\n--- TOP FAILURE BUCKETS ---");
    let mut buckets: Vec<(usize, String)> =
        reason_buckets.into_iter().map(|(k, v)| (v, k)).collect();
    buckets.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (cnt, msg) in buckets.iter().take(40) {
        eprintln!("  {cnt:4}  {msg}");
    }
    eprintln!("\n--- PARTIAL / FAILING FILES ---");
    for p in &partial_files {
        eprintln!("{p}");
    }
}

pub(crate) fn run_qualify_selected_benchmarks_strict() {
    let filter_raw = std::env::var("SPELLWAKE_QUALIFY_BENCHMARKS").expect(
        "SPELLWAKE_QUALIFY_BENCHMARKS must be set to comma-separated benchmark id prefixes or ALL",
    );
    let prefixes: Vec<String> = filter_raw
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    assert!(
        !prefixes.is_empty(),
        "SPELLWAKE_QUALIFY_BENCHMARKS cannot be empty"
    );

    let select_all = prefixes.len() == 1 && prefixes[0].eq_ignore_ascii_case("ALL");
    let exact_match = std::env::var("SPELLWAKE_QUALIFY_EXACT")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let honor_pack_mode = std::env::var("SPELLWAKE_QUALIFY_HONOR_PACK_MODE")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let mut matched_by_prefix: BTreeMap<String, usize> =
        prefixes.iter().map(|p| (p.clone(), 0usize)).collect();
    let files = discover_benchmark_files();
    let mut tasks = Vec::new();
    let mut matched_files = 0usize;

    for (file_idx, path) in files.into_iter().enumerate() {
        let raw = std::fs::read_to_string(&path).expect("read benchmark json");
        let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
        let bench_id = doc
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let matched = if select_all {
            true
        } else {
            let mut hit = false;
            for p in &prefixes {
                if bench_id == *p || (!exact_match && bench_id.starts_with(p)) {
                    *matched_by_prefix.entry(p.clone()).or_insert(0) += 1;
                    hit = true;
                }
            }
            hit
        };
        if !matched {
            continue;
        }
        matched_files += 1;
        let strict_mode = doc
            .get("strict_mode")
            .and_then(Value::as_bool)
            .unwrap_or(!honor_pack_mode);
        let cards_map = Arc::new(
            doc.get("cards")
                .and_then(Value::as_object)
                .expect("cards")
                .clone(),
        );
        let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
        for (case_idx, case) in cases.iter().enumerate() {
            let case_id = case
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            tasks.push(ParallelCaseTask {
                file_idx,
                case_idx,
                bench_id: bench_id.clone(),
                case_id,
                strict_mode,
                cards_map: Arc::clone(&cards_map),
                case: case.clone(),
            });
        }
    }
    if !select_all {
        let unmatched: Vec<&String> = matched_by_prefix
            .iter()
            .filter(|(_, c)| **c == 0)
            .map(|(p, _)| p)
            .collect();
        assert!(
            unmatched.is_empty(),
            "Unmatched SPELLWAKE_QUALIFY_BENCHMARKS selectors: {unmatched:?}"
        );
    }
    assert!(
        !tasks.is_empty(),
        "SPELLWAKE_QUALIFY_BENCHMARKS matched 0 cases"
    );
    let total_cases = tasks.len();
    let results = run_parallel_benchmark_tasks(tasks, false);
    let failures: Vec<String> = results
        .into_iter()
        .filter_map(|(_, _, bench_id, cid, res)| {
            res.err().map(|e| format!("{bench_id}::{cid}: {e}"))
        })
        .collect();
    eprintln!(
        "qualify_selected_benchmarks_strict: executed {matched_files} files / {total_cases} cases ({} failures)",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} draft benchmark case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
