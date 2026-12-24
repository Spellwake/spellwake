"""Reuse isolated Rust and database checks from the current protected staging push."""
import hashlib
import json
import os
import re
import subprocess
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path


def output(*args):
    return subprocess.check_output(args, text=True, timeout=30).strip()


def api(path):
    return json.loads(output("gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"))


def fingerprint(tree, shard, env, run=output):
    # The complete checkout tree includes actions, configuration, locks and fixtures.
    image = [env[k] for k in ("ImageOS", "ImageVersion", "RUNNER_OS", "RUNNER_ARCH")]
    if not all(image):
        raise ValueError("missing runner identity")
    tools = [run("rustc", "-vV"), run("cargo", "-V"), run("cargo", "clippy", "-V"),
             run("rustfmt", "-V"), sys.version]
    if shard == "application":
        database = run("docker", "image", "inspect", "postgres:17", "--format", "{{.Id}}")
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", database):
            raise ValueError("missing PostgreSQL image identity")
        tools += [database, run("docker", "version", "--format", "{{.Server.Version}}")]
    flags = {k: v for k, v in env.items() if k.startswith("CARGO_PROFILE_") or k in
             ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUST_MIN_STACK", "RUSTDOCFLAGS")}
    payload = json.dumps([tree, shard, image, tools, flags], sort_keys=True)
    return "rust-" + shard + "-" + hashlib.sha256(payload.encode()).hexdigest()


def evidence(repo, tree, key, get=api, workflow="rust.yml"):
    keys = [key] if isinstance(key, str) else list(key)
    if not keys:
        return None
    stage = get("branches/staging")
    if stage["protected"] is not True or stage["commit"]["commit"]["tree"]["sha"] != tree:
        return None
    sha = stage["commit"]["sha"]
    runs = get(f"actions/workflows/{workflow}/runs?event=push&branch=staging&head_sha="
               + sha + "&per_page=10")["workflow_runs"]
    candidates = [
        run
        for run in runs
        if (run["repository"]["full_name"] == run["head_repository"]["full_name"] == repo
            and run["head_branch"] == "staging" and run["head_sha"] == sha
            and run["path"] == f".github/workflows/{workflow}" and run["event"] == "push"
            and run["status"] == "completed" and run["conclusion"] == "success")
    ]
    if not candidates:
        return None
    run = max(candidates, key=lambda item: (item.get("run_number", 0), item.get("id", 0)))
    age = datetime.now(timezone.utc) - datetime.fromisoformat(run["created_at"].replace("Z", "+00:00"))
    if not (timedelta(0) <= age <= timedelta(hours=24)):
        return None
    needed = set(keys)
    found = set()
    page = 1
    seen = 0
    while True:
        resp = get(f"actions/runs/{run['id']}/artifacts?per_page=100&page={page}")
        artifacts = resp.get("artifacts", [])
        for a in artifacts:
            if a.get("expired") is False and a.get("name") in needed:
                found.add(a["name"])
        if found == needed:
            return run["id"]
        seen += len(artifacts)
        total = resp.get("total_count")
        if not artifacts or len(artifacts) < 100 or (isinstance(total, int) and seen >= total):
            break
        page += 1
    return None


def domain_health_verified(repo, tree, get=api):
    """Return the protected staging domain-health.yml run ID if it succeeded with its report for tree."""
    return evidence(repo, tree, "domain-health-report", get=get, workflow="domain-health.yml")


MOBILE_EMULATOR_JOBS = frozenset({"iPhone Safari PWA", "Android Chrome PWA"})


def mobile_emulators_verified(repo, tree, get=api):
    """Return the protected staging tauri.yml run ID if both mobile emulator jobs succeeded for tree."""
    stage = get("branches/staging")
    if stage.get("protected") is not True or stage["commit"]["commit"]["tree"]["sha"] != tree:
        return None
    sha = stage["commit"]["sha"]
    runs = get(
        f"actions/workflows/tauri.yml/runs?event=push&branch=staging&head_sha={sha}&per_page=10"
    ).get("workflow_runs", [])
    candidates = [
        run
        for run in runs
        if run.get("repository", {}).get("full_name") == repo
        and run.get("head_repository", {}).get("full_name") == repo
        and run.get("head_branch") == "staging"
        and run.get("head_sha") == sha
        and run.get("path") == ".github/workflows/tauri.yml"
        and run.get("event") == "push"
        and run.get("status") == "completed"
        and run.get("conclusion") == "success"
    ]
    if not candidates:
        return None
    run = max(candidates, key=lambda item: (item.get("run_number", 0), item.get("id", 0)))
    age = datetime.now(timezone.utc) - datetime.fromisoformat(run["created_at"].replace("Z", "+00:00"))
    if not (timedelta(0) <= age <= timedelta(hours=24)):
        return None
    passed = set()
    page = 1
    seen = 0
    while True:
        resp = get(f"actions/runs/{run['id']}/jobs?per_page=100&page={page}")
        jobs = resp.get("jobs", [])
        for job in jobs:
            if (
                job.get("name") in MOBILE_EMULATOR_JOBS
                and job.get("status") == "completed"
                and job.get("conclusion") == "success"
            ):
                passed.add(job["name"])
        if passed == MOBILE_EMULATOR_JOBS:
            return run["id"]
        seen += len(jobs)
        total = resp.get("total_count")
        if not jobs or len(jobs) < 100 or (isinstance(total, int) and seen >= total):
            break
        page += 1
    return None


def decide(env, shard, require_shards=()):
    event, ref = env["GITHUB_EVENT_NAME"], env["GITHUB_REF"]
    repo = env["GITHUB_REPOSITORY"]
    if repo.lower() != "spellwake/spellwake":
        return "", None
    producer = event == "push" and ref == "refs/heads/staging" and env.get("PROTECTED") == "true"
    consumer = event == "push" and ref == "refs/heads/main"
    if event == "pull_request" and env.get("GITHUB_BASE_REF") == "main":
        pr = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text())["pull_request"]
        consumer = pr["head"]["repo"]["full_name"] == repo
    if consumer and env.get("GITHUB_RUN_ATTEMPT") != "1":
        return "", None
    if shard == "domain-health":
        if not consumer:
            return "", None
        tree = output("git", "rev-parse", "HEAD^{tree}")
        return "", domain_health_verified(repo, tree)
    if not (producer or consumer):
        return "", None
    tree = output("git", "rev-parse", "HEAD^{tree}")
    key = fingerprint(tree, shard, env)
    if producer:
        Path(env["RUNNER_TEMP"], "qualification.txt").write_text(key + "\n")
        return key, None
    workflow = "application-api.yml" if shard in ("application", "application-rust") else "rust.yml"
    extra = [s for s in require_shards if s and s != shard]
    if extra:
        all_keys = [key] + [fingerprint(tree, s, env) for s in extra]
        return "", evidence(repo, tree, all_keys, workflow=workflow)
    return "", evidence(repo, tree, key, workflow=workflow)


def main():
    shard = sys.argv[1]
    require_shards = []
    if len(sys.argv) >= 4 and sys.argv[2] == "--require-shards":
        require_shards = [s.strip() for s in sys.argv[3].split(",") if s.strip()]
    try:
        key, source = decide(os.environ, shard, require_shards=require_shards)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"No usable staging evidence ({type(error).__name__}). Running locally.")
        key, source = "", None
    message = (f"Verified unchanged Rust checks against staging run {source}."
               if source else "Running full checks for this partition.")
    print(message)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
        print(message, file=summary)
    with open(os.environ["GITHUB_OUTPUT"], "a") as out:
        print(f"record={key}", file=out)
        print(f"reuse={'true' if source else 'false'}", file=out)
        print(f"source={source if source is not None else ''}", file=out)


if __name__ == "__main__":
    main()
