"""Unit and integration tests for incremental catalog refresh, preview isolation, and health badges."""

from __future__ import annotations

import gzip
import hashlib
import json
import sys
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import badge_svg  # noqa: E402
import catalog_refresh  # noqa: E402
import health_checks  # noqa: E402
import run_journeys  # noqa: E402
import rules_benchmarks  # noqa: E402
import reported_card_benchmarks  # noqa: E402


def _make_card(
    scryfall_id: str,
    oracle_id: str,
    name: str,
    type_line: str,
    mana_cost: str,
    oracle_text: str,
    *,
    power: str | None = None,
    toughness: str | None = None,
    standard: str = "not_legal",
    modern: str = "legal",
    commander: str = "legal",
    future: str = "not_legal",
) -> dict:
    card = {
        "object": "card",
        "id": scryfall_id,
        "oracle_id": oracle_id,
        "name": name,
        "layout": "normal",
        "type_line": type_line,
        "mana_cost": mana_cost,
        "oracle_text": oracle_text,
        "legalities": {
            "commander": commander,
            "standard": standard,
            "pioneer": "not_legal",
            "modern": modern,
            "legacy": modern,
            "vintage": modern,
            "future": future,
        },
    }
    if power is not None:
        card["power"] = power
    if toughness is not None:
        card["toughness"] = toughness
    return card


def _write_snapshot(directory: Path, prefix: str, updated_at: str, cards: list[dict]) -> tuple[Path, Path]:
    snap_path = directory / f"{prefix}.jsonl.gz"
    meta_path = directory / f"{prefix}.meta.json"
    raw_lines = "".join(json.dumps(card) + "\n" for card in cards).encode("utf-8")
    compressed = gzip.compress(raw_lines)
    snap_path.write_bytes(compressed)
    metadata = {
        "object": "bulk_data",
        "id": "27bf3214-1271-490b-bdfe-c0be6c23d02e",
        "type": "oracle_cards",
        "updated_at": updated_at,
        "jsonl_download_uri": f"https://data.scryfall.io/oracle-cards/{prefix}.jsonl.gz",
        "compressed_size": len(compressed),
    }
    meta_path.write_text(json.dumps(metadata), encoding="utf-8")
    return meta_path, snap_path


class CatalogRefreshTests(unittest.TestCase):
    def test_incomplete_badge_never_rounds_to_100_percent(self) -> None:
        self.assertEqual(catalog_refresh._coverage_message(39999, 40000), "39,999 / 40,000 (>99.9%)")
        self.assertEqual(catalog_refresh._coverage_message(40000, 40000), "40,000 / 40,000 (100.0%)")

    def test_reject_empty_or_partial_catalog_audit(self) -> None:
        for total, parsed, bound in ((0, 0, 0), (1, 1, 1), (2, 3, 2), (2, 2, -1)):
            audit = {
                "unique_cards_by_bucket": {"collectible": 1, "in_game_only": 1},
                "overall": {"total": total, "stage1_parsed": parsed, "stage2_playable": bound},
            }
            with self.subTest(audit=audit), patch.object(catalog_refresh, "_run_audit", return_value=audit):
                with self.assertRaisesRegex(ValueError, "Invalid full catalog"):
                    catalog_refresh.run_full_catalog_audit(Path("cards"), Path("vocab"))

    def test_live_badges_follow_new_printings_independent_of_base_formats(self) -> None:
        release = ROOT / "target" / "release"
        binary = release / ("spellwake-card-programs.exe" if sys.platform == "win32" else "spellwake-card-programs")
        if not binary.is_file():
            self.skipTest("requires the release catalog CLIs built by catalog-refresh")
        bear = _make_card("s1", "11111111-1111-1111-1111-111111111111", "Grizzly Bears",
                          "Creature — Bear", "{1}{G}", "", power="2", toughness="2")
        token = _make_card("s2", "22222222-2222-2222-2222-222222222222", "Soldier",
                           "Token Creature — Soldier", "", "", power="1", toughness="1",
                           commander="not_legal", modern="not_legal")
        token["layout"] = "token"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            meta, oracle = _write_snapshot(root, "oracle", "2026-11-05T00:00:00Z", [bear])
            headers = {catalog_refresh.DEFAULT_BULK_API_URL: meta.read_bytes()}
            downloads = {json.loads(meta.read_bytes())["jsonl_download_uri"]: oracle.read_bytes()}

            def download(url, destination, expected_size, *, full_catalog):
                self.assertEqual(full_catalog, "default-cards/" in url)
                self.assertEqual(len(downloads[url]), expected_size)
                destination.write_bytes(downloads[url])

            def refresh(*, badges=True):
                return catalog_refresh.run_catalog_refresh(
                    metadata_path=None, snapshot_path=None, fetch_scryfall=True,
                    vocab_path=catalog_refresh.DEFAULT_VOCAB_PATH, state_dir=root / "state",
                    qualifications_path=root / "absent.json", game_log_path=None,
                    output_path=root / "report.json", badges_dir=root / "badges" if badges else None,
                    binary_override=binary, skip_parser_audit=True,
                )

            with (
                patch.object(catalog_refresh, "_http_get_bytes", side_effect=lambda url, _: headers[url]),
                patch.object(catalog_refresh, "_http_download_to_file", side_effect=download) as fetch,
            ):
                cards = [bear, dict(bear, id="reprint"), dict(token, digital=True, id="digital")]
                for count in (1, 2):
                    if count == 2:
                        cards.append(token)
                    path, snap = _write_snapshot(root, f"full-{count}", f"2026-11-0{count}T00:00:00Z", cards)
                    descriptor = json.loads(path.read_bytes())
                    uri = f"https://data.scryfall.io/default-cards/{snap.name}"
                    descriptor.update(type="default_cards", jsonl_download_uri=uri)
                    headers[catalog_refresh.FULL_CATALOG_API_URL] = json.dumps(descriptor).encode()
                    downloads[uri] = snap.read_bytes()
                    report = refresh()
                    self.assertEqual(report["honestCardSupport"]["requiredBaseFormatCards"], 1)
                    self.assertEqual(report["fullCatalogSupport"]["inGameOnlyCards"], count - 1)
                    for badge in ("ast", "engine"):
                        svg = (root / "badges" / f"card-support-{badge}.svg").read_text(encoding="utf-8")
                        self.assertIn(f"{count} / {count} (100.0%)", svg)
                without_badges = refresh(badges=False)["fullCatalogSupport"]
                self.assertFalse(without_badges["downloadedNewSnapshot"])
                self.assertEqual(without_badges["totalCards"], report["fullCatalogSupport"]["totalCards"])
                self.assertEqual(without_badges["stage2EngineBlocked"], 0)
                self.assertEqual(fetch.call_count, 3)  # One Oracle file and two versions of default-cards.

                # Lowering can fail even when the parser accepted every card.
                partial = dict(report["fullCatalogSupport"], stage2EngineBound=1)
                with patch.object(catalog_refresh, "run_full_catalog_audit", return_value=partial):
                    refresh()
                ast = root / "badges" / "card-support-ast.svg"
                engine = root / "badges" / "card-support-engine.svg"
                self.assertIn("2 / 2 (100.0%)", ast.read_text(encoding="utf-8"))
                self.assertIn("1 / 2 (50.0%)", engine.read_text(encoding="utf-8"))

    def test_live_vocabulary_preserves_verified_input_on_regression(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, patch.object(catalog_refresh.subprocess, "run") as run:
            root = Path(tmp)
            self.assertEqual(catalog_refresh.resolve_vocabulary(None, False, root), catalog_refresh.DEFAULT_VOCAB_PATH)
            self.assertEqual(catalog_refresh.resolve_vocabulary(root / "pin", True, root), root / "pin")
            run.assert_not_called()
            current = catalog_refresh.DEFAULT_VOCAB_PATH.read_bytes()
            run.return_value.stdout = current
            path = catalog_refresh.resolve_vocabulary(None, True, root)
            self.assertEqual(json.loads(path.read_bytes()), json.loads(current))
            saved = path.read_bytes()
            old = json.loads(current)
            old["rules_revision"] = "CR-20260925"
            run.return_value.stdout = json.dumps(old).encode()
            with self.assertRaises(ValueError):
                catalog_refresh.resolve_vocabulary(None, True, root)
            self.assertEqual(path.read_bytes(), saved)

    def test_catalog_vocabulary_recognizes_gwyndalas_creature_types(self) -> None:
        vocabulary = json.loads(catalog_refresh.DEFAULT_VOCAB_PATH.read_bytes())
        members = {label.replace("’", "'") for label in vocabulary["members"]}
        self.assertTrue({"Vau-N'Akat", "Advisor"}.issubset(members))

    def test_should_download_snapshot_skips_unchanged_descriptor(self) -> None:
        prev = {
            "updatedAt": "2026-10-29T21:01:58.033+00:00",
            "jsonlDownloadUri": "https://data.scryfall.io/oracle-cards/oracle-cards-20261029210158.jsonl.gz",
            "compressedSize": 25229019,
        }
        same_remote = {
            "updated_at": "2026-10-29T21:01:58.033+00:00",
            "jsonl_download_uri": "https://data.scryfall.io/oracle-cards/oracle-cards-20261029210158.jsonl.gz",
            "compressed_size": 25229019,
        }
        changed_remote = dict(same_remote, updated_at="2026-10-30T21:01:58.033+00:00")
        self.assertFalse(catalog_refresh.should_download_snapshot(prev, same_remote))
        self.assertTrue(catalog_refresh.should_download_snapshot(prev, changed_remote))
        self.assertTrue(catalog_refresh.should_download_snapshot(None, same_remote))

    def test_stage3_qualifications_detect_drifted_text_and_require_game_log(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            oid_ok = "11111111-1111-1111-1111-111111111111"
            oid_drift = "22222222-2222-2222-2222-222222222222"
            card_ok = _make_card("s1", oid_ok, "Grizzly Bears", "Creature — Bear", "{1}{G}", "", power="2", toughness="2")
            card_drift = _make_card("s2", oid_drift, "Errata Bolt", "Instant", "{R}", "Errata Bolt deals 4 damage to any target.")
            _, snap = _write_snapshot(root, "snap", "2026-11-05T00:00:00Z", [card_ok, card_drift])

            ok_sha = catalog_refresh._printed_faces_sha256(card_ok)
            old_drift_sha = hashlib.sha256(b"old-text").hexdigest()
            qual_path = root / "qualifications.json"
            qual_path.write_text(
                json.dumps(
                    [
                        {
                            "name": "Grizzly Bears",
                            "oracle_id": oid_ok,
                            "printed_faces_sha256": ok_sha,
                            "scope": "complete",
                            "evidence": "Vanilla bear game check.",
                            "tests": ["grizzly_bears_cast_and_combat"],
                        },
                        {
                            "name": "Errata Bolt",
                            "oracle_id": oid_drift,
                            "printed_faces_sha256": old_drift_sha,
                            "scope": "complete",
                            "evidence": "Old text check.",
                            "tests": ["errata_bolt_damage"],
                        },
                    ]
                ),
                encoding="utf-8",
            )

            # Without a game log, verifiedCompleteCards MUST remain None (unverified).
            unverified = catalog_refresh.evaluate_stage3_qualifications(
                snap, qual_path, {oid_ok, oid_drift}, {oid_ok, oid_drift}, game_log_path=None
            )
            self.assertEqual(unverified["declaredCompleteMatchingSnapshot"], 1)
            self.assertEqual(len(unverified["staleOrDriftedEntries"]), 1)
            self.assertEqual(unverified["staleOrDriftedEntries"][0]["reason"], "printed-faces-drifted")
            self.assertEqual(unverified["verificationState"], "unverified-in-this-run")
            self.assertIsNone(unverified["verifiedCompleteCards"])

            # With an actual passing game log, verifiedCompleteCards reflects the confirmed test.
            log_path = root / "games.log"
            log_path.write_text(
                "test keyword_creatures::tests::grizzly_bears_cast_and_combat ... ok\n",
                encoding="utf-8",
            )
            verified = catalog_refresh.evaluate_stage3_qualifications(
                snap, qual_path, {oid_ok, oid_drift}, {oid_ok, oid_drift}, game_log_path=log_path
            )
            self.assertEqual(verified["verificationState"], "verified-by-game-log")
            self.assertEqual(verified["verifiedCompleteCards"], 1)


class HealthChecksTests(unittest.TestCase):
    def test_cosmetics_includes_pets_and_regresses_to_partial_if_qualification_is_lost(self) -> None:
        cosmetics_spec = next(d for d in health_checks.DOMAINS if d.slug == "cosmetics")
        sub_slugs = [s.slug for s in cosmetics_spec.subdomains]
        self.assertEqual(sub_slugs, ["card-backs", "sleeves", "dice", "playmats", "pets"])
        pets_sub = next(s for s in cosmetics_spec.subdomains if s.slug == "pets")
        self.assertIsNone(pets_sub.unqualified_reason)

        synth = health_checks.DomainSpec(
            slug="cosmetics-synth",
            label="Cosmetics",
            rust_checks=(
                health_checks.CommandSpec(
                    kind="cargo",
                    label="synthetic cosmetics pass",
                    args=(sys.executable, "-c", "print('test result: ok. 5 passed; 0 failed; 0 ignored;')"),
                ),
            ),
            db_filters=(),
            frontend_checks=(),
            hosted_credentials=(),
            subdomains=cosmetics_spec.subdomains,
        )
        result = health_checks.evaluate_domain(
            synth, run_db=True, run_frontend=True, db_available=True
        )
        self.assertEqual(result["localStatus"], "local-verified")
        self.assertEqual(result["unqualifiedSubdomains"], [])
        self.assertTrue(all(s["status"] == "local-verified" for s in result["subdomains"]))

        incomplete = replace(synth, subdomains=tuple(
            replace(sub, unqualified_reason="Missing approved artwork") if sub.slug == "pets" else sub
            for sub in synth.subdomains
        ))
        result = health_checks.evaluate_domain(
            incomplete, run_db=True, run_frontend=True, db_available=True
        )
        self.assertEqual(result["localStatus"], "local-partial")
        self.assertEqual(result["localBadge"]["color"], "yellow")
        self.assertEqual(result["passedTests"], 5)
        self.assertEqual([u["slug"] for u in result["unqualifiedSubdomains"]], ["pets"])
        pets_report = next(s for s in result["subdomains"] if s["slug"] == "pets")
        self.assertEqual(pets_report["status"], "unknown")

    def test_zero_test_command_never_produces_green_badge(self) -> None:
        spec = health_checks.DomainSpec(
            slug="synthetic-empty",
            label="Synthetic",
            rust_checks=(
                health_checks.CommandSpec(
                    kind="cargo",
                    label="empty filter simulation",
                    args=("python3", "-c", "print('test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out')"),
                ),
            ),
            db_filters=(),
            frontend_checks=(),
            hosted_credentials=("HOSTED_SECRET",),
        )
        result = health_checks.evaluate_domain(
            spec, run_db=False, run_frontend=False, db_available=False
        )
        self.assertEqual(result["localStatus"], "unknown")
        self.assertEqual(result["localBadge"]["color"], "lightgrey")
        self.assertEqual(result["liveStatus"], "unknown")

    def test_failing_command_produces_red_badge(self) -> None:
        spec = health_checks.DomainSpec(
            slug="synthetic-fail",
            label="Synthetic",
            rust_checks=(
                health_checks.CommandSpec(
                    kind="cargo",
                    label="failing check simulation",
                    args=(
                        "python3",
                        "-c",
                        "import sys; print('test result: FAILED. 2 passed; 1 failed; 0 ignored;'); sys.exit(1)",
                    ),
                ),
            ),
            db_filters=(),
            frontend_checks=(),
            hosted_credentials=("HOSTED_SECRET",),
        )
        result = health_checks.evaluate_domain(
            spec, run_db=False, run_frontend=False, db_available=False
        )
        self.assertEqual(result["localStatus"], "failing")
        self.assertEqual(result["localBadge"]["color"], "red")
        self.assertEqual(result["failedTests"], 1)

    def test_parser_audit_reads_v2_report_file(self) -> None:
        summary = {"total_cards": 3, "strictly_compiled_cards": 2, "failed_cards": 1,
                   "error_stage_counts": {"Face": 1}}

        def write_report(command: list[str], **_kwargs: object) -> None:
            output = Path(command[command.index("--output") + 1])
            output.write_text(json.dumps({"summary": summary}), encoding="utf-8")

        with patch.object(catalog_refresh.subprocess, "run", side_effect=write_report):
            audit = catalog_refresh.run_parser_semantic_audit(Path("cards"), Path("vocab"))
        self.assertEqual(audit["strictlyCompiledCards"], 2)
        self.assertEqual(audit["cardsWithStrictFailures"], 1)
        with tempfile.TemporaryDirectory() as tmp:
            badges = catalog_refresh.write_parser_audit_badges(Path(tmp), audit)
        self.assertEqual(badges, {})

    def test_parser_audit_badges_enforce_honest_purity_and_defect_gating(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            badges_dir = Path(tmp)
            typed, opaque = 911, 89  # Exercise a fractional percentage.
            total = typed + opaque
            passing = {
                "totalCards": total,
                "strictlyCompiledCards": total,
                "zeroCriticalDefectCards": total,
                "zeroStructuralDefectCards": total,
                "fullyTypedPureCards": typed,
                "cardsWithCriticalDefects": 0,
                "cardsWithStructuralDefects": 0,
                "cardsWithStrictFailures": 0,
                "cardsWithOpaqueStrings": opaque,
            }
            eps = catalog_refresh.write_parser_audit_badges(badges_dir, passing)
            self.assertEqual(eps["parserAuditDefects"]["color"], "green")
            self.assertFalse(eps["parserAuditDefects"]["isError"])
            self.assertIn("0 defects", eps["parserAuditDefects"]["message"])
            self.assertEqual(eps["parserTypedAst"]["color"], "blue")
            self.assertIn("91.1%", eps["parserTypedAst"]["message"])
            self.assertNotIn("100.0%", eps["parserTypedAst"]["message"])

            new_set_unparsed = dict(
                passing,
                totalCards=total + 141,
                strictlyCompiledCards=total,
                zeroCriticalDefectCards=total,
                zeroStructuralDefectCards=total + 141,
                cardsWithCriticalDefects=141,
                cardsWithStructuralDefects=0,
                cardsWithStrictFailures=141,
            )
            unparsed_eps = catalog_refresh.write_parser_audit_badges(badges_dir, new_set_unparsed)
            self.assertEqual(unparsed_eps["parserAuditDefects"]["color"], "yellow")
            self.assertFalse(unparsed_eps["parserAuditDefects"]["isError"])
            self.assertIn("0 corruption", unparsed_eps["parserAuditDefects"]["message"])
            self.assertIn("141 unparsed", unparsed_eps["parserAuditDefects"]["message"])

            failing = dict(
                passing,
                zeroCriticalDefectCards=total - 5,
                zeroStructuralDefectCards=total - 5,
                cardsWithCriticalDefects=5,
                cardsWithStructuralDefects=5,
            )
            fail_eps = catalog_refresh.write_parser_audit_badges(badges_dir, failing)
            self.assertEqual(fail_eps["parserAuditDefects"]["color"], "red")
            self.assertTrue(fail_eps["parserAuditDefects"]["isError"])
            self.assertIn("fail", fail_eps["parserAuditDefects"]["message"])
            self.assertIn("5 structural", fail_eps["parserAuditDefects"]["message"])

            empty = dict(
                passing,
                totalCards=0,
                strictlyCompiledCards=0,
                zeroCriticalDefectCards=0,
                zeroStructuralDefectCards=0,
                fullyTypedPureCards=0,
            )
            empty_eps = catalog_refresh.write_parser_audit_badges(badges_dir, empty)
            self.assertEqual(empty_eps["parserAuditDefects"]["color"], "lightgrey")
            self.assertEqual(empty_eps["parserAuditDefects"]["message"], "unknown")

    def test_oracle_parser_domain_reports_offline_live_status_honestly(self) -> None:
        spec = next(d for d in health_checks.DOMAINS if d.slug == "oracle-parser")
        self.assertTrue(spec.local_only)
        synth = health_checks.DomainSpec(
            slug="oracle-parser-synth",
            label="Oracle Parser",
            rust_checks=(
                health_checks.CommandSpec(
                    kind="cargo",
                    label="synthetic parser pass",
                    args=("python3", "-c", "print('test result: ok. 4 passed; 0 failed; 0 ignored;')"),
                ),
            ),
            db_filters=(),
            frontend_checks=(),
            hosted_credentials=(),
            local_only=True,
        )
        res = health_checks.evaluate_domain(
            synth, run_db=False, run_frontend=False, db_available=False
        )
        self.assertEqual(res["localStatus"], "local-verified")
        self.assertEqual(res["localBadge"]["color"], "green")
        self.assertEqual(res["liveStatus"], "not-applicable")
        self.assertEqual(res["liveBadge"]["message"], "n/a · offline")

    def test_badge_svg_renders_valid_svg_and_escapes_xml(self) -> None:
        svg = badge_svg.render_svg("AI & Pets", "unknown <unqualified>", "lightgrey")
        self.assertTrue(svg.startswith("<svg "))
        self.assertIn("viewBox=", svg)
        self.assertIn("AI &amp; Pets", svg)
        self.assertIn("unknown &lt;unqualified&gt;", svg)
        self.assertIn("#57606a", svg)

    def test_registry_loads_all_registered_domains_and_validates_cleanly(self) -> None:
        errors = rules_benchmarks.validate_registry()
        self.assertEqual(errors, [])
        slugs = [d.slug for d in health_checks.DOMAINS]
        self.assertEqual(
            slugs,
            [
                "patreon",
                "stripe",
                "matchmaking",
                "predictions",
                "market",
                "cosmetics",
                "account-auth",
                "decks-collection",
                "custom-cards",
                "social",
                "league-progression",
                "rendering",
                "oracle-parser",
                "rules-engine",
                "ai",
            ],
        )
        rendering_spec = next(d for d in health_checks.DOMAINS if d.slug == "rendering")
        self.assertEqual(
            [s.slug for s in rendering_spec.subdomains],
            ["3d-tabletop", "ui-responsive", "component-gallery"],
        )
        patreon_spec = next(d for d in health_checks.DOMAINS if d.slug == "patreon")
        self.assertIn("patreon_association", patreon_spec.db_filters)

    def test_parse_python_unittest_counts(self) -> None:
        ok_out = "......\n----------------------------------------------------------------------\nRan 12 tests in 0.042s\n\nOK\n"
        self.assertEqual(health_checks.parse_test_counts("python", ok_out), (12, 0, 0))
        fail_out = "Ran 10 tests in 0.100s\n\nFAILED (failures=2, errors=1, skipped=1)\n"
        self.assertEqual(health_checks.parse_test_counts("python", fail_out), (6, 3, 1))

    def test_rules_benchmarks_validate_urzas_saga_blood_moon_honestly_as_pending(self) -> None:
        report = rules_benchmarks.evaluate_benchmarks()
        self.assertTrue(report["validationPassed"], report["validationErrors"])
        self.assertIn(report["status"], ("partial", "pending-engine"))
        self.assertIn(report["badge"]["color"], ("yellow", "lightgrey"))
        self.assertFalse(report["badge"]["isError"])
        registered = reported_card_benchmarks.read_cases(rules_benchmarks.BENCHMARKS_ROOT / "reported-cards")
        declarative_files = rules_benchmarks.discover_benchmark_files(rules_benchmarks.BENCHMARKS_ROOT)
        declarative_cases = sum(
            len(json.loads(p.read_text(encoding="utf-8")).get("cases", []))
            for p in declarative_files
        )
        self.assertGreaterEqual(len(declarative_files), 163)
        self.assertGreaterEqual(declarative_cases, 730)
        total_cases = declarative_cases + len(registered)
        summary = report["summary"]
        self.assertEqual(summary["totalCases"], total_cases)
        self.assertIn(f"{summary['passingCases']}/{total_cases} pass", report["badge"]["message"])
        self.assertIn(f"{summary['pendingCases']} pending", report["badge"]["message"])
        ids = [b["id"] for b in report["benchmarks"]]
        for expected_id in (
            "casting-and-costs/affinity-x-converge-storm-stolen-miracle-and-mayhem-adventures",
            "casting-and-costs/alternative-costs-601-2g-hickory-woodlot-and-keyword-granter-sac",
            "casting-and-costs/cost-lockin-601-2f-and-phyrexian-compleated-601-2b",
            "casting-and-costs/cost-reductions-kicker-sacrifice-led-and-workhorse-convoke",
            "casting-and-costs/lier-adventures-flashback-x-mv-and-life-payment-locks",
            "casting-and-costs/panglacial-wurm-selvala-rollback",
            "casting-and-costs/payment-order-halo-fountain-permission-stacking-powerbalance-and-search",
            "casting-and-costs/pre-cast-legality-split-jumpstart-and-cascade-layouts",
            "casting-and-costs/release-notes-spm-tmt-msh-fra-trk-recent-mechanics",
            "casting-and-costs/release-notes-tdm-fin-harmonize-tiered-behold-endure-renew",
            "casting-and-costs/trinisphere-kci-and-bone-splinters",
            "casting-and-costs/villainous-choice-unless-costs-exotic-orchard-and-put-cast-play",
            "combat-and-sba/bolt-the-tarmogoyf-and-sba-timing",
            "combat-and-sba/combat-damage-division-arcbond-redirect-annihilator-and-poison-stacking",
            "combat-and-sba/deathtouch-trample-lifelink-and-sba",
            "combat-and-sba/double-strike-trample-indestructible-vs-protection-adeline-and-progenitus",
            "combat-and-sba/exquisite-archangel-darkness-crystal-and-double-negative-sbas",
            "combat-and-sba/firebending-combat-windows-goad-requirements-and-banding",
            "combat-and-sba/flash-foliage-crafty-mobilize-creature-planeswalkers-and-attacking-puts",
            "combat-and-sba/sba-loops-saga-assault-suit-role-tokens-and-soulless-one-cda",
            "combat-and-sba/trample-damage-doubling-and-life-exchange-locks",
            "combat-and-sba/trample-deathtouch-double-strike-vs-protection-and-sba-counters",
            "combat-and-sba/undying-lki-sba-mid-combat-strike-and-siege-battles",
            "copy-effects/bestow-three-dog-mutate-walkers-saga-mutate-and-copy-status",
            "copy-effects/card-copy-zones-permanent-spell-tokens-and-panglacial-copy",
            "copy-effects/clone-and-copyable-values",
            "copy-effects/copiable-exceptions-face-down-layer1b-morph-mutate-and-tdfc-tokens",
            "copy-effects/dfc-transform-copies-monstrous-designations-and-face-down-layer1a",
            "copy-effects/paradigm-702-192a-panoptic-mirror-linked-and-cast-vs-resolution-choices",
            "copy-effects/preparation-room-and-prototype-copy-semantics",
            "copy-effects/princess-yue-orvar-mirage-saga-and-earthbending-copies",
            "copy-effects/spell-copies-splice-overload-impending-and-ertais-meddling",
            "copy-effects/thespians-stage-moon-and-copy-chain-layer1",
            "layers-and-sagas/blood-moon-urborg-dependency-and-pt-switch",
            "layers-and-sagas/deadpool-layer3-text-swaps-swirl-and-volraths-licid",
            "layers-and-sagas/dralnus-crusade-non-transitive-dependency-devoid-kindred-and-layer3-vs-4",
            "layers-and-sagas/humility-opalescence-timestamps",
            "layers-and-sagas/kudo-layer7b-after-layer6-toph-dependency-and-color-timestamps",
            "layers-and-sagas/layer4-dependencies-gods-aetherspark-ashaya-and-magus-moon",
            "layers-and-sagas/layer6-timestamps-xui-fit-inkmoth-gravity-sphere-and-kardur-611-2c",
            "layers-and-sagas/layer7-sublayers-cdas-saga-tba-doubling-and-worldspine-hushbringer",
            "layers-and-sagas/read-ahead-sagas-mutual-dependency-and-counter-timestamps",
            "layers-and-sagas/static-timestamps-layer6-after-layer4-and-batching-text",
            "layers-and-sagas/stations-timestamps-bello-impending-and-xu-ifit-grist-306-5b",
            "layers-and-sagas/tifa-about-face-layer7d-keyword-counter-timestamps-and-arixmethes-toxicrene",
            "layers-and-sagas/urzas-saga-blood-moon",
            "replacement-effects/academy-manufactor-token-replacements-and-miirym-sequential-doubling",
            "replacement-effects/collective-inferno-double-and-imposter-mech-redirect",
            "replacement-effects/draw-discard-dredge-and-prevention-ordering-replacements",
            "replacement-effects/etb-lookahead-god-devotion-echoing-deeps-hexproof-counters-and-exile-sacrifice",
            "replacement-effects/lookahead-614-12-volraths-shapeshifter-clone-and-multiversal-passage-blood-moon",
            "replacement-effects/quantum-riddler-alms-collector-pariah-sivvi-and-chains-sylvan-library",
            "replacement-effects/rain-of-gore-kalitas-and-angraths-marauders",
            "replacement-effects/ranar-samurai-crafty-cutpurse-brenard-manufactor-mobilize-and-rip-self-exile",
            "replacement-effects/replacement-priority-616-1-chain-and-unpreventable-615-12",
            "replacement-effects/rest-in-peace-and-doubling-season",
            "stack-and-priority/extra-turns-lifo-leonin-arbiter-priority-and-target-counting",
            "stack-and-priority/farewell-mode-order-pyroblast-vs-reb-lki-lifelink-and-branch-mana-triggers",
            "stack-and-priority/manifest-priority-reset-deflecting-swat-redirect-and-beating-split-second",
            "stack-and-priority/sequential-copy-fizzles-countered-sevinne-approach-and-no-priority-windows",
            "stack-and-priority/split-second-and-apnap-triggers",
            "stack-and-priority/ulalek-copy-order-and-aeon-engine-apnap",
            "stack-and-priority/untargeted-resolution-choices-phasing-target-persistence-and-non-hexproof-protection",
            "state-triggers-and-loops/caged-sun-mana-loop-and-transcendence-lichs-mastery",
            "state-triggers-and-loops/endangered-armodon-mandatory-loop",
            "state-triggers-and-loops/fragmented-loops-optional-exits-and-state-trigger-stifle",
            "triggers-and-timing/cast-ownership-multi-storm-doppelgang-and-trigger-doublers",
            "triggers-and-timing/cleanup-commander-sba-overkill-lki-aetherspark-equipment-and-linked-spy-kit",
            "triggers-and-timing/cleanup-step-sba-before-necromancy-earthbend-negative-clamp-and-koh-linked-abilities",
            "triggers-and-timing/cleanup-step-triggers-zidane-mirage-tower-and-gitrog-orims-chant",
            "triggers-and-timing/cross-player-two-part-apnap-trigger-stacking",
            "triggers-and-timing/end-step-delayed-triggers-and-oblivion-ring",
            "triggers-and-timing/intervening-if-transform-limits-mutate-phage-and-valakut-mind-bend",
            "triggers-and-timing/look-back-triggers-delayed-control-and-cascade-exile",
            "triggers-and-timing/once-each-turn-limits-birgi-apnap-intervening-vs-trailing-if-and-cat-reflex",
            "triggers-and-timing/reflexive-persist-miracle-random-discard-braid-copy-and-linked-summation",
            "triggers-and-timing/token-exile-cavalier-vs-gerrard-yorion-steal-willbreaker-and-multiplayer-phasing",
            "triggers-and-timing/zone-change-triggers-leaves-graveyard-same-zone-shufflers-and-mayhem-devil",
            "zones-and-special-actions/commander-zone-changes-commanderness-meld-and-mutate-traps",
            "zones-and-special-actions/cranial-insertion-sunburst-incubate-hideaway-channel-cycling",
            "zones-and-special-actions/exile-ownership-re-exile-multiplayer-leave-and-aura-protection",
            "zones-and-special-actions/instant-sorcery-battlefield-bars-suspended-lands-max-speed-and-lotus-vale",
            "zones-and-special-actions/mdfc-graveyard-flicker-nameless-objects-animate-dead-stifle-and-suspend-haste",
            "zones-and-special-actions/modern-special-actions-116-2-under-split-second",
            "zones-and-special-actions/multiplayer-departure-800-4-phased-exilers-piles-700-3-and-bare-subtypes-109-2",
            "zones-and-special-actions/name-stickers-across-public-zones-and-karn-restart-companions",
            "zones-and-special-actions/ozolith-skullbriar-out-of-time-and-opposition-wurm",
            "zones-and-special-actions/threaten-phasing-summoning-sickness-and-vraska-non-planeswalker-ugin",
            "zones-and-special-actions/zone-transitions-and-instant-suspend",
        ):
            self.assertIn(expected_id, ids)
        self.assertEqual(len(ids), len(declarative_files) + len(registered))
        self.assertGreaterEqual(len({case["oracle_id"] for case in registered}), 63)
        self.assertEqual(report["summary"]["readyBenchmarks"], len(registered))
        with tempfile.TemporaryDirectory() as tmp:
            badges_dir = Path(tmp)
            ep = rules_benchmarks.write_benchmark_badge(report, badges_dir)
            self.assertIn(ep["color"], ("yellow", "lightgrey"))
            self.assertTrue((badges_dir / "rules-engine-benchmarks.svg").is_file())
            self.assertTrue((badges_dir / "rules-engine-benchmarks.json").is_file())

    def test_native_benchmark_scores_only_complete_runs(self) -> None:
        output = ("test reported_cards::alpha ... ok\n"
                  "test reported_cards::beta ... FAILED\n"
                  "---- reported_cards::beta stdout ----\nwrong life total\n\n"
                  "failures:\n    reported_cards::beta\n"
                  "test result: FAILED. 1 passed; 1 failed; 0 ignored\n")
        expected = {"alpha", "beta"}
        result = reported_card_benchmarks.parse_results(output, 101, expected)
        self.assertEqual(result["alpha"]["executionStatus"], "passing")
        self.assertEqual(result["beta"]["executionStatus"], "failing")
        self.assertIn("wrong life total", result["beta"]["failure"])
        for bad_output, code in [(output, 1), (output, 0), (output.split("test result:")[0], 101),
                                 (output.replace("::beta ...", "::alpha ..."), 101)]:
            with self.subTest(output=bad_output, code=code), self.assertRaises(ValueError):
                reported_card_benchmarks.parse_results(bad_output, code, expected)

    def test_rules_benchmarks_reject_passing_without_execution_receipt(self) -> None:
        spec_path = (
            ROOT
            / "tests"
            / "domains"
            / "rules-engine"
            / "benchmarks"
            / "layers-and-sagas"
            / "urzas-saga-blood-moon.benchmark.json"
        )
        spec = json.loads(spec_path.read_text(encoding="utf-8"))
        spec["execution_status"] = "passing"
        spec["execution_receipt"] = None
        errors = rules_benchmarks.validate_benchmark_spec(spec, path=spec_path)
        self.assertTrue(
            any("execution_receipt" in e for e in errors),
            f"Expected missing receipt error, got: {errors}",
        )

    def test_rules_benchmarks_reject_unknown_card_alias_and_nonsequential_steps(self) -> None:
        spec_path = (
            ROOT
            / "tests"
            / "domains"
            / "rules-engine"
            / "benchmarks"
            / "layers-and-sagas"
            / "urzas-saga-blood-moon.benchmark.json"
        )
        spec = json.loads(spec_path.read_text(encoding="utf-8"))
        spec["cases"][0]["initial_state"]["objects"][0]["card"] = "nonexistent_card"
        spec["cases"][0]["steps"][0]["step"] = 99
        errors = rules_benchmarks.validate_benchmark_spec(spec, path=spec_path)
        self.assertTrue(any("not in cards" in e for e in errors), errors)
        self.assertTrue(any("must be sequential" in e for e in errors), errors)


class FullSystemJourneyTests(unittest.TestCase):
    def test_registry_registers_all_six_journeys_with_valid_files(self) -> None:
        journeys = run_journeys.load_journeys_from_registry()
        slugs = [j.slug for j in journeys]
        self.assertEqual(
            slugs,
            [
                "play-ai-core",
                "system-events",
                "economy-loop",
                "supporter-entitlements",
                "browser-tabletop",
                "live-staging-canary",
            ],
        )
        for j in journeys:
            self.assertGreater(len(j.steps), 0, f"{j.slug} has no steps")
            for step in j.steps:
                if step.kind == "postgres_sql":
                    self.assertIsNotNone(step.path)
                    self.assertTrue((ROOT / str(step.path)).is_file(), f"missing SQL file {step.path}")
                elif step.kind in ("python", "playwright") and len(step.args) >= 2:
                    self.assertTrue((ROOT / str(step.args[1])).is_file(), f"missing script {step.args[1]}")

    def test_live_only_and_gated_journeys_report_honest_unknown_or_skipped(self) -> None:
        journeys = {j.slug: j for j in run_journeys.load_journeys_from_registry()}
        canary_spec = journeys["live-staging-canary"]
        for run_live in (False, True):
            with patch.dict("os.environ", {"SPELLWAKE_CANARY_API_URL": "https://api.example"}, clear=True):
                result = run_journeys.evaluate_journey(
                    canary_spec,
                    template_db=None,
                    run_browser=False,
                    run_live=run_live,
                )
            self.assertEqual(result["status"], "unknown")
            self.assertEqual(result["badge"]["color"], "lightgrey")
            self.assertIn("live creds", result["badge"]["message"])

        db_res = run_journeys.evaluate_journey(
            journeys["play-ai-core"],
            template_db=None,
            run_browser=False,
            run_live=False,
        )
        self.assertEqual(db_res["status"], "unknown")
        self.assertEqual(db_res["badge"]["color"], "lightgrey")

        browser_res = run_journeys.evaluate_journey(
            journeys["browser-tabletop"],
            template_db=None,
            run_browser=False,
            run_live=False,
        )
        self.assertEqual(browser_res["status"], "unknown")
        self.assertIn("browser", browser_res["badge"]["message"])
        self.assertEqual(browser_res["badge"]["color"], "lightgrey")

    def test_real_subprocess_zero_pass_and_min_passes_honesty_plus_badges(self) -> None:
        zero_step = run_journeys.JourneyStep(
            kind="python",
            label="zero pass check",
            args=(sys.executable, "-c", "print('nothing emitted')"),
            cwd=ROOT,
            expected_min_passes=1,
        )
        zero_out = run_journeys.run_command_step(zero_step)
        self.assertEqual(zero_out["status"], "unknown")
        self.assertEqual(zero_out["passed"], 0)

        under_min_step = run_journeys.JourneyStep(
            kind="python",
            label="under min pass check",
            args=(sys.executable, "-c", "print('JOURNEY_PASS: only one')"),
            cwd=ROOT,
            expected_min_passes=2,
        )
        under_out = run_journeys.run_command_step(under_min_step)
        self.assertEqual(under_out["status"], "failing")
        self.assertEqual(under_out["passed"], 1)

        journeys = {j.slug: j for j in run_journeys.load_journeys_from_registry()}
        spec = journeys["play-ai-core"]
        with patch.object(run_journeys, "run_sql_journey_step", return_value=zero_out), patch.object(
            run_journeys, "run_command_step", return_value=zero_out
        ):
            res = run_journeys.evaluate_journey(
                spec,
                template_db="fake_template",
                run_browser=False,
                run_live=False,
            )
        self.assertNotEqual(res["status"], "passing")
        self.assertNotEqual(res["badge"]["color"], "green")
        with tempfile.TemporaryDirectory() as tmp:
            badges_dir = Path(tmp)
            run_journeys.write_journey_badges({"journeys": [res]}, badges_dir)
            svg = badges_dir / "journey-play-ai-core.svg"
            self.assertTrue(svg.is_file())
            self.assertIn("<svg", svg.read_text(encoding="utf-8"))
            self.assertTrue((badges_dir / "journey-endpoints.json").is_file())

    def test_every_cargo_test_target_in_suites_and_journeys_exists_in_manifest(self) -> None:
        import tomllib

        manifests = {
            "spellwake-engine": ROOT / "crates" / "engine" / "Cargo.toml",
            "spellwake-card-programs": ROOT / "crates" / "card_programs" / "Cargo.toml",
            "spellwake-reference-tools": ROOT / "crates" / "reference_tools" / "Cargo.toml",
            "spellwake-oracle-compiler": ROOT / "crates" / "oracle_compiler" / "Cargo.toml",
            "spellwake-application": ROOT / "services" / "application" / "Cargo.toml",
        }
        valid_targets: dict[str, set[str]] = {}
        for pkg, manifest in manifests.items():
            doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
            names = {t["name"] for t in doc.get("test", [])}
            if doc["package"].get("autotests", True):
                tdir = manifest.parent / "tests"
                if tdir.is_dir():
                    names |= {p.stem for p in tdir.glob("*.rs")}
            valid_targets[pkg] = names

        checked = 0
        for domain in health_checks.load_domains_from_registry():
            for spec in domain.rust_checks:
                args = list(spec.args)
                pkg = args[args.index("-p") + 1] if "-p" in args else "spellwake-application"
                for idx, arg in enumerate(args):
                    if arg == "--test":
                        target = args[idx + 1]
                        self.assertIn(target, valid_targets[pkg], f"{domain.slug}: missing --test {target} in {pkg}")
                        checked += 1
        for journey in run_journeys.load_journeys_from_registry():
            for step in journey.steps:
                if step.kind != "cargo":
                    continue
                args = list(step.args)
                pkg = args[args.index("-p") + 1] if "-p" in args else "spellwake-application"
                for idx, arg in enumerate(args):
                    if arg == "--test":
                        target = args[idx + 1]
                        self.assertIn(target, valid_targets[pkg], f"{journey.slug}: missing --test {target} in {pkg}")
                        checked += 1
        self.assertGreater(checked, 0)


if __name__ == "__main__":
    unittest.main()
