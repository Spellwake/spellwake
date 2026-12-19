"""Read-only GitHub Actions timing report for staging and production releases."""
import json
import os
import subprocess
from datetime import datetime, timezone
from pathlib import Path

WORKFLOWS = {"tauri", "application-api", "domain-health", "rust", "public-boundary-guard", "catalog-refresh"}
BRANCHES = {"staging", "main"}


def api(path):
    repo = os.environ["GITHUB_REPOSITORY"]
    return json.loads(subprocess.check_output(["gh", "api", f"repos/{repo}/{path}"], timeout=30))


def elapsed(start, end):
    return max(0, int((end - datetime.fromisoformat(start.replace("Z", "+00:00"))).total_seconds()))


def timing(job, now):
    # GitHub can set started_at on unassigned jobs. Use the first actual runner step.
    steps = job["steps"]
    first = next((step["started_at"] for step in steps if step.get("started_at")), None)
    end = datetime.fromisoformat(job["completed_at"].replace("Z", "+00:00")) if job["completed_at"] else now
    total = elapsed(job["created_at"], end)
    running = elapsed(first, end) if first else 0
    waiting = max(0, total - running)
    alert = ""
    if not first and waiting >= 600:
        alert = "No runner started for 10 minutes"
    elif not job["completed_at"]:
        active = next((s for s in steps if s["status"] == "in_progress"), None)
        if active and active.get("started_at") and elapsed(active["started_at"], now) >= 1800:
            alert = "Step running for at least 30 minutes"
    return waiting, running, alert


def release(run, repo):
    return (run["event"] == "push" and run["head_branch"] in BRANCHES
            and run["head_repository"]["full_name"] == repo
            and run["path"] in {f".github/workflows/{name}.yml" for name in WORKFLOWS})


def report(runs, repo, get=api):
    now = datetime.now(timezone.utc)
    rows = []
    for run in runs:
        if not release(run, repo):
            continue
        path = f"actions/runs/{int(run['id'])}/jobs?filter=all&per_page=100"
        for job in get(path)["jobs"]:
            if job["conclusion"] == "skipped":
                continue
            wait, active, alert = timing(job, now)
            link = f"https://github.com/{repo}/actions/runs/{run['id']}/job/{job['id']}"
            if alert:
                print(f"::warning title=Release delay::{alert} {link}")
            name = job["name"].replace("|", "/").replace("\n", " ")
            state = job["conclusion"] or job["status"]
            rows.append(f"| {run['head_branch']} | [{name}]({link}) | {job['run_attempt']} | "
                        f"{wait}s | {active}s | {state} | {alert} |")
    if not rows:
        return "No active release jobs."
    return "\n".join(["## Release jobs", "", "| Branch | Job | Attempt | Queue | Execution | Status | Delay |",
                       "|---|---|---|---|---|---|---|", *rows])


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    if "workflow_run" in event:
        runs = [event["workflow_run"]]
    else:
        runs = []
        for branch in sorted(BRANCHES):
            runs.extend(run for run in api(f"actions/runs?event=push&branch={branch}&per_page=25")["workflow_runs"]
                        if run["status"] != "completed")
    summary = report(runs, os.environ["GITHUB_REPOSITORY"])
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf8") as out:
        print(summary, file=out)


if __name__ == "__main__":
    main()
