"""Retry only hosted runner allocation failures, never executed tests or releases."""
import json
import os
import subprocess
from pathlib import Path


ALLOCATION_ERROR = "The job was not acquired by Runner of type hosted even after multiple attempts"
PLATFORM_JOBS = {"Desktop macos-arm64", "Desktop macos-x64", "Desktop linux-x64",
                 "Desktop windows-x64", "Android Chrome PWA", "iPhone Safari PWA"}


def get(path):
    return json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"], text=True, timeout=30))


def eligible(event, repo, get=get):
    run = event["workflow_run"]
    if not (run["repository"]["full_name"] == run["head_repository"]["full_name"] == repo
            and run["path"] == ".github/workflows/tauri.yml"
            and run["event"] in ("push", "pull_request")
            and run["status"] == "completed" and run["conclusion"] == "failure"
            and 1 <= run["run_attempt"] < 3):
        return False
    if run["event"] == "pull_request":
        prs = run["pull_requests"]
        if len(prs) != 1:
            return False
        pr = get(f"pulls/{int(prs[0]['number'])}")
        if (pr["state"] != "open" or pr["head"]["repo"]["full_name"] != repo
                or pr["head"]["sha"] != run["head_sha"]
                or pr["base"]["sha"] != prs[0]["base"]["sha"]):
            return False
    else:
        branch = run["head_branch"]
        if branch not in ("dev", "staging", "main") or get(f"branches/{branch}")["commit"]["sha"] != run["head_sha"]:
            return False

    path = f"actions/runs/{int(run['id'])}"
    jobs = get(f"{path}/attempts/{run['run_attempt']}/jobs?per_page=100")
    if jobs["total_count"] != len(jobs["jobs"]):
        return False
    failures = [job for job in jobs["jobs"] if job["conclusion"] not in ("success", "skipped")]
    if not failures:
        return False
    for job in failures:
        if not (job["name"] in PLATFORM_JOBS and job["conclusion"] in ("cancelled", "failure")
                and job["steps"] == [] and job["runner_id"] == 0 and not job["runner_name"]):
            return False
        notes = get(f"check-runs/{int(job['id'])}/annotations?per_page=100")
        if len(notes) >= 100 or [n["message"] for n in notes if n["annotation_level"] == "failure"] != [ALLOCATION_ERROR]:
            return False
    latest = get(path)
    return (latest["run_attempt"] == run["run_attempt"] and latest["status"] == "completed"
            and latest["conclusion"] == "failure" and latest["head_sha"] == run["head_sha"])


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    repo = os.environ["GITHUB_REPOSITORY"]
    if not eligible(event, repo):
        print("No eligible allocation failures.")
        return
    run_id = int(event["workflow_run"]["id"])
    print(f"Retrying failed jobs only for workflow run {run_id}.")
    subprocess.run(["gh", "api", "--method", "POST",
                    f"repos/{repo}/actions/runs/{run_id}/rerun-failed-jobs"], check=True, timeout=30)


if __name__ == "__main__":
    main()
