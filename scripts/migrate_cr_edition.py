#!/usr/bin/env python3
"""Migrate declarative rules benchmark packs across WotC Comprehensive Rules editions.

Matches the live benchmark schema (`rules_edition.edition`, `rules_edition.source_url`,
and `rules_edition.cited_rules` objects `[{"rule": ..., "summary": ...}]`), supporting
both bare date (`YYYY-MM-DD`) and formatted (`MTG Comprehensive Rules (YYYY-MM-DD)`)
edition strings. Applies deterministic CR rule-number renamings from `cr-edition-map.json`
while refusing to auto-migrate packs citing any rule flagged under `substantive_changes`.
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
DEFAULT_MAP_PATH = DEFAULT_BENCHMARKS_ROOT / "cr-edition-map.json"
EDITION_DATE_RE = re.compile(r"\b(\d{4}-\d{2}-\d{2})\b")


def extract_edition_date(edition_value: Any) -> str | None:
    if not isinstance(edition_value, str):
        return None
    m = EDITION_DATE_RE.search(edition_value)
    return m.group(1) if m else None


def _rewrite_rule_strings(rules: list[Any], renumbered: dict[str, str]) -> tuple[list[Any], int]:
    out: list[Any] = []
    seen: set[str] = set()
    changed = 0
    for rule in rules:
        if not isinstance(rule, str):
            out.append(rule)
            continue
        mapped = renumbered.get(rule, rule)
        if mapped != rule:
            changed += 1
        if mapped not in seen:
            seen.add(mapped)
            out.append(mapped)
    return out, changed


def _rewrite_cited_rule_objects(
    cited_rules: list[Any], renumbered: dict[str, str]
) -> tuple[list[Any], int]:
    out: list[Any] = []
    seen: set[str] = set()
    changed = 0
    for entry in cited_rules:
        if not isinstance(entry, dict) or not isinstance(entry.get("rule"), str):
            out.append(entry)
            continue
        old_rule = entry["rule"]
        mapped = renumbered.get(old_rule, old_rule)
        if mapped != old_rule:
            changed += 1
        if mapped in seen:
            continue
        seen.add(mapped)
        new_entry = dict(entry)
        new_entry["rule"] = mapped
        out.append(new_entry)
    return out, changed


def find_migration(
    edition_map: dict[str, Any], from_edition: str, to_edition: str
) -> dict[str, Any]:
    for entry in edition_map.get("migrations", []):
        if (
            isinstance(entry, dict)
            and entry.get("from_edition") == from_edition
            and entry.get("to_edition") == to_edition
        ):
            return entry
    raise ValueError(
        f"No migration entry found for {from_edition!r} -> {to_edition!r} in cr-edition-map.json"
    )


def migrate_pack_data(
    doc: dict[str, Any],
    *,
    from_edition: str,
    to_edition: str,
    to_source_url: str | None = None,
    renumbered: dict[str, str],
    substantive_rules: set[str],
) -> tuple[dict[str, Any], list[str], int]:
    """Return (updated_doc, flagged_substantive_rules, rewritten_count)."""
    rules_edition = doc.get("rules_edition")
    if not isinstance(rules_edition, dict):
        return doc, [], 0
    current_date = extract_edition_date(rules_edition.get("edition"))
    if current_date != from_edition:
        return doc, [], 0

    cited: set[str] = set()
    for entry in rules_edition.get("cited_rules", []):
        if isinstance(entry, dict) and isinstance(entry.get("rule"), str):
            cited.add(entry["rule"])
    for case in doc.get("cases", []):
        if not isinstance(case, dict):
            continue
        for r in case.get("rules", []):
            if isinstance(r, str):
                cited.add(r)
        for inv in case.get("invariants", []):
            if isinstance(inv, dict):
                for r in inv.get("rules", []):
                    if isinstance(r, str):
                        cited.add(r)

    flagged = sorted(cited & substantive_rules)
    if flagged:
        return doc, flagged, 0

    updated = json.loads(json.dumps(doc))
    rewrites = 0
    old_ed = updated["rules_edition"]["edition"]
    updated["rules_edition"]["edition"] = old_ed.replace(from_edition, to_edition, 1)
    if to_source_url:
        updated["rules_edition"]["source_url"] = to_source_url
    if isinstance(updated["rules_edition"].get("cited_rules"), list):
        new_cited, n = _rewrite_cited_rule_objects(
            updated["rules_edition"]["cited_rules"], renumbered
        )
        updated["rules_edition"]["cited_rules"] = new_cited
        rewrites += n

    for case in updated.get("cases", []):
        if not isinstance(case, dict):
            continue
        if isinstance(case.get("rules"), list):
            new_rules, n = _rewrite_rule_strings(case["rules"], renumbered)
            case["rules"] = new_rules
            rewrites += n
        for inv in case.get("invariants", []):
            if isinstance(inv, dict) and isinstance(inv.get("rules"), list):
                new_inv, n = _rewrite_rule_strings(inv["rules"], renumbered)
                inv["rules"] = new_inv
                rewrites += n

    return updated, [], rewrites


def migrate_benchmarks(
    *,
    benchmarks_root: Path = DEFAULT_BENCHMARKS_ROOT,
    map_path: Path = DEFAULT_MAP_PATH,
    from_edition: str,
    to_edition: str,
    apply: bool = False,
) -> dict[str, Any]:
    edition_map = json.loads(map_path.read_text(encoding="utf-8"))
    migration = find_migration(edition_map, from_edition, to_edition)
    renumbered = {
        str(k): str(v) for k, v in (migration.get("renumbered") or {}).items()
    }
    to_source_url = migration.get("to_source_url")
    if to_source_url is not None and not isinstance(to_source_url, str):
        to_source_url = None
    substantive_rules = {
        str(item["rule"])
        for item in (migration.get("substantive_changes") or [])
        if isinstance(item, dict) and item.get("requires_manual_audit", True) and "rule" in item
    }

    migrated: list[str] = []
    flagged_packs: dict[str, list[str]] = {}
    skipped = 0
    total_rewrites = 0

    for path in sorted(benchmarks_root.rglob("*.benchmark.json")):
        doc = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(doc, dict):
            continue
        rules_edition = doc.get("rules_edition")
        if not isinstance(rules_edition, dict) or extract_edition_date(rules_edition.get("edition")) != from_edition:
            skipped += 1
            continue
        updated, flagged, rewrites = migrate_pack_data(
            doc,
            from_edition=from_edition,
            to_edition=to_edition,
            to_source_url=to_source_url,
            renumbered=renumbered,
            substantive_rules=substantive_rules,
        )
        rel = path.relative_to(benchmarks_root).as_posix()
        if flagged:
            flagged_packs[rel] = flagged
            continue
        migrated.append(rel)
        total_rewrites += rewrites
        if apply:
            path.write_text(json.dumps(updated, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    return {
        "from_edition": from_edition,
        "to_edition": to_edition,
        "apply": apply,
        "migrated_packs": migrated,
        "flagged_for_manual_audit": flagged_packs,
        "skipped_packs": skipped,
        "rule_rewrites": total_rewrites,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--from", dest="from_edition", required=True, help="Source CR edition date (YYYY-MM-DD).")
    parser.add_argument("--to", dest="to_edition", required=True, help="Target CR edition date (YYYY-MM-DD).")
    parser.add_argument("--map", type=Path, default=DEFAULT_MAP_PATH, help="Path to cr-edition-map.json.")
    parser.add_argument("--benchmarks-root", type=Path, default=DEFAULT_BENCHMARKS_ROOT, help="Benchmarks directory.")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="Report planned migrations without writing files (default).")
    mode.add_argument("--apply", action="store_true", help="Write migrated benchmark packs to disk.")
    args = parser.parse_args()

    result = migrate_benchmarks(
        benchmarks_root=args.benchmarks_root,
        map_path=args.map,
        from_edition=args.from_edition,
        to_edition=args.to_edition,
        apply=args.apply,
    )
    print(json.dumps(result, indent=2))
    if result["flagged_for_manual_audit"]:
        print(
            f"Manual audit required for {len(result['flagged_for_manual_audit'])} pack(s) "
            f"citing substantive CR changes.",
            file=sys.stderr,
        )
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
