import unittest
from datetime import datetime, timezone

from ci_release_timing import report, timing


class ReleaseTimingTests(unittest.TestCase):
    now = datetime(2026, 1, 1, 12, 0, tzinfo=timezone.utc)

    def setUp(self):
        self.job = dict(name="Check", created_at="2026-01-01T11:00:00Z",
                        started_at="2026-01-01T11:00:00Z", completed_at=None,
                        status="queued", conclusion=None, steps=[], run_attempt=1, id=7)

    def test_timestamps_without_a_runner_are_queue_time(self):
        wait, active, alert = timing(self.job, self.now)
        self.assertEqual((wait, active), (3600, 0))
        self.assertIn("No runner", alert)

    def test_long_step_and_completed_job_are_distinct(self):
        self.job["steps"] = [dict(status="in_progress", started_at="2026-01-01T11:04:00Z")]
        wait, active, alert = timing(self.job, self.now)
        self.assertEqual((wait, active), (240, 3360))
        self.assertIn("Step", alert)
        self.job.update(completed_at="2026-01-01T11:12:00Z", status="completed", conclusion="success")
        self.assertEqual(timing(self.job, self.now), (240, 480, ""))

    def test_only_release_pushes_are_inspected(self):
        run = dict(id=5, event="push", head_repository={"full_name": "repo"},
                   path=".github/workflows/tauri.yml", head_branch="staging")
        for change in (dict(event="pull_request"), dict(head_branch="dev"),
                       dict(path="other"), dict(head_repository={"full_name": "other"})):
            self.assertEqual(report([dict(run, **change)], "repo", self.fail), "No active release jobs.")
        self.job.update(completed_at="2026-01-01T11:01:00Z", status="completed", conclusion="success")
        self.assertIn("runs/5/job/7", report([run], "repo", lambda _: {"jobs": [self.job]}))
