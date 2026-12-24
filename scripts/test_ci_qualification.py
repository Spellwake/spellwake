import unittest
import tempfile
from pathlib import Path
from copy import deepcopy
from datetime import datetime, timedelta, timezone
from unittest.mock import patch

import ci_domains as domains
import ci_runner_retry as retry
import ci_scope as scope
import ci_staging as staging


class DomainTests(unittest.TestCase):
    def setUp(self):
        self.specs = domains.health.DOMAINS
        self.parts = {}
        for part, slugs in domains.partitions(self.specs).items():
            self.parts[part] = {
                "schemaVersion": 1, "registryPath": "tests/registry.json",
                "liveProvidersActivated": False, "postgresContainerDetected": True,
                "domains": [{"slug": slug, "localStatus": "unknown"} for slug in slugs],
            }
        self.parts["rules"]["rulesBenchmarks"] = {"status": "passing"}

    def test_order_coverage_and_failures(self):
        self.parts["app-b"]["domains"][0]["localStatus"] = "failing"
        combined = domains.combine(self.specs, self.parts)
        self.assertEqual([d["slug"] for d in combined["domains"]], [d.slug for d in self.specs])
        self.assertEqual(sum(d["localStatus"] == "failing" for d in combined["domains"]), 1)
        self.assertEqual(combined["rulesBenchmarks"], {"status": "passing"})

    def test_incomplete_evidence_is_rejected(self):
        for mutate in (lambda p: p.pop("app-b"),
                       lambda p: p["app-a"]["domains"].pop(),
                       lambda p: p["rules"]["domains"].extend(p["app-a"]["domains"]),
                       lambda p: p["rules"].pop("rulesBenchmarks"),
                       lambda p: p["app-a"].update(postgresContainerDetected=False)):
            parts = deepcopy(self.parts)
            mutate(parts)
            with self.assertRaises(ValueError):
                domains.combine(self.specs, parts)


class StagingTests(unittest.TestCase):
    def setUp(self):
        self.branch = {"protected": True, "commit": {"sha": "revision", "commit": {"tree": {"sha": "tree"}}}}
        self.run_data = dict(id=42, head_branch="staging", event="push", head_sha="revision",
                             status="completed", conclusion="success", run_attempt=1,
                             path=".github/workflows/rust.yml", repository={"full_name": "repo"},
                             head_repository={"full_name": "repo"},
                             created_at=datetime.now(timezone.utc).isoformat())
        self.artifact = {"name": "key", "expired": False}

    def get(self, path):
        if path == "branches/staging":
            return self.branch
        if path.startswith("actions/workflows/rust.yml/runs?"):
            return {"workflow_runs": [self.run_data]}
        self.assertEqual(path, "actions/runs/42/artifacts?per_page=100&page=1")
        return {"total_count": 1, "artifacts": [self.artifact]}

    def test_artifact_pagination_finds_artifact_past_first_page(self):
        page1 = [{"name": f"other-{i}", "expired": False} for i in range(100)]
        page2 = [self.artifact]
        calls = []

        def paged_get(path):
            calls.append(path)
            if path == "branches/staging":
                return self.branch
            if path.startswith("actions/workflows/rust.yml/runs?"):
                return {"workflow_runs": [self.run_data]}
            if path == "actions/runs/42/artifacts?per_page=100&page=1":
                return {"total_count": 101, "artifacts": page1}
            if path == "actions/runs/42/artifacts?per_page=100&page=2":
                return {"total_count": 101, "artifacts": page2}
            raise AssertionError(f"unexpected path {path}")

        self.assertEqual(staging.evidence("repo", "tree", "key", paged_get), 42)
        self.assertIn("actions/runs/42/artifacts?per_page=100&page=2", calls)

    def test_coordinated_multi_shard_evidence_requires_all_artifacts(self):
        def multi_get(path):
            if path == "branches/staging":
                return self.branch
            if path.startswith("actions/workflows/rust.yml/runs?"):
                return {"workflow_runs": [self.run_data]}
            return {
                "total_count": 2,
                "artifacts": [
                    {"name": "k-build", "expired": False},
                    {"name": "k-bench-1", "expired": False},
                ],
            }

        self.assertEqual(staging.evidence("repo", "tree", ["k-build", "k-bench-1"], multi_get), 42)
        self.assertIsNone(
            staging.evidence("repo", "tree", ["k-build", "k-bench-1", "k-bench-2"], multi_get)
        )

    def test_only_current_protected_tree(self):
        self.assertEqual(staging.evidence("repo", "tree", "key", self.get), 42)
        self.assertIsNone(staging.evidence("repo", "diff", "key", self.get))
        self.assertIsNone(staging.evidence("repo", "tree", "different", self.get))
        self.artifact["expired"] = True
        self.assertIsNone(staging.evidence("repo", "tree", "key", self.get))
        self.artifact["expired"] = False
        self.branch["protected"] = False
        self.assertIsNone(staging.evidence("repo", "tree", "key", self.get))

    def test_application_requires_its_own_workflow_and_exact_database_image(self):
        env = dict(ImageOS="ubuntu24", ImageVersion="v", RUNNER_OS="Linux", RUNNER_ARCH="X64")

        def key(digest):
            return staging.fingerprint("tree", "application", env, lambda *args:
                digest if args[:2] == ("docker", "image") else "tool")

        with self.assertRaises(ValueError):
            key("")
        self.assertNotEqual(key("sha256:" + "1" * 64), key("sha256:" + "2" * 64))

        def get(path):
            return self.get(path.replace("application-api.yml", "rust.yml"))

        self.assertIsNone(staging.evidence("repo", "tree", "key", get, "application-api.yml"))
        self.run_data["path"] = ".github/workflows/application-api.yml"
        self.assertEqual(staging.evidence("repo", "tree", "key", get, "application-api.yml"), 42)
        self.assertIsNone(staging.evidence("repo", "tree", "key", get))

    def test_untrusted_stale_and_failed_runs(self):
        old = (datetime.now(timezone.utc) - timedelta(days=2)).isoformat()
        for key, value in dict(created_at=old, event="pull_request", status="in_progress",
                               conclusion="failure", head_branch="dev", head_sha="old",
                               path="other.yml", head_repository={"full_name": "fork"}).items():
            with patch.dict(self.run_data, {key: value}):
                self.assertIsNone(staging.evidence("repo", "tree", "key", self.get))
        # A retried protected staging run that succeeded for the same tree is still valid evidence.
        with patch.dict(self.run_data, {"run_attempt": 2}):
            self.assertEqual(staging.evidence("repo", "tree", "key", self.get), 42)

    def test_only_protected_staging_records_and_only_main_consumes(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(staging, "output", return_value="tree"), \
                patch.object(staging, "fingerprint", return_value="key"), \
                patch.object(staging, "evidence", return_value=42) as get:
            env = dict(GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/staging",
                       GITHUB_REPOSITORY="Spellwake/spellwake", GITHUB_RUN_ATTEMPT="1",
                       RUNNER_TEMP=tmp, PROTECTED="false")
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            env["PROTECTED"] = "true"
            self.assertEqual(staging.decide(env, "cards"), ("key", None))
            self.assertEqual(Path(tmp, "qualification.txt").read_text().strip(), "key")
            # Retried protected staging push still records its qualification artifact.
            env["GITHUB_RUN_ATTEMPT"] = "2"
            self.assertEqual(staging.decide(env, "cards"), ("key", None))
            env["GITHUB_RUN_ATTEMPT"] = "1"
            env["GITHUB_REF"] = "refs/heads/dev"
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            env["GITHUB_REF"] = "refs/heads/main"
            self.assertEqual(staging.decide(env, "cards"), ("", 42))
            # Manual retry on main forces a fresh run instead of reusing staging.
            env["GITHUB_RUN_ATTEMPT"] = "2"
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            env.update(GITHUB_RUN_ATTEMPT="1", GITHUB_EVENT_NAME="workflow_dispatch")
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            get.assert_called_once()

    def test_domain_health_verified_reuses_protected_staging_report(self):
        dh_run = dict(
            self.run_data,
            id=77,
            run_attempt=2,
            path=".github/workflows/domain-health.yml",
        )
        artifacts = [{"name": "domain-health-report", "expired": False}]

        def get(path):
            if path == "branches/staging":
                return self.branch
            if path.startswith("actions/workflows/domain-health.yml/runs?"):
                return {"workflow_runs": [dh_run]}
            if path == "actions/runs/77/artifacts?per_page=100&page=1":
                return {"total_count": len(artifacts), "artifacts": artifacts}
            raise AssertionError(f"unexpected path {path}")

        self.assertEqual(staging.domain_health_verified("repo", "tree", get), 77)
        artifacts[0]["expired"] = True
        self.assertIsNone(staging.domain_health_verified("repo", "tree", get))
        artifacts[0]["expired"] = False
        self.assertIsNone(staging.domain_health_verified("repo", "other-tree", get))

    def test_application_rust_shard_routes_to_application_api_workflow(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(staging, "output", return_value="tree"), \
                patch.object(staging, "fingerprint", return_value="key"), \
                patch.object(staging, "evidence", return_value=91) as get:
            env = dict(
                GITHUB_EVENT_NAME="push",
                GITHUB_REF="refs/heads/main",
                GITHUB_REPOSITORY="Spellwake/spellwake",
                GITHUB_RUN_ATTEMPT="1",
                RUNNER_TEMP=tmp,
                PROTECTED="true",
            )
            self.assertEqual(staging.decide(env, "application-rust"), ("", 91))
            get.assert_called_once_with("Spellwake/spellwake", "tree", "key", workflow="application-api.yml")

    def test_every_tested_application_binary_is_covered_by_application_api_workflow(self):
        import re

        repo_root = Path(__file__).resolve().parent.parent
        workflow_text = (repo_root / ".github" / "workflows" / "application-api.yml").read_text(encoding="utf-8")
        bin_dir = repo_root / "services" / "application" / "src" / "bin"
        for src in sorted(bin_dir.glob("*.rs")):
            text = src.read_text(encoding="utf-8")
            if re.search(r"#\[(?:tokio::)?test\]", text):
                self.assertIn(
                    f"--bin {src.stem}",
                    workflow_text,
                    f"Tested binary {src.name} must be included in application-api.yml cargo test command",
                )

    def test_runner_toolchain_profile_and_shard(self):
        env = dict(ImageOS="ubuntu", ImageVersion="1", RUNNER_OS="Linux", RUNNER_ARCH="X64")
        def key(shard="cards", tool="v1"):
            return staging.fingerprint("tree", shard, env, lambda *args: tool)
        expected = key()
        self.assertNotEqual(expected, key("engine"))
        self.assertNotEqual(expected, key(tool="v2"))
        for change in (dict(ImageVersion="2"), dict(RUSTFLAGS="x"), dict(CARGO_PROFILE_TEST_OPT_LEVEL="2")):
            with patch.dict(env, change):
                self.assertNotEqual(expected, key())

    def test_mobile_emulators_verified_requires_protected_staging_and_both_jobs(self):
        tauri_run = dict(
            self.run_data,
            id=88,
            run_number=10,
            run_attempt=4,
            path=".github/workflows/tauri.yml",
        )
        jobs = [
            {"name": "iPhone Safari PWA", "status": "completed", "conclusion": "success"},
            {"name": "Android Chrome PWA", "status": "completed", "conclusion": "success"},
        ]

        def get(path):
            if path == "branches/staging":
                return self.branch
            if path.startswith("actions/workflows/tauri.yml/runs?"):
                return {"workflow_runs": [tauri_run]}
            if path == "actions/runs/88/jobs?per_page=100&page=1":
                return {"total_count": len(jobs), "jobs": jobs}
            raise AssertionError(f"unexpected path {path}")

        self.assertEqual(staging.mobile_emulators_verified("repo", "tree", get), 88)
        # Missing or skipped emulator job must fail closed.
        jobs[0]["conclusion"] = "skipped"
        self.assertIsNone(staging.mobile_emulators_verified("repo", "tree", get))
        jobs[0]["conclusion"] = "success"
        # Tree mismatch or unprotected branch fails closed.
        self.assertIsNone(staging.mobile_emulators_verified("repo", "other-tree", get))
        self.branch["protected"] = False
        self.assertIsNone(staging.mobile_emulators_verified("repo", "tree", get))
        self.branch["protected"] = True
        # Stale run (>24h) fails closed.
        old = (datetime.now(timezone.utc) - timedelta(days=2)).isoformat()
        with patch.dict(tauri_run, {"created_at": old}):
            self.assertIsNone(staging.mobile_emulators_verified("repo", "tree", get))


class RetryTests(unittest.TestCase):
    def setUp(self):
        self.run_data = dict(id=42, event="push", run_attempt=1, status="completed",
                             conclusion="failure", head_branch="dev", head_sha="current",
                             repository={"full_name": "repo"}, head_repository={"full_name": "repo"},
                             path=".github/workflows/tauri.yml")
        self.job = dict(id=123, name="Desktop macos-arm64", conclusion="cancelled", steps=[],
                        runner_id=0, runner_name="")
        self.jobs = [self.job, {"conclusion": "success"}, {"conclusion": "skipped"}]
        self.messages = [dict(annotation_level="failure", message=retry.ALLOCATION_ERROR)]
        self.latest = self.run_data
        self.tip = "current"

    def get(self, path):
        if path == "branches/dev":
            return {"commit": {"sha": self.tip}}
        if path.startswith("actions/runs/42/attempts/"):
            return {"jobs": self.jobs, "total_count": len(self.jobs)}
        if path == "check-runs/123/annotations?per_page=100":
            return self.messages
        if path == "pulls/7":
            return dict(state="open", head=dict(repo=dict(full_name="repo"), sha="current"),
                        base=dict(sha=self.tip))
        self.assertEqual(path, "actions/runs/42")
        return self.latest

    def eligible(self):
        return retry.eligible({"workflow_run": self.run_data}, "repo", self.get)

    def test_independent_safari_job_only_retries_unassigned_runners(self):
        self.job["name"] = "iPhone Safari PWA"
        self.assertTrue(self.eligible())
        self.job["steps"] = [{"name": "Exercise the web app in Safari on an iPhone simulator"}]
        self.assertFalse(self.eligible())

    def test_retry_cap_and_current_head(self):
        self.assertTrue(self.eligible())
        self.run_data["run_attempt"] = 2
        self.assertTrue(self.eligible())
        self.run_data["run_attempt"] = 4
        self.assertTrue(self.eligible())
        self.run_data["run_attempt"] = 5
        self.assertFalse(self.eligible())
        self.run_data["run_attempt"] = 1
        self.latest = dict(self.run_data, run_attempt=2)
        self.assertFalse(self.eligible())
        self.tip = "new"
        self.latest = self.run_data
        self.assertFalse(self.eligible())

    def test_no_user_cancellations_releases_forks_or_ambiguous_failures(self):
        for key, value in dict(conclusion="cancelled", event="workflow_dispatch", path="other.yml",
                               head_repository=dict(full_name="fork")).items():
            with patch.dict(self.run_data, {key: value}):
                self.assertFalse(self.eligible())
        for change in (dict(steps=[{"name": "test"}]), dict(runner_id=10),
                       dict(name="Distribute the completed release")):
            with patch.dict(self.job, change):
                self.assertFalse(self.eligible())
        self.jobs.append(dict(self.job, conclusion="failure", steps=[{"name": "test"}]))
        self.assertFalse(self.eligible())
        self.jobs.pop()
        self.messages.clear()
        self.assertFalse(self.eligible())

    def test_pull_request_base_must_still_match(self):
        self.run_data.update(event="pull_request", pull_requests=[dict(number=7, base=dict(sha="current"))])
        self.assertTrue(self.eligible())
        self.tip = "moved"
        self.assertFalse(self.eligible())


class ScopeTests(unittest.TestCase):
    def test_promotion_prs_defer_desktop_bundling_and_mobile_emulators_to_protected_pushes(self):
        for base_ref, expect_native_check in (("staging", True), ("main", False)):
            env = dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF=base_ref)
            res = scope.compute_scope(env, changed_files=["README.md"])
            self.assertTrue(res["full"], env)
            self.assertTrue(res["rust_workspace"])
            self.assertTrue(res["rust_reference"])
            self.assertTrue(res["rust_release_build"])
            self.assertTrue(res["api_contracts"])
            self.assertTrue(res["api_application"])
            self.assertTrue(res["api_linux_release"])
            self.assertTrue(res["web_validate"])
            self.assertEqual(res["tauri_native_check"], expect_native_check)
            self.assertFalse(res["desktop_packages"])
            self.assertFalse(res["mobile_emulators"])

    def test_release_pushes_and_dispatch_run_desktop_and_scope_mobile_emulators(self):
        # workflow_dispatch always runs full desktop + mobile emulators.
        dispatch = scope.compute_scope(
            dict(GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF="refs/heads/dev"),
            changed_files=["README.md"],
        )
        self.assertTrue(dispatch["full"])
        self.assertTrue(dispatch["desktop_packages"])
        self.assertTrue(dispatch["mobile_emulators"])
        self.assertFalse(dispatch["tauri_native_check"])

        # Pure backend/SQL-only staging or main push skips both desktop packages and mobile emulators.
        backend_only = [
            "services/application/src/api.rs",
            "services/application/supabase/migrations/20261221070000_scale.sql",
            "crates/engine/src/effects.rs",
        ]
        # Touching src-tauri version/host files builds desktop packages while still skipping mobile emulators.
        desktop_version_bump = [
            "services/application/src/api.rs",
            "src-tauri/tauri.conf.json",
            "src-tauri/Cargo.toml",
            "src-tauri/Cargo.lock",
        ]
        for ref in ("refs/heads/staging", "refs/heads/main"):
            env = dict(GITHUB_EVENT_NAME="push", GITHUB_REF=ref)
            res_backend = scope.compute_scope(env, changed_files=backend_only)
            self.assertTrue(res_backend["full"])
            self.assertFalse(res_backend["desktop_packages"])
            self.assertFalse(res_backend["mobile_emulators"])
            self.assertFalse(res_backend["tauri_native_check"])

            res = scope.compute_scope(env, changed_files=desktop_version_bump)
            self.assertTrue(res["full"])
            self.assertTrue(res["desktop_packages"])
            self.assertFalse(res["mobile_emulators"])
            self.assertFalse(res["tauri_native_check"])

            # Unknown diff fails closed to running mobile emulators.
            unknown = scope.compute_scope(env, changed_files=None)
            self.assertTrue(unknown["desktop_packages"])
            self.assertTrue(unknown["mobile_emulators"])

            # Frontend/PWA change runs mobile emulators on staging push and unverified main push.
            web = scope.compute_scope(env, changed_files=["apps/play/src/App.tsx"])
            self.assertTrue(web["desktop_packages"])
            self.assertTrue(web["mobile_emulators"])

        # Main push reuses verified exact-tree staging mobile emulator evidence.
        reused = scope.compute_scope(
            dict(GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/main"),
            changed_files=["apps/play/src/App.tsx"],
            staging_mobile_verified=True,
        )
        self.assertTrue(reused["desktop_packages"])
        self.assertFalse(reused["mobile_emulators"])

        # Staging push ignores staging_mobile_verified (staging is the producer).
        staging_prod = scope.compute_scope(
            dict(GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/staging"),
            changed_files=["apps/play/src/App.tsx"],
            staging_mobile_verified=True,
        )
        self.assertTrue(staging_prod["mobile_emulators"])

    def test_dev_pr_isolates_frontend_backend_engine_and_tauri_changes(self):
        dev_pr = dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF="dev")

        # Frontend-only PR skips Rust, API, desktop installers, and emulators.
        ui = scope.compute_scope(dev_pr, changed_files=["apps/play/src/App.tsx"])
        self.assertFalse(ui["full"])
        self.assertTrue(ui["web_validate"])
        self.assertFalse(ui["rust_workspace"])
        self.assertFalse(ui["api_application"])
        self.assertFalse(ui["api_contracts"])
        self.assertFalse(ui["tauri_native_check"])
        self.assertFalse(ui["desktop_packages"])
        self.assertFalse(ui["mobile_emulators"])

        # Engine-only PR runs Rust workspace + API tests, skips web, release builds, and ARM64 replay.
        engine = scope.compute_scope(dev_pr, changed_files=["crates/engine/src/lib.rs"])
        self.assertTrue(engine["rust_workspace"])
        self.assertFalse(engine["rust_reference"])
        self.assertFalse(engine["rust_release_build"])
        self.assertTrue(engine["api_application"])
        self.assertFalse(engine["api_linux_release"])
        self.assertFalse(engine["web_validate"])
        self.assertFalse(engine["desktop_packages"])

        # Tauri host PR triggers lightweight Linux native check + web validate, not 4-OS bundling.
        native = scope.compute_scope(dev_pr, changed_files=["src-tauri/src/main.rs"])
        self.assertTrue(native["tauri_native_check"])
        self.assertTrue(native["web_validate"])
        self.assertFalse(native["desktop_packages"])
        self.assertFalse(native["rust_workspace"])

        # TypeScript automation script PR triggers web_validate (which runs play:test -> automation-sync.test.ts).
        ts_script = scope.compute_scope(dev_pr, changed_files=["scripts/check-wotc-schema-drift.ts"])
        self.assertTrue(ts_script["web_validate"])
        self.assertFalse(ts_script["rust_workspace"])
        self.assertFalse(ts_script["api_application"])

        # Reference tools PR enables reference replay on dev PR too.
        ref = scope.compute_scope(dev_pr, changed_files=["crates/reference_tools/src/lib.rs"])
        self.assertTrue(ref["rust_workspace"])
        self.assertTrue(ref["rust_reference"])
        self.assertEqual(ref["benchmark_mode"], "full")
        self.assertEqual(ref["targeted_benchmark_ids"], "")

    def test_dev_pr_benchmark_mode_targeted_vs_full_and_fail_closed(self):
        dev_pr = dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF="dev")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            b1 = root / "tests/domains/rules-engine/benchmarks/stack-and-priority/pack-a.benchmark.json"
            b2 = root / "tests/domains/rules-engine/benchmarks/combat-and-sba/pack-b.benchmark.json"
            b1.parent.mkdir(parents=True, exist_ok=True)
            b2.parent.mkdir(parents=True, exist_ok=True)
            b1.write_text('{"id": "stack-and-priority/pack-a"}', encoding="utf-8")
            b2.write_text('{"id": "combat-and-sba/pack-b"}', encoding="utf-8")

            # Benchmark-only dev PR enters targeted mode with exact sorted pack IDs.
            targeted = scope.compute_scope(
                dev_pr,
                changed_files=[
                    "tests/domains/rules-engine/benchmarks/stack-and-priority/pack-a.benchmark.json",
                    "tests/domains/rules-engine/benchmarks/combat-and-sba/pack-b.benchmark.json",
                ],
                repo_root=root,
            )
            self.assertTrue(targeted["rust_workspace"])
            self.assertEqual(targeted["benchmark_mode"], "targeted")
            self.assertEqual(
                targeted["targeted_benchmark_ids"],
                "combat-and-sba/pack-b,stack-and-priority/pack-a",
            )

            # Touching crates/ alongside a benchmark pack forces full sharded mode.
            mixed = scope.compute_scope(
                dev_pr,
                changed_files=[
                    "tests/domains/rules-engine/benchmarks/stack-and-priority/pack-a.benchmark.json",
                    "crates/engine/src/effects.rs",
                ],
                repo_root=root,
            )
            self.assertEqual(mixed["benchmark_mode"], "full")
            self.assertEqual(mixed["targeted_benchmark_ids"], "")

            # Touching benchmark schema.json or validator forces full mode.
            schema_pr = scope.compute_scope(
                dev_pr,
                changed_files=["tests/domains/rules-engine/benchmarks/schema.json"],
                repo_root=root,
            )
            self.assertEqual(schema_pr["benchmark_mode"], "full")

            # Deleted / missing benchmark pack fails closed to full mode.
            deleted_pr = scope.compute_scope(
                dev_pr,
                changed_files=["tests/domains/rules-engine/benchmarks/stack-and-priority/deleted.benchmark.json"],
                repo_root=root,
            )
            self.assertEqual(deleted_pr["benchmark_mode"], "full")

            # Untrusted / newline-injected benchmark ID fails closed to full mode (never written to GITHUB_OUTPUT).
            evil = root / "tests/domains/rules-engine/benchmarks/stack-and-priority/evil.benchmark.json"
            evil.write_text(
                '{"id": "stack-and-priority/evil\\nrust_workspace=false\\nbenchmark_mode=none"}',
                encoding="utf-8",
            )
            evil_pr = scope.compute_scope(
                dev_pr,
                changed_files=["tests/domains/rules-engine/benchmarks/stack-and-priority/evil.benchmark.json"],
                repo_root=root,
            )
            self.assertEqual(evil_pr["benchmark_mode"], "full")
            self.assertEqual(evil_pr["targeted_benchmark_ids"], "")

            # Frontend-only PR skips benchmarks completely.
            ui_pr = scope.compute_scope(dev_pr, changed_files=["apps/play/src/App.tsx"], repo_root=root)
            self.assertEqual(ui_pr["benchmark_mode"], "none")
            self.assertEqual(ui_pr["targeted_benchmark_ids"], "")

    def test_detect_pr_changed_files_uses_nul_delimited_bytes_preserving_cr(self):
        captured = []

        def fake_run(cmd, **kwargs):
            captured.append((cmd, kwargs))
            return b"apps/play/src/App.tsx\0crates/engine/odd\rname.rs\0"

        files = scope.detect_pr_changed_files(run=fake_run)
        self.assertEqual(
            files,
            ["apps/play/src/App.tsx", "crates/engine/odd\rname.rs"],
        )
        self.assertIn("-z", captured[0][0])
        self.assertIn("--no-renames", captured[0][0])
        self.assertNotIn("text", captured[0][1])

    def test_dev_pr_fails_closed_when_git_diff_unavailable(self):
        dev_pr = dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF="dev")
        res = scope.compute_scope(dev_pr, changed_files=None)
        self.assertFalse(res["full"])
        self.assertTrue(res["rust_workspace"])
        self.assertEqual(res["benchmark_mode"], "full")
        self.assertEqual(res["targeted_benchmark_ids"], "")
        self.assertTrue(res["rust_reference"])
        self.assertTrue(res["api_contracts"])
        self.assertTrue(res["api_application"])
        self.assertTrue(res["web_validate"])
        self.assertTrue(res["tauri_native_check"])
        self.assertFalse(res["desktop_packages"])
        self.assertFalse(res["mobile_emulators"])
        self.assertFalse(res["api_linux_release"])
        self.assertFalse(res["rust_release_build"])
