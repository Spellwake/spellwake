"""Inventory interaction boundaries. A route reference is not gameplay proof.

Run python scripts/verify_interaction_pipeline.py [--report PATH] from any directory.
The report links the native definitions to their adapters, decision owners and
consumers. Refuse missing arms even when a wildcard would let a build compile.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
SERVICE = "services/application/src/"
NATIVE = SERVICE + "native_game/"
WIRE = SERVICE + "player_wire/"
CLIENT = "apps/play/src/match/"
CONTRACT = "packages/application-contracts/src/"
SOURCES = {
    "frames": "crates/engine/src/game.rs",
    "projection": NATIVE + "projection/decisions.rs",
    "translation": NATIVE + "translate.rs",
    "wire": WIRE + "decisions.rs",
    "actions": WIRE + "actions.rs",
    "kinds": WIRE + "vocabulary.rs",
    "contract": CONTRACT + "player-decisions.ts",
    "draft": CLIENT + "decision-drafts.ts",
    "route": CLIENT + "decision-routing.ts",
    "fixture": SERVICE + "ai_runtime/affordances/fixtures.rs",
    "schema": SERVICE + "ai_runtime/compact.rs",
}


# Retain old descriptors for stored payloads. These have no top-level
# native producer. Distribution currently arrives inside PromptChoice.
COMPATIBILITY = {
    "PlayerDomain": {"CounterRemoval", "Distribution"},
    "PlayerChoice": {"CounterRemoval", "Distribution"},
    "DecisionKind": {"CounterRemoval", "Distribution", "AttackDirection",
                     "DamageRecipient", "PlaneswalkerType"},
}


def variant_lines(text: str, enum: str) -> dict[str, int]:
    start = text.index("pub enum " + enum + " {")
    end = text.index("\n}", start)
    return {
        match[1]: text.count("\n", 0, start + match.start()) + 1
        for match in re.finditer(r"^    ([A-Z]\w*)\b", text[start:end], re.M)
    }


def position(text: str, pattern: str) -> int | None:
    match = re.search(pattern, text, re.M)
    return text.count("\n", 0, match.start()) + 1 if match else None


def kebab(name: str) -> str:
    return re.sub(r"(?<!^)([A-Z])", r"-\1", name).lower()


def audit(files: dict[str, str]) -> tuple[list[str], list[str]]:
    issues = []
    rows = ["# Decision inventory", "",
            "Line numbers identify source references. They do not certify the outcome, "
            "coverage of every branch, privacy or fixture quality.", ""]
    for key, path in SOURCES.items():
        rows.append(f"- {key} — " + "`" + path + "`")
    for key, enum, checks in [
        ("frames", "RuleFrame", [("projection", r"RuleFrame::{}"), ("translation", r"RuleFrame::{}")]),
        ("wire", "PlayerDomain", [
            ("projection", r"PlayerDomain::{}"),
            ("contract", r'kind:\s*z\.(?:literal\(|enum\(\[[^\]]*)"{}"'),
            ("route", r'^\s+"?{}"?:\s*"(\w+)"'),
            ("fixture", r"PlayerDomain::{}"),
            ("schema", r"PlayerDomain::{}"),
        ]),
        ("wire", "PlayerPromptDomain", [
            ("projection", r"PlayerPromptDomain::{}"),
            ("contract", r'kind:\s*z\.literal\("{}"'),
            ("draft", r'"{}"'),
            ("fixture", r"PlayerPromptDomain::{}"),
            ("schema", r"PlayerPromptDomain::{}"),
        ]),
        ("actions", "PlayerPromptReply", [
            ("translation", r"PlayerPromptReply::{}"),
            ("draft", r'kind:\s*"{}"'),
            ("fixture", r"PlayerPromptReply::{}"),
        ]),
        ("kinds", "DecisionKind", [("projection", r"DecisionKind::{}"), ("contract", r'"{}"')]),
        ("actions", "PlayerAction", [("translation", r"PlayerAction::{}")]),
        ("actions", "PlayerChoice", [("translation", r"PlayerChoice::{}")]),
    ]:
        variants = variant_lines(files[key], enum)
        if not variants:
            raise ValueError("Could not parse " + enum)
        rows += ["", f"## {enum} ({len(variants)})", "",
                 "| Variant | " + key + " | " + " | ".join(k for k, _ in checks) + " |",
                 "|---|---|" + "---|" * len(checks)]
        for name, definition in variants.items():
            columns = [name, str(definition)]
            for target, template in checks:
                literal = kebab(name) if target in ("route", "contract", "draft") else name
                pattern = template.format(re.escape(literal)) + (r"\b" if "::" in template else "")
                source = files[target]
                if target in ("fixture", "schema", "translation"):
                    source = source.split("#[cfg(test)]\nmod tests")[0]
                line = position(source, pattern)
                if name in COMPATIBILITY.get(enum, set()) and target in ("projection", "translation"):
                    if line is not None:
                        issues.append(f"{enum}::{name} now has a native route, review compatibility")
                    columns.append("wire only")
                elif line is None:
                    issues.append(f"{enum}::{name} missing {target}")
                    columns.append("missing")
                elif target == "route":
                    columns.append(f"{re.search(pattern, source, re.M)[1]} ({line})")
                else:
                    columns.append(str(line))
            rows.append("| " + " | ".join(columns) + " |")
    return rows, issues


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    files = {key: (ROOT / path).read_text(encoding="utf8") for key, path in SOURCES.items()}
    rows, issues = audit(files)
    if args.report:
        args.report.write_text("\n".join(rows) + "\n", encoding="utf8")
    print("\n".join(r for r in rows if r.startswith("## ")))
    for problem in issues:
        print(problem)
    return int(bool(issues))


if __name__ == "__main__":
    raise SystemExit(main())
