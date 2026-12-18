#!/usr/bin/env python3
"""Verify Pack-LPT rules benchmark shard receipts for completeness, disjointness,
corpus fidelity, and coordinated staging-reuse consistency in GitHub Actions CI.

Pure Python standard library only.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_BENCHMARKS_ROOT = REPO_ROOT / "tests" / "domains" / "rules-engine" / "benchmarks"
HEX16_RE = re.compile(r"^[0-9a-f]{16}$")
POSITIVE_RUN_ID_RE = re.compile(r"^[1-9][0-9]*$")


def _is_strict_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def fnv1a64_strings(items: list[str]) -> str:
    """Exact mirror of `rules_benchmarks::sharding::fnv1a64_strings`."""
    h = 0xCBF29CE484222325
    mask = 0xFFFFFFFFFFFFFFFF
    prime = 0x100000001B3
    for item in items:
        for b in item.encode("utf-8"):
            h = ((h ^ b) * prime) & mask
        h = ((h ^ 0xFF) * prime) & mask
    return f"{h:016x}"


def compute_expected_lpt_plan(
    benchmarks_root: Path, expected_shards: int
) -> dict[str, Any]:
    """Recompute the exact canonical Pack-LPT partition from checked-out benchmark files."""
    if not benchmarks_root.is_dir():
        raise ValueError(f"Benchmarks root does not exist: {benchmarks_root}")
    passing: list[tuple[str, int]] = []
    for path in sorted(benchmarks_root.rglob("*.benchmark.json")):
        data = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(data, dict) or data.get("execution_status") != "passing":
            continue
        bench_id = data.get("id")
        cases = data.get("cases")
        if not isinstance(bench_id, str) or not isinstance(cases, list):
            raise ValueError(f"Malformed passing benchmark pack: {path}")
        passing.append((bench_id, len(cases)))

    passing.sort(key=lambda item: item[0])
    for i in range(len(passing) - 1):
        if passing[i][0] == passing[i + 1][0]:
            raise ValueError(f"Duplicate passing benchmark pack id: {passing[i][0]}")
    if not passing:
        raise ValueError("Expected at least one passing benchmark pack")

    all_keys = [f"{bid}#{cnt}" for bid, cnt in passing]
    total_cases = sum(cnt for _, cnt in passing)
    all_hash = fnv1a64_strings(all_keys)

    lpt_order = sorted(
        range(len(passing)),
        key=lambda idx: (-passing[idx][1], passing[idx][0]),
    )
    bin_loads = [0] * expected_shards
    bins: list[list[int]] = [[] for _ in range(expected_shards)]
    for idx in lpt_order:
        best_bin = min(range(expected_shards), key=lambda b: (bin_loads[b], b))
        bin_loads[best_bin] += passing[idx][1]
        bins[best_bin].append(idx)

    shard_plans: dict[int, dict[str, Any]] = {}
    for b_idx, pack_indices in enumerate(bins, start=1):
        keys = sorted(f"{passing[i][0]}#{passing[i][1]}" for i in pack_indices)
        shard_plans[b_idx] = {
            "executed_packs": len(pack_indices),
            "executed_cases": sum(passing[i][1] for i in pack_indices),
            "shard_packs_fnv1a64": fnv1a64_strings(keys),
            "executed_pack_keys": keys,
        }

    return {
        "total_passing_packs": len(passing),
        "total_passing_cases": total_cases,
        "all_packs_fnv1a64": all_hash,
        "shards": shard_plans,
    }


def _parse_pack_key(key: Any) -> tuple[str, int] | None:
    if not isinstance(key, str) or "#" not in key:
        return None
    bench_id, _, count_str = key.rpartition("#")
    if not bench_id or not count_str.isdigit():
        return None
    return bench_id, int(count_str)


def verify_receipts(
    receipts: list[tuple[str, dict[str, Any]]],
    expected_shards: int,
    *,
    expected_plan: dict[str, Any] | None = None,
    expected_staging_run_id: str | None = None,
    forbid_staging_reuse: bool = False,
) -> list[str]:
    """Validate parsed shard receipt objects. Returns a list of error strings (empty = valid)."""
    errors: list[str] = []
    if not _is_strict_int(expected_shards) or expected_shards < 1:
        return [f"expected_shards must be a positive integer, got {expected_shards!r}"]

    if len(receipts) != expected_shards:
        errors.append(
            f"Expected exactly {expected_shards} shard receipt file(s), found {len(receipts)}"
        )

    by_shard: dict[int, tuple[str, dict[str, Any]]] = {}
    for label, data in receipts:
        if not isinstance(data, dict):
            errors.append(f"{label}: receipt root must be a JSON object")
            continue
        shard = data.get("shard")
        total = data.get("total_shards")
        reused = data.get("reused_from_staging")
        if not _is_strict_int(shard) or shard < 1 or shard > expected_shards:
            errors.append(f"{label}: shard must be an integer in 1..={expected_shards}, got {shard!r}")
            continue
        if not _is_strict_int(total) or total != expected_shards:
            errors.append(f"{label}: total_shards must equal {expected_shards}, got {total!r}")
        if not isinstance(reused, bool):
            errors.append(f"{label}: reused_from_staging must be a boolean, got {reused!r}")
        if shard in by_shard:
            prev_label, _ = by_shard[shard]
            errors.append(f"{label}: duplicate receipt for shard {shard} (already seen in {prev_label})")
            continue
        by_shard[shard] = (label, data)

    missing = [s for s in range(1, expected_shards + 1) if s not in by_shard]
    if missing:
        errors.append(f"Missing receipt(s) for shard(s): {missing}")

    if errors:
        return errors

    reused_flags = {data["reused_from_staging"] for _, data in by_shard.values()}
    if len(reused_flags) > 1:
        errors.append(
            "Inconsistent staging reuse across shards: all shards must either execute freshly "
            "or all reuse verified protected staging evidence"
        )
        return errors

    all_reused = next(iter(reused_flags))
    if all_reused:
        if forbid_staging_reuse:
            return ["Staging reuse receipts are forbidden for this run (expected fresh shard execution)"]
        seen_sources: set[str] = set()
        for shard in range(1, expected_shards + 1):
            label, data = by_shard[shard]
            source = data.get("staging_source_run_id")
            if isinstance(source, bool) or not isinstance(source, (int, str)):
                errors.append(
                    f"{label}: reused_from_staging=true requires a positive staging_source_run_id, got {source!r}"
                )
                continue
            source_str = str(source).strip()
            if not POSITIVE_RUN_ID_RE.fullmatch(source_str):
                errors.append(
                    f"{label}: staging_source_run_id must be a positive numeric run ID, got {source!r}"
                )
                continue
            seen_sources.add(source_str)
        if len(seen_sources) > 1:
            errors.append(
                f"Reused shards disagree on staging_source_run_id: {sorted(seen_sources)}"
            )
        if (
            not errors
            and expected_staging_run_id is not None
            and seen_sources != {expected_staging_run_id}
        ):
            errors.append(
                f"Reused shards reported staging_source_run_id={sorted(seen_sources)} "
                f"!= expected verified staging run {expected_staging_run_id!r}"
            )
        return errors

    if expected_staging_run_id is not None:
        return [
            f"Expected staging-reused receipts for run {expected_staging_run_id!r}, "
            "but shards reported fresh execution"
        ]

    # Freshly executed shards: prove corpus identity, exact disjoint union, and checked-out fidelity.
    total_passing_values: set[int] = set()
    all_pack_hashes: set[str] = set()
    shard_pack_hashes: dict[str, int] = {}
    seen_pack_ids: dict[str, int] = {}
    union_pack_keys: list[str] = []
    sum_executed_cases = 0
    sum_executed_packs = 0

    for shard in range(1, expected_shards + 1):
        label, data = by_shard[shard]
        exec_packs = data.get("executed_packs")
        exec_cases = data.get("executed_cases")
        total_passing = data.get("total_passing_cases")
        all_hash = data.get("all_packs_fnv1a64")
        shard_hash = data.get("shard_packs_fnv1a64")
        pack_keys = data.get("executed_pack_keys")

        if not _is_strict_int(exec_packs) or exec_packs < 0:
            errors.append(f"{label}: executed_packs must be a non-negative integer, got {exec_packs!r}")
            continue
        if not _is_strict_int(exec_cases) or exec_cases < 0:
            errors.append(f"{label}: executed_cases must be a non-negative integer, got {exec_cases!r}")
            continue
        if (exec_packs == 0) != (exec_cases == 0):
            errors.append(
                f"{label}: executed_packs ({exec_packs}) and executed_cases ({exec_cases}) must both be 0 or both be > 0"
            )
            continue
        if not _is_strict_int(total_passing) or total_passing <= 0:
            errors.append(f"{label}: total_passing_cases must be a positive integer, got {total_passing!r}")
            continue
        if not isinstance(all_hash, str) or not HEX16_RE.fullmatch(all_hash):
            errors.append(f"{label}: all_packs_fnv1a64 must be a 16-char lowercase hex string, got {all_hash!r}")
            continue
        if not isinstance(shard_hash, str) or not HEX16_RE.fullmatch(shard_hash):
            errors.append(f"{label}: shard_packs_fnv1a64 must be a 16-char lowercase hex string, got {shard_hash!r}")
            continue
        if not isinstance(pack_keys, list) or len(pack_keys) != exec_packs:
            errors.append(
                f"{label}: executed_pack_keys must be a list of length {exec_packs}, got {type(pack_keys).__name__}"
            )
            continue

        parsed_cases = 0
        shard_local_ids: set[str] = set()
        key_error = False
        for key in pack_keys:
            parsed = _parse_pack_key(key)
            if parsed is None:
                errors.append(f"{label}: malformed executed_pack_keys entry {key!r}")
                key_error = True
                continue
            bid, cnt = parsed
            if cnt <= 0:
                errors.append(f"{label}: pack key {key!r} must have positive case count")
                key_error = True
                continue
            if bid in shard_local_ids:
                errors.append(f"{label}: duplicate pack id {bid!r} inside shard {shard}")
                key_error = True
                continue
            shard_local_ids.add(bid)
            if bid in seen_pack_ids:
                errors.append(
                    f"{label}: pack id {bid!r} overlaps with shard {seen_pack_ids[bid]}"
                )
                key_error = True
                continue
            seen_pack_ids[bid] = shard
            parsed_cases += cnt
            union_pack_keys.append(key)
        if key_error:
            continue

        if parsed_cases != exec_cases:
            errors.append(
                f"{label}: sum of executed_pack_keys counts ({parsed_cases}) != executed_cases ({exec_cases})"
            )
            continue

        expected_local_hash = fnv1a64_strings(sorted(pack_keys))
        if shard_hash != expected_local_hash:
            errors.append(
                f"{label}: shard_packs_fnv1a64 ({shard_hash}) != hash of executed_pack_keys ({expected_local_hash})"
            )
            continue

        total_passing_values.add(total_passing)
        all_pack_hashes.add(all_hash)
        sum_executed_cases += exec_cases
        sum_executed_packs += exec_packs

        if exec_packs > 0:
            if shard_hash in shard_pack_hashes:
                errors.append(
                    f"{label}: shard_packs_fnv1a64={shard_hash} duplicates shard {shard_pack_hashes[shard_hash]}"
                )
            else:
                shard_pack_hashes[shard_hash] = shard

        if expected_plan is not None:
            exp_shard = expected_plan["shards"][shard]
            if exec_packs != exp_shard["executed_packs"] or exec_cases != exp_shard["executed_cases"]:
                errors.append(
                    f"{label}: shard {shard} executed ({exec_packs} packs / {exec_cases} cases) "
                    f"!= expected checked-out LPT assignment ({exp_shard['executed_packs']} packs / {exp_shard['executed_cases']} cases)"
                )
            if shard_hash != exp_shard["shard_packs_fnv1a64"]:
                errors.append(
                    f"{label}: shard {shard} hash {shard_hash} != expected checked-out LPT hash {exp_shard['shard_packs_fnv1a64']}"
                )
            if sorted(pack_keys) != exp_shard["executed_pack_keys"]:
                errors.append(
                    f"{label}: shard {shard} executed_pack_keys do not match checked-out LPT assignment"
                )

    if len(total_passing_values) > 1:
        errors.append(f"Shards disagree on total_passing_cases: {sorted(total_passing_values)}")
    if len(all_pack_hashes) > 1:
        errors.append(f"Shards disagree on all_packs_fnv1a64: {sorted(all_pack_hashes)}")

    if not errors and len(total_passing_values) == 1 and len(all_pack_hashes) == 1:
        expected_total = next(iter(total_passing_values))
        reported_all_hash = next(iter(all_pack_hashes))
        if sum_executed_cases != expected_total:
            errors.append(
                f"Executed case sum mismatch: sum(executed_cases)={sum_executed_cases} "
                f"!= total_passing_cases={expected_total}"
            )
        union_sorted = sorted(union_pack_keys, key=lambda k: k.rpartition("#")[0])
        computed_union_hash = fnv1a64_strings(union_sorted)
        if computed_union_hash != reported_all_hash:
            errors.append(
                f"Disjoint union pack hash ({computed_union_hash}) != reported all_packs_fnv1a64 ({reported_all_hash})"
            )
        if expected_plan is not None:
            if expected_total != expected_plan["total_passing_cases"]:
                errors.append(
                    f"Reported total_passing_cases ({expected_total}) != checked-out corpus ({expected_plan['total_passing_cases']})"
                )
            if reported_all_hash != expected_plan["all_packs_fnv1a64"]:
                errors.append(
                    f"Reported all_packs_fnv1a64 ({reported_all_hash}) != checked-out corpus ({expected_plan['all_packs_fnv1a64']})"
                )
        if sum_executed_packs >= expected_shards:
            empty_shards = [
                s for s in range(1, expected_shards + 1)
                if by_shard[s][1].get("executed_packs") == 0
            ]
            if empty_shards:
                errors.append(
                    f"Non-empty corpus ({sum_executed_packs} packs across {expected_shards} shards) "
                    f"had empty shard(s): {empty_shards}"
                )

    return errors


def verify_directory(
    receipts_dir: Path,
    expected_shards: int,
    *,
    benchmarks_root: Path | None = DEFAULT_BENCHMARKS_ROOT,
    expected_staging_run_id: str | None = None,
    forbid_staging_reuse: bool = False,
) -> tuple[list[str], dict[str, Any]]:
    if not receipts_dir.is_dir():
        return [f"Receipts directory does not exist: {receipts_dir}"], {}

    files = sorted(receipts_dir.rglob("*.json"))
    receipts: list[tuple[str, dict[str, Any]]] = []
    parse_errors: list[str] = []
    for path in files:
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            parse_errors.append(f"{path.name}: failed to parse receipt JSON: {exc}")
            continue
        receipts.append((path.name, data))

    if parse_errors:
        return parse_errors, {}

    expected_plan = None
    if benchmarks_root is not None:
        try:
            expected_plan = compute_expected_lpt_plan(benchmarks_root, expected_shards)
        except (OSError, ValueError, json.JSONDecodeError) as exc:
            return [f"Failed to compute expected corpus LPT plan from {benchmarks_root}: {exc}"], {}

    errors = verify_receipts(
        receipts,
        expected_shards,
        expected_plan=expected_plan,
        expected_staging_run_id=expected_staging_run_id,
        forbid_staging_reuse=forbid_staging_reuse,
    )
    summary: dict[str, Any] = {}
    if not errors and receipts:
        first = receipts[0][1]
        reused = bool(first.get("reused_from_staging"))
        summary = {
            "expected_shards": expected_shards,
            "reused_from_staging": reused,
            "staging_source_run_id": str(first.get("staging_source_run_id")) if reused else None,
            "total_passing_cases": None if reused else first.get("total_passing_cases"),
            "executed_packs": None if reused else sum(r.get("executed_packs", 0) for _, r in receipts),
            "executed_cases": None if reused else sum(r.get("executed_cases", 0) for _, r in receipts),
            "all_packs_fnv1a64": None if reused else first.get("all_packs_fnv1a64"),
        }
    return errors, summary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dir", type=Path, required=True, help="Directory containing shard receipt JSON files.")
    parser.add_argument("--expected-shards", type=int, required=True, help="Expected total number of shards.")
    parser.add_argument(
        "--benchmarks-root",
        type=Path,
        default=DEFAULT_BENCHMARKS_ROOT,
        help="Path to checked-out declarative benchmarks directory to cross-check exact LPT assignments.",
    )
    parser.add_argument(
        "--skip-corpus-check",
        action="store_true",
        help="Skip checked-out corpus cross-checking (only verify internal receipt disjointness & hashes).",
    )
    parser.add_argument(
        "--expected-staging-run-id",
        default=None,
        help="Require all shards to reuse this exact verified protected staging workflow run ID.",
    )
    parser.add_argument(
        "--forbid-staging-reuse",
        action="store_true",
        help="Reject staging-reused receipts and require fresh shard execution.",
    )
    args = parser.parse_args()

    errors, summary = verify_directory(
        args.dir,
        args.expected_shards,
        benchmarks_root=None if args.skip_corpus_check else args.benchmarks_root,
        expected_staging_run_id=args.expected_staging_run_id,
        forbid_staging_reuse=args.forbid_staging_reuse,
    )
    if errors:
        print("Rules benchmark shard verification FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    if summary.get("reused_from_staging"):
        print(
            f"Rules benchmark shard verification PASSED "
            f"({summary['expected_shards']}/{summary['expected_shards']} shards reused verified protected staging run {summary['staging_source_run_id']})."
        )
    else:
        print(
            f"Rules benchmark shard verification PASSED "
            f"({summary['expected_shards']}/{summary['expected_shards']} shards, "
            f"{summary['executed_packs']} packs, {summary['executed_cases']}/{summary['total_passing_cases']} cases, "
            f"all_packs_fnv1a64={summary['all_packs_fnv1a64']})."
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
