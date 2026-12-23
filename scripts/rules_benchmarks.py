#!/usr/bin/env python3
"""Validate and summarize Spellwake's test registry and Rules Engine benchmarks.

Enforces strict structural and honesty invariants on:
1. tests/registry.json and every tests/domains/<slug>/suite.json manifest.
2. Every declarative MTG interaction benchmark under
   tests/domains/rules-engine/benchmarks/**/*.benchmark.json.

Honesty invariants:
- Preemptive benchmarks with execution_status='pending-engine' are validated
  structurally and counted as pending, never as passing.
- A benchmark cannot declare execution_status='passing' without an explicit
  execution_receipt naming the command, timestamp, and engine target.
- Any validation error or execution_status='failing' produces a red badge and
  exits non-zero.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
REGISTRY_PATH = ROOT / "tests" / "registry.json"
BENCHMARKS_ROOT = ROOT / "tests" / "domains" / "rules-engine" / "benchmarks"

sys.path.insert(0, str(Path(__file__).resolve().parent))
import badge_svg  # noqa: E402
import reported_card_benchmarks as native  # noqa: E402

SLUG_RE = re.compile(r"^[a-z0-9-]+$")
BENCHMARK_ID_RE = re.compile(r"^[a-z0-9-]+/[a-z0-9-]+$")
CAPABILITY_RE = re.compile(r"^[a-z0-9-]+\.[a-z0-9-]+$")
RULE_RE = re.compile(r"^[0-9]{3}(\.[0-9]+[a-z]?)?$")
UUID_RE = re.compile(
    r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
)
ALIAS_RE = re.compile(r"^[a-z0-9_-]+$")

VALID_EXECUTION_STATUSES = {
    "pending-engine",
    "ready",
    "passing",
    "failing",
    "blocked",
}
VALID_REVIEW_STATUSES = {
    "draft",
    "pending-independent-review",
    "reviewed",
}
VALID_ZONES = {
    "LIBRARY",
    "HAND",
    "BATTLEFIELD",
    "GRAVEYARD",
    "STACK",
    "EXILE",
    "COMMAND",
    "STICKER_DECK",
}
VALID_ACTION_KINDS = {
    "play-land",
    "cast-spell",
    "cast-from-library",
    "attempt-illegal-cast",
    "resolve-top",
    "resolve-all",
    "advance-phase",
    "advance-to-next-turn",
    "activate-ability",
    "activate-mana-ability",
    "attempt-illegal-activation",
    "special-action",
    "declare-attackers",
    "pay-attack-cost",
    "attempt-illegal-attack",
    "declare-blockers",
    "attempt-illegal-block",
    "assign-combat-damage",
    "choose-replacement-order",
    "pass-priority",
    "check-sba",
    "player-leaves-game",
}
VALID_ASSERTION_KINDS = {
    "object-zone",
    "object-controller",
    "object-name",
    "object-colors",
    "object-types",
    "object-subtypes",
    "object-stats",
    "object-counters",
    "object-tapped",
    "object-face-down",
    "object-flipped",
    "object-attached-to",
    "object-phased-out",
    "object-damage-marked",
    "object-abilities-present",
    "object-abilities-absent",
    "object-chapter-abilities",
    "stack-contains",
    "stack-order",
    "stack-empty",
    "trigger-count",
    "trigger-not-fired",
    "action-rejected",
    "choice-accepted",
    "damage-assigned",
    "combat-blocked-status",
    "spell-total-cost",
    "spell-mana-value",
    "mana-pool",
    "library-order",
    "turn-order",
    "player-life",
    "player-alive",
    "player-cards-drawn",
    "game-result",
    "token-count",
    "token-stats",
    "sba-not-sacrificed",
    "sba-sacrificed",
    "player-poison",
    "player-monarch",
    "day-night",
    "emblem-count",
    "face-down-revealed",
    "face-down-exile-viewer",
    "state-unchanged",
}
VALID_TABLE_VARIANTS = {
    "standard_ffa",
    "two_headed_giant",
    "three_headed_giant",
    "emperor",
    "kingdoms",
    "archenemy",
}
EXCLUDED_CARD_LAYOUTS = {"art_series", "vanguard"}
ALLOWED_STRUCTURED_CHOICE_KEYS = {
    "abundance",
    "alt_cost",
    "aura_attach",
    "cascade_cast",
    "choose_player",
    "chosen_color",
    "copy_donor",
    "copy_targets",
    "damage_source",
    "discard",
    "exile",
    "knowledge_pool_cast",
    "madness_cast",
    "objects",
    "pile_choice",
    "pile_split",
    "pile_splitter",
    "proliferate",
    "rebound_cast",
    "return_commander",
    "shock_pay_life",
    "show_and_tell",
    "suspend_cast",
    "team_life_recipient",
    "sylvan_draw",
    "target",
    "trigger_target",
}
VALID_DAY_NIGHT_STATES = {"DAY", "NIGHT", "NEITHER"}
VALID_SUITE_CATEGORIES = {"core-engine", "service-domain", "client-ui"}
VALID_READINESS_STAGES = {
    "active",
    "hold-for-rules-engine",
    "automated-daily-polling",
}
VALID_CHECK_KINDS = {"cargo", "bun", "python", "playwright"}


def _load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def validate_registry(
    registry_path: Path = REGISTRY_PATH,
    repo_root: Path = ROOT,
) -> list[str]:
    """Validate tests/registry.json and every domain suite.json it references."""
    errors: list[str] = []
    if not registry_path.is_file():
        return [f"Missing test registry: {registry_path}"]

    try:
        registry = _load_json(registry_path)
    except json.JSONDecodeError as exc:
        return [f"Invalid JSON in {registry_path}: {exc}"]

    if not isinstance(registry, dict) or registry.get("schemaVersion") != 1:
        errors.append("tests/registry.json must be an object with schemaVersion == 1")
        return errors

    domains = registry.get("domains")
    if not isinstance(domains, list) or not domains:
        errors.append("tests/registry.json must contain a non-empty 'domains' list")
        return errors

    seen_slugs: set[str] = set()
    for index, entry in enumerate(domains):
        if not isinstance(entry, dict):
            errors.append(f"registry.domains[{index}] must be an object")
            continue
        slug = entry.get("slug")
        suite_rel = entry.get("suitePath")
        if not isinstance(slug, str) or not SLUG_RE.match(slug):
            errors.append(f"registry.domains[{index}].slug is invalid: {slug!r}")
            continue
        if slug in seen_slugs:
            errors.append(f"Duplicate domain slug in registry: {slug}")
            continue
        seen_slugs.add(slug)

        if not isinstance(suite_rel, str) or not suite_rel:
            errors.append(f"Domain '{slug}' missing suitePath")
            continue
        suite_path = repo_root / suite_rel
        if not suite_path.is_file():
            errors.append(f"Domain '{slug}' suite manifest not found: {suite_rel}")
            continue
        errors.extend(_validate_suite_manifest(suite_path, expected_slug=slug))

    # Ensure no orphan domain suite directories exist outside registry.json.
    domains_dir = repo_root / "tests" / "domains"
    if domains_dir.is_dir():
        for child in sorted(domains_dir.iterdir()):
            if child.is_dir() and (child / "suite.json").is_file():
                if child.name not in seen_slugs:
                    errors.append(
                        f"Domain suite '{child.name}' exists under tests/domains/ but is not registered in tests/registry.json"
                    )

    return errors


def _validate_suite_manifest(path: Path, *, expected_slug: str) -> list[str]:
    errors: list[str] = []
    rel = path.as_posix()
    try:
        suite = _load_json(path)
    except json.JSONDecodeError as exc:
        return [f"{rel}: invalid JSON: {exc}"]

    if not isinstance(suite, dict):
        return [f"{rel}: manifest must be a JSON object"]

    if suite.get("schemaVersion") != 1:
        errors.append(f"{rel}: schemaVersion must be 1")
    if suite.get("slug") != expected_slug:
        errors.append(
            f"{rel}: slug {suite.get('slug')!r} does not match registry slug {expected_slug!r}"
        )
    if not isinstance(suite.get("label"), str) or not suite["label"].strip():
        errors.append(f"{rel}: label must be a non-empty string")
    if suite.get("category") not in VALID_SUITE_CATEGORIES:
        errors.append(
            f"{rel}: category must be one of {sorted(VALID_SUITE_CATEGORIES)}"
        )
    if suite.get("readinessStage") not in VALID_READINESS_STAGES:
        errors.append(
            f"{rel}: readinessStage must be one of {sorted(VALID_READINESS_STAGES)}"
        )
    if not isinstance(suite.get("localOnly"), bool):
        errors.append(f"{rel}: localOnly must be a boolean")

    subdomains = suite.get("subdomains", [])
    if not isinstance(subdomains, list):
        errors.append(f"{rel}: subdomains must be a list when present")
    else:
        seen_sub_slugs: set[str] = set()
        for idx, sub in enumerate(subdomains):
            if not isinstance(sub, dict):
                errors.append(f"{rel}: subdomains[{idx}] must be an object")
                continue
            sub_slug = sub.get("slug")
            if not isinstance(sub_slug, str) or not SLUG_RE.match(sub_slug):
                errors.append(f"{rel}: subdomains[{idx}].slug is invalid: {sub_slug!r}")
            elif sub_slug in seen_sub_slugs:
                errors.append(f"{rel}: duplicate subdomain slug {sub_slug!r}")
            else:
                seen_sub_slugs.add(sub_slug)
            if not isinstance(sub.get("label"), str) or not sub["label"].strip():
                errors.append(f"{rel}: subdomains[{idx}].label must be non-empty")
            if not isinstance(sub.get("description"), str) or not sub["description"].strip():
                errors.append(f"{rel}: subdomains[{idx}].description must be non-empty")
            unqual = sub.get("unqualifiedReason")
            if unqual is not None and (not isinstance(unqual, str) or not unqual.strip()):
                errors.append(f"{rel}: subdomains[{idx}].unqualifiedReason must be null or a non-empty string")

    checks = suite.get("checks")
    if not isinstance(checks, dict):
        errors.append(f"{rel}: checks must be an object")
        return errors

    for bucket in ("rust", "frontend", "browserE2e", "python"):
        items = checks.get(bucket, [])
        if not isinstance(items, list):
            errors.append(f"{rel}: checks.{bucket} must be a list")
            continue
        for i, cmd in enumerate(items):
            if not isinstance(cmd, dict):
                errors.append(f"{rel}: checks.{bucket}[{i}] must be an object")
                continue
            if cmd.get("kind") not in VALID_CHECK_KINDS:
                errors.append(
                    f"{rel}: checks.{bucket}[{i}].kind must be one of {sorted(VALID_CHECK_KINDS)}"
                )
            if not isinstance(cmd.get("label"), str) or not cmd["label"].strip():
                errors.append(f"{rel}: checks.{bucket}[{i}].label must be non-empty")
            args = cmd.get("args")
            if not isinstance(args, list) or not args or not all(isinstance(a, str) for a in args):
                errors.append(
                    f"{rel}: checks.{bucket}[{i}].args must be a non-empty list of strings"
                )

    db_filters = checks.get("postgresDbFilters", [])
    if not isinstance(db_filters, list) or not all(
        isinstance(f, str) and f.strip() for f in db_filters
    ):
        errors.append(f"{rel}: checks.postgresDbFilters must be a list of non-empty strings")

    return errors


def validate_benchmark_spec(
    data: Any,
    *,
    path: Path,
    benchmarks_root: Path = BENCHMARKS_ROOT,
) -> list[str]:
    """Validate one rules-engine benchmark JSON payload against the v1 contract."""
    errors: list[str] = []
    label = path.as_posix()

    if not isinstance(data, dict):
        return [f"{label}: top-level document must be a JSON object"]

    if data.get("schema_version") != 1:
        errors.append(f"{label}: schema_version must be 1")

    strict_mode = False
    if "strict_mode" in data:
        if data["strict_mode"] is not True:
            errors.append(
                f"{label}: strict_mode must be true when present (omit only for legacy packs)"
            )
        else:
            strict_mode = True
    strict_only_assertions = {
        "player-poison",
        "player-monarch",
        "day-night",
        "emblem-count",
        "face-down-revealed",
        "face-down-exile-viewer",
        "state-unchanged",
    }
    if not strict_mode and isinstance(data.get("cases"), list):
        for c in data["cases"]:
            if not isinstance(c, dict):
                continue
            init_c = c.get("initial_state")
            if isinstance(init_c, dict) and (
                any(
                    k in init_c
                    for k in (
                        "variant",
                        "table_variant",
                        "range_of_influence",
                        "teams",
                        "emperor",
                        "commander_format",
                    )
                )
                or (
                    isinstance(init_c.get("players"), list)
                    and any(
                        isinstance(p, dict) and ("team" in p or "speed" in p)
                        for p in init_c["players"]
                    )
                )
            ):
                errors.append(
                    f"{label}: multiplayer/variant/strict initial_state fields require explicit strict_mode: true"
                )
                break
            steps_c = c.get("steps")
            if isinstance(steps_c, list):
                uses_strict_feature = False
                for st in steps_c:
                    if not isinstance(st, dict):
                        continue
                    act_c = st.get("action")
                    if (
                        isinstance(act_c, dict)
                        and isinstance(act_c.get("choices"), dict)
                        and (set(act_c["choices"].keys()) & ALLOWED_STRUCTURED_CHOICE_KEYS)
                    ):
                        uses_strict_feature = True
                        break
                    cp_c = st.get("checkpoint")
                    if isinstance(cp_c, dict) and isinstance(cp_c.get("assertions"), list):
                        if any(
                            isinstance(a, dict) and a.get("kind") in strict_only_assertions
                            for a in cp_c["assertions"]
                        ):
                            uses_strict_feature = True
                            break
                if uses_strict_feature:
                    errors.append(
                        f"{label}: structured choices or v1.1 strict assertions require explicit strict_mode: true"
                    )
                    break

    expected_category = path.parent.name
    expected_stem = path.name.removesuffix(".benchmark.json")
    expected_id = f"{expected_category}/{expected_stem}"

    bench_id = data.get("id")
    category = data.get("category")
    if not isinstance(category, str) or not SLUG_RE.match(category):
        errors.append(f"{label}: category must be kebab-case, got {category!r}")
    elif path.parent != benchmarks_root and category != expected_category:
        errors.append(
            f"{label}: category {category!r} must match parent directory {expected_category!r}"
        )

    if not isinstance(bench_id, str) or not BENCHMARK_ID_RE.match(bench_id):
        errors.append(f"{label}: id must match '<category>/<slug>', got {bench_id!r}")
    elif path.parent != benchmarks_root and bench_id != expected_id:
        errors.append(
            f"{label}: id {bench_id!r} must match relative path '{expected_id}'"
        )

    if not isinstance(data.get("title"), str) or len(data["title"].strip()) < 4:
        errors.append(f"{label}: title must be a string with at least 4 characters")

    exec_status = data.get("execution_status")
    if exec_status not in VALID_EXECUTION_STATUSES:
        errors.append(
            f"{label}: execution_status must be one of {sorted(VALID_EXECUTION_STATUSES)}"
        )

    receipt = data.get("execution_receipt")
    if exec_status == "passing":
        if not isinstance(receipt, dict):
            errors.append(
                f"{label}: execution_status='passing' requires a non-null execution_receipt"
            )
        else:
            for req in ("command", "verified_at", "engine_target"):
                if not isinstance(receipt.get(req), str) or not receipt[req].strip():
                    errors.append(
                        f"{label}: execution_receipt.{req} must be a non-empty string"
                    )
    elif exec_status == "pending-engine" and receipt is not None:
        errors.append(
            f"{label}: execution_status='pending-engine' must have execution_receipt=null"
        )

    if data.get("review_status") not in VALID_REVIEW_STATUSES:
        errors.append(
            f"{label}: review_status must be one of {sorted(VALID_REVIEW_STATUSES)}"
        )

    rules_ed = data.get("rules_edition")
    cited_rule_set: set[str] = set()
    if not isinstance(rules_ed, dict):
        errors.append(f"{label}: rules_edition must be an object")
    else:
        if not isinstance(rules_ed.get("edition"), str) or len(rules_ed["edition"].strip()) < 4:
            errors.append(f"{label}: rules_edition.edition must be non-empty")
        if not isinstance(rules_ed.get("source_url"), str) or len(rules_ed["source_url"].strip()) < 8:
            errors.append(f"{label}: rules_edition.source_url must be non-empty")
        cited = rules_ed.get("cited_rules")
        if not isinstance(cited, list) or not cited:
            errors.append(f"{label}: rules_edition.cited_rules must be a non-empty list")
        else:
            for i, entry in enumerate(cited):
                if not isinstance(entry, dict):
                    errors.append(f"{label}: cited_rules[{i}] must be an object")
                    continue
                if not isinstance(entry.get("rule"), str) or not RULE_RE.match(entry["rule"]):
                    errors.append(f"{label}: cited_rules[{i}].rule is invalid: {entry.get('rule')!r}")
                else:
                    cited_rule_set.add(entry["rule"])
                if not isinstance(entry.get("summary"), str) or len(entry["summary"].strip()) < 5:
                    errors.append(f"{label}: cited_rules[{i}].summary must be non-empty")

    provenance = data.get("provenance")
    if not isinstance(provenance, dict):
        errors.append(f"{label}: provenance must be an object")
    else:
        for req in ("source_summary", "scope_notes"):
            if not isinstance(provenance.get(req), str) or len(provenance[req].strip()) < 5:
                errors.append(f"{label}: provenance.{req} must be non-empty")

    caps = data.get("required_capabilities")
    if not isinstance(caps, list) or not caps:
        errors.append(f"{label}: required_capabilities must be a non-empty list")
    else:
        if len(set(caps)) != len(caps):
            errors.append(f"{label}: required_capabilities contains duplicates")
        if caps != sorted(caps):
            errors.append(f"{label}: required_capabilities must be sorted deterministically")
        for cap in caps:
            if not isinstance(cap, str) or not CAPABILITY_RE.match(cap):
                errors.append(
                    f"{label}: invalid capability key {cap!r} (expected '<subsystem>.<capability>')"
                )

    cards = data.get("cards")
    card_aliases: set[str] = set()
    if not isinstance(cards, dict) or not cards:
        errors.append(f"{label}: cards must be a non-empty object")
    else:
        for alias, card in cards.items():
            if not isinstance(alias, str) or not ALIAS_RE.match(alias):
                errors.append(f"{label}: invalid card alias {alias!r}")
                continue
            card_aliases.add(alias)
            if not isinstance(card, dict):
                errors.append(f"{label}: cards.{alias} must be an object")
                continue
            if not isinstance(card.get("name"), str) or not card["name"].strip():
                errors.append(f"{label}: cards.{alias}.name must be non-empty")
            if "oracle_id" not in card:
                errors.append(f"{label}: cards.{alias} missing required 'oracle_id' field (UUID string or null)")
            else:
                oid = card.get("oracle_id")
                if oid is not None and (not isinstance(oid, str) or not UUID_RE.match(oid)):
                    errors.append(f"{label}: cards.{alias}.oracle_id must be a valid UUID or null")
            for req in ("mana_cost", "type_line", "oracle_text"):
                if not isinstance(card.get(req), str):
                    errors.append(f"{label}: cards.{alias}.{req} must be a string")
            layout = card.get("layout")
            if layout is not None and (not isinstance(layout, str) or layout in EXCLUDED_CARD_LAYOUTS):
                errors.append(f"{label}: cards.{alias}.layout is excluded by catalogue policy: {layout!r}")
            if isinstance(card.get("type_line"), str) and not card["type_line"].strip():
                errors.append(f"{label}: cards.{alias}.type_line must be non-empty")

    cases = data.get("cases")
    if not isinstance(cases, list) or not cases:
        errors.append(f"{label}: cases must be a non-empty list")
        return errors

    seen_case_ids: set[str] = set()
    used_cards: set[str] = set()
    for idx, case in enumerate(cases):
        prefix = f"{label}: cases[{idx}]"
        if not isinstance(case, dict):
            errors.append(f"{prefix} must be an object")
            continue
        case_id = case.get("id")
        if not isinstance(case_id, str) or not SLUG_RE.match(case_id):
            errors.append(f"{prefix}.id must be kebab-case")
        elif case_id in seen_case_ids:
            errors.append(f"{prefix}.id duplicate: {case_id}")
        else:
            seen_case_ids.add(case_id)

        for req in ("name", "summary"):
            if not isinstance(case.get(req), str) or len(case[req].strip()) < 4:
                errors.append(f"{prefix}.{req} must be a non-empty string")

        case_rules = case.get("rules")
        if not isinstance(case_rules, list) or not case_rules:
            errors.append(f"{prefix}.rules must be a non-empty list")
        else:
            for r in case_rules:
                if not isinstance(r, str) or not RULE_RE.match(r):
                    errors.append(f"{prefix}.rules contains invalid rule citation {r!r}")
                elif strict_mode and r not in cited_rule_set:
                    errors.append(f"{prefix}.rules cites rule {r!r} not in rules_edition.cited_rules")

        init = case.get("initial_state")
        player_ids: set[str] = set()
        seen_obj_aliases: set[str] = set()
        if not isinstance(init, dict):
            errors.append(f"{prefix}.initial_state must be an object")
        else:
            players = init.get("players")
            if not isinstance(players, list) or len(players) < 2:
                errors.append(f"{prefix}.initial_state.players must list at least 2 players")
            else:
                for p in players:
                    if not isinstance(p, dict) or not isinstance(p.get("id"), str) or not p["id"]:
                        errors.append(f"{prefix}.initial_state.players contains invalid player")
                    else:
                        player_ids.add(p["id"])
                    if isinstance(p, dict) and (isinstance(p.get("life"), bool) or not isinstance(p.get("life"), int)):
                        errors.append(f"{prefix}.initial_state.players life must be an integer")

            table_variant = init.get("table_variant")
            if table_variant is not None and (
                not isinstance(table_variant, str) or table_variant not in VALID_TABLE_VARIANTS
            ):
                errors.append(f"{prefix}.initial_state.table_variant is invalid: {table_variant!r}")
            teams = init.get("teams")
            if teams is not None:
                if not isinstance(teams, dict) or set(teams.keys()) != player_ids:
                    errors.append(f"{prefix}.initial_state.teams must map every declared player")
                else:
                    for tp, tid in teams.items():
                        if isinstance(tid, bool) or not isinstance(tid, int) or not (0 <= tid <= 255):
                            errors.append(f"{prefix}.initial_state.teams[{tp!r}] must be u8 (0..=255), got {tid!r}")
            roi = init.get("range_of_influence")
            if roi is not None and (isinstance(roi, bool) or not isinstance(roi, int) or not (1 <= roi <= 255)):
                errors.append(f"{prefix}.initial_state.range_of_influence must be 1..=255, got {roi!r}")

            if init.get("active_player") not in player_ids:
                errors.append(f"{prefix}.initial_state.active_player must reference a declared player")
            turn_num = init.get("turn_number")
            if isinstance(turn_num, bool) or not isinstance(turn_num, int) or turn_num < 1:
                errors.append(f"{prefix}.initial_state.turn_number must be an integer >= 1")
            if not isinstance(init.get("phase"), str) or not init["phase"].strip():
                errors.append(f"{prefix}.initial_state.phase must be non-empty")

            objs = init.get("objects")
            if not isinstance(objs, list) or not objs:
                errors.append(f"{prefix}.initial_state.objects must be a non-empty list")
            else:
                for o_idx, obj in enumerate(objs):
                    if not isinstance(obj, dict):
                        errors.append(f"{prefix}.initial_state.objects[{o_idx}] must be an object")
                        continue
                    o_alias = obj.get("alias")
                    if not isinstance(o_alias, str) or not ALIAS_RE.match(o_alias):
                        errors.append(f"{prefix}.initial_state.objects[{o_idx}].alias is invalid")
                    elif o_alias in seen_obj_aliases:
                        errors.append(f"{prefix}.initial_state.objects duplicate alias {o_alias!r}")
                    else:
                        seen_obj_aliases.add(o_alias)
                    if obj.get("card") not in card_aliases:
                        errors.append(
                            f"{prefix}.initial_state.objects[{o_idx}].card {obj.get('card')!r} not in cards"
                        )
                    else:
                        used_cards.add(obj["card"])
                    if obj.get("owner") not in player_ids:
                        errors.append(f"{prefix}.initial_state.objects[{o_idx}].owner not in players")
                    if obj.get("controller") not in player_ids:
                        errors.append(f"{prefix}.initial_state.objects[{o_idx}].controller not in players")
                    if obj.get("zone") not in VALID_ZONES:
                        errors.append(f"{prefix}.initial_state.objects[{o_idx}].zone is invalid")

        steps = case.get("steps")
        if not isinstance(steps, list) or not steps:
            errors.append(f"{prefix}.steps must be a non-empty list")
        else:
            checkpoint_ids: set[str] = set()
            for s_idx, step in enumerate(steps, start=1):
                if not isinstance(step, dict):
                    errors.append(f"{prefix}.steps[{s_idx - 1}] must be an object")
                    continue
                if step.get("step") != s_idx:
                    errors.append(
                        f"{prefix}.steps[{s_idx - 1}].step must be sequential ({s_idx}), got {step.get('step')!r}"
                    )
                action = step.get("action")
                if not isinstance(action, dict):
                    errors.append(f"{prefix}.steps[{s_idx - 1}].action must be an object")
                else:
                    if action.get("kind") not in VALID_ACTION_KINDS:
                        errors.append(
                            f"{prefix}.steps[{s_idx - 1}].action.kind is invalid: {action.get('kind')!r}"
                        )
                    actor = action.get("actor")
                    if actor != "game" and actor not in player_ids:
                        errors.append(
                            f"{prefix}.steps[{s_idx - 1}].action.actor {actor!r} must be 'game' or a declared player"
                        )
                    if not isinstance(action.get("description"), str) or len(action["description"].strip()) < 4:
                        errors.append(f"{prefix}.steps[{s_idx - 1}].action.description must be non-empty")
                    if strict_mode:
                        if "x" in action:
                            errors.append(f"{prefix}.steps[{s_idx - 1}].action uses 'x' instead of 'x_value'")
                        if action.get("kind") == "attempt-illegal-attack":
                            has_att_list_key = "attackers" in action
                            atts = action.get("attackers")
                            has_source = (
                                isinstance(action.get("source"), str)
                                and action["source"] in seen_obj_aliases
                            )
                            valid_att_tgts = player_ids | seen_obj_aliases
                            has_atts = isinstance(atts, list) and len(atts) > 0 and all(
                                isinstance(a, dict)
                                and isinstance(a.get("attacker"), str)
                                and a["attacker"] in seen_obj_aliases
                                and (
                                    "target" not in a
                                    or (isinstance(a["target"], str) and a["target"] in valid_att_tgts)
                                )
                                for a in atts
                            )
                            if (has_att_list_key and not has_atts) or (not has_att_list_key and not has_source):
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action attempt-illegal-attack requires non-empty attackers objects or source referencing declared object aliases"
                                )
                        if "replicate" in action:
                            rep = action["replicate"]
                            if isinstance(rep, bool) or not isinstance(rep, int) or not (1 <= rep <= (2**63 - 1)):
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.replicate must be an integer in [1, 2^63-1], got {rep!r}"
                                )
                        if "improvise" in action:
                            imp = action["improvise"]
                            if (
                                not isinstance(imp, list)
                                or not imp
                                or not all(isinstance(x, str) and x in seen_obj_aliases for x in imp)
                            ):
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.improvise must be a non-empty list of declared object aliases"
                                )
                        for res_key in (
                            "discard",
                            "exile",
                            "harmonize_tap",
                            "web_slinging_return",
                            "sneak_return",
                            "behold_object",
                            "bounce",
                        ):
                            if res_key in action:
                                rv = action[res_key]
                                if not isinstance(rv, str) or rv not in seen_obj_aliases:
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.{res_key} {rv!r} must reference a declared object alias"
                                    )
                        for res_key in ("sacrifice", "teamwork_tap"):
                            if res_key in action:
                                rv = action[res_key]
                                ok_res = (isinstance(rv, str) and rv in seen_obj_aliases) or (
                                    isinstance(rv, list)
                                    and len(rv) > 0
                                    and all(isinstance(x, str) and x in seen_obj_aliases for x in rv)
                                )
                                if not ok_res:
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.{res_key} {rv!r} must reference declared object alias(es)"
                                    )
                        if "delve" in action:
                            dv = action["delve"]
                            if not isinstance(dv, list) or not all(
                                isinstance(x, str) and x in seen_obj_aliases for x in dv
                            ):
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.delve must reference declared object aliases"
                                )
                        if action.get("kind") in (
                            "declare-attackers",
                            "attempt-illegal-attack",
                        ) and "target" in action:
                            att_tgt = action["target"]
                            valid_att_tgts = player_ids | seen_obj_aliases
                            if not isinstance(att_tgt, str) or att_tgt not in valid_att_tgts:
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.target {att_tgt!r} must reference a declared player or object alias"
                                )
                        if action.get("kind") in (
                            "cast-spell",
                            "attempt-illegal-cast",
                            "activate-ability",
                            "attempt-illegal-activation",
                        ):
                            valid_tgts = seen_obj_aliases | player_ids | {"top-of-stack"}
                            if "target" in action:
                                tgt_v = action["target"]
                                if not isinstance(tgt_v, str) or tgt_v not in valid_tgts:
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.target {tgt_v!r} must reference a declared player or object alias"
                                    )
                            if "targets" in action:
                                tgts_v = action["targets"]
                                if not isinstance(tgts_v, list) or not all(
                                    isinstance(x, str) and x in valid_tgts for x in tgts_v
                                ):
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.targets must reference declared player or object aliases"
                                    )
                        if action.get("kind") == "attempt-illegal-block":
                            has_block_list_key = "blockers" in action or "blocks" in action
                            blks = action.get("blockers") if "blockers" in action else action.get("blocks")
                            has_pair = (
                                isinstance(action.get("source"), str)
                                and action["source"] in seen_obj_aliases
                                and isinstance(action.get("target"), str)
                                and action["target"] in seen_obj_aliases
                            )
                            has_blks = isinstance(blks, list) and len(blks) > 0 and all(
                                isinstance(b, dict)
                                and isinstance(b.get("blocker"), str)
                                and b["blocker"] in seen_obj_aliases
                                and isinstance(b.get("attacker"), str)
                                and b["attacker"] in seen_obj_aliases
                                for b in blks
                            )
                            if (has_block_list_key and not has_blks) or (not has_block_list_key and not has_pair):
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action attempt-illegal-block requires non-empty blockers or source/target referencing declared object aliases"
                                )
                        if "loyalty" in action:
                            loy = action["loyalty"]
                            loy_ok = False
                            if not isinstance(loy, bool):
                                if isinstance(loy, int):
                                    loy_ok = -(2**31) <= loy <= (2**31 - 1)
                                elif isinstance(loy, str) and re.match(r"^[+-]?[0-9]+$", loy.strip()):
                                    parsed_loy = int(loy.strip())
                                    loy_ok = -(2**31) <= parsed_loy <= (2**31 - 1)
                            if not loy_ok:
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.loyalty must be a 32-bit integer or signed integer string, got {loy!r}"
                                )
                        if "chosen_color" in action:
                            cc = action["chosen_color"]
                            if not isinstance(cc, str) or cc.strip().upper() not in {
                                "W", "U", "B", "R", "G", "WHITE", "BLUE", "BLACK", "RED", "GREEN"
                            }:
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.chosen_color must be a valid color symbol/name, got {cc!r}"
                                )
                        if "chosen_type" in action:
                            ct = action["chosen_type"]
                            if not isinstance(ct, str) or not ct.strip():
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.chosen_type must be a non-empty string, got {ct!r}"
                                )
                        choices = action.get("choices")
                        if isinstance(choices, dict):
                            unknown_ch = set(choices.keys()) - ALLOWED_STRUCTURED_CHOICE_KEYS
                            if unknown_ch:
                                errors.append(
                                    f"{prefix}.steps[{s_idx - 1}].action.choices has unrecognized keys {sorted(unknown_ch)}"
                                )
                            if "objects" in choices:
                                objs = choices["objects"]
                                if isinstance(objs, str):
                                    obj_list = [objs]
                                elif isinstance(objs, list) and objs and all(isinstance(x, str) for x in objs):
                                    obj_list = objs
                                else:
                                    obj_list = None
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.choices.objects must be a non-empty string or list of alias strings"
                                    )
                                if obj_list is not None:
                                    for alias in obj_list:
                                        if alias not in seen_obj_aliases:
                                            errors.append(
                                                f"{prefix}.steps[{s_idx - 1}].action.choices.objects references unknown object alias {alias!r}"
                                            )
                            if "pile_split" in choices:
                                ps = choices["pile_split"]
                                if (
                                    not isinstance(ps, list)
                                    or len(ps) != 2
                                    or not all(isinstance(pile, list) and all(isinstance(x, str) for x in pile) for pile in ps)
                                ):
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.choices.pile_split must be a 2-element list of alias lists"
                                    )
                                else:
                                    seen_ps: set[str] = set()
                                    for p_idx, pile in enumerate(ps):
                                        for alias in pile:
                                            if alias not in seen_obj_aliases:
                                                errors.append(
                                                    f"{prefix}.steps[{s_idx - 1}].action.choices.pile_split[{p_idx}] references unknown object alias {alias!r}"
                                                )
                                            elif alias in seen_ps:
                                                errors.append(
                                                    f"{prefix}.steps[{s_idx - 1}].action.choices.pile_split duplicates alias {alias!r}"
                                                )
                                            else:
                                                seen_ps.add(alias)
                            if "copy_targets" in choices:
                                ct = choices["copy_targets"]
                                if not isinstance(ct, dict) or not ct:
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.choices.copy_targets must be a non-empty player->target map"
                                    )
                                else:
                                    for k_seat, v_tgt in ct.items():
                                        if not isinstance(k_seat, str) or k_seat not in player_ids:
                                            errors.append(
                                                f"{prefix}.steps[{s_idx - 1}].action.choices.copy_targets key {k_seat!r} must be a declared player"
                                            )
                                        if not isinstance(v_tgt, str) or (
                                            v_tgt not in player_ids and v_tgt not in seen_obj_aliases
                                        ):
                                            errors.append(
                                                f"{prefix}.steps[{s_idx - 1}].action.choices.copy_targets[{k_seat!r}] target {v_tgt!r} must be a declared player or object alias"
                                            )
                            if "pile_choice" in choices:
                                pc = choices["pile_choice"]
                                if isinstance(pc, bool) or not isinstance(pc, int) or pc not in (1, 2):
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.choices.pile_choice must be 1 or 2"
                                    )
                            if "pile_splitter" in choices:
                                if not isinstance(choices["pile_splitter"], str) or choices["pile_splitter"] not in player_ids:
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].action.choices.pile_splitter must be a declared player"
                                    )
                        attackers = action.get("attackers")
                        if isinstance(attackers, list):
                            valid_att_tgts = player_ids | seen_obj_aliases
                            for atk in attackers:
                                if isinstance(atk, dict):
                                    if "defender" in atk or "target" not in atk:
                                        errors.append(
                                            f"{prefix}.steps[{s_idx - 1}].action.attackers must use 'target', not 'defender'"
                                        )
                                    elif not isinstance(atk["target"], str) or atk["target"] not in valid_att_tgts:
                                        errors.append(
                                            f"{prefix}.steps[{s_idx - 1}].action.attackers target {atk['target']!r} must reference a declared player or object alias"
                                        )

                if "bind_new_token" in step:
                    bt = step["bind_new_token"]
                    if not isinstance(bt, str) or not bt.strip():
                        errors.append(f"{prefix}.steps[{s_idx - 1}].bind_new_token must be a non-empty string")
                    elif bt in seen_obj_aliases or bt in player_ids:
                        errors.append(
                            f"{prefix}.steps[{s_idx - 1}].bind_new_token {bt!r} collides with an existing alias"
                        )
                    else:
                        seen_obj_aliases.add(bt)

                checkpoint = step.get("checkpoint")
                if checkpoint is not None:
                    if not isinstance(checkpoint, dict):
                        errors.append(f"{prefix}.steps[{s_idx - 1}].checkpoint must be an object")
                    else:
                        cp_id = checkpoint.get("id")
                        if not isinstance(cp_id, str) or not SLUG_RE.match(cp_id):
                            errors.append(f"{prefix}.steps[{s_idx - 1}].checkpoint.id must be kebab-case")
                        elif cp_id in checkpoint_ids:
                            errors.append(f"{prefix}: duplicate checkpoint id {cp_id!r}")
                        else:
                            checkpoint_ids.add(cp_id)
                        assertions = checkpoint.get("assertions")
                        if not isinstance(assertions, list) or not assertions:
                            errors.append(f"{prefix}.steps[{s_idx - 1}].checkpoint.assertions must be non-empty")
                        else:
                            for a_idx, assertion in enumerate(assertions):
                                if not isinstance(assertion, dict) or assertion.get("kind") not in VALID_ASSERTION_KINDS:
                                    errors.append(
                                        f"{prefix}.steps[{s_idx - 1}].checkpoint.assertions[{a_idx}].kind is invalid"
                                    )
                                    continue
                                a_kind = assertion["kind"]
                                a_prefix = f"{prefix}.steps[{s_idx - 1}].checkpoint.assertions[{a_idx}]"
                                if a_kind == "game-result":
                                    has_w_key = "winner" in assertion
                                    has_r_key = "result" in assertion
                                    has_w = isinstance(assertion.get("winner"), str) and assertion["winner"] in player_ids
                                    res = assertion.get("result")
                                    has_r = isinstance(res, str) and (
                                        res in ("draw", "ongoing", "none")
                                        or (res.endswith("-wins") and res[:-5] in player_ids)
                                    )
                                    if "draw" in assertion or (has_w_key and has_r_key) or not (has_w or has_r):
                                        errors.append(f"{a_prefix}: invalid game-result assertion {assertion!r}")
                                elif a_kind == "player-monarch":
                                    if "player" not in assertion or (
                                        assertion["player"] is not None
                                        and (not isinstance(assertion["player"], str) or assertion["player"] not in player_ids)
                                    ):
                                        errors.append(f"{a_prefix}: player-monarch requires declared player or null 'player'")
                                elif a_kind == "player-poison":
                                    pl = assertion.get("player")
                                    cnt = assertion.get("counters", assertion.get("expected"))
                                    if not isinstance(pl, str) or pl not in player_ids:
                                        errors.append(f"{a_prefix}: player-poison requires declared 'player'")
                                    if isinstance(cnt, bool) or not isinstance(cnt, int) or cnt < 0:
                                        errors.append(f"{a_prefix}: player-poison requires non-negative integer 'counters'")
                                elif a_kind == "day-night":
                                    st_val = assertion.get("state", assertion.get("expected"))
                                    if not isinstance(st_val, str) or st_val.upper() not in VALID_DAY_NIGHT_STATES:
                                        errors.append(f"{a_prefix}: day-night requires state in {sorted(VALID_DAY_NIGHT_STATES)}")
                                elif a_kind == "emblem-count":
                                    pl = assertion.get("player")
                                    cnt = assertion.get("count", assertion.get("expected"))
                                    if not isinstance(pl, str) or pl not in player_ids:
                                        errors.append(f"{a_prefix}: emblem-count requires declared 'player'")
                                    if isinstance(cnt, bool) or not isinstance(cnt, int) or cnt < 0:
                                        errors.append(f"{a_prefix}: emblem-count requires non-negative integer 'count'")
                                elif a_kind == "face-down-revealed":
                                    ob = assertion.get("object")
                                    rev = assertion.get("revealed")
                                    if not isinstance(ob, str) or ob not in seen_obj_aliases:
                                        errors.append(f"{a_prefix}: face-down-revealed requires declared 'object'")
                                    if not isinstance(rev, bool):
                                        errors.append(f"{a_prefix}: face-down-revealed requires boolean 'revealed'")
                                elif a_kind == "face-down-exile-viewer":
                                    ob = assertion.get("object")
                                    vw = assertion.get("viewer")
                                    if not isinstance(ob, str) or ob not in seen_obj_aliases:
                                        errors.append(f"{a_prefix}: face-down-exile-viewer requires declared 'object'")
                                    if "viewer" not in assertion or (
                                        vw is not None and (not isinstance(vw, str) or vw not in player_ids)
                                    ):
                                        errors.append(f"{a_prefix}: face-down-exile-viewer requires declared player or null 'viewer'")
                                elif a_kind == "state-unchanged":
                                    extra_keys = set(assertion.keys()) - {"kind"}
                                    if extra_keys:
                                        errors.append(f"{a_prefix}: state-unchanged takes no extra operands: {sorted(extra_keys)}")
            if not checkpoint_ids:
                errors.append(f"{prefix}: every case must define at least one checkpoint")

        invariants = case.get("invariants")
        if not isinstance(invariants, list) or not invariants:
            errors.append(f"{prefix}.invariants must be a non-empty list")
        else:
            seen_inv_ids: set[str] = set()
            for inv_idx, inv in enumerate(invariants):
                if not isinstance(inv, dict):
                    errors.append(f"{prefix}.invariants[{inv_idx}] must be an object")
                    continue
                inv_id = inv.get("id")
                if not isinstance(inv_id, str) or not SLUG_RE.match(inv_id):
                    errors.append(f"{prefix}.invariants[{inv_idx}].id must be kebab-case")
                elif inv_id in seen_inv_ids:
                    errors.append(f"{prefix}.invariants duplicate id {inv_id!r}")
                else:
                    seen_inv_ids.add(inv_id)
                inv_rules = inv.get("rules")
                if not isinstance(inv_rules, list) or not inv_rules or not all(
                    isinstance(r, str) and RULE_RE.match(r) for r in inv_rules
                ):
                    errors.append(f"{prefix}.invariants[{inv_idx}].rules must list valid CR numbers")
                elif strict_mode:
                    for r in inv_rules:
                        if r not in cited_rule_set:
                            errors.append(
                                f"{prefix}.invariants[{inv_idx}].rules cites rule {r!r} not in rules_edition.cited_rules"
                            )
                if not isinstance(inv.get("description"), str) or len(inv["description"].strip()) < 8:
                    errors.append(f"{prefix}.invariants[{inv_idx}].description must be non-empty")

    if strict_mode and card_aliases:
        unused_cards = sorted(card_aliases - used_cards)
        if unused_cards:
            errors.append(f"{label}: unused card definitions: {unused_cards}")

    return errors


def discover_benchmark_files(
    benchmarks_root: Path = BENCHMARKS_ROOT,
    *,
    category: str | None = None,
) -> list[Path]:
    """Return sorted list of all *.benchmark.json files under benchmarks_root."""
    if not benchmarks_root.is_dir():
        return []
    files = sorted(benchmarks_root.rglob("*.benchmark.json"))
    if category is not None:
        files = [f for f in files if f.parent.name == category]
    return files


def evaluate_benchmarks(
    *,
    benchmarks_root: Path = BENCHMARKS_ROOT,
    registry_path: Path = REGISTRY_PATH,
    repo_root: Path = ROOT,
    category: str | None = None,
    check_registry: bool = True,
    run_card_cases: bool = False,
    run_declarative: bool = False,
    include_case_ids: bool = True,
) -> dict[str, Any]:
    """Validate registry + benchmark specs and compute an honest scorecard."""
    validation_errors: list[str] = []
    if check_registry:
        validation_errors.extend(validate_registry(registry_path=registry_path, repo_root=repo_root))

    files = discover_benchmark_files(benchmarks_root, category=category)
    entries: list[dict[str, Any]] = []
    seen_ids: set[str] = set()
    status_counts: Counter[str] = Counter()
    case_status_counts: Counter[str] = Counter()
    category_counts: Counter[str] = Counter()
    missing_capabilities: Counter[str] = Counter()

    for path in files:
        try:
            data = _load_json(path)
        except json.JSONDecodeError as exc:
            validation_errors.append(f"{path.as_posix()}: invalid JSON: {exc}")
            continue

        spec_errors = validate_benchmark_spec(data, path=path, benchmarks_root=benchmarks_root)
        validation_errors.extend(spec_errors)

        bench_id = data.get("id", path.name)
        if isinstance(bench_id, str):
            if bench_id in seen_ids:
                validation_errors.append(f"Duplicate benchmark id: {bench_id}")
            seen_ids.add(bench_id)

        exec_status = data.get("execution_status", "blocked")
        case_list = data.get("cases", []) if isinstance(data.get("cases"), list) else []
        case_count = len(case_list)
        cat = data.get("category", path.parent.name)
        caps = data.get("required_capabilities", []) if isinstance(data.get("required_capabilities"), list) else []

        status_counts[exec_status] += 1
        case_status_counts[exec_status] += case_count
        category_counts[cat] += 1
        if exec_status != "passing":
            for cap in caps:
                if isinstance(cap, str):
                    missing_capabilities[cap] += 1

        try:
            rel_path = path.relative_to(repo_root).as_posix()
        except ValueError:
            rel_path = path.as_posix()

        entry: dict[str, Any] = {
            "id": bench_id,
            "title": data.get("title", ""),
            "category": cat,
            "path": rel_path,
            "executionStatus": exec_status,
            "reviewStatus": data.get("review_status", "draft"),
            "caseCount": case_count,
            "requiredCapabilities": caps,
            "valid": len(spec_errors) == 0,
            "errors": spec_errors,
        }
        if include_case_ids:
            entry["cases"] = [c.get("id", "") for c in case_list if isinstance(c, dict)]
        entries.append(entry)

    if (
        run_declarative
        and (repo_root / "Cargo.toml").is_file()
        and any(e["executionStatus"] == "passing" for e in entries)
    ):
        decl_cmd = [
            "cargo",
            "test",
            "--locked",
            "-p",
            "spellwake-card-programs",
            "--test",
            "rules_benchmarks_runner",
            "passing_declarative_benchmarks_pass_live_engine",
        ]
        decl_env = dict(os.environ)
        decl_env.setdefault("RUST_MIN_STACK", "67108864")
        try:
            decl_run = subprocess.run(
                decl_cmd,
                cwd=repo_root,
                env=decl_env,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
                check=False,
            )
            if decl_run.returncode != 0:
                validation_errors.append(
                    f"Declarative passing benchmark verification failed (exit {decl_run.returncode}): "
                    f"{decl_run.stdout[-1200:]}"
                )
        except OSError as exc:
            validation_errors.append(f"Declarative passing benchmark verification failed: {exc}")

    folder = benchmarks_root / native.CATEGORY
    include_native = category in (None, native.CATEGORY) and (
        folder.exists() or category == native.CATEGORY or benchmarks_root == BENCHMARKS_ROOT
    )
    if include_native:
        cases = []
        results = {}
        try:
            cases = native.read_cases(folder)
            if run_card_cases:
                results = native.execute(repo_root, {case["test"] for case in cases})
        except (ValueError, OSError, TypeError, KeyError, subprocess.SubprocessError) as exc:
            validation_errors.append(f"Reported-card benchmark: {exc}")
        for case in cases:
            test = case["test"]
            bench_id = f"{native.CATEGORY}/{test.replace('_', '-')}"
            if bench_id in seen_ids:
                validation_errors.append(f"Duplicate benchmark id: {bench_id}")
            seen_ids.add(bench_id)
            result = results.get(test, {"executionStatus": "blocked" if run_card_cases else "ready"})
            status = result["executionStatus"]
            status_counts[status] += 1
            case_status_counts[status] += 1
            category_counts[native.CATEGORY] += 1
            native_entry: dict[str, Any] = {
                "id": bench_id,
                "title": f"{case['card']} - {case['scenario']}",
                "category": native.CATEGORY,
                "path": (folder / "gameplay.rs").relative_to(repo_root).as_posix()
                        if folder.is_relative_to(repo_root) else str(folder / "gameplay.rs"),
                "caseCount": 1, "reviewStatus": "draft",
                "requiredCapabilities": [], "valid": True, "errors": [],
                "card": case["card"], "scenario": case["scenario"], "source": case["source"],
                "oracleId": case["oracle_id"], **result,
            }
            if include_case_ids:
                native_entry["cases"] = [test]
            entries.append(native_entry)

    total_benchmarks = len(entries)
    total_cases = sum(e["caseCount"] for e in entries)
    passing_cases = case_status_counts["passing"]
    failing_cases = case_status_counts["failing"]
    pending_cases = case_status_counts["pending-engine"] + case_status_counts["ready"] + case_status_counts["blocked"]

    if validation_errors:
        badge_status = "failing"
        badge_msg = f"invalid · {len(validation_errors)} errors"
        badge_color = "red"
    elif status_counts["failing"] > 0:
        badge_status = "failing"
        badge_msg = f"fail · {failing_cases}/{total_cases} cases"
        badge_color = "red"
    elif total_cases == 0:
        badge_status = "unknown"
        badge_msg = "0 specs"
        badge_color = "lightgrey"
    elif passing_cases == total_cases:
        badge_status = "passing"
        badge_msg = f"pass · {passing_cases}/{total_cases} cases"
        badge_color = "green"
    elif passing_cases > 0:
        badge_status = "partial"
        badge_msg = f"{passing_cases}/{total_cases} pass · {pending_cases} pending"
        badge_color = "yellow"
    else:
        badge_status = "pending-engine"
        badge_msg = f"0/{total_cases} pass · {pending_cases} pending"
        badge_color = "lightgrey"

    return {
        "schemaVersion": 1,
        **({"nativeCommand": native.COMMAND} if run_card_cases and include_native else {}),
        "generatedAt": datetime.now(timezone.utc).isoformat(),
        "validationPassed": len(validation_errors) == 0,
        "validationErrors": validation_errors,
        "status": badge_status,
        "badge": {
            "label": "Rules Benchmarks",
            "message": badge_msg,
            "color": badge_color,
            "isError": badge_status == "failing",
            "ariaLabel": f"Rules Benchmarks: {badge_msg}",
        },
        "summary": {
            "totalBenchmarks": total_benchmarks,
            "totalCases": total_cases,
            "passingBenchmarks": status_counts["passing"],
            "failingBenchmarks": status_counts["failing"],
            "pendingEngineBenchmarks": status_counts["pending-engine"],
            "readyBenchmarks": status_counts["ready"],
            "blockedBenchmarks": status_counts["blocked"],
            "passingCases": passing_cases,
            "failingCases": failing_cases,
            "pendingCases": pending_cases,
            "categories": dict(sorted(category_counts.items())),
            "missingCapabilities": dict(sorted(missing_capabilities.items())),
        },
        "benchmarks": entries,
    }


def compact_report_for_stdout(report: dict[str, Any]) -> dict[str, Any]:
    """Return a compact benchmark summary suitable for stdout logs at 10k-35k+ scale.

    Omits per-pack entry/case-ID dumps while preserving full summary counts, badges,
    validation errors, and any failing or invalid benchmark entries.
    """
    benchmarks = report.get("benchmarks")
    failing_or_invalid = (
        [
            {k: v for k, v in entry.items() if k != "cases"}
            for entry in benchmarks
            if isinstance(entry, dict)
            and (not entry.get("valid", True) or entry.get("executionStatus") == "failing")
        ]
        if isinstance(benchmarks, list)
        else []
    )
    compact = {k: v for k, v in report.items() if k != "benchmarks"}
    compact["benchmarkEntryCount"] = len(benchmarks) if isinstance(benchmarks, list) else 0
    if failing_or_invalid:
        compact["failingOrInvalidBenchmarks"] = failing_or_invalid
    return compact


def write_benchmark_badge(report: dict[str, Any], badges_dir: Path) -> dict[str, Any]:
    """Write rules-engine-benchmarks.svg and rules-engine-benchmarks.json."""
    b = report["badge"]
    endpoint = badge_svg.write_badge(
        badges_dir,
        "rules-engine-benchmarks",
        b["label"],
        b["message"],
        b["color"],
        is_error=bool(b["isError"]),
        aria_label=b.get("ariaLabel"),
    )
    badge_svg.write_atomic_json(badges_dir / "rules-engine-benchmarks.json", endpoint)
    return endpoint


def _print_table(report: dict[str, Any]) -> None:
    s = report["summary"]
    print(
        f"Rules Engine Benchmarks: {s['totalBenchmarks']} specs, {s['totalCases']} cases "
        f"({s['passingCases']} pass, {s['failingCases']} fail, {s['pendingCases']} pending)"
    )
    print(f"Registry & schema validation: {'PASS' if report['validationPassed'] else 'FAIL'}")
    print("")
    for entry in report["benchmarks"]:
        print(
            f"- [{entry['executionStatus']}] {entry['id']} "
            f"({entry['caseCount']} cases, review={entry['reviewStatus']})"
        )
        print(f"  Title: {entry['title']}")
        print(f"  Capabilities: {', '.join(entry['requiredCapabilities'])}")
    if report["validationErrors"]:
        print("\nValidation errors:")
        for err in report["validationErrors"]:
            print(f"  - {err}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--category",
        default=None,
        help="Filter benchmarks to a single category folder.",
    )
    parser.add_argument(
        "--list",
        action="store_true",
        help="Print a concise human-readable benchmark summary table instead of JSON.",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Optional path to write the benchmark evaluation JSON report.",
    )
    parser.add_argument(
        "--badges-dir",
        type=Path,
        default=None,
        help="Optional directory to write rules-engine-benchmarks.svg and .json.",
    )
    parser.add_argument("--run-card-cases", action="store_true", help="Execute reported-card regressions against the Rust engine.")
    parser.add_argument("--run-declarative", action="store_true", help="Execute passing declarative benchmarks against the Rust engine.")
    parser.add_argument(
        "--compact",
        action="store_true",
        help="Omit per-case ID lists and full passing entry arrays from stdout JSON.",
    )
    args = parser.parse_args()

    report = evaluate_benchmarks(
        category=args.category,
        run_card_cases=args.run_card_cases,
        run_declarative=args.run_declarative,
        include_case_ids=not args.compact,
    )
    if args.output is not None:
        badge_svg.write_atomic_json(args.output, report)
    if args.badges_dir is not None:
        write_benchmark_badge(report, args.badges_dir)

    if args.list:
        _print_table(report)
    else:
        stdout_payload = compact_report_for_stdout(report) if args.compact else report
        print(json.dumps(stdout_payload, indent=2))

    return 0 if report["status"] != "failing" else 1


if __name__ == "__main__":
    raise SystemExit(main())
