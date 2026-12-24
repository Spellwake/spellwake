import unittest

import ci_promote as promote


class PromotePolicyTests(unittest.TestCase):
    def test_dev_to_staging_never_allows_auto_merge(self):
        spec = promote.SPECS["dev-to-staging"]
        self.assertFalse(promote.resolve_auto_merge(spec, False))
        with self.assertRaises(ValueError):
            promote.resolve_auto_merge(spec, True)

    def test_staging_to_main_allows_explicit_auto_merge(self):
        spec = promote.SPECS["staging-to-main"]
        self.assertFalse(promote.resolve_auto_merge(spec, False))
        self.assertTrue(promote.resolve_auto_merge(spec, True))

    def test_plan_promotion_commit_is_idempotent(self):
        self.assertEqual(
            promote.plan_promotion_commit("treeA", "tgt1", "treeA", None, None),
            "in_sync",
        )
        self.assertEqual(
            promote.plan_promotion_commit("treeB", "tgt1", "treeA", "tgt1", "treeB"),
            "up_to_date",
        )
        self.assertEqual(
            promote.plan_promotion_commit("treeB", "tgt2", "treeA", "tgt1", "treeB"),
            "update",
        )
        self.assertEqual(
            promote.plan_promotion_commit("treeC", "tgt1", "treeA", "tgt1", "treeB"),
            "update",
        )


class StagingWorkflowGateTests(unittest.TestCase):
    def setUp(self):
        self.repo = "Spellwake/spellwake"
        self.sha = "a" * 40
        self.branch = {"protected": True, "commit": {"sha": self.sha}}
        self.runs = [
            {
                "id": idx + 1,
                "run_number": idx + 1,
                "path": wf,
                "event": "push",
                "head_branch": "staging",
                "head_sha": self.sha,
                "status": "completed",
                "conclusion": "success",
                "repository": {"full_name": self.repo},
                "head_repository": {"full_name": self.repo},
            }
            for idx, wf in enumerate(promote.STAGING_REQUIRED_WORKFLOWS)
        ]

    def fetch(self, path: str):
        if path == "branches/staging":
            return self.branch
        self.assertTrue(path.startswith("actions/runs?"))
        return {"workflow_runs": self.runs}

    def test_ready_when_all_required_staging_workflows_succeed(self):
        ready, _, sha = promote.verify_staging_push_workflows(
            self.repo, expected_sha=self.sha, get=self.fetch
        )
        self.assertTrue(ready)
        self.assertEqual(sha, self.sha)

    def test_blocks_when_branch_unprotected_or_sha_moved(self):
        self.branch["protected"] = False
        ready, _, _ = promote.verify_staging_push_workflows(
            self.repo, expected_sha=self.sha, get=self.fetch
        )
        self.assertFalse(ready)

        self.branch["protected"] = True
        ready, _, _ = promote.verify_staging_push_workflows(
            self.repo, expected_sha="b" * 40, get=self.fetch
        )
        self.assertFalse(ready)

    def test_blocks_when_any_required_workflow_pending_missing_or_failed(self):
        self.runs[0]["status"] = "in_progress"
        self.runs[0]["conclusion"] = None
        ready, reason, _ = promote.verify_staging_push_workflows(
            self.repo, expected_sha=self.sha, get=self.fetch
        )
        self.assertFalse(ready)
        self.assertIn("rust.yml", reason)

        self.runs[0]["status"] = "completed"
        self.runs[0]["conclusion"] = "failure"
        ready, _, _ = promote.verify_staging_push_workflows(
            self.repo, expected_sha=self.sha, get=self.fetch
        )
        self.assertFalse(ready)

        # A newer successful re-run supersedes an earlier failure.
        self.runs.append({**self.runs[0], "id": 999, "run_number": 999, "conclusion": "success"})
        ready, _, _ = promote.verify_staging_push_workflows(
            self.repo, expected_sha=self.sha, get=self.fetch
        )
        self.assertTrue(ready)

    def test_ignores_fork_runs(self):
        self.runs[1]["head_repository"] = {"full_name": "attacker/spellwake"}
        ready, reason, _ = promote.verify_staging_push_workflows(
            self.repo, expected_sha=self.sha, get=self.fetch
        )
        self.assertFalse(ready)
        self.assertIn("tauri.yml", reason)


class ActivePromoteRunDeferralTests(unittest.TestCase):
    def test_detects_in_progress_pr_runs_and_ignores_completed_or_fork_runs(self):
        repo = "Spellwake/spellwake"
        branch = "promote/dev-to-staging"
        sha = "c" * 40
        runs = [
            {
                "id": 1,
                "name": "Application API",
                "head_branch": branch,
                "head_sha": sha,
                "status": "completed",
                "repository": {"full_name": repo},
                "head_repository": {"full_name": repo},
            },
            {
                "id": 2,
                "name": "Fork Run",
                "head_branch": branch,
                "head_sha": sha,
                "status": "in_progress",
                "repository": {"full_name": repo},
                "head_repository": {"full_name": "attacker/spellwake"},
            },
        ]
        active, names = promote.has_active_branch_runs(
            repo, branch, sha, get=lambda _: {"workflow_runs": runs}
        )
        self.assertFalse(active)
        self.assertEqual(names, [])

        runs.append(
            {
                "id": 3,
                "name": "Domain health checks",
                "head_branch": branch,
                "head_sha": sha,
                "status": "in_progress",
                "repository": {"full_name": repo},
                "head_repository": {"full_name": repo},
            }
        )
        active, names = promote.has_active_branch_runs(
            repo, branch, sha, get=lambda _: {"workflow_runs": runs}
        )
        self.assertTrue(active)
        self.assertEqual(names, ["Domain health checks"])


if __name__ == "__main__":
    unittest.main()
