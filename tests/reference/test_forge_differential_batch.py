"""Unit & negative-control tests for scripts/run_forge_differential_batch.py."""
from __future__ import annotations

import copy
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "run_forge_differential_batch", ROOT / "scripts/run_forge_differential_batch.py"
)
assert SPEC is not None and SPEC.loader is not None
BATCH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BATCH)


def sample_observation(zone: str = "BATTLEFIELD", life_b: int = 17) -> dict:
    return {
        "checkpoint": "after-bolt",
        "life": {"A": 20, "B": life_b},
        "stack_bottom_first": [],
        "cards": [
            {
                "alias": "bolt",
                "owner": "A",
                "zone": "GRAVEYARD",
                "damage": None,
                "power": None,
                "toughness": None,
            },
            {
                "alias": "bears",
                "owner": "B",
                "zone": zone,
                "damage": 0,
                "power": 2,
                "toughness": 2,
            },
        ],
    }


class ForgeDifferentialBatchTests(unittest.TestCase):
    def setUp(self) -> None:
        self.native = {
            "scenarios": [
                {"scenario": "s1", "observations": [sample_observation()]},
            ]
        }
        self.forge = copy.deepcopy(self.native)
        self.expectations = {
            "review_status": "reviewed",
            "cases": [
                {
                    "scenario": "s1",
                    "rules": ["120.3"],
                    "reasoning": "Lightning Bolt deals 3 damage to B.",
                    "observations": [sample_observation()],
                }
            ],
        }

    def test_external_json_batch_agrees_when_all_three_match(self) -> None:
        report = BATCH.compare_external_json_batch(
            self.native, self.forge, self.expectations
        )
        self.assertEqual(report["scenariosAgreed"], 1)
        self.assertEqual(report["scenariosDisagreed"], 0)
        self.assertEqual(report["scenariosNativeMatchesForge"], 1)

    def test_external_forge_disagreement_fails_explicitly(self) -> None:
        for field in ("zone", "life", "stack", "power"):
            forge = copy.deepcopy(self.forge)
            cp = forge["scenarios"][0]["observations"][0]
            if field == "zone":
                cp["cards"][1]["zone"] = "GRAVEYARD"
            elif field == "life":
                cp["life"]["B"] = 20
            elif field == "stack":
                cp["stack_bottom_first"] = [{"card": "bolt", "targets": ["B"]}]
            else:
                cp["cards"][1]["power"] = 3
            report = BATCH.compare_external_json_batch(
                self.native, forge, self.expectations
            )
            self.assertEqual(report["scenariosDisagreed"], 1, f"missed {field}")
            self.assertEqual(report["scenariosAgreed"], 0)
            self.assertEqual(report["scenariosNativeMatchesForge"], 0)

    def test_native_and_forge_consensus_cannot_override_reviewed_expectation(self) -> None:
        native = copy.deepcopy(self.native)
        forge = copy.deepcopy(self.forge)
        native["scenarios"][0]["observations"][0]["life"]["B"] = 20
        forge["scenarios"][0]["observations"][0]["life"]["B"] = 20
        report = BATCH.compare_external_json_batch(native, forge, self.expectations)
        self.assertEqual(report["scenariosNativeMatchesForge"], 1)
        self.assertEqual(report["scenariosDisagreed"], 1)
        self.assertEqual(report["scenariosAgreed"], 0)

    def test_pending_review_never_counts_as_agreed(self) -> None:
        exp = copy.deepcopy(self.expectations)
        exp["review_status"] = "pending-independent-review"
        report = BATCH.compare_external_json_batch(self.native, self.forge, exp)
        self.assertEqual(report["scenariosAgreed"], 0)
        self.assertEqual(report["scenariosAwaitingReview"], 1)
        self.assertEqual(report["scenariosDisagreed"], 0)

    def test_environment_probe_reports_missing_prerequisites_honestly(self) -> None:
        env = BATCH.check_external_environment(ROOT)
        self.assertIsInstance(env["liveReferenceExecutionReady"], bool)
        self.assertIsInstance(env["missingPrerequisites"], list)
        if not env["liveReferenceExecutionReady"]:
            self.assertGreater(len(env["missingPrerequisites"]), 0)

    def test_cli_compare_external_exit_codes_enforce_review_and_agreement(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tdir = Path(tmp)
            native_p = tdir / "native.json"
            forge_p = tdir / "forge.json"
            exp_reviewed_p = tdir / "exp_reviewed.json"
            exp_pending_p = tdir / "exp_pending.json"
            forge_bad_p = tdir / "forge_bad.json"

            native_p.write_text(json.dumps(self.native), encoding="utf-8")
            forge_p.write_text(json.dumps(self.forge), encoding="utf-8")
            exp_reviewed_p.write_text(json.dumps(self.expectations), encoding="utf-8")

            pending_exp = copy.deepcopy(self.expectations)
            pending_exp["review_status"] = "pending-independent-review"
            exp_pending_p.write_text(json.dumps(pending_exp), encoding="utf-8")

            bad_forge = copy.deepcopy(self.forge)
            bad_forge["scenarios"][0]["observations"][0]["life"]["B"] = 19
            forge_bad_p.write_text(json.dumps(bad_forge), encoding="utf-8")

            with contextlib.redirect_stdout(io.StringIO()):
                rc_ok = BATCH.main(
                    [
                        "compare-external",
                        "--native",
                        str(native_p),
                        "--forge",
                        str(forge_p),
                        "--expectations",
                        str(exp_reviewed_p),
                    ]
                )
                rc_pending = BATCH.main(
                    [
                        "compare-external",
                        "--native",
                        str(native_p),
                        "--forge",
                        str(forge_p),
                        "--expectations",
                        str(exp_pending_p),
                    ]
                )
                rc_bad = BATCH.main(
                    [
                        "compare-external",
                        "--native",
                        str(native_p),
                        "--forge",
                        str(forge_bad_p),
                        "--expectations",
                        str(exp_reviewed_p),
                    ]
                )

            self.assertEqual(rc_ok, 0)
            self.assertEqual(rc_pending, 1)
            self.assertEqual(rc_bad, 1)

    def test_retained_check_always_labels_retained_mode_and_enforces_agreed_exit_code(
        self,
    ) -> None:
        fake_env_ready = {
            "javaAvailable": True,
            "mavenAvailable": True,
            "forgeCheckoutPresent": True,
            "xmageCheckoutPresent": True,
            "frozenRulesPresent": True,
            "liveReferenceExecutionReady": True,
            "missingPrerequisites": [],
        }

        def make_fake_report(agreed: int, total: int, disagreed: int, cps: int) -> dict:
            return {
                "scenariosAgreed": agreed,
                "scenariosDisagreed": disagreed,
                "referenceAgreements": {
                    "forge": {"scenariosMatchingNative": total, "checkpointsMatchingNative": cps},
                    "xmage": {"scenariosMatchingNative": total, "checkpointsMatchingNative": cps},
                },
            }

        with tempfile.TemporaryDirectory() as tmp:
            tdir = Path(tmp)
            ni = tdir / "ni.json"
            nc = tdir / "nc.json"
            ni.write_text("{}", encoding="utf-8")
            nc.write_text("{}", encoding="utf-8")

            # Even when liveReferenceExecutionReady is True, retained-check MUST report
            # referenceEvidenceMode == "retained-pinned-traces".
            ci_mod = BATCH.load_compare_interactions()
            n_inst_scen = len(ci_mod.STAGES)
            n_inst_cp = sum(len(v) for v in ci_mod.STAGES.values())
            n_copy_scen = len(ci_mod.COPY_STAGES)
            n_copy_cp = sum(len(v) for v in ci_mod.COPY_STAGES.values())

            with mock.patch.object(BATCH, "check_external_environment", return_value=fake_env_ready):
                # Pending review (agreed < total) must exit 1 despite 0 disagreements.
                with mock.patch.object(
                    ci_mod,
                    "compare",
                    side_effect=[
                        make_fake_report(0, n_inst_scen, 0, n_inst_cp),
                        make_fake_report(0, n_copy_scen, 0, n_copy_cp),
                    ],
                ), mock.patch.object(BATCH, "load_compare_interactions", return_value=ci_mod):
                    buf = io.StringIO()
                    with contextlib.redirect_stdout(buf):
                        rc_unreviewed = BATCH.main(
                            [
                                "retained-check",
                                "--native-instant",
                                str(ni),
                                "--native-copies",
                                str(nc),
                            ]
                        )
                    payload = json.loads(buf.getvalue())
                    self.assertEqual(payload["referenceEvidenceMode"], "retained-pinned-traces")
                    self.assertEqual(payload["summary"]["scenariosAgreed"], 0)
                    self.assertEqual(rc_unreviewed, 1)

                # All agreed must exit 0 and still label retained-pinned-traces.
                with mock.patch.object(
                    ci_mod,
                    "compare",
                    side_effect=[
                        make_fake_report(n_inst_scen, n_inst_scen, 0, n_inst_cp),
                        make_fake_report(n_copy_scen, n_copy_scen, 0, n_copy_cp),
                    ],
                ), mock.patch.object(BATCH, "load_compare_interactions", return_value=ci_mod):
                    buf = io.StringIO()
                    with contextlib.redirect_stdout(buf):
                        rc_ok = BATCH.main(
                            [
                                "retained-check",
                                "--native-instant",
                                str(ni),
                                "--native-copies",
                                str(nc),
                            ]
                        )
                    payload = json.loads(buf.getvalue())
                    self.assertEqual(payload["referenceEvidenceMode"], "retained-pinned-traces")
                    self.assertEqual(
                        payload["summary"]["scenariosAgreed"],
                        payload["summary"]["totalScenarios"],
                    )
                    self.assertEqual(rc_ok, 0)


if __name__ == "__main__":
    unittest.main()
