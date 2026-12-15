"""Discover and execute the native card regressions used by the domain scorecard."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
from uuid import UUID

CATEGORY = "reported-cards"
COMMAND = ["cargo", "test", "--locked", "-p", "spellwake-card-programs", "--test",
           "v2_lowering_gameplay", "reported_cards::", "--", "--ignored", "--test-threads=1"]
RESULT = re.compile(r"^test reported_cards::(\w+) \.\.\. (ok|FAILED)$", re.MULTILINE)


def read_cases(folder: Path) -> list[dict]:
    cases = json.loads((folder / "cases.json").read_bytes())
    faces = json.loads((folder / "oracle-faces.json").read_bytes())
    if not isinstance(cases, list) or not isinstance(faces, dict):
        raise ValueError("invalid reported-card manifest or face catalogue")
    identifiers = set()
    card_by_id = {}
    for case in cases:
        if not isinstance(case, dict) or not all(isinstance(case.get(field), str) for field in
                                                 ("test", "card", "scenario", "source", "oracle_id")):
            raise ValueError("reported-card entries require test, card, scenario, source and oracle_id")
        test = case["test"]
        if not re.fullmatch(r"[a-z][a-z0-9_]*", test) or test in identifiers:
            raise ValueError(f"invalid or duplicate reported-card test {test!r}")
        if case["card"] not in faces or not case["scenario"].strip() or not case["source"].startswith("https://"):
            raise ValueError(f"missing fixture, scenario, or source in {test}")
        oracle_id = UUID(case["oracle_id"])
        if card_by_id.setdefault(oracle_id, case["card"]) != case["card"]:
            raise ValueError(f"conflicting names for Oracle ID {oracle_id}")
        identifiers.add(test)
    if not identifiers:
        raise ValueError("empty reported-card manifest")
    return cases


def parse_results(output: str, returncode: int, expected: set[str]) -> dict[str, dict]:
    rows = RESULT.findall(output)
    names = {name for name, _ in rows}
    if names != expected or len(rows) != len(names):
        raise ValueError(f"incomplete native benchmark: missing={sorted(expected - names)}, "
                         f"unexpected={sorted(names - expected)}, rows={len(rows)}\n{output[-1800:]}")
    summary = re.search(r"^test result: (FAILED|ok)\. (\d+) passed; (\d+) failed; (\d+) ignored", output, re.M)
    failures = sum(status == "FAILED" for _, status in rows)
    if (returncode != (101 if failures else 0) or summary is None
            or summary.groups() != ("FAILED" if failures else "ok", str(len(rows) - failures), str(failures), "0")):
        raise ValueError(f"native benchmark did not finish normally (exit {returncode})\n{output[-1800:]}")
    results = {}
    for name, status in rows:
        row = {"executionStatus": "passing" if status == "ok" else "failing"}
        if status == "FAILED":
            detail = re.search(rf"^---- reported_cards::{name} stdout ----\n(.*?)(?=\n\n----|\n\nfailures:|\Z)",
                               output, re.M | re.S)
            row["failure"] = detail.group(1).strip() if detail else "native assertion failed"
            row["failureStage"] = "card-compilation" if " did not compile:" in row["failure"] else "scenario"
        results[name] = row
    return results


def execute(repo: Path, expected: set[str]) -> dict[str, dict]:
    # Reported faces include Star Trek. Pin their vocabulary to rule 205.3m from
    # https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    env = dict(os.environ)
    env.setdefault("RUST_MIN_STACK", "67108864")
    env["SPELLWAKE_CREATURE_VOCABULARY_INPUT"] = str(
        repo / "tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json"
    )
    run = subprocess.run(COMMAND, cwd=repo, env=env, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    return parse_results(run.stdout, run.returncode, expected)
