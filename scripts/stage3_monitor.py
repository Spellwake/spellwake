#!/usr/bin/env python3
"""Stage 3 Discovery Ledger, Batch Slicer, and Live Progress Monitor.

Manages discovery-only Comprehensive Rules audits across the entire Magic catalogue
produced by `spellwake-stage3-triage`.

Subcommands:
  status           Print live progress by tier/format, bug rate, top bug clusters, and ETA.
  audit-health     Check batch completeness, status conflicts, and verified-vs-static false negatives.
  next-batch       Slice the next N untested cards into a worker batch JSON file (with claim lock).
                   Supports --focus silent-demotion|non-evergreen-keywords, --dedupe-templates,
                   --sample-seed, and --stratified-by format|archetype.
  template-summary Inspect deduplicated Oracle template families and keyword coverage for a tier.
  record           Record validated worker results into stage3-ledger.jsonl and stage3-bugs.jsonl.
  export-bugs      Regenerate buggy-cards.txt and bug-clusters.md from static + live bug ledgers.
  release-claim    Release a stale worker claim if a worker aborted before recording results.
"""

from __future__ import annotations

import argparse
import json
import random
import re
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

DEFAULT_AUDIT_DIR = Path("work/stage3-audit")
TRACKED_FORMATS = ("standard", "pioneer", "modern", "commander", "legacy", "vintage")
VALID_STATUSES = ("verified", "bug_found", "unsupported")

EVERGREEN_KEYWORDS = frozenset(
    {
        "deathtouch",
        "defender",
        "double strike",
        "first strike",
        "flash",
        "flying",
        "haste",
        "hexproof",
        "indestructible",
        "lifelink",
        "menace",
        "prowess",
        "reach",
        "shroud",
        "trample",
        "vigilance",
        "ward",
    }
)
MANA_PATTERN = re.compile(r"(?:\{(?:[WUBRGCXS]|[WUBRG2]/[WUBRGP]|[WUBRG]/P|\d+)\})+")
PT_MOD_PATTERN = re.compile(r"[+-]\d+/[+-]\d+")
NUMBER_PATTERN = re.compile(
    r"\b(?:one|two|three|four|five|six|seven|eight|nine|ten|\d+)\b", re.IGNORECASE
)
STORM_CASCADE_PATTERN = re.compile(r"\b(?:storm|cascade|suspend|convoke)\b", re.IGNORECASE)
PROTECTION_PATTERN = re.compile(r"^protection from .+$", re.IGNORECASE)
LANDWALK_PATTERN = re.compile(
    r"^(?:snow\s+)?(?:plains|island|swamp|mountain|forest|nonbasic land|legendary land|desert)walk$",
    re.IGNORECASE,
)


def strip_reminder_text(text: str) -> str:
    """Remove parenthesized reminder text from Oracle text."""
    out: list[str] = []
    depth = 0
    for ch in text:
        if ch == "(":
            depth += 1
        elif ch == ")" and depth > 0:
            depth -= 1
        elif depth == 0:
            out.append(ch)
    return "".join(out)


def card_clean_oracle(card: dict[str, Any]) -> str:
    """Return combined reminder-stripped Oracle text across all faces of a manifest card."""
    parts = [str(face.get("oracle_text") or "") for face in card.get("faces", [])]
    return strip_reminder_text("\n//\n".join(p for p in parts if p)).strip()


def card_type_prefix(card: dict[str, Any]) -> str:
    """Return normalized primary card type(s) before the subtype separator."""
    prefixes: list[str] = []
    for face in card.get("faces", []):
        tl = str(face.get("type_line") or "")
        main_part, _, sub_part = tl.partition("\u2014")
        main_clean = " ".join(main_part.split())
        if "Aura" in sub_part:
            main_clean = f"{main_clean} [Aura]"
        elif "Equipment" in sub_part:
            main_clean = f"{main_clean} [Equipment]"
        elif "Vehicle" in sub_part:
            main_clean = f"{main_clean} [Vehicle]"
        elif "Saga" in sub_part:
            main_clean = f"{main_clean} [Saga]"
        prefixes.append(main_clean)
    return " // ".join(prefixes) if prefixes else "Unknown"


def is_non_evergreen_tier1_keyword_card(card: dict[str, Any]) -> bool:
    """Return True if a tier1_simple card has non-evergreen single-line keyword text."""
    if card.get("tier") != "tier1_simple":
        return False
    cleaned = card_clean_oracle(card)
    if not cleaned or cleaned.startswith("{T}: Add "):
        return False
    parts = [p.strip().lower() for p in re.split(r",|\n", cleaned) if p.strip()]
    return any(p not in EVERGREEN_KEYWORDS for p in parts)


def silent_demotion_reasons(card: dict[str, Any]) -> list[str]:
    """Identify complex-Oracle signals on non-tier3 cards that indicate possible silent drops."""
    if card.get("tier") == "tier3_complex":
        return []
    cleaned = card_clean_oracle(card)
    lower = cleaned.lower()
    reasons: list[str] = []

    if "instead" in lower or ("if " in lower and " would " in lower):
        reasons.append("replacement_effect")
    if "from your graveyard" in lower and "cast" in lower:
        reasons.append("graveyard_self_cast")
    if ("may play" in lower or "may cast" in lower) and "exile" in lower:
        reasons.append("impulse_exile_play")
    if "as an additional cost" in lower:
        reasons.append("additional_cast_cost")
    if "choose one" in lower or "choose two" in lower or "choose up to" in lower:
        reasons.append("modal_choice")
    if "copy target" in lower and "spell" in lower:
        reasons.append("copy_spell")
    if STORM_CASCADE_PATTERN.search(lower):
        reasons.append("storm_cascade_suspend_convoke")
    if any(p in lower for p in ("choose a ", "choose an ", "your choice", "chooses ")):
        reasons.append("interactive_choice")
    if "where x is" in lower or "with x " in lower:
        reasons.append("unbound_x_variable")
    if any(
        p in lower
        for p in ("roll a", "d20", "d6", "sticker", "attraction", "contraption", "subgame")
    ):
        reasons.append("un_set_or_die_roll")
    if any(
        p in lower
        for p in (
            "can't untap",
            "can't be countered",
            "can't cast",
            "can't gain life",
            "can't draw",
            "can't activate",
        )
    ):
        reasons.append("cant_rule_override")
    if is_non_evergreen_tier1_keyword_card(card):
        reasons.append("non_evergreen_tier1_keyword")

    return reasons


def card_template_key(card: dict[str, Any]) -> str:
    """Build a normalized structural Oracle template key for deduplicating similar cards."""
    cleaned = card_clean_oracle(card)
    tier = str(card.get("tier", "unknown"))
    if tier == "tier1_simple":
        if not cleaned:
            return "tier1:vanilla"
        if cleaned.startswith("{T}: Add "):
            norm_mana = MANA_PATTERN.sub("{mana}", cleaned)
            return f"tier1:mana:{' '.join(norm_mana.split())}"
        parts: list[str] = []
        for raw_part in re.split(r",|\n", cleaned):
            p = " ".join(raw_part.strip().lower().split())
            if not p:
                continue
            if PROTECTION_PATTERN.match(p):
                parts.append("protection from X")
            elif LANDWALK_PATTERN.match(p):
                parts.append("landwalk")
            else:
                p = MANA_PATTERN.sub("{mana}", p)
                p = NUMBER_PATTERN.sub("N", p)
                parts.append(p)
        return "tier1:kw:" + " + ".join(sorted(set(parts)))

    text = cleaned
    for face in card.get("faces", []):
        face_name = str(face.get("name") or "").strip()
        if face_name:
            text = text.replace(face_name, "CARDNAME")
    card_name = str(card.get("name") or "").strip()
    if card_name:
        text = text.replace(card_name, "CARDNAME")
    text = MANA_PATTERN.sub("{mana}", text)
    text = PT_MOD_PATTERN.sub("+N/+N", text)
    text = NUMBER_PATTERN.sub("N", text)
    text = " ".join(text.split())
    return f"{card_type_prefix(card)} | {text or '(empty)'}"


def card_archetype_stratum(card: dict[str, Any]) -> str:
    """Classify a card into a coarse mechanical archetype for stratified sampling."""
    cleaned = card_clean_oracle(card).lower()
    tprefix = card_type_prefix(card).lower()
    if ": add " in cleaned:
        return "mana_ability"
    if "[aura]" in tprefix or "[equipment]" in tprefix:
        return "aura_equipment"
    if "instant" in tprefix or "sorcery" in tprefix:
        return "instant_sorcery"
    if any(w in cleaned for w in ("when ", "whenever ", "at the beginning")):
        return "triggered"
    if ":" in cleaned:
        return "activated"
    return "static_or_keyword"


def card_format_stratum(card: dict[str, Any]) -> str:
    """Assign each card to its highest-priority constructed format stratum."""
    fmts = set(card.get("formats", []))
    for fmt in ("standard", "pioneer", "modern"):
        if fmt in fmts:
            return fmt
    return "commander_legacy_vintage"


def utc_now_iso() -> str:
    """Return current UTC timestamp in ISO-8601 format."""
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    """Read a JSONL file into a list of dicts, returning empty if missing."""
    if not path.exists():
        return []
    rows: list[dict[str, Any]] = []
    with path.open("r", encoding="utf-8") as fh:
        for line_num, raw in enumerate(fh, start=1):
            stripped = raw.strip()
            if not stripped:
                continue
            try:
                rows.append(json.loads(stripped))
            except json.JSONDecodeError as exc:
                raise ValueError(f"Invalid JSON at {path}:{line_num}: {exc}") from exc
    return rows


def append_jsonl(path: Path, records: list[dict[str, Any]]) -> None:
    """Append records as JSON lines to a file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as fh:
        for rec in records:
            fh.write(json.dumps(rec, ensure_ascii=False) + "\n")


def load_claims(claims_path: Path) -> dict[str, dict[str, Any]]:
    """Load active worker claims keyed by worker_id."""
    if not claims_path.exists():
        return {}
    return json.loads(claims_path.read_text(encoding="utf-8"))


def save_claims(claims_path: Path, claims: dict[str, dict[str, Any]]) -> None:
    """Persist active worker claims."""
    claims_path.parent.mkdir(parents=True, exist_ok=True)
    claims_path.write_text(
        json.dumps(claims, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )


def ledger_key(oracle_id: str, semantic_sha256: str, compiler_revision: str) -> tuple[str, str, str]:
    """Build the immutable qualification key for a card at a compiler revision."""
    return (oracle_id, semantic_sha256, compiler_revision)


def export_bug_reports(audit_dir: Path) -> tuple[int, int]:
    """Generate buggy-cards.txt (plain names) and bug-clusters.md (ranked clusters).

    Returns (unique_buggy_cards, total_bug_records).
    """
    static_bugs = load_jsonl(audit_dir / "static-bugs.jsonl")
    live_bugs = load_jsonl(audit_dir / "stage3-bugs.jsonl")

    seen_pairs: set[tuple[str, str]] = set()
    all_bugs: list[dict[str, Any]] = []
    for rec in live_bugs + static_bugs:
        oid = str(rec.get("oracle_id", ""))
        tag = str(rec.get("bug_tag", "unspecified"))
        if (oid, tag) in seen_pairs:
            continue
        seen_pairs.add((oid, tag))
        all_bugs.append(rec)

    buggy_names = sorted({str(r.get("card_name", "")) for r in all_bugs if r.get("card_name")})
    buggy_txt = audit_dir / "buggy-cards.txt"
    buggy_txt.write_text(
        "\n".join(buggy_names) + ("\n" if buggy_names else ""), encoding="utf-8"
    )

    by_tag: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for rec in all_bugs:
        by_tag[str(rec.get("bug_tag", "unspecified"))].append(rec)

    ranked = sorted(by_tag.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    lines = [
        "# Stage 3 Bug Clusters",
        "",
        f"Generated: `{utc_now_iso()}`",
        f"Unique buggy cards: **{len(buggy_names)}** | Total bug entries: **{len(all_bugs)}**",
        "",
        "| Bug Tag | Cards | Source Breakdown | Sample Cards |",
        "|---|---:|---|---|",
    ]
    for tag, items in ranked:
        sources = Counter(str(i.get("source", "live_agent")) for i in items)
        src_str = ", ".join(f"{k}: {v}" for k, v in sorted(sources.items()))
        sample_names = sorted({str(i.get("card_name", "")) for i in items})[:6]
        samples = ", ".join(sample_names)
        lines.append(f"| `{tag}` | {len(items)} | {src_str} | {samples} |")

    lines.append("")
    lines.append("## Detailed Cluster Notes")
    lines.append("")
    for tag, items in ranked:
        lines.append(f"### `{tag}` ({len(items)} cards)")
        first = items[0]
        summary = str(first.get("summary", "")).strip()
        ir_clue = str(first.get("ir_clue", "")).strip()
        if summary:
            lines.append(f"- **Summary:** {summary}")
        if ir_clue:
            lines.append(f"- **IR Clue:** `{ir_clue}`")
        names = sorted({str(i.get("card_name", "")) for i in items})
        preview = ", ".join(names[:25])
        if len(names) > 25:
            preview += f", ... (+{len(names) - 25} more)"
        lines.append(f"- **Cards:** {preview}")
        lines.append("")

    (audit_dir / "bug-clusters.md").write_text("\n".join(lines), encoding="utf-8")
    return len(buggy_names), len(all_bugs)


def cmd_status(args: argparse.Namespace) -> int:
    """Print live Stage 3 discovery progress and bug-cluster dashboard."""
    audit_dir = Path(args.audit_dir)
    manifest = load_jsonl(audit_dir / "manifest.jsonl")
    if not manifest:
        print(f"No manifest found at {audit_dir / 'manifest.jsonl'}. Run spellwake-stage3-triage first.")
        return 1

    ledger = load_jsonl(audit_dir / "stage3-ledger.jsonl")
    static_bugs = load_jsonl(audit_dir / "static-bugs.jsonl")
    live_bugs = load_jsonl(audit_dir / "stage3-bugs.jsonl")
    claims = load_claims(audit_dir / "claims.json")

    latest_by_key: dict[tuple[str, str, str], dict[str, Any]] = {}
    status_priority = {"verified": 0, "unsupported": 1, "bug_found": 2}
    for entry in ledger:
        k = ledger_key(
            str(entry.get("oracle_id", "")),
            str(entry.get("semantic_sha256", "")),
            str(entry.get("compiler_revision", "")),
        )
        prev = latest_by_key.get(k)
        if prev is None or status_priority.get(str(entry.get("status", "")), 0) >= status_priority.get(
            str(prev.get("status", "")), 0
        ):
            latest_by_key[k] = entry

    static_bug_oids = {str(r.get("oracle_id", "")) for r in static_bugs}
    static_non_stage2_oids = {
        str(r.get("oracle_id", ""))
        for r in static_bugs
        if str(r.get("bug_tag", "")) != "stage2_compile_or_validate_failed"
    }
    claimed_oids: set[str] = set()
    for claim in claims.values():
        claimed_oids.update(str(oid) for oid in claim.get("oracle_ids", []))

    total = len(manifest)
    counts = Counter()
    static_false_negatives = 0
    tier_totals: dict[str, Counter[str]] = defaultdict(Counter)
    fmt_totals: dict[str, Counter[str]] = defaultdict(Counter)

    for card in manifest:
        oid = str(card["oracle_id"])
        k = ledger_key(oid, str(card["semantic_sha256"]), str(card["compiler_revision"]))
        tier = str(card.get("tier", "unknown"))
        if k in latest_by_key:
            st = str(latest_by_key[k].get("status", "verified"))
            if st == "verified" and oid in static_non_stage2_oids:
                static_false_negatives += 1
        elif oid in static_bug_oids:
            st = "static_flagged"
        elif oid in claimed_oids:
            st = "in_flight"
        else:
            st = "untested"

        counts[st] += 1
        tier_totals[tier][st] += 1
        tier_totals[tier]["total"] += 1
        for fmt in card.get("formats", []):
            fmt_totals[fmt][st] += 1
            fmt_totals[fmt]["total"] += 1

    live_audited = counts["verified"] + counts["bug_found"] + counts["unsupported"]
    live_bug_rate = (counts["bug_found"] / live_audited * 100.0) if live_audited else 0.0

    # Throughput + ETA from ledger timestamps
    timestamps: list[datetime] = []
    for entry in ledger:
        raw_ts = entry.get("verified_at")
        if isinstance(raw_ts, str):
            try:
                timestamps.append(datetime.fromisoformat(raw_ts.replace("Z", "+00:00")))
            except ValueError:
                pass

    throughput_line = "Throughput: n/a (need >= 2 timestamped records)"
    if len(timestamps) >= 2:
        timestamps.sort()
        span_hrs = (timestamps[-1] - timestamps[0]).total_seconds() / 3600.0
        if span_hrs > 0.001:
            rate = len(timestamps) / span_hrs
            remaining = counts["untested"] + counts["in_flight"]
            eta_hrs = remaining / rate if rate > 0 else 0.0
            throughput_line = (
                f"Throughput: {rate:.1f} cards/hr | Remaining: {remaining:,} | ETA: {eta_hrs:.1f} hrs"
            )

    print("=== Spellwake Stage 3 Discovery Dashboard ===")
    print(f"Audit Dir:   {audit_dir}")
    print(f"Total Cards: {total:,}")
    print(
        f"Status:      verified={counts['verified']:,} | bug_found={counts['bug_found']:,} | "
        f"static_flagged={counts['static_flagged']:,} | in_flight={counts['in_flight']:,} | "
        f"untested={counts['untested']:,}"
    )
    print(
        f"Live CR Bug Rate: {live_bug_rate:.1f}% ({counts['bug_found']}/{live_audited} live-audited)"
        + (
            f" | Static-lint false negatives on verified: {static_false_negatives}"
            if static_false_negatives
            else ""
        )
    )
    print(throughput_line)
    print("")

    print("By Complexity Tier:")
    for tier in ("tier3_complex", "tier2_medium", "tier1_simple"):
        c = tier_totals[tier]
        if c["total"] == 0:
            continue
        done = c["verified"] + c["bug_found"] + c["unsupported"]
        pct = done / c["total"] * 100.0
        print(
            f"  {tier:<14} total={c['total']:>6,} | audited={done:>5,} ({pct:5.1f}%) | "
            f"bugs={c['bug_found']:>4,} | static={c['static_flagged']:>4,} | untested={c['untested']:>6,}"
        )

    print("")
    print("By Format:")
    for fmt in TRACKED_FORMATS:
        c = fmt_totals[fmt]
        if c["total"] == 0:
            continue
        done = c["verified"] + c["bug_found"] + c["unsupported"]
        pct = done / c["total"] * 100.0
        print(
            f"  {fmt:<10} total={c['total']:>6,} | audited={done:>5,} ({pct:5.1f}%) | "
            f"bugs={c['bug_found']:>4,} | static={c['static_flagged']:>4,} | untested={c['untested']:>6,}"
        )

    print("")
    print("Outside tier3_complex (Coverage Targets):")
    untested_demoted_t2 = 0
    untested_demoted_t1 = 0
    done_templates: set[str] = set()
    for card in manifest:
        oid = str(card["oracle_id"])
        k = ledger_key(oid, str(card["semantic_sha256"]), str(card["compiler_revision"]))
        if k in latest_by_key or oid in claimed_oids:
            done_templates.add(card_template_key(card))
    untested_t2_templates: set[str] = set()
    untested_t1_non_evergreen_kws: set[str] = set()
    for card in manifest:
        tier = str(card.get("tier", "unknown"))
        if tier == "tier3_complex":
            continue
        oid = str(card["oracle_id"])
        k = ledger_key(oid, str(card["semantic_sha256"]), str(card["compiler_revision"]))
        if k in latest_by_key or oid in claimed_oids:
            continue
        reasons = silent_demotion_reasons(card)
        if reasons:
            if tier == "tier2_medium":
                untested_demoted_t2 += 1
            elif tier == "tier1_simple":
                untested_demoted_t1 += 1
        tkey = card_template_key(card)
        if tkey in done_templates:
            continue
        if tier == "tier2_medium":
            untested_t2_templates.add(tkey)
        elif is_non_evergreen_tier1_keyword_card(card):
            untested_t1_non_evergreen_kws.add(tkey)
    print(
        f"  silent-demotion untested: tier2_medium={untested_demoted_t2:,} | "
        f"tier1_simple={untested_demoted_t1:,}"
    )
    print(
        f"  uncovered templates:      tier2_medium={len(untested_t2_templates):,} unique shapes | "
        f"tier1_simple non-evergreen={len(untested_t1_non_evergreen_kws):,} keyword families"
    )

    tag_counts = Counter(str(r.get("bug_tag", "unspecified")) for r in live_bugs + static_bugs)
    if tag_counts:
        print("")
        print("Top Bug Clusters (static + live):")
        for tag, cnt in tag_counts.most_common(12):
            print(f"  {tag:<38} {cnt:>5,} cards")

    return 0


def cmd_next_batch(args: argparse.Namespace) -> int:
    """Slice and claim the next N untested cards into a worker batch JSON file."""
    audit_dir = Path(args.audit_dir)
    manifest = load_jsonl(audit_dir / "manifest.jsonl")
    if not manifest:
        print(f"No manifest found at {audit_dir / 'manifest.jsonl'}.", file=sys.stderr)
        return 1

    ledger = load_jsonl(audit_dir / "stage3-ledger.jsonl")
    done_keys = {
        ledger_key(
            str(e.get("oracle_id", "")),
            str(e.get("semantic_sha256", "")),
            str(e.get("compiler_revision", "")),
        )
        for e in ledger
    }
    done_oids_rev = {
        (str(e.get("oracle_id", "")), str(e.get("compiler_revision", "")))
        for e in ledger
    }

    claims_path = audit_dir / "claims.json"
    claims = load_claims(claims_path)
    claimed_oids: set[str] = set()
    for wid, claim in claims.items():
        if wid == args.worker_id:
            continue
        claimed_oids.update(str(oid) for oid in claim.get("oracle_ids", []))

    done_templates: set[str] = set()
    if args.dedupe_templates:
        for card in manifest:
            oid = str(card["oracle_id"])
            rev = str(card["compiler_revision"])
            k = ledger_key(oid, str(card["semantic_sha256"]), rev)
            if k in done_keys or (oid, rev) in done_oids_rev or oid in claimed_oids:
                done_templates.add(card_template_key(card))

    candidates: list[dict[str, Any]] = []
    seen_oids: set[str] = set()
    for card in manifest:
        oid = str(card["oracle_id"])
        rev = str(card["compiler_revision"])
        k = ledger_key(oid, str(card["semantic_sha256"]), rev)
        if k in done_keys or (oid, rev) in done_oids_rev or oid in claimed_oids or oid in seen_oids:
            continue
        if args.tier and card.get("tier") != args.tier:
            continue
        if args.format and args.format not in card.get("formats", []):
            continue
        if args.exclude_static_bugs and card.get("static_lints"):
            continue
        if args.stage2_only and not card.get("stage2_ok", False):
            continue
        if args.focus == "silent-demotion":
            reasons = silent_demotion_reasons(card)
            if not reasons:
                continue
            card = {**card, "focus_reasons": reasons}
        elif args.focus == "non-evergreen-keywords":
            if not is_non_evergreen_tier1_keyword_card(card):
                continue
            card = {**card, "focus_reasons": ["non_evergreen_tier1_keyword"]}
        seen_oids.add(oid)
        candidates.append(card)

    if args.dedupe_templates:
        family_counts: Counter[str] = Counter(card_template_key(c) for c in candidates)
        rep_by_template: dict[str, dict[str, Any]] = {}
        for card in candidates:
            tkey = card_template_key(card)
            if tkey in done_templates or tkey in rep_by_template:
                continue
            rep_by_template[tkey] = {
                **card,
                "template_key": tkey,
                "template_family_size": family_counts[tkey],
            }
        # Prioritize largest template families first unless a random sample seed is requested.
        candidates = sorted(
            rep_by_template.values(),
            key=lambda c: (-int(c["template_family_size"]), str(c["name"])),
        )

    if args.sample_seed is not None:
        rng = random.Random(args.sample_seed)
        rng.shuffle(candidates)

    if args.stratified_by != "none":
        buckets: dict[str, list[dict[str, Any]]] = defaultdict(list)
        stratum_fn = (
            card_format_stratum if args.stratified_by == "format" else card_archetype_stratum
        )
        for card in candidates:
            stratum = stratum_fn(card)
            buckets[stratum].append({**card, "stratum": stratum})
        ordered_strata = sorted(buckets.keys())
        interleaved: list[dict[str, Any]] = []
        idx = 0
        while len(interleaved) < args.count:
            added_any = False
            for stratum in ordered_strata:
                bucket = buckets[stratum]
                if idx < len(bucket):
                    interleaved.append(bucket[idx])
                    added_any = True
                    if len(interleaved) >= args.count:
                        break
            if not added_any:
                break
            idx += 1
        selected = interleaved
    else:
        selected = candidates[: args.count]

    if args.dry_run:
        print(
            f"[DRY RUN] Would claim {len(selected)} cards for {args.worker_id} "
            f"(eligible pool before cap: {len(candidates):,})"
        )
        for idx, c in enumerate(selected[:15], start=1):
            extra: list[str] = []
            if c.get("focus_reasons"):
                extra.append("focus=" + ",".join(c["focus_reasons"]))
            if c.get("template_family_size"):
                extra.append(f"family={c['template_family_size']}x")
            if c.get("stratum"):
                extra.append(f"stratum={c['stratum']}")
            suffix = f" ({'; '.join(extra)})" if extra else ""
            print(f"  {idx:>2}. [{c['tier']}] {c['name']}{suffix}")
        return 0

    out_path = Path(args.out) if args.out else audit_dir / "batches" / f"{args.worker_id}.json"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "worker_id": args.worker_id,
        "claimed_at": utc_now_iso(),
        "selection": {
            "tier": args.tier,
            "format": args.format,
            "focus": args.focus,
            "dedupe_templates": args.dedupe_templates,
            "sample_seed": args.sample_seed,
            "stratified_by": args.stratified_by,
        },
        "count": len(selected),
        "cards": selected,
    }
    out_path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    claims[args.worker_id] = {
        "claimed_at": payload["claimed_at"],
        "batch_path": str(out_path),
        "oracle_ids": [str(c["oracle_id"]) for c in selected],
    }
    save_claims(claims_path, claims)
    print(f"Claimed {len(selected)} cards for {args.worker_id} -> {out_path}")
    return 0


def cmd_record(args: argparse.Namespace) -> int:
    """Validate and record worker results into stage3-ledger.jsonl and stage3-bugs.jsonl."""
    audit_dir = Path(args.audit_dir)
    input_path = Path(args.input)
    manifest = load_jsonl(audit_dir / "manifest.jsonl")
    manifest_by_oid = {str(c["oracle_id"]): c for c in manifest}
    manifest_by_name = {str(c["name"]): c for c in manifest}
    manifest_by_oid_name = {(str(c["oracle_id"]), str(c["name"])): c for c in manifest}

    raw_text = input_path.read_text(encoding="utf-8").strip()
    if raw_text.startswith("["):
        results: list[dict[str, Any]] = json.loads(raw_text)
    else:
        results = load_jsonl(input_path)

    ledger_entries: list[dict[str, Any]] = []
    bug_entries: list[dict[str, Any]] = []
    now = utc_now_iso()

    for idx, rec in enumerate(results, start=1):
        name_key = str(rec.get("card_name", "")).strip()
        oid = str(rec.get("oracle_id", "")).strip()
        if not oid:
            oid = str(manifest_by_name.get(name_key, {}).get("oracle_id", "")).strip()
        status = str(rec.get("status", "")).strip()
        if not oid:
            raise ValueError(f"Record #{idx} missing oracle_id")
        if status not in VALID_STATUSES:
            raise ValueError(f"Record #{idx} ({oid}) has invalid status '{status}'")

        m = manifest_by_oid_name.get((oid, name_key)) or manifest_by_oid.get(oid, {})
        card_name = str(rec.get("card_name") or m.get("name") or "")
        sha = str(rec.get("semantic_sha256") or m.get("semantic_sha256") or "")
        rev = str(rec.get("compiler_revision") or m.get("compiler_revision") or "")
        tier = str(rec.get("tier") or m.get("tier") or "unknown")
        formats = rec.get("formats") or m.get("formats") or []
        worker_id = str(rec.get("worker_id") or args.worker_id or "unknown")

        entry = {
            "oracle_id": oid,
            "card_name": card_name,
            "semantic_sha256": sha,
            "compiler_revision": rev,
            "tier": tier,
            "formats": formats,
            "status": status,
            "worker_id": worker_id,
            "verified_at": str(rec.get("verified_at") or now),
            "notes": str(rec.get("summary") or rec.get("notes") or ""),
        }
        ledger_entries.append(entry)

        if status in ("bug_found", "unsupported"):
            bug_entries.append(
                {
                    "oracle_id": oid,
                    "card_name": card_name,
                    "semantic_sha256": sha,
                    "compiler_revision": rev,
                    "tier": tier,
                    "formats": formats,
                    "source": "live_agent",
                    "worker_id": worker_id,
                    "verified_at": entry["verified_at"],
                    "bug_tag": str(rec.get("bug_tag") or "unspecified_cr_bug"),
                    "summary": str(rec.get("summary") or ""),
                    "ir_clue": str(rec.get("ir_clue") or ""),
                }
            )

    append_jsonl(audit_dir / "stage3-ledger.jsonl", ledger_entries)
    if bug_entries:
        append_jsonl(audit_dir / "stage3-bugs.jsonl", bug_entries)

    if args.worker_id:
        claims_path = audit_dir / "claims.json"
        claims = load_claims(claims_path)
        if args.worker_id in claims:
            del claims[args.worker_id]
            save_claims(claims_path, claims)

    unique_buggy, total_bugs = export_bug_reports(audit_dir)
    print(
        f"Recorded {len(ledger_entries)} cards ({len(bug_entries)} new bugs). "
        f"Total unique buggy cards across static+live: {unique_buggy} ({total_bugs} entries)."
    )
    return 0


def cmd_export_bugs(args: argparse.Namespace) -> int:
    """Regenerate buggy-cards.txt and bug-clusters.md."""
    audit_dir = Path(args.audit_dir)
    unique_buggy, total_bugs = export_bug_reports(audit_dir)
    print(f"Exported {unique_buggy} unique buggy cards ({total_bugs} bug entries) to {audit_dir}")
    return 0


def cmd_template_summary(args: argparse.Namespace) -> int:
    """Summarize deduplicated Oracle templates and silent-demotion candidates."""
    audit_dir = Path(args.audit_dir)
    manifest = load_jsonl(audit_dir / "manifest.jsonl")
    if not manifest:
        print(f"No manifest found at {audit_dir / 'manifest.jsonl'}.", file=sys.stderr)
        return 1

    filtered: list[dict[str, Any]] = []
    for card in manifest:
        if args.tier and card.get("tier") != args.tier:
            continue
        if args.format and args.format not in card.get("formats", []):
            continue
        if args.focus == "silent-demotion" and not silent_demotion_reasons(card):
            continue
        if args.focus == "non-evergreen-keywords" and not is_non_evergreen_tier1_keyword_card(
            card
        ):
            continue
        filtered.append(card)

    families: dict[str, list[str]] = defaultdict(list)
    archetypes: Counter[str] = Counter()
    for card in filtered:
        families[card_template_key(card)].append(str(card["name"]))
        archetypes[card_archetype_stratum(card)] += 1

    ranked = sorted(families.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    singletons = sum(1 for _, names in ranked if len(names) == 1)
    multi_card = len(ranked) - singletons
    multi_card_total = sum(len(names) for _, names in ranked if len(names) > 1)

    print("=== Stage 3 Template & Coverage Summary ===")
    print(
        f"Filter: tier={args.tier or 'all'} | format={args.format or 'all'} | focus={args.focus}"
    )
    print(
        f"Cards: {len(filtered):,} -> Unique templates: {len(ranked):,} "
        f"(multi-card families: {multi_card:,} covering {multi_card_total:,} cards; "
        f"singletons: {singletons:,})"
    )
    print("Archetypes:", ", ".join(f"{k}={v:,}" for k, v in archetypes.most_common()))
    print("")
    print(f"Top {args.top} Largest Template Families:")
    for tkey, names in ranked[: args.top]:
        samples = ", ".join(sorted(names)[:4])
        short_key = tkey if len(tkey) <= 95 else tkey[:92] + "..."
        print(f"  {len(names):>4}x | {short_key}  [{samples}]")
    return 0


def cmd_audit_health(args: argparse.Namespace) -> int:
    """Check batch completeness, status conflicts, and live-verified vs static-lint recall."""
    audit_dir = Path(args.audit_dir)
    ledger = load_jsonl(audit_dir / "stage3-ledger.jsonl")
    static_bugs = load_jsonl(audit_dir / "static-bugs.jsonl")
    claims = load_claims(audit_dir / "claims.json")

    by_oid: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in ledger:
        by_oid[str(row.get("oracle_id", ""))].append(row)

    conflicts = [
        (oid, rows)
        for oid, rows in by_oid.items()
        if len({str(r.get("status", "")) for r in rows}) > 1
    ]

    status_priority = {"verified": 0, "unsupported": 1, "bug_found": 2}
    effective: dict[str, dict[str, Any]] = {}
    for row in ledger:
        oid = str(row.get("oracle_id", ""))
        prev = effective.get(oid)
        if prev is None or status_priority.get(str(row.get("status", "")), 0) >= status_priority.get(
            str(prev.get("status", "")), 0
        ):
            effective[oid] = row

    static_by_oid: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for sb in static_bugs:
        if str(sb.get("bug_tag", "")) == "stage2_compile_or_validate_failed":
            continue
        static_by_oid[str(sb.get("oracle_id", ""))].append(sb)

    caught = 0
    missed: list[tuple[dict[str, Any], list[dict[str, Any]]]] = []
    for oid, sbs in static_by_oid.items():
        row = effective.get(oid)
        if row is None:
            continue
        if str(row.get("status", "")) == "verified":
            missed.append((row, sbs))
        else:
            caught += 1

    results_dir = audit_dir / "results"
    short_results = 0
    total_results = 0
    if results_dir.exists():
        for rf in sorted(list(results_dir.glob("*.json")) + list(results_dir.glob("*.jsonl"))):
            total_results += 1
            raw = rf.read_text(encoding="utf-8").strip()
            rows = json.loads(raw) if raw.startswith("[") else load_jsonl(rf)
            if len(rows) < 25:
                short_results += 1

    print("=== Stage 3 Audit Health Check ===")
    print(f"Result files: {total_results} | Short (<25 cards): {short_results} | Active claims: {len(claims)}")
    print(f"Unique audited oracle_ids: {len(by_oid):,} | Status conflicts: {len(conflicts)}")
    for _, rows in conflicts[:10]:
        summary = ", ".join(f"{r.get('worker_id')}:{r.get('status')}" for r in rows)
        print(f"  CONFLICT: {rows[0].get('card_name')} ({summary})")

    overlap = caught + len(missed)
    if overlap:
        recall = caught / overlap * 100.0
        print(
            f"Static-lint recall on live-audited cards: {caught}/{overlap} ({recall:.1f}%) | "
            f"False negatives (marked verified): {len(missed)}"
        )
        miss_tags = Counter(str(sb.get("bug_tag", "")) for _, sbs in missed for sb in sbs)
        for tag, cnt in miss_tags.most_common(12):
            print(f"  missed {tag:<50} {cnt:>3} cards")
    else:
        print("Static-lint recall: no overlapping live-audited cards with non-Stage2 static lints.")
    return 0


def cmd_release_claim(args: argparse.Namespace) -> int:
    """Release an active worker claim."""
    audit_dir = Path(args.audit_dir)
    claims_path = audit_dir / "claims.json"
    claims = load_claims(claims_path)
    if args.worker_id in claims:
        del claims[args.worker_id]
        save_claims(claims_path, claims)
        print(f"Released claim for {args.worker_id}")
    else:
        print(f"No active claim for {args.worker_id}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Stage 3 Discovery Ledger & Monitor")
    parser.add_argument(
        "--audit-dir",
        default=str(DEFAULT_AUDIT_DIR),
        help="Path to stage3 audit directory (default: work/stage3-audit)",
    )
    sub = parser.add_subparsers(dest="command", required=True)

    sub.add_parser("status", help="Print live Stage 3 progress dashboard")
    sub.add_parser(
        "audit-health",
        help="Check batch completeness, status conflicts, and verified-vs-static false negatives",
    )

    p_batch = sub.add_parser("next-batch", help="Claim next N untested cards for a worker")
    p_batch.add_argument("--count", type=int, default=25, help="Number of cards to claim")
    p_batch.add_argument("--worker-id", required=True, help="Unique worker identifier")
    p_batch.add_argument(
        "--tier",
        choices=("tier1_simple", "tier2_medium", "tier3_complex"),
        help="Filter by complexity tier",
    )
    p_batch.add_argument("--format", choices=TRACKED_FORMATS, help="Filter by format legality")
    p_batch.add_argument(
        "--exclude-static-bugs",
        action="store_true",
        help="Skip cards already flagged by static IR lints",
    )
    p_batch.add_argument(
        "--stage2-only",
        action="store_true",
        help="Only include cards that passed Stage 2 compilation",
    )
    p_batch.add_argument(
        "--focus",
        choices=("all", "silent-demotion", "non-evergreen-keywords"),
        default="all",
        help="Target high-risk silent-demotion cards or non-evergreen tier1 keyword cards",
    )
    p_batch.add_argument(
        "--dedupe-templates",
        action="store_true",
        help="Pick at most 1 representative card per normalized Oracle template family",
    )
    p_batch.add_argument(
        "--sample-seed",
        type=int,
        default=None,
        help="Deterministic random seed for unbiased sampling across the eligible pool",
    )
    p_batch.add_argument(
        "--stratified-by",
        choices=("none", "format", "archetype"),
        default="none",
        help="Interleave evenly across format or mechanical archetype strata",
    )
    p_batch.add_argument(
        "--dry-run",
        action="store_true",
        help="Preview selected cards without writing a batch file or mutating claims.json",
    )
    p_batch.add_argument("--out", help="Optional output path for batch JSON")

    p_tpl = sub.add_parser(
        "template-summary",
        help="Inspect deduplicated Oracle template families for a tier/format/focus",
    )
    p_tpl.add_argument(
        "--tier",
        choices=("tier1_simple", "tier2_medium", "tier3_complex"),
        help="Filter by complexity tier",
    )
    p_tpl.add_argument("--format", choices=TRACKED_FORMATS, help="Filter by format legality")
    p_tpl.add_argument(
        "--focus",
        choices=("all", "silent-demotion", "non-evergreen-keywords"),
        default="all",
        help="Filter by focus cohort",
    )
    p_tpl.add_argument("--top", type=int, default=20, help="Number of top template families to show")

    p_rec = sub.add_parser("record", help="Record worker audit results into the ledger")
    p_rec.add_argument("--input", required=True, help="Path to worker results JSON or JSONL")
    p_rec.add_argument("--worker-id", help="Worker ID to clear from active claims")

    sub.add_parser("export-bugs", help="Regenerate buggy-cards.txt and bug-clusters.md")

    p_rel = sub.add_parser("release-claim", help="Release an active worker claim")
    p_rel.add_argument("--worker-id", required=True, help="Worker ID to release")

    return parser


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()
    handlers = {
        "status": cmd_status,
        "audit-health": cmd_audit_health,
        "next-batch": cmd_next_batch,
        "template-summary": cmd_template_summary,
        "record": cmd_record,
        "export-bugs": cmd_export_bugs,
        "release-claim": cmd_release_claim,
    }
    return handlers[args.command](args)


if __name__ == "__main__":
    raise SystemExit(main())
