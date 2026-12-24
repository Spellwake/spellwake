import contextlib
import subprocess
import tempfile
import unittest
from pathlib import Path

import ci_production as prod
from ci_version import CARGO, CONFIG, LOCK, next_version, versioned_tree


class Versions(unittest.TestCase):
    def test_patch_or_explicit_increase(self):
        self.assertEqual(next_version("1.0.0", "1.0.9"), "1.0.10")
        self.assertEqual(next_version("1.1.0", "1.0.9"), "1.1.0")
        with self.assertRaises(ValueError):
            next_version("1.0.0", "1.0.65535")

    def test_one_bump_per_promotion_and_no_dev_mutations(self):
        with tempfile.TemporaryDirectory() as tmp, contextlib.chdir(tmp):
            def git(*args):
                return subprocess.check_output(["git", *args], text=True).strip()
            git("init", "-q")
            git("config", "user.email", "ci@example.org")
            git("config", "user.name", "CI")
            Path("src-tauri").mkdir()
            Path(CONFIG).write_text('{\n  "version": "1.0.0"\n}\n')
            for path, header in [(CARGO, "[package]"), (LOCK, "[[package]]")]:
                Path(path).write_text(header + '\nname = "spellwake-app"\nversion = "1.0.0"\n')
            git("add", ".")
            git("commit", "-qm", "base")
            base = git("rev-parse", "HEAD")
            Path("change").write_text("a")
            git("add", ".")
            git("commit", "-qm", "feature")
            tree, version = versioned_tree("HEAD", base)
            self.assertEqual(version, "1.0.1")
            self.assertEqual(versioned_tree("HEAD", base), (tree, version))
            self.assertEqual(versioned_tree("HEAD", tree), (tree, version))
            for path in (CARGO, CONFIG, LOCK):
                self.assertIn("1.0.1", git("show", f"{tree}:{path}"))
                self.assertIn("1.0.0", Path(path).read_text())
            self.assertFalse(git("status", "--porcelain"))
            Path("change").write_text("b")
            git("commit", "-qam", "another change")
            self.assertEqual(versioned_tree("HEAD", tree)[1], "1.0.2")
            # A direct hotfix on main that advances main ahead of staging must not cause a collision.
            hotfix_tree, _ = versioned_tree("HEAD", tree)
            hotfix_commit = git("commit-tree", hotfix_tree, "-p", base, "-m", "main hotfix 1.0.2")
            self.assertEqual(versioned_tree("HEAD", base, floor_refs=(hotfix_commit,))[1], "1.0.3")
            # Backend-only release (bump_version=False) retains the published floor version instead of bumping.
            self.assertEqual(
                versioned_tree("HEAD", base, floor_refs=(hotfix_commit,), bump_version=False)[1],
                "1.0.2",
            )


class ProductionChecks(unittest.TestCase):
    def setUp(self):
        self.runs = [
            dict(event="push", head_sha="abc", head_branch="main", head_repository={"full_name": prod.REPO},
                 path=f".github/workflows/{check}.yml", id=i+1, run_attempt=1,
                 status="completed", conclusion="success") for i, check in enumerate(prod.CHECKS)
        ]

    def test_only_success_for_same_commit(self):
        self.assertEqual(prod.checked_run(self.runs, "abc"), 1)
        for key, value in [("head_sha", "other"), ("head_branch", "dev"), ("event", "pull_request"),
                           ("head_repository", {"full_name": "someone/fork"}), ("status", "queued")]:
            changed = [dict(self.runs[0], **{key: value})] + self.runs[1:]
            self.assertIsNone(prod.checked_run(changed, "abc"))
        failed = dict(self.runs[0], id=99, conclusion="failure")
        self.assertIsNone(prod.checked_run(self.runs + [failed], "abc"))
        with self.assertRaises(RuntimeError):
            prod.checked_run(self.runs + [failed], "abc", allow_retry=False)
        self.assertIsNone(prod.checked_run(self.runs + [dict(failed, run_attempt=4)], "abc"))
        with self.assertRaises(RuntimeError):
            prod.checked_run(self.runs + [dict(failed, run_attempt=5)], "abc")

    def test_history_drift_rejected(self):
        for remote in [["a", "c"], [], ["a", "x"], ["a", "b", "c", "d"]]:
            with self.assertRaises(ValueError):
                prod.check_history(["a", "b", "c"], remote, ["a"])

    def test_unapplied_migrations_from_blocked_prior_main_commit_are_applied(self):
        # A previous main push may have failed a build/release gate before migrate ran,
        # leaving remote at an earlier non-empty prefix of before and local.
        self.assertEqual(prod.check_history(["a", "b", "c"], ["a"], ["a", "b"]), ["b", "c"])
        self.assertEqual(prod.check_history(["a", "b"], ["a"], ["a", "b"]), ["b"])
        with self.assertRaises(ValueError):
            prod.check_history(["a", "x", "c"], ["a"], ["a", "b"])

    def test_retry_resumes_from_committed_prefix_and_rechecks(self):
        local = {k: (None, k + ".sql") for k in "abc"}
        remote = ["a", "b"]
        writes = []
        def run(*args):
            if args[0] == "migration":
                return {"migrations": [{"local": k, "remote": k if k in remote else ""} for k in local]}
            self.assertIn("--skip-vault", args)
            if "--dry-run" in args:
                return {"dryRun": True, "migrations": [v[1] for k, v in local.items() if k not in remote]}
            self.assertIn("--yes", args)
            self.assertEqual(writes, ["current"])
            remote.append("c")
        for _ in range(2):
            prod.apply_migrations(run, local, {"a": local["a"]}, lambda: writes.append("current"))
        self.assertEqual(writes, ["current"])
        self.assertEqual(remote, list("abc"))

    def test_unexpected_preview_aborts(self):
        def run(*args):
            if args[0] == "migration":
                return {"migrations": [{"local": "a", "remote": ""}]}
            self.assertIn("--dry-run", args)
            return {"dryRun": True, "migrations": ["other.sql"]}
        with self.assertRaises(ValueError):
            prod.apply_migrations(run, {"a": (None, "a.sql")}, {}, self.fail)

    def test_desktop_release_required_only_skips_when_backend_only_and_version_published(self):
        published = {"tag_name": "app-v1.0.14", "draft": False, "prerelease": False}
        get = lambda path: published if path == "releases/latest" else None
        # Backend-only changes + already-published latest version skips desktop release.
        self.assertFalse(
            prod.desktop_release_required(["services/application/src/api.rs"], "1.0.14", get=get)
        )
        # Touching any desktop/frontend/contract/tauri file requires desktop release.
        self.assertTrue(
            prod.desktop_release_required(["apps/play/src/App.tsx"], "1.0.14", get=get)
        )
        self.assertTrue(
            prod.desktop_release_required(["packages/application-contracts/src/index.ts"], "1.0.14", get=get)
        )
        self.assertTrue(
            prod.desktop_release_required(["src-tauri/tauri.conf.json"], "1.0.14", get=get)
        )
        # Missing diff or unpublished version fails closed to requiring desktop release.
        self.assertTrue(prod.desktop_release_required(None, "1.0.14", get=get))
        self.assertTrue(
            prod.desktop_release_required(["services/application/src/api.rs"], "1.0.15", get=get)
        )
        self.assertTrue(
            prod.desktop_release_required(
                ["services/application/src/api.rs"],
                "1.0.14",
                get=lambda _: {"tag_name": "app-v1.0.14", "draft": True, "prerelease": False},
            )
        )
