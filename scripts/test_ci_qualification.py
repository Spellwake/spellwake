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
        self.assertEqual(path, "actions/runs/42/artifacts")
        return {"artifacts": [self.artifact]}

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
                               conclusion="failure", run_attempt=2, head_branch="dev", head_sha="old",
                               path="other.yml", head_repository={"full_name": "fork"}).items():
            with patch.dict(self.run_data, {key: value}):
                self.assertIsNone(staging.evidence("repo", "tree", "key", self.get))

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
            env["GITHUB_REF"] = "refs/heads/dev"
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            env["GITHUB_REF"] = "refs/heads/main"
            self.assertEqual(staging.decide(env, "cards"), ("", 42))
            env["GITHUB_RUN_ATTEMPT"] = "2"
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            env.update(GITHUB_RUN_ATTEMPT="1", GITHUB_EVENT_NAME="workflow_dispatch")
            self.assertEqual(staging.decide(env, "cards"), ("", None))
            get.assert_called_once()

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
        self.run_data["run_attempt"] = 3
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
    def test_staging_main_and_dispatch_always_run_full_qualification(self):
        for env in (
            dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF="staging"),
            dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF="main"),
            dict(GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/staging"),
            dict(GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/main"),
            dict(GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF="refs/heads/dev"),
        ):
            res = scope.compute_scope(env, changed_files=["README.md"])
            self.assertTrue(res["full"], env)
            self.assertTrue(res["rust_workspace"])
            self.assertTrue(res["rust_reference"])
            self.assertTrue(res["rust_release_build"])
            self.assertTrue(res["api_contracts"])
            self.assertTrue(res["api_application"])
            self.assertTrue(res["api_linux_release"])
            self.assertTrue(res["web_validate"])
            self.assertTrue(res["desktop_packages"])
            self.assertTrue(res["mobile_emulators"])
            self.assertFalse(res["tauri_native_check"])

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

    def test_dev_pr_fails_closed_when_git_diff_unavailable(self):
        dev_pr = dict(GITHUB_EVENT_NAME="pull_request", GITHUB_BASE_REF="dev")
        res = scope.compute_scope(dev_pr, changed_files=None)
        self.assertFalse(res["full"])
        self.assertTrue(res["rust_workspace"])
        self.assertTrue(res["rust_reference"])
        self.assertTrue(res["api_contracts"])
        self.assertTrue(res["api_application"])
        self.assertTrue(res["web_validate"])
        self.assertTrue(res["tauri_native_check"])
        self.assertFalse(res["desktop_packages"])
        self.assertFalse(res["mobile_emulators"])
        self.assertFalse(res["api_linux_release"])
        self.assertFalse(res["rust_release_build"])
