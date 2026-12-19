import json
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path

import migrate_cr_edition as migrate
import rules_benchmarks as rb
import verify_benchmark_shards as verify


def _fresh_receipts(n: int = 4, packs_per_shard: int = 2, cases_per_pack: int = 10) -> list[tuple[str, dict]]:
    all_keys: list[str] = []
    per_shard_keys: dict[int, list[str]] = {}
    for s in range(1, n + 1):
        keys = [f"cat/pack-s{s:02d}-p{p:02d}#{cases_per_pack}" for p in range(1, packs_per_shard + 1)]
        keys.sort()
        per_shard_keys[s] = keys
        all_keys.extend(keys)
    all_keys.sort(key=lambda k: k.rpartition("#")[0])
    all_hash = verify.fnv1a64_strings(all_keys)
    total_cases = len(all_keys) * cases_per_pack

    out: list[tuple[str, dict]] = []
    for s in range(1, n + 1):
        keys = per_shard_keys[s]
        out.append(
            (
                f"shard-{s}.json",
                {
                    "shard": s,
                    "total_shards": n,
                    "executed_packs": len(keys),
                    "executed_cases": len(keys) * cases_per_pack,
                    "total_passing_cases": total_cases,
                    "all_packs_fnv1a64": all_hash,
                    "shard_packs_fnv1a64": verify.fnv1a64_strings(keys),
                    "executed_pack_keys": keys,
                    "reused_from_staging": False,
                },
            )
        )
    return out


class VerifyBenchmarkShardsTests(unittest.TestCase):
    def test_valid_fresh_8_shards_passes(self):
        self.assertEqual(verify.verify_receipts(_fresh_receipts(8), 8), [])

    def test_valid_staging_reused_8_shards_passes(self):
        reused = [
            (
                f"shard-{i}.json",
                {
                    "shard": i,
                    "total_shards": 8,
                    "reused_from_staging": True,
                    "staging_source_run_id": "123456",
                },
            )
            for i in range(1, 9)
        ]
        self.assertEqual(verify.verify_receipts(reused, 8), [])

    def test_reused_missing_nonnumeric_or_mismatched_staging_source_fails(self):
        missing_source = [
            (f"shard-{i}.json", {"shard": i, "total_shards": 2, "reused_from_staging": True})
            for i in range(1, 3)
        ]
        self.assertTrue(verify.verify_receipts(missing_source, 2))

        zero_source = [
            (
                f"shard-{i}.json",
                {"shard": i, "total_shards": 2, "reused_from_staging": True, "staging_source_run_id": "0"},
            )
            for i in range(1, 3)
        ]
        self.assertTrue(verify.verify_receipts(zero_source, 2))

        mismatched = [
            (
                "shard-1.json",
                {"shard": 1, "total_shards": 2, "reused_from_staging": True, "staging_source_run_id": "101"},
            ),
            (
                "shard-2.json",
                {"shard": 2, "total_shards": 2, "reused_from_staging": True, "staging_source_run_id": "102"},
            ),
        ]
        self.assertTrue(verify.verify_receipts(mismatched, 2))

    def test_overlapping_shards_AB_and_BC_against_ABCD_corpus_rejected(self):
        all_keys = ["cat/a#5", "cat/b#5", "cat/c#5", "cat/d#5"]
        all_hash = verify.fnv1a64_strings(all_keys)
        s1_keys = ["cat/a#5", "cat/b#5"]
        s2_keys = ["cat/b#5", "cat/c#5"]
        overlapping = [
            (
                "shard-1.json",
                {
                    "shard": 1,
                    "total_shards": 2,
                    "executed_packs": 2,
                    "executed_cases": 10,
                    "total_passing_cases": 20,
                    "all_packs_fnv1a64": all_hash,
                    "shard_packs_fnv1a64": verify.fnv1a64_strings(s1_keys),
                    "executed_pack_keys": s1_keys,
                    "reused_from_staging": False,
                },
            ),
            (
                "shard-2.json",
                {
                    "shard": 2,
                    "total_shards": 2,
                    "executed_packs": 2,
                    "executed_cases": 10,
                    "total_passing_cases": 20,
                    "all_packs_fnv1a64": all_hash,
                    "shard_packs_fnv1a64": verify.fnv1a64_strings(s2_keys),
                    "executed_pack_keys": s2_keys,
                    "reused_from_staging": False,
                },
            ),
        ]
        errs = verify.verify_receipts(overlapping, 2)
        self.assertTrue(errs)
        self.assertTrue(any("overlaps" in e for e in errs), errs)

    def test_zero_packs_positive_cases_and_nonhex_hashes_rejected(self):
        bad_zero = _fresh_receipts(2)
        bad_zero[0][1]["executed_packs"] = 0
        bad_zero[0][1]["executed_pack_keys"] = []
        self.assertTrue(verify.verify_receipts(bad_zero, 2))

        bad_hex = _fresh_receipts(2)
        bad_hex[0][1]["all_packs_fnv1a64"] = "zzzzzzzzzzzzzzzz"
        bad_hex[1][1]["all_packs_fnv1a64"] = "zzzzzzzzzzzzzzzz"
        self.assertTrue(verify.verify_receipts(bad_hex, 2))

    def test_missing_or_duplicate_shard_fails(self):
        missing = _fresh_receipts(4)[:-1]
        self.assertTrue(verify.verify_receipts(missing, 4))

        dup = _fresh_receipts(4)
        dup[-1] = ("shard-4.json", {**dup[-1][1], "shard": 3})
        self.assertTrue(verify.verify_receipts(dup, 4))

    def test_sum_mismatch_and_hash_tampering_fail(self):
        bad_sum = _fresh_receipts(4)
        bad_sum[0][1]["executed_cases"] -= 1
        self.assertTrue(verify.verify_receipts(bad_sum, 4))

        bad_corpus = _fresh_receipts(4)
        bad_corpus[2][1]["all_packs_fnv1a64"] = "fedcba9876543210"
        self.assertTrue(verify.verify_receipts(bad_corpus, 4))

        copied_shard = _fresh_receipts(4)
        copied_shard[3][1]["shard_packs_fnv1a64"] = copied_shard[0][1]["shard_packs_fnv1a64"]
        copied_shard[3][1]["executed_pack_keys"] = list(copied_shard[0][1]["executed_pack_keys"])
        self.assertTrue(verify.verify_receipts(copied_shard, 4))

    def test_mixed_staging_reuse_and_fresh_fails_closed(self):
        mixed = _fresh_receipts(4)
        mixed[0] = (
            "shard-1.json",
            {
                "shard": 1,
                "total_shards": 4,
                "reused_from_staging": True,
                "staging_source_run_id": "99",
            },
        )
        self.assertTrue(verify.verify_receipts(mixed, 4))

    def test_directory_end_to_end_with_checked_out_corpus_lpt_cross_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bench_root = root / "benchmarks" / "cat"
            bench_root.mkdir(parents=True)
            for idx, count in enumerate([5, 4, 3, 2], start=1):
                pack = {
                    "id": f"cat/pack-{idx}",
                    "execution_status": "passing",
                    "cases": [{"id": f"c{j}"} for j in range(count)],
                }
                (bench_root / f"pack-{idx}.benchmark.json").write_text(json.dumps(pack), encoding="utf-8")

            plan = verify.compute_expected_lpt_plan(root / "benchmarks", 2)
            rdir = root / "receipts"
            rdir.mkdir()
            for s in (1, 2):
                sp = plan["shards"][s]
                payload = {
                    "shard": s,
                    "total_shards": 2,
                    "executed_packs": sp["executed_packs"],
                    "executed_cases": sp["executed_cases"],
                    "total_passing_cases": plan["total_passing_cases"],
                    "all_packs_fnv1a64": plan["all_packs_fnv1a64"],
                    "shard_packs_fnv1a64": sp["shard_packs_fnv1a64"],
                    "executed_pack_keys": sp["executed_pack_keys"],
                    "reused_from_staging": False,
                }
                (rdir / f"shard-{s}.json").write_text(json.dumps(payload), encoding="utf-8")

            errs, summary = verify.verify_directory(rdir, 2, benchmarks_root=root / "benchmarks")
            self.assertEqual(errs, [])
            self.assertEqual(summary["executed_cases"], 14)

            # Adding an unexecuted passing pack to the checked-out corpus must immediately fail fan-in!
            extra = {"id": "cat/pack-5", "execution_status": "passing", "cases": [{"id": "c0"}]}
            (bench_root / "pack-5.benchmark.json").write_text(json.dumps(extra), encoding="utf-8")
            errs, _ = verify.verify_directory(rdir, 2, benchmarks_root=root / "benchmarks")
            self.assertTrue(errs)


class CrEditionMigrationTests(unittest.TestCase):
    def test_real_schema_both_edition_formats_migrate_and_substantive_changes_flag(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bench_dir = root / "combat-and-sba"
            bench_dir.mkdir(parents=True)
            map_path = root / "cr-edition-map.json"
            map_path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "current_edition": "2027-01-01",
                        "migrations": [
                            {
                                "from_edition": "2026-09-25",
                                "to_edition": "2027-01-01",
                                "to_source_url": "https://media.wizards.com/2027/downloads/MagicCompRules%2020270101.txt",
                                "renumbered": {"701.63a": "701.64a"},
                                "substantive_changes": [
                                    {"rule": "510.1c", "summary": "Combat change", "requires_manual_audit": True}
                                ],
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            bare_pack = {
                "id": "combat-and-sba/bare",
                "rules_edition": {
                    "edition": "2026-09-25",
                    "source_url": "https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt",
                    "cited_rules": [{"rule": "701.63a", "summary": "Endure N puts N +1/+1 counters or creates Spirit."}],
                },
                "cases": [
                    {
                        "id": "c1",
                        "rules": ["701.63a"],
                        "invariants": [{"id": "inv1", "rules": ["701.63a"], "description": "ok"}],
                    }
                ],
            }
            formatted_pack = deepcopy(bare_pack)
            formatted_pack["id"] = "combat-and-sba/formatted"
            formatted_pack["rules_edition"]["edition"] = "MTG Comprehensive Rules (2026-09-25)"

            flagged_pack = deepcopy(bare_pack)
            flagged_pack["id"] = "combat-and-sba/flagged"
            flagged_pack["rules_edition"]["cited_rules"] = [
                {"rule": "510.1c", "summary": "Combat damage distribution rule."}
            ]
            flagged_pack["cases"][0]["rules"] = ["510.1c"]

            bare_path = bench_dir / "bare.benchmark.json"
            fmt_path = bench_dir / "formatted.benchmark.json"
            flagged_path = bench_dir / "flagged.benchmark.json"
            bare_path.write_text(json.dumps(bare_pack), encoding="utf-8")
            fmt_path.write_text(json.dumps(formatted_pack), encoding="utf-8")
            flagged_path.write_text(json.dumps(flagged_pack), encoding="utf-8")

            res = migrate.migrate_benchmarks(
                benchmarks_root=root,
                map_path=map_path,
                from_edition="2026-09-25",
                to_edition="2027-01-01",
                apply=True,
            )
            self.assertEqual(
                res["migrated_packs"],
                ["combat-and-sba/bare.benchmark.json", "combat-and-sba/formatted.benchmark.json"],
            )
            self.assertEqual(
                res["flagged_for_manual_audit"],
                {"combat-and-sba/flagged.benchmark.json": ["510.1c"]},
            )
            self.assertEqual(res["rule_rewrites"], 6)

            u_bare = json.loads(bare_path.read_text(encoding="utf-8"))
            self.assertEqual(u_bare["rules_edition"]["edition"], "2027-01-01")
            self.assertEqual(
                u_bare["rules_edition"]["source_url"],
                "https://media.wizards.com/2027/downloads/MagicCompRules%2020270101.txt",
            )
            self.assertEqual(
                u_bare["rules_edition"]["cited_rules"],
                [{"rule": "701.64a", "summary": "Endure N puts N +1/+1 counters or creates Spirit."}],
            )
            self.assertEqual(u_bare["cases"][0]["rules"], ["701.64a"])
            self.assertEqual(u_bare["cases"][0]["invariants"][0]["rules"], ["701.64a"])

            u_fmt = json.loads(fmt_path.read_text(encoding="utf-8"))
            self.assertEqual(u_fmt["rules_edition"]["edition"], "MTG Comprehensive Rules (2027-01-01)")

            u_flagged = json.loads(flagged_path.read_text(encoding="utf-8"))
            self.assertEqual(u_flagged["rules_edition"]["edition"], "2026-09-25")


class CompactStdoutTests(unittest.TestCase):
    def test_compact_report_omits_passing_entries_and_retains_failures(self):
        fake = {
            "schemaVersion": 1,
            "validationPassed": False,
            "validationErrors": ["err"],
            "status": "failing",
            "summary": {"totalBenchmarks": 2, "totalCases": 50},
            "benchmarks": [
                {"id": "ok/pack", "executionStatus": "passing", "valid": True, "cases": ["a", "b"]},
                {"id": "bad/pack", "executionStatus": "failing", "valid": False, "cases": ["c"]},
            ],
        }
        compact = rb.compact_report_for_stdout(fake)
        self.assertNotIn("benchmarks", compact)
        self.assertEqual(compact["benchmarkEntryCount"], 2)
        self.assertEqual(len(compact["failingOrInvalidBenchmarks"]), 1)
        self.assertEqual(compact["failingOrInvalidBenchmarks"][0]["id"], "bad/pack")
        self.assertNotIn("cases", compact["failingOrInvalidBenchmarks"][0])
