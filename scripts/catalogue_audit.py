"""Full catalogue execution and player-view audits on one reproducible snapshot."""
from __future__ import annotations

from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import subprocess
from typing import Any

import catalog_refresh

ROOT = Path(__file__).resolve().parents[1]
WIRE_TEST = "native_game::tests::wire_audit::gate2_wire_reachability_audit_all_current_bound_programs"


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def prepare(directory: Path, resume: bool) -> tuple[Path, Path]:
    """Freeze the live feeds and vocabulary together. Resume never changes inputs."""
    directory.mkdir(parents=True, exist_ok=True)
    snapshot = directory / "current.jsonl.gz"
    vocabulary = directory / "vocabulary.json"
    receipt = directory / "inputs.json"
    if resume:
        inputs = json.loads(receipt.read_bytes())
        if inputs["snapshot"] != digest(snapshot) or inputs["vocabulary"] != digest(vocabulary):
            raise ValueError("Audit input changed since the run started")
        return snapshot, vocabulary
    if receipt.exists():
        raise FileExistsError("Choose a fresh output directory or use --resume")
    oracle_meta, oracle, _ = catalog_refresh.fetch_or_reuse_scryfall_snapshot(directory, None)
    full_meta, full, _ = catalog_refresh.fetch_or_reuse_scryfall_snapshot(directory, None, full_catalog=True)
    catalog_refresh.combine_snapshots(oracle, full, snapshot)
    vocabulary.write_bytes(subprocess.check_output([
        "cargo", "run", "--locked", "--profile", "dev-fast", "--manifest-path",
        "services/application/Cargo.toml", "--bin", "live_creature_vocabulary",
    ], cwd=ROOT))
    receipt.write_text(json.dumps({
        "snapshot": digest(snapshot), "vocabulary": digest(vocabulary),
        "feeds": [json.loads(p.read_bytes()) for p in (oracle_meta, full_meta)],
    }, indent=2), encoding="utf-8")
    return snapshot, vocabulary


def outcomes(path: Path) -> dict[str, str]:
    result: dict[str, str] = {}
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            row = json.loads(line)
            key = row["oracle_id"] or row["printing_id"]
            if not key or key in result:
                raise ValueError(f"Missing or duplicate identity in {path.name}: {key}")
            result[key] = row["status"]
    return result


def reconcile(directory: Path, snapshot_hash: str) -> dict[str, Any]:
    """Fail closed on incomplete reports even if both processes exited successfully."""
    live = json.loads((directory / "live/live-audit-summary.json").read_bytes())
    wire = json.loads((directory / "wire/wire-summary.json").read_bytes())
    gameplay = outcomes(directory / "live/live-audit-cards.jsonl")
    views = outcomes(directory / "wire/wire-cards.jsonl")
    total = len(gameplay)
    if not (
        total and gameplay.keys() == views.keys()
        and live["source_sha256"] == wire["source_sha256"] == snapshot_hash
        and live["eligible"] == wire["eligible"] == total
        and live["compiled_ok"] + live["compiled_failed"] == live["total_cards"] == total
        and live["skipped"] == wire["skipped"] == 0
        and sum(wire["outcomes"].values()) == total
    ):
        raise ValueError("Audit inputs, coverage or identity sets disagree")
    return {
        "sourceSha256": snapshot_hash, "eligible": total,
        "gameplay": dict(sorted(Counter(gameplay.values()).items())),
        "wire": dict(sorted(Counter(views.values()).items())),
        "allExercisedAndProjected": all(
            gameplay[key] == "exercised" and views[key] == "projected" for key in gameplay
        ),
    }


def run(directory: Path, resume: bool, workers: int) -> int:
    if workers < 1:
        raise ValueError("A positive worker count is required")
    snapshot, vocabulary = prepare(directory, resume)
    environment = dict(
        os.environ, SPELLWAKE_CATALOGUE_INPUT=str(snapshot),
        SPELLWAKE_CREATURE_VOCABULARY_INPUT=str(vocabulary),
        SPELLWAKE_AUDIT_OUTPUT=str(directory / "wire"), SPELLWAKE_AUDIT_WORKERS=str(workers),
    )
    commands = [
        ["cargo", "run", "--locked", "--release", "-p", "spellwake-card-programs",
         "--bin", "spellwake-live-audit", "--", "--snapshot", str(snapshot),
         "--vocab", str(vocabulary), "--threads", str(workers), "--out-dir", str(directory / "live")],
        ["cargo", "test", "--locked", "--profile", "dev-fast", "--manifest-path",
         "services/application/Cargo.toml", "--lib", WIRE_TEST, "--", "--ignored", "--exact", "--nocapture"],
    ]
    # A failed execution check must not prevent the independent projection check.
    codes = [subprocess.run(cmd, cwd=ROOT, env=environment, check=False).returncode for cmd in commands]
    summary = reconcile(directory, digest(snapshot))
    summary["exitCodes"] = codes
    report = json.dumps(summary, indent=2)
    (directory / "summary.json").write_text(report + "\n", encoding="utf-8")
    print(report)
    return int(any(codes) or not summary["allExercisedAndProjected"])
