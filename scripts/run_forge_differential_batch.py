"""GPL-clean external Forge/XMage differential comparison batch runner.

Exchanges normalized JSON observations only; never vendors or translates external
engine code. Delegates core instant-interaction and spell-copy comparisons directly
to scripts/compare-interactions.py and reports external checkout/tool availability
explicitly without fabricating live Forge runs when local Maven/checkouts are absent.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import sys
from typing import Any


ROOT = Path(__file__).resolve().parents[1]


def load_compare_interactions() -> Any:
    spec = importlib.util.spec_from_file_location(
        "compare_interactions", ROOT / "scripts/compare-interactions.py"
    )
    if spec is None or spec.loader is None:
        raise RuntimeError("Missing scripts/compare-interactions.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def check_external_environment(project: Path) -> dict[str, Any]:
    """Report truthfully whether external GPL Forge/XMage checkouts and build tools exist."""
    java_path = shutil.which("java")
    mvn_path = shutil.which("mvn")
    forge_dir = project / "work/reference-research/forge"
    xmage_dir = project / "work/reference-research/mage"
    frozen_rules = project / "work/rules/MagicCompRules-20260925.txt"
    missing: list[str] = []
    if not java_path:
        missing.append("java")
    if not mvn_path:
        missing.append("mvn")
    if not forge_dir.is_dir():
        missing.append("work/reference-research/forge")
    if not xmage_dir.is_dir():
        missing.append("work/reference-research/mage")
    if not frozen_rules.is_file():
        missing.append("work/rules/MagicCompRules-20260925.txt")
    return {
        "javaAvailable": bool(java_path),
        "mavenAvailable": bool(mvn_path),
        "forgeCheckoutPresent": forge_dir.is_dir(),
        "xmageCheckoutPresent": xmage_dir.is_dir(),
        "frozenRulesPresent": frozen_rules.is_file(),
        "liveReferenceExecutionReady": len(missing) == 0,
        "missingPrerequisites": missing,
    }


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_retained_comparison(
    project: Path,
    native_instant_path: Path,
    native_copies_path: Path,
) -> dict[str, Any]:
    """Compare freshly executed native Spellwake traces against retained pinned Forge/XMage evidence."""
    ci = load_compare_interactions()
    env_status = check_external_environment(project)

    profiles = [
        ("instant-interactions", False, native_instant_path, ci.STAGES, "tests/scenarios/instant-interactions.expected.json"),
        ("spell-copies", True, native_copies_path, ci.COPY_STAGES, "tests/scenarios/spell-copies.expected.json"),
    ]

    profile_reports: dict[str, Any] = {}
    total_scenarios = 0
    total_checkpoints = 0
    total_agreed = 0
    total_disagreed = 0
    forge_matched_scenarios = 0
    forge_matched_checkpoints = 0
    xmage_matched_scenarios = 0
    xmage_matched_checkpoints = 0

    for label, copy_aware, native_path, stages, exp_rel in profiles:
        native_raw = native_path.read_bytes()
        native_json = json.loads(native_raw.decode("utf-8-sig"))
        references = {
            engine: {
                name: json.loads(
                    (project / f"tests/reference/{engine}/evidence/{name}.json").read_text(
                        encoding="utf-8"
                    )
                )
                for name in stages
            }
            for engine in ci.ENGINES
        }
        exp_path = project / exp_rel
        expectations = json.loads(exp_path.read_text(encoding="utf-8"))
        report = ci.compare(native_json, references, expectations, copy_aware)
        report["nativeTraceSha256"] = hashlib.sha256(native_raw).hexdigest()
        report["expectationsSha256"] = sha256_file(exp_path)
        profile_reports[label] = report

        n_scen = len(stages)
        n_cp = sum(len(v) for v in stages.values())
        total_scenarios += n_scen
        total_checkpoints += n_cp
        total_agreed += report["scenariosAgreed"]
        total_disagreed += report["scenariosDisagreed"]
        forge_matched_scenarios += report["referenceAgreements"]["forge"]["scenariosMatchingNative"]
        forge_matched_checkpoints += report["referenceAgreements"]["forge"]["checkpointsMatchingNative"]
        xmage_matched_scenarios += report["referenceAgreements"]["xmage"]["scenariosMatchingNative"]
        xmage_matched_checkpoints += report["referenceAgreements"]["xmage"]["checkpointsMatchingNative"]

    return {
        "kind": "external-forge-differential-batch",
        "referenceEvidenceMode": "retained-pinned-traces",
        "externalEnvironment": env_status,
        "summary": {
            "totalScenarios": total_scenarios,
            "totalCheckpoints": total_checkpoints,
            "scenariosAgreed": total_agreed,
            "scenariosDisagreed": total_disagreed,
            "forgeScenariosMatchingNative": forge_matched_scenarios,
            "forgeCheckpointsMatchingNative": forge_matched_checkpoints,
            "xmageScenariosMatchingNative": xmage_matched_scenarios,
            "xmageCheckpointsMatchingNative": xmage_matched_checkpoints,
        },
        "profiles": profile_reports,
    }


def normalize_generic_checkpoint(cp: dict[str, Any]) -> dict[str, Any]:
    """Canonicalize an external JSON checkpoint observation for differential comparison."""
    ci = load_compare_interactions()
    if not isinstance(cp.get("checkpoint"), str) or not cp["checkpoint"].strip():
        raise ValueError("checkpoint missing non-empty name")
    life_raw = cp.get("life", {})
    if not isinstance(life_raw, dict):
        raise ValueError("life must be a player->quantity mapping")
    life = {str(k): ci.number(v) for k, v in sorted(life_raw.items())}
    cards_raw = cp.get("cards", [])
    if not isinstance(cards_raw, list):
        raise ValueError("cards must be a list")
    cards = []
    seen_aliases: set[str] = set()
    for card in cards_raw:
        alias = card["alias"]
        if alias in seen_aliases:
            raise ValueError(f"duplicate card alias: {alias}")
        seen_aliases.add(alias)
        cards.append(
            {
                "alias": str(alias),
                "owner": str(card["owner"]),
                "zone": str(card["zone"]),
                "damage": ci.number(card.get("damage")),
                "power": ci.number(card.get("power")),
                "toughness": ci.number(card.get("toughness")),
            }
        )
    cards.sort(key=lambda c: c["alias"])
    stack_raw = cp.get("stack_bottom_first", [])
    if not isinstance(stack_raw, list):
        raise ValueError("stack_bottom_first must be a list")
    return {
        "checkpoint": cp["checkpoint"],
        "life": life,
        "stack_bottom_first": stack_raw,
        "cards": cards,
    }


def compare_external_json_batch(
    native_batch: dict[str, Any],
    external_forge_batch: dict[str, Any],
    expectations_batch: dict[str, Any],
) -> dict[str, Any]:
    """Compare any external-process Forge JSON batch against native Spellwake + reviewed expectations."""
    review_status = expectations_batch.get("review_status")
    if review_status not in ("reviewed", "pending-independent-review", "unresolved"):
        raise ValueError("invalid expectations review_status")
    native_by_id = {s["scenario"]: s for s in native_batch.get("scenarios", [])}
    forge_by_id = {s["scenario"]: s for s in external_forge_batch.get("scenarios", [])}
    exp_by_id = {s["scenario"]: s for s in expectations_batch.get("cases", [])}

    if not exp_by_id:
        raise ValueError("expectations batch contains zero cases")
    if set(native_by_id) != set(exp_by_id) or set(forge_by_id) != set(exp_by_id):
        raise ValueError("scenario set mismatch across native, external Forge, and expectations")

    results = []
    agreed = 0
    disagreed = 0
    awaiting_review = 0
    forge_matches_native = 0

    for sid in sorted(exp_by_id):
        exp_case = exp_by_id[sid]
        if not exp_case.get("rules") or not str(exp_case.get("reasoning", "")).strip():
            raise ValueError(f"scenario {sid} lacks CR citations or reasoning")
        n_obs = [normalize_generic_checkpoint(c) for c in native_by_id[sid]["observations"]]
        f_obs = [normalize_generic_checkpoint(c) for c in forge_by_id[sid]["observations"]]
        e_obs = [normalize_generic_checkpoint(c) for c in exp_case["observations"]]
        if len(n_obs) != len(e_obs) or len(f_obs) != len(e_obs):
            raise ValueError(f"checkpoint count mismatch in scenario {sid}")
        if [c["checkpoint"] for c in n_obs] != [c["checkpoint"] for c in e_obs] or [
            c["checkpoint"] for c in f_obs
        ] != [c["checkpoint"] for c in e_obs]:
            raise ValueError(f"checkpoint order mismatch in scenario {sid}")

        native_eq_forge = n_obs == f_obs
        if native_eq_forge:
            forge_matches_native += 1
        all_match_expected = (n_obs == e_obs) and (f_obs == e_obs)
        if not all_match_expected:
            status = "disagreed"
            disagreed += 1
        elif review_status == "reviewed":
            status = "agreed"
            agreed += 1
        else:
            status = "awaiting-review"
            awaiting_review += 1
        results.append(
            {
                "scenario": sid,
                "status": status,
                "nativeMatchesForge": native_eq_forge,
                "nativeMatchesExpected": n_obs == e_obs,
                "forgeMatchesExpected": f_obs == e_obs,
                "checkpoints": len(e_obs),
            }
        )

    return {
        "kind": "external-json-differential-comparison",
        "expectationReview": review_status,
        "scenariosTotal": len(results),
        "scenariosAgreed": agreed,
        "scenariosDisagreed": disagreed,
        "scenariosAwaitingReview": awaiting_review,
        "scenariosNativeMatchesForge": forge_matches_native,
        "results": results,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)

    p_ret = sub.add_parser("retained-check", help="Compare live native traces vs pinned retained Forge/XMage traces")
    p_ret.add_argument("--native-instant", type=Path, required=True)
    p_ret.add_argument("--native-copies", type=Path, required=True)
    p_ret.add_argument("--out", type=Path, default=None)

    p_ext = sub.add_parser("compare-external", help="Compare external Forge JSON batch vs native + expectations")
    p_ext.add_argument("--native", type=Path, required=True)
    p_ext.add_argument("--forge", type=Path, required=True)
    p_ext.add_argument("--expectations", type=Path, required=True)
    p_ext.add_argument("--out", type=Path, default=None)

    args = parser.parse_args(argv)
    if args.mode == "retained-check":
        report = run_retained_comparison(ROOT, args.native_instant, args.native_copies)
        text = json.dumps(report, indent=2)
        if args.out is not None:
            args.out.parent.mkdir(parents=True, exist_ok=True)
            args.out.write_text(text + "\n", encoding="utf-8")
        print(text)
        ok = (
            report["summary"]["scenariosAgreed"] == report["summary"]["totalScenarios"]
            and report["summary"]["scenariosDisagreed"] == 0
            and report["summary"]["forgeCheckpointsMatchingNative"]
            == report["summary"]["totalCheckpoints"]
            and report["summary"]["xmageCheckpointsMatchingNative"]
            == report["summary"]["totalCheckpoints"]
        )
        return 0 if ok else 1

    native_json = json.loads(args.native.read_text(encoding="utf-8-sig"))
    forge_json = json.loads(args.forge.read_text(encoding="utf-8-sig"))
    exp_json = json.loads(args.expectations.read_text(encoding="utf-8-sig"))
    report = compare_external_json_batch(native_json, forge_json, exp_json)
    text = json.dumps(report, indent=2)
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n", encoding="utf-8")
    print(text)
    ok = (
        report["scenariosAgreed"] == report["scenariosTotal"]
        and report["scenariosDisagreed"] == 0
    )
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
