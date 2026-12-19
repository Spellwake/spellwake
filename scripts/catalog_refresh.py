#!/usr/bin/env python3
"""Incremental/scheduled Scryfall Oracle catalog refresh and honest card-support counts.

Uses the existing Rust parser (`spellwake-oracle-compiler`), rolling engine compiler
(`spellwake-card-programs support-report`), and card-specific qualification ledger
(`scripts/card-game-qualifications.json`) while keeping preview formats (`future` /
Future Standard) strictly isolated from ordinary base-format legality.
README badges use the canonical engine audit across all eligible printings, independent
of format legality. The audit deduplicates printings before measuring both stages.

Never fabricates Stage 3 gameplay qualification counts: declared qualifications are
hash-checked against the actual snapshot's printed faces and only marked verified when
a real gameplay test log confirming every named test is provided.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BULK_API_URL = "https://api.scryfall.com/bulk-data/oracle-cards"
FULL_CATALOG_API_URL = "https://api.scryfall.com/bulk-data/default-cards"
MAX_METADATA_BYTES = 1024 * 1024
MAX_SNAPSHOT_BYTES = 512 * 1024 * 1024
DEFAULT_QUALIFICATIONS_PATH = ROOT / "scripts" / "card-game-qualifications.json"
# The live catalog includes Star Trek creature types (CR 205.3m). The older
# qualification fixture remains pinned for tests of that specific ruleset.
DEFAULT_VOCAB_PATH = (
    ROOT / "tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json"
)
FACE_KEYS = (
    "name",
    "type_line",
    "mana_cost",
    "oracle_text",
    "power",
    "toughness",
    "loyalty",
    "defense",
    "color_indicator",
)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import badge_svg  # noqa: E402


def _http_get_bytes(url: str, max_bytes: int, timeout: int = 60) -> bytes:
    request = urllib.request.Request(
        url,
        headers={
            "User-Agent": "SpellwakeCatalogRefresh/1.0 (+https://spellwake.com)",
            "Accept": "application/json",
        },
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        data = response.read(max_bytes + 1)
    if len(data) > max_bytes:
        raise ValueError(f"response from {url} exceeded {max_bytes} byte safety bound")
    return data


def _http_download_to_file(
    url: str, destination: Path, expected_size: int, timeout: int = 180, *, full_catalog: bool = False
) -> str:
    collection = "default-cards" if full_catalog else "oracle-cards"
    if not url.startswith(f"https://data.scryfall.io/{collection}/"):
        raise ValueError(f"refusing untrusted Scryfall download URI: {url}")
    if expected_size <= 0 or expected_size > MAX_SNAPSHOT_BYTES:
        raise ValueError(f"invalid expected compressed_size: {expected_size}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    request = urllib.request.Request(
        url,
        headers={
            "User-Agent": "SpellwakeCatalogRefresh/1.0 (+https://spellwake.com)",
            "Accept": "*/*",
        },
    )
    fd, tmp_name = tempfile.mkstemp(dir=destination.parent, prefix=".scryfall-download-", suffix=".tmp")
    tmp_path = Path(tmp_name)
    digest = hashlib.sha256()
    total = 0
    try:
        with os.fdopen(fd, "wb") as out, urllib.request.urlopen(request, timeout=timeout) as response:
            while True:
                chunk = response.read(1024 * 256)
                if not chunk:
                    break
                total += len(chunk)
                if total > MAX_SNAPSHOT_BYTES:
                    raise ValueError("Scryfall snapshot exceeded safety bound during download")
                digest.update(chunk)
                out.write(chunk)
        if total != expected_size:
            raise ValueError(
                f"downloaded compressed length {total} differs from metadata compressed_size {expected_size}"
            )
        tmp_path.replace(destination)
        return digest.hexdigest()
    finally:
        tmp_path.unlink(missing_ok=True)


def should_download_snapshot(previous_state: dict[str, Any] | None, metadata: dict[str, Any]) -> bool:
    """Return False when the remote bulk descriptor matches persisted state exactly."""
    if not previous_state:
        return True
    return (
        previous_state.get("updatedAt") != metadata.get("updated_at")
        or previous_state.get("jsonlDownloadUri") != metadata.get("jsonl_download_uri")
        or previous_state.get("compressedSize") != metadata.get("compressed_size")
    )


def fetch_or_reuse_scryfall_snapshot(
    state_dir: Path,
    previous_state: dict[str, Any] | None,
    *,
    bulk_api_url: str = DEFAULT_BULK_API_URL,
    force_download: bool = False,
    full_catalog: bool = False,
) -> tuple[Path, Path, bool]:
    """Fetch Scryfall bulk metadata and incrementally skip snapshot download if unchanged."""
    prefix = "default" if full_catalog else "oracle"
    meta_path = state_dir / f"{prefix}-metadata.json"
    snap_path = state_dir / f"{prefix}-cards.jsonl.gz"
    if full_catalog:
        # The incremental compiler owns refresh-state.json for oracle_cards only.
        bulk_api_url = FULL_CATALOG_API_URL
        previous_state = None
        if meta_path.is_file():
            cached = json.loads(meta_path.read_bytes())
            previous_state = {
                "updatedAt": cached.get("updated_at"),
                "jsonlDownloadUri": cached.get("jsonl_download_uri"),
                "compressedSize": cached.get("compressed_size"),
            }
    raw_meta = _http_get_bytes(bulk_api_url, MAX_METADATA_BYTES)
    metadata = json.loads(raw_meta)
    if metadata.get("object") != "bulk_data" or metadata.get("type") != f"{prefix}_cards":
        raise ValueError("unexpected Scryfall bulk_data metadata payload")

    needs_download = force_download or should_download_snapshot(previous_state, metadata) or not snap_path.is_file()
    if not needs_download and snap_path.is_file():
        actual_size = snap_path.stat().st_size
        if actual_size != metadata.get("compressed_size"):
            needs_download = True

    if needs_download:
        _http_download_to_file(
            metadata["jsonl_download_uri"],
            snap_path,
            int(metadata["compressed_size"]),
            full_catalog=full_catalog,
        )
        badge_svg.write_atomic_text(meta_path, raw_meta.decode("utf-8"))
        return meta_path, snap_path, True

    if not meta_path.is_file():
        badge_svg.write_atomic_text(meta_path, raw_meta.decode("utf-8"))
    return meta_path, snap_path, False


def _printed_faces_sha256(raw_card: dict[str, Any]) -> str:
    """Compute the exact printed_faces_sha256 used by scripts/card-support-audit.py."""
    faces = raw_card.get("card_faces") or [raw_card]
    normalized = [{k: face[k] for k in FACE_KEYS if k in face} for face in faces]
    encoded = json.dumps(normalized, ensure_ascii=False)
    return hashlib.sha256(encoded.encode("utf-8")).hexdigest()


def evaluate_stage3_qualifications(
    snapshot_path: Path,
    qualifications_path: Path,
    bound_oracle_ids: set[str],
    required_oracle_ids: set[str],
    game_log_path: Path | None = None,
) -> dict[str, Any]:
    """Join card-game-qualifications.json against actual printed faces and optional game logs.

    Separates:
    - declared entries whose printed_faces_sha256 matches the snapshot AND whose card is
      Stage-2 engine-bound in an ordinary base format
    - stale entries whose Oracle text drifted or whose card is no longer bound/required
    - live-verified entries confirmed by actual passing tests in `game_log_path`
    """
    if not qualifications_path.is_file():
        return {
            "ledgerPresent": False,
            "declaredEntries": 0,
            "declaredCompleteMatchingSnapshot": 0,
            "declaredPartialMatchingSnapshot": 0,
            "staleOrDriftedEntries": [],
            "verificationState": "unknown-ledger-missing",
            "verifiedCompleteCards": None,
            "verifiedPartialCards": None,
        }

    entries = json.loads(qualifications_path.read_text(encoding="utf-8"))
    by_oracle: dict[str, dict[str, Any]] = {}
    for entry in entries:
        oid = entry["oracle_id"]
        if oid in by_oracle:
            raise ValueError(f"duplicate qualification entry for oracle_id {oid}")
        by_oracle[oid] = entry

    observed_hashes: dict[str, tuple[str, str]] = {}
    with gzip.open(snapshot_path, "rt", encoding="utf-8") as handle:
        for line in handle:
            raw = json.loads(line)
            oid = raw.get("oracle_id")
            if oid in by_oracle:
                observed_hashes[oid] = (raw["name"], _printed_faces_sha256(raw))

    matching_complete: list[dict[str, Any]] = []
    matching_partial: list[dict[str, Any]] = []
    stale: list[dict[str, Any]] = []

    for oid, entry in sorted(by_oracle.items()):
        observed = observed_hashes.get(oid)
        if observed is None:
            stale.append({"oracleId": oid, "name": entry["name"], "reason": "missing-from-snapshot"})
            continue
        obs_name, obs_sha = observed
        if obs_name != entry["name"] or obs_sha != entry["printed_faces_sha256"]:
            stale.append({"oracleId": oid, "name": entry["name"], "reason": "printed-faces-drifted"})
            continue
        if oid not in required_oracle_ids:
            stale.append({"oracleId": oid, "name": entry["name"], "reason": "not-in-ordinary-base-formats"})
            continue
        if oid not in bound_oracle_ids:
            stale.append({"oracleId": oid, "name": entry["name"], "reason": "not-stage2-engine-bound"})
            continue
        if entry.get("scope") == "complete":
            matching_complete.append(entry)
        else:
            matching_partial.append(entry)

    verification_state = "unverified-in-this-run"
    verified_complete: int | None = None
    verified_partial: int | None = None
    missing_tests: list[str] = []

    if game_log_path is not None and game_log_path.is_file():
        log_text = game_log_path.read_text(encoding="utf-8")
        passed_tests = {
            name.rsplit("::", 1)[-1]
            for name in re.findall(r"^test ([\w:]+) \.\.\. ok$", log_text, re.MULTILINE)
        }
        vc = 0
        vp = 0
        for entry in matching_complete:
            missing = [t for t in entry.get("tests", []) if t not in passed_tests]
            if not missing and entry.get("tests"):
                vc += 1
            else:
                missing_tests.extend(missing)
        for entry in matching_partial:
            missing = [t for t in entry.get("tests", []) if t not in passed_tests]
            if not missing and entry.get("tests"):
                vp += 1
            else:
                missing_tests.extend(missing)
        verified_complete = vc
        verified_partial = vp
        verification_state = (
            "verified-by-game-log" if not missing_tests else "partially-verified-by-game-log"
        )

    return {
        "ledgerPresent": True,
        "ledgerPath": str(qualifications_path.relative_to(ROOT))
        if qualifications_path.is_relative_to(ROOT)
        else str(qualifications_path),
        "declaredEntries": len(entries),
        "declaredCompleteMatchingSnapshot": len(matching_complete),
        "declaredPartialMatchingSnapshot": len(matching_partial),
        "staleOrDriftedEntries": stale,
        "verificationState": verification_state,
        "verifiedCompleteCards": verified_complete,
        "verifiedPartialCards": verified_partial,
        "missingTestsFromGameLog": sorted(set(missing_tests)),
    }


def _resolve_command(package: str, binary: str, binary_override: Path | None) -> list[str]:
    if binary_override is not None:
        return [str(binary_override)]
    return ["cargo", "run", "--locked", "--release", "-p", package, "--bin", binary, "--"]


def _run_audit(
    package: str, binary: str, binary_override: Path | None, args: list[str]
) -> dict[str, Any]:
    """Read one fresh report from the requested audit CLI."""
    cmd = _resolve_command(package, binary, binary_override)
    env = os.environ.copy()
    env.setdefault("RUST_MIN_STACK", "67108864")
    with tempfile.TemporaryDirectory() as directory:
        report = Path(directory) / "audit.json"
        subprocess.run(cmd + args + ["--output", str(report)], cwd=ROOT, env=env, check=True)
        return json.loads(report.read_text(encoding="utf-8"))


def run_parser_semantic_audit(
    snapshot_path: Path,
    vocab_path: Path,
    *,
    audit_binary_override: Path | None = None,
) -> dict[str, Any]:
    """Run full-corpus Stage 1 parser semantic and structural invariant audit."""
    raw = _run_audit(
        "spellwake-oracle-compiler", "spellwake-oracle-audit", audit_binary_override,
        ["audit-corpus", "--snapshot", str(snapshot_path), "--vocab", str(vocab_path)],
    )["summary"]
    total = raw["total_cards"]
    compiled = raw["strictly_compiled_cards"]
    failed = raw["failed_cards"]
    if any(type(n) is not int or n < 0 for n in (total, compiled, failed)) or compiled + failed != total:
        raise ValueError("Invalid parser audit card counts")
    return {
        "totalCards": total,
        "strictlyCompiledCards": compiled,
        "cardsWithStrictFailures": failed,
        "errorStageCounts": raw["error_stage_counts"],
    }


def combine_snapshots(oracle: Path, printings: Path, output: Path) -> None:
    """Stream both gzip members. A representative printing can be digital-only."""
    with output.open("wb") as joined:
        for path in (oracle, printings):
            with path.open("rb") as source:
                shutil.copyfileobj(source, joined)


def run_full_catalog_audit(snapshot_path: Path, vocab_path: Path) -> dict[str, Any]:
    """Measure both stages on the same canonical collectible and in-game-only cards."""
    audit = _run_audit(
        "spellwake-card-programs", "spellwake-engine-audit", None,
        ["--snapshot", str(snapshot_path), "--vocab", str(vocab_path), "--bucket", "engine"],
    )
    stats = audit["overall"]
    buckets = audit["unique_cards_by_bucket"]
    total = stats["total"]
    parsed = stats["stage1_parsed"]
    bound = stats["stage2_playable"]
    collectible = buckets.get("collectible", 0)
    in_game = buckets.get("in_game_only", 0)
    if (
        any(type(n) is not int or n < 0 for n in (total, parsed, bound, collectible, in_game))
        or total == 0 or total != collectible + in_game or max(parsed, bound) > total
    ):
        raise ValueError("Invalid full catalog audit card counts")
    return {
        "policyVersion": audit["policy_version"],
        "printingsScanned": audit["total_printings_scanned"],
        "collectibleCards": collectible,
        "inGameOnlyCards": in_game,
        "totalCards": total,
        "stage1AstParsed": parsed,
        "stage2EngineBound": bound,
        "stage2EngineBlocked": total - bound,
        "excludedIdentities": buckets.get("excluded", 0),
    }


def _coverage_message(passed: int, total: int) -> str:
    percentage = f"{100 * passed / total:.1f}%"
    if passed < total and percentage == "100.0%":
        percentage = ">99.9%"
    return f"{passed:,} / {total:,} ({percentage})"


def write_parser_audit_badges(badges_dir: Path, parser_audit: dict[str, Any]) -> dict[str, Any]:
    """Write honest Stage 1 parser purity and invariant-audit SVG badges when measured."""
    total = int(parser_audit.get("totalCards", 0))
    if "fullyTypedPureCards" not in parser_audit:
        # The v2 corpus audit does not track legacy v1 purity/defect split metrics.
        return {}
    pure = int(parser_audit.get("fullyTypedPureCards", 0))
    crit = int(parser_audit.get("cardsWithCriticalDefects", 0))
    strict = int(parser_audit.get("strictlyCompiledCards", total))
    strict_fail = int(parser_audit.get("cardsWithStrictFailures", max(total - strict, 0)))
    structural = int(parser_audit.get("cardsWithStructuralDefects", crit))
    pure_pct = (pure / total * 100.0) if total else 0.0
    pure_color = "green" if pure_pct >= 99.0 else ("blue" if pure_pct >= 85.0 else "yellow")
    typed_ep = badge_svg.write_badge(
        badges_dir,
        "parser-typed-ast",
        "Parser (Pure Typed AST)",
        f"{pure:,} / {total:,} ({pure_pct:.1f}%)",
        pure_color,
    )
    if total <= 0:
        audit_ep = badge_svg.write_badge(
            badges_dir,
            "parser-audit-defects",
            "Parser Audit",
            "unknown",
            "lightgrey",
            is_error=False,
        )
    elif structural > 0:
        audit_ep = badge_svg.write_badge(
            badges_dir,
            "parser-audit-defects",
            "Parser Audit",
            f"fail · {structural:,} structural",
            "red",
            is_error=True,
        )
    elif strict_fail == 0 and crit == 0:
        audit_ep = badge_svg.write_badge(
            badges_dir,
            "parser-audit-defects",
            "Parser Audit",
            f"0 defects · {total:,} cards",
            "green",
            is_error=False,
        )
    else:
        audit_ep = badge_svg.write_badge(
            badges_dir,
            "parser-audit-defects",
            "Parser Audit",
            f"0 corruption · {strict_fail:,} unparsed",
            "yellow",
            is_error=False,
        )
    return {"parserTypedAst": typed_ep, "parserAuditDefects": audit_ep}


def run_catalog_refresh(
    *,
    metadata_path: Path | None,
    snapshot_path: Path | None,
    fetch_scryfall: bool,
    vocab_path: Path,
    state_dir: Path,
    qualifications_path: Path,
    game_log_path: Path | None,
    output_path: Path,
    badges_dir: Path | None,
    full_catalog_snapshot: Path | None = None,
    binary_override: Path | None = None,
    audit_binary_override: Path | None = None,
    skip_parser_audit: bool = False,
    force_full_recompile: bool = False,
    bulk_api_url: str = DEFAULT_BULK_API_URL,
) -> dict[str, Any]:
    """Run incremental refresh + honest Stage 1/2/3 & preview-format evaluation."""
    state_dir.mkdir(parents=True, exist_ok=True)
    state_file = state_dir / "refresh-state.json"
    cache_file = state_dir / "support-cache.json"

    previous_state: dict[str, Any] | None = None
    if state_file.is_file():
        previous_state = json.loads(state_file.read_text(encoding="utf-8"))

    downloaded = False
    source_mode = "retained-fixture"
    if fetch_scryfall:
        source_mode = "scryfall-live"
        metadata_path, snapshot_path, downloaded = fetch_or_reuse_scryfall_snapshot(
            state_dir,
            previous_state,
            bulk_api_url=bulk_api_url,
            force_download=force_full_recompile,
        )
    else:
        if metadata_path is None or snapshot_path is None:
            raise ValueError("either --fetch-scryfall or both --metadata and --snapshot are required")

    cmd = _resolve_command("spellwake-card-programs", "spellwake-card-programs", binary_override) + [
        "support-report",
        str(metadata_path),
        str(snapshot_path),
        "--creature-vocabulary-input",
        str(vocab_path),
        "--write-state",
        str(state_file),
        "--write-cache",
        str(cache_file),
    ]
    if state_file.is_file():
        cmd.extend(["--previous-state", str(state_file)])
    if cache_file.is_file() and not force_full_recompile:
        cmd.extend(["--cache", str(cache_file)])

    proc = subprocess.run(
        cmd,
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"spellwake-card-programs support-report failed (exit {proc.returncode}): {proc.stderr.strip()}"
        )
    envelope = json.loads(proc.stdout)
    if envelope.get("status") != "success":
        raise RuntimeError(f"support-report returned non-success envelope: {envelope}")
    report = envelope["data"]

    written_cache = json.loads(cache_file.read_text(encoding="utf-8"))
    written_state = json.loads(state_file.read_text(encoding="utf-8"))

    bound_oracle_ids = {
        oid
        for oid, info in written_cache.get("cards", {}).items()
        if info.get("stage2EngineBound") is True
    }
    required_oracle_ids = {
        oid
        for oid, info in written_state.get("cards", {}).items()
        if any(
            status.get("status") in ("legal", "restricted")
            for status in info.get("ordinaryLegalities", {}).values()
        )
    }

    stage3 = evaluate_stage3_qualifications(
        snapshot_path,
        qualifications_path,
        bound_oracle_ids,
        required_oracle_ids,
        game_log_path=game_log_path,
    )
    if fetch_scryfall:
        full_meta, full_catalog_snapshot, full_downloaded = fetch_or_reuse_scryfall_snapshot(
            state_dir, None, full_catalog=True, force_download=force_full_recompile,
        )
    with tempfile.TemporaryDirectory(dir=state_dir) as tmp:
        audit_input = snapshot_path
        if full_catalog_snapshot is not None:
            audit_input = Path(tmp) / "catalogue.jsonl.gz"
            combine_snapshots(snapshot_path, full_catalog_snapshot, audit_input)
        full_catalog = run_full_catalog_audit(audit_input, vocab_path)
        parser_audit = None if skip_parser_audit else run_parser_semantic_audit(
            audit_input, vocab_path, audit_binary_override=audit_binary_override,
        )
    if parser_audit is not None and parser_audit["totalCards"] != full_catalog["totalCards"]:
        raise ValueError("Parser and engine disagree on the policy-eligible card count")
    full_catalog["scope"] = "oracle-and-printings" if full_catalog_snapshot else "supplied-snapshot"
    if fetch_scryfall:
        full_catalog["updatedAt"] = json.loads(full_meta.read_bytes())["updated_at"]
        full_catalog["downloadedNewSnapshot"] = full_downloaded

    ordinary = report["ordinaryBaseFormats"]
    preview = report["previewFormats"]
    summary = {
        "schemaVersion": 1,
        "sourceMode": source_mode,
        "downloadedNewSnapshot": downloaded,
        "snapshot": {
            "updatedAt": report["source"]["updated_at"],
            "compressedSize": report["source"]["compressed_size"],
            "compressedSha256": report["compressedSha256"],
            "sourceRecords": ordinary["sourceRecords"],
        },
        "creatureVocabularyId": report["creatureVocabularyId"],
        "compilerRevision": report["compilerRevision"],
        "incremental": {
            "refreshStatus": report["incremental"]["diff"]["refreshStatus"],
            "cacheCompatible": report["incremental"]["cacheCompatible"],
            "reusedCachedCards": report["incremental"]["reusedCachedCards"],
            "recompiledCards": report["incremental"]["recompiledCards"],
            "addedCount": len(report["incremental"]["diff"]["addedOracleIds"]),
            "removedCount": len(report["incremental"]["diff"]["removedOracleIds"]),
            "semanticallyChangedCount": len(
                report["incremental"]["diff"]["semanticallyChangedOracleIds"]
            ),
            "ordinaryLegalityChangedCount": len(
                report["incremental"]["diff"]["ordinaryLegalityChangedOracleIds"]
            ),
            "previewLegalityChangedCount": len(
                report["incremental"]["diff"]["previewLegalityChangedOracleIds"]
            ),
            "unchangedCount": report["incremental"]["diff"]["unchangedOracleIds"],
        },
        "honestCardSupport": {
            "ordinaryBaseFormats": ordinary["formats"],
            "requiredBaseFormatCards": ordinary["requiredRecords"],
            "stage1AstParsed": ordinary["stage1AstParsed"],
            "stage1AstFailed": ordinary["stage1AstFailed"],
            "stage2EngineBound": ordinary["stage2EngineBound"],
            "stage2EngineBlocked": ordinary["stage2EngineBlocked"],
            "unsupportedCards": [
                {
                    "oracleId": oid,
                    "name": written_state["cards"][oid]["name"],
                    "reason": written_cache["cards"][oid].get("blockerReason") or "unbound",
                }
                for oid in sorted(required_oracle_ids - bound_oracle_ids)
            ],
            "stage3GameQualification": stage3,
            "byOrdinaryFormat": ordinary["byFormat"],
            "topBlockers": ordinary["topBlockers"],
        },
        "parserSemanticAudit": parser_audit,
        "fullCatalogSupport": full_catalog,
        "isolatedPreviewFormats": preview,
        "hostedPublicationRequirements": {
            "publishedToHostedDatabase": False,
            "requiredCredentials": [
                "SPELLWAKE_SUPABASE_URL",
                "SPELLWAKE_SUPABASE_SECRET_KEY",
                "SPELLWAKE_CATALOGUE_BUCKET",
            ],
        },
    }

    badge_svg.write_atomic_json(output_path, summary)

    if badges_dir is not None:
        total = full_catalog["totalCards"]
        s3_verified = stage3["verifiedCompleteCards"]
        badge_svg.write_badge(
            badges_dir,
            "card-support-ast",
            "Parser (Strict Parse)",
            _coverage_message(full_catalog["stage1AstParsed"], total),
            "blue",
        )
        if parser_audit is not None:
            write_parser_audit_badges(badges_dir, parser_audit)
        badge_svg.write_badge(
            badges_dir,
            "card-support-engine",
            "Rules Engine",
            _coverage_message(full_catalog["stage2EngineBound"], total),
            "blue",
        )
        if s3_verified is not None:
            badge_svg.write_badge(
                badges_dir,
                "card-support-qualified",
                "Stage 3 Qualified",
                f"{s3_verified:,} verified",
                "green" if s3_verified > 0 else "lightgrey",
            )
        future_eligible = preview["eligibleByFormat"].get("future", 0)
        preview_only = preview["previewOnlyRecords"]
        badge_svg.write_badge(
            badges_dir,
            "preview-formats",
            "Future Standard",
            f"{future_eligible:,} isolated ({preview_only:,} unreleased)",
            "green" if preview["isolatedFromOrdinaryLegality"] else "red",
        )

    if parser_audit is not None:
        if parser_audit["totalCards"] == 0:
            raise RuntimeError("Stage 1 parser semantic audit evaluated 0 cards")
        structural_cards = int(
            parser_audit.get("cardsWithStructuralDefects", 0)
        )
        if structural_cards > 0:
            raise RuntimeError(
                f"Stage 1 parser semantic audit detected {structural_cards} "
                f"card(s) with structural corruption defects: "
                f"{parser_audit.get('structuralDefectCounts', parser_audit['criticalDefectCounts'])}"
            )

    return summary


def resolve_vocabulary(explicit: Path | None, live: bool, state_dir: Path) -> Path:
    """Honor explicit replay inputs. Live audits use the service's rules resolver."""
    if explicit is not None:
        return explicit
    if not live:
        return DEFAULT_VOCAB_PATH
    result = subprocess.run(
        ["cargo", "run", "--locked", "--quiet", "--manifest-path",
         str(ROOT / "services/application/Cargo.toml"), "--bin", "live_creature_vocabulary"],
        cwd=ROOT, stdout=subprocess.PIPE, check=True,
    )
    current = json.loads(result.stdout)
    previous = state_dir / "live-creature-vocabulary.json"
    if previous.is_file():
        old = json.loads(previous.read_bytes())
        if (old["rules_revision"] > current["rules_revision"]
                or (old["rules_revision"] == current["rules_revision"] and old["id"] != current["id"])
                or not set(old["members"]).issubset(current["members"])):
            raise ValueError("Creature vocabulary changed incompatibly since the last audit")
    state_dir.mkdir(parents=True, exist_ok=True)
    badge_svg.write_atomic_text(previous, result.stdout.decode("utf-8"))
    return previous


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--metadata", type=Path, help="Local saved Scryfall bulk metadata JSON")
    parser.add_argument("--snapshot", type=Path, help="Local saved Scryfall oracle-cards .jsonl.gz")
    parser.add_argument("--full-catalog-snapshot", type=Path,
                        help="Additional default-cards JSONL gzip for offline replay")
    parser.add_argument(
        "--fetch-scryfall",
        action="store_true",
        help="Fetch oracle_cards and default_cards. Reuse unchanged snapshots.",
    )
    parser.add_argument("--vocab", type=Path, help="Explicit retained vocabulary for reproducible runs")
    parser.add_argument("--state-dir", type=Path, required=True)
    parser.add_argument("--qualifications", type=Path, default=DEFAULT_QUALIFICATIONS_PATH)
    parser.add_argument("--game-log", type=Path, default=None)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--badges-dir", type=Path, default=None)
    parser.add_argument("--binary", type=Path, default=None)
    parser.add_argument("--audit-binary", type=Path, default=None)
    parser.add_argument("--skip-parser-audit", action="store_true")
    parser.add_argument("--force-full-recompile", action="store_true")
    parser.add_argument("--bulk-api-url", default=DEFAULT_BULK_API_URL)
    args = parser.parse_args()
    if args.fetch_scryfall and args.full_catalog_snapshot:
        parser.error("--full-catalog-snapshot is for offline replay only")

    summary = run_catalog_refresh(
        metadata_path=args.metadata,
        snapshot_path=args.snapshot,
        fetch_scryfall=args.fetch_scryfall,
        vocab_path=resolve_vocabulary(args.vocab, args.fetch_scryfall, args.state_dir),
        state_dir=args.state_dir,
        qualifications_path=args.qualifications,
        game_log_path=args.game_log,
        output_path=args.output,
        badges_dir=args.badges_dir,
        full_catalog_snapshot=args.full_catalog_snapshot,
        binary_override=args.binary,
        audit_binary_override=args.audit_binary,
        skip_parser_audit=args.skip_parser_audit,
        force_full_recompile=args.force_full_recompile,
        bulk_api_url=args.bulk_api_url,
    )
    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
