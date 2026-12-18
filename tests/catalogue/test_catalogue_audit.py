"""Regression tests for full catalogue accounting without a network or Rust toolchain."""
import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import catalogue_audit as audit


class CatalogueAuditTests(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        (self.directory / "live").mkdir()
        (self.directory / "wire").mkdir()

    def save(self, rows: list[tuple[str, str, str]]) -> None:
        compiled = sum(result != "compile_failed" for _, result, _ in rows)
        header = dict(source_sha256="input", eligible=len(rows), skipped=0)
        live = dict(header, compiled_ok=compiled, compiled_failed=len(rows) - compiled,
                    total_cards=len(rows), unexercised=sum(x[1] == "unexercised" for x in rows))
        wire = dict(header, outcomes=dict(audit.Counter(x[2] for x in rows)),
                    compiled=sum(x[2] not in {"blocked", "missing"} for x in rows))
        for subdir, data, column in [("live/live-audit", live, 1), ("wire/wire", wire, 2)]:
            (self.directory / f"{subdir}-summary.json").write_text(json.dumps(data))
            (self.directory / f"{subdir}-cards.jsonl").write_text("".join(
                json.dumps(dict(oracle_id=row[0], status=row[column])) + "\n" for row in rows
            ))

    def test_new_blocked_or_unexercised_cards_stay_in_the_denominator(self) -> None:
        rows = [("base", "exercised", "projected")]
        self.save(rows)
        self.assertTrue(audit.reconcile(self.directory, "input")["allExercisedAndProjected"])
        rows.extend([("new", "compile_failed", "blocked"), ("other", "unexercised", "projected")])
        self.save(rows)
        report = audit.reconcile(self.directory, "input")
        self.assertEqual(report["eligible"], len(rows))
        self.assertFalse(report["allExercisedAndProjected"])
        self.assertEqual(report["gameplay"]["unexercised"], 1)
        self.assertEqual(report["wire"]["blocked"], 1)

    def test_mismatched_duplicate_or_missing_identities_fail(self) -> None:
        self.save([("a", "exercised", "projected"), ("b", "exercised", "projected")])
        path = self.directory / "wire/wire-cards.jsonl"
        first, second = path.read_text().splitlines(keepends=True)
        for lines in [first, first + first, first + second.replace('"b"', '"c"'),
                      first + second.replace("projected", "blocked")]:
            path.write_text(lines)
            with self.assertRaises(ValueError):
                audit.reconcile(self.directory, "input")

    def test_independent_parser_catches_shared_omissions_and_static_rows_must_match(self) -> None:
        self.save([("a", "exercised", "projected")])
        summary = audit.reconcile(self.directory, "input")
        triage = self.directory / "triage"
        triage.mkdir()
        (triage / "triage-summary.json").write_text(json.dumps(
            dict(total_unique_selected=1, static_lint_cards=1)))
        manifest = triage / "manifest.jsonl"
        row = json.dumps(dict(oracle_id="a", stage2_ok=True, static_lints=["review"])) + "\n"
        manifest.write_text(row)
        with self.assertRaises(ValueError):
            audit.verify_scope(self.directory, summary, dict(totalCards=2))
        audit.verify_scope(self.directory, summary, dict(totalCards=1))
        self.assertEqual(summary["staticReviewCards"], 1)
        for invalid in ["", row + row, row.replace('"a"', '"b"'), row.replace("true", "false")]:
            manifest.write_text(invalid)
            with self.assertRaises(ValueError):
                audit.verify_scope(self.directory, summary, dict(totalCards=1))

    def test_historical_registry_preserves_missing_cards_without_counting_them_as_bound(self) -> None:
        registry = runpy.run_path(str(audit.ROOT / "scripts/card-support-audit.py"))
        cards = [dict(oracleId=status, required=True, binding=dict(status=status))
                 for status in ("partial", "missing", "blocked")]
        data = dict(requiredRecords=len(cards), cards=cards, requiredPartialBindings=1)
        path = self.directory / "registry.json"
        path.write_text(json.dumps(dict(status="success", data=data)))
        _, loaded = registry["load_registry"](path)
        self.assertEqual(registry["admitted"](loaded), {"partial"})
        cards.append(cards[0])
        path.write_text(json.dumps(dict(status="success", data=data)))
        with self.assertRaises(ValueError):
            registry["load_registry"](path)

    def test_live_command_uses_full_selection_and_never_reuses_a_stale_summary(self) -> None:
        self.save([("a", "exercised", "projected")])
        snapshot = self.directory / "current.jsonl.gz"
        snapshot.write_bytes(b"input")
        vocabulary = self.directory / "vocabulary.json"
        vocabulary.write_bytes(b"vocab")
        (self.directory / "inputs.json").write_text(json.dumps(
            dict(snapshot=audit.digest(snapshot), vocabulary=audit.digest(vocabulary))))
        with (patch.object(audit.subprocess, "run") as launch,
              patch.object(audit.catalog_refresh, "run_parser_semantic_audit", return_value={})):
            # An empty test filter can exit successfully while producing no evidence.
            launch.return_value.returncode = 0
            with self.assertRaises(FileNotFoundError):
                audit.run(self.directory, True, 1)
            commands = [call.args[0] for call in launch.call_args_list]
            self.assertIn(audit.WIRE_TEST, commands[1])
            self.assertIn("spellwake-stage3-triage", commands[2])
            for command in (commands[0], commands[2]):
                self.assertIn(str(snapshot), command)
                self.assertFalse(set(command) & {"--limit", "--card", "--sample-every", "--bucket"})
            self.assertFalse((self.directory / "summary.json").exists())

    def test_resume_refuses_changed_inputs_before_starting_workers(self) -> None:
        snapshot = self.directory / "current.jsonl.gz"
        vocabulary = self.directory / "vocabulary.json"
        snapshot.write_bytes(b"snapshot")
        vocabulary.write_bytes(b"vocabulary")
        (self.directory / "inputs.json").write_text(json.dumps(
            dict(snapshot=audit.digest(snapshot), vocabulary=audit.digest(vocabulary))))
        self.assertEqual(audit.prepare(self.directory, True), (snapshot, vocabulary))
        snapshot.write_bytes(b"new")
        with patch.object(audit.subprocess, "run") as launch:
            with self.assertRaises(ValueError):
                audit.run(self.directory, True, 1)
            launch.assert_not_called()
