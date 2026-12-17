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
    stage = get("branches/staging")
    if stage["protected"] is not True or stage["commit"]["commit"]["tree"]["sha"] != tree:
        return None
    sha = stage["commit"]["sha"]
    runs = get(f"actions/workflows/{workflow}/runs?event=push&branch=staging&head_sha="
               + sha + "&per_page=1")["workflow_runs"]
    if not runs:
        return None
    run = runs[0]
    age = datetime.now(timezone.utc) - datetime.fromisoformat(run["created_at"].replace("Z", "+00:00"))
    if not (run["repository"]["full_name"] == run["head_repository"]["full_name"] == repo
            and run["head_branch"] == "staging" and run["head_sha"] == sha
            and run["path"] == f".github/workflows/{workflow}" and run["event"] == "push"
            and run["status"] == "completed" and run["conclusion"] == "success"
            and run["run_attempt"] == 1 and timedelta(0) <= age <= timedelta(hours=24)):
        return None
    artifacts = get(f"actions/runs/{run['id']}/artifacts")["artifacts"]
    if any(a["name"] == key and a["expired"] is False for a in artifacts):
        return run["id"]
    return None


def decide(env, shard):
    event, ref = env["GITHUB_EVENT_NAME"], env["GITHUB_REF"]
    repo = env["GITHUB_REPOSITORY"]
    if repo.lower() != "spellwake/spellwake" or env.get("GITHUB_RUN_ATTEMPT") != "1":
        return "", None
    producer = event == "push" and ref == "refs/heads/staging" and env.get("PROTECTED") == "true"
    consumer = event == "push" and ref == "refs/heads/main"
    if event == "pull_request" and env.get("GITHUB_BASE_REF") == "main":
        pr = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text())["pull_request"]
        consumer = pr["head"]["repo"]["full_name"] == repo
    if not (producer or consumer):
        return "", None
    tree = output("git", "rev-parse", "HEAD^{tree}")
    key = fingerprint(tree, shard, env)
    if producer:
        Path(env["RUNNER_TEMP"], "qualification.txt").write_text(key + "\n")
        return key, None
    workflow = "application-api.yml" if shard == "application" else "rust.yml"
    return "", evidence(repo, tree, key, workflow=workflow)


def main():
    try:
        key, source = decide(os.environ, sys.argv[1])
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


if __name__ == "__main__":
    main()
