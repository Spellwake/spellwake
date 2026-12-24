"""Gate production on the checked main commit and an append-only migration history."""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import urlparse

from ci_scope import desktop_packages_affected, detect_changed_files

REPO = "Spellwake/spellwake"
CHECKS = ("tauri", "rust", "public-boundary-guard", "domain-health", "catalog-refresh")
MIGRATIONS = "services/application/supabase/migrations"


def github(path):
    for attempt in range(3):
        try:
            return json.loads(subprocess.check_output(
                ["gh", "api", f"repos/{REPO}/{path}"], timeout=45))
        except (subprocess.SubprocessError, json.JSONDecodeError):
            if attempt == 2:
                raise
            time.sleep(5 * (attempt + 1))


def assert_head(sha):
    if (os.environ.get("GITHUB_REPOSITORY") != REPO or
            os.environ.get("GITHUB_EVENT_NAME") != "push" or
            os.environ.get("GITHUB_REF") != "refs/heads/main" or
            github("git/ref/heads/main")["object"]["sha"] != sha):
        raise RuntimeError("Only the current main push can deploy")


def checked_run(runs, sha, allow_retry=True):
    selected = {}
    for run in runs:
        if (run["event"] == "push" and run["head_sha"] == sha and
                run["head_branch"] == "main" and run["head_repository"]["full_name"] == REPO):
            path = run["path"]
            if path not in selected or run["id"] > selected[path]["id"]:
                selected[path] = run
    for check in CHECKS:
        run = selected.get(f".github/workflows/{check}.yml")
        if not run or run["status"] != "completed":
            return None
        if run["conclusion"] != "success":
            if check == "tauri" and run["run_attempt"] < 5 and allow_retry:
                return None
            raise RuntimeError(f"Blocked by {check} run {run['id']}")
    return selected[".github/workflows/tauri.yml"]["id"]


def desktop_release_required(changed_files, current_version, get=github):
    """Return True unless no desktop/client files changed AND current_version is already published."""
    if desktop_packages_affected(changed_files):
        return True
    try:
        latest = get("releases/latest")
    except Exception:
        return True
    if not isinstance(latest, dict):
        return True
    return not (
        latest.get("tag_name") == f"app-v{current_version}"
        and latest.get("draft") is False
        and latest.get("prerelease") is False
    )


def gate(sha):
    changed_files = detect_changed_files("HEAD^1")
    current_version = json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf8"))["version"]
    need_desktop = desktop_release_required(changed_files, current_version)
    start = time.monotonic()
    failed_at = None
    while time.monotonic() - start < 105 * 60:
        assert_head(sha)
        runs = github(f"actions/runs?event=push&branch=main&head_sha={sha}&per_page=100")["workflow_runs"]
        # Allow the allocation-only retry workflow to restore a job which never got a runner.
        failed = any(r["path"] == ".github/workflows/tauri.yml" and r["status"] == "completed"
                     and r["conclusion"] != "success" for r in runs)
        failed_at = (failed_at or time.monotonic()) if failed else None
        run_id = checked_run(runs, sha, not failed_at or time.monotonic() - failed_at < 180)
        if run_id:
            if need_desktop:
                jobs = github(f"actions/runs/{run_id}/jobs?per_page=100")["jobs"]
                if not any(job["name"] == "Verify signed desktop updates" and job["conclusion"] == "success"
                           for job in jobs):
                    raise RuntimeError("Missing signed desktop qualification")
            with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf8") as output:
                print(f"desktop_run={run_id if need_desktop else ''}", file=output)
                print(f"publish_desktop={'true' if need_desktop else 'false'}", file=output)
            mode = f"signed desktop run {run_id}" if need_desktop else f"backend-only (reusing published app-v{current_version})"
            print(f"Main {sha} qualified: {mode}")
            return
        time.sleep(35)
    raise RuntimeError("Timed out waiting for main qualification")


def check_history(local, remote, before):
    if len(local) != len(set(local)) or local != sorted(local):
        raise ValueError("Migration timestamps must be unique and ordered")
    if local[:len(before)] != before:
        raise ValueError("Only appended migrations are allowed")
    if before and not remote:
        raise ValueError("Database history is empty for an existing migration sequence")
    if remote != local[:len(remote)]:
        raise ValueError("Database history is not a prefix of the checked migrations")
    return local[len(remote):]


def migration_versions(ref):
    listing = subprocess.check_output(["git", "ls-tree", "-r", ref, "--", MIGRATIONS], text=True)
    files = {}
    for line in listing.splitlines():
        info, path = line.split("\t", 1)
        if not path.endswith(".sql"):
            continue
        match = re.fullmatch(MIGRATIONS + r"/(\d{14})_[\w.-]+\.sql", path)
        if not match or not info.startswith("100644 blob ") or match[1] in files:
            raise ValueError("Unexpected migration path, duplicate timestamp or file mode")
        files[match[1]] = (info, Path(path).name)
    if not files:
        raise ValueError("Missing migration history")
    return files


def apply_migrations(run, local, previous, pre_write):
    def pending():
        rows = run("migration", "list")["migrations"]
        if [row["local"] for row in rows if row["local"]] != list(local):
            raise ValueError("Migration files differ from the release tree")
        remote = [row["remote"] for row in rows if row["remote"]]
        return check_history(list(local), remote, list(previous))

    planned = pending()
    preview = run("db", "push", "--skip-vault", "--dry-run")
    if (preview["migrations"] != [local[v][1] for v in planned] or preview.get("seeds")
            or preview.get("roles") or not preview["dryRun"]):
        raise ValueError("Unexpected migration plan")
    print(f"Checked {len(local)} migrations. Pending: {', '.join(planned) or 'none'}")
    if planned:
        pre_write()
        run("db", "push", "--skip-vault", "--yes")
        if pending():
            raise RuntimeError("Database did not reach the expected migration head")


def check_append_only(base, candidate):
    previous = migration_versions(base)
    local = migration_versions(candidate)
    if not previous.items() <= local.items() or list(local)[:len(previous)] != list(previous):
        raise ValueError("Migrations must append new timestamps without changing released files")
    return previous, local


def migrate(sha):
    assert_head(sha)
    base = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())["before"]
    previous, local = check_append_only(base, sha)
    ref = urlparse(os.environ["PROJECT_URL"]).hostname
    if not ref or not re.fullmatch(r"[a-z0-9]{20}\.supabase\.co", ref):
        raise ValueError("Unexpected production project")
    if not os.environ.get("PGPASSWORD"):
        raise ValueError("Missing production database password")
    url = (f"postgresql://postgres.{ref.split('.')[0]}@aws-1-us-east-1.pooler.supabase.com:5432/"
           "postgres?sslmode=verify-full&sslrootcert=" + os.environ["RUNNER_TEMP"] + "/supabase-ca.crt")

    def run(*args):
        command = [os.environ["RUNNER_TEMP"] + "/supabase", *args, "--remote=" + url, "--output-format", "json"]
        result = subprocess.run(command, cwd="services/application", capture_output=True, timeout=900)
        if result.returncode:
            # Database errors can contain private row contents. Never print the payload.
            code = re.search(rb"SQLSTATE[ :]+([0-9A-Z]{5})", result.stderr)
            raise RuntimeError(f"Supabase {args[:2]} failed, SQLSTATE {code[1].decode() if code else 'unknown'}")
        return json.loads(result.stdout)

    apply_migrations(run, local, previous, lambda: assert_head(sha))


if __name__ == "__main__":
    {"gate": gate, "migrate": migrate, "head": assert_head}[sys.argv[1]](os.environ["GITHUB_SHA"])
