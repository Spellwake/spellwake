"""Create or update release promotion branches and PRs (dev -> staging, staging -> main).

Policy:
- dev -> staging: sets the release version and creates/updates `promote/dev-to-staging` PR, NEVER enables auto-merge.
- staging -> main: verifies all required protected `staging` push workflows succeeded for
  the exact `staging` head SHA, sets the release version and creates/updates `promote/staging-to-main` PR with the exact
  same Git tree SHA (preserving `ci_staging.py` Rust evidence reuse), and enables squash
  auto-merge so `main` merges once its required checks pass.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

from dataclasses import dataclass
from typing import Callable

from ci_production import check_append_only
from ci_scope import desktop_packages_affected, detect_changed_files
from ci_version import versioned_tree


STAGING_REQUIRED_WORKFLOWS = (
    ".github/workflows/rust.yml",
    ".github/workflows/tauri.yml",
    ".github/workflows/application-api.yml",
    ".github/workflows/domain-health.yml",
    ".github/workflows/public-boundary-guard.yml",
)


@dataclass(frozen=True)
class PromotionSpec:
    direction: str
    source: str
    target: str
    branch: str
    allow_auto_merge: bool
    require_protected_source_checks: bool


SPECS: dict[str, PromotionSpec] = {
    "dev-to-staging": PromotionSpec(
        direction="dev-to-staging",
        source="dev",
        target="staging",
        branch="promote/dev-to-staging",
        allow_auto_merge=False,
        require_protected_source_checks=False,
    ),
    "staging-to-main": PromotionSpec(
        direction="staging-to-main",
        source="staging",
        target="main",
        branch="promote/staging-to-main",
        allow_auto_merge=True,
        require_protected_source_checks=True,
    ),
}


def run_cmd(args: list[str], *, input_text: str | None = None, timeout: int = 60) -> str:
    return subprocess.check_output(
        args,
        input=input_text,
        text=True,
        timeout=timeout,
    ).strip()


def gh_api(repo: str, path: str, run: Callable[..., str] = run_cmd):
    return json.loads(run(["gh", "api", f"repos/{repo}/{path}"]))


def verify_staging_push_workflows(
    repo: str,
    expected_sha: str | None = None,
    get: Callable[[str], object] | None = None,
) -> tuple[bool, str, str | None]:
    """Return (ready, reason, staging_sha) for protected staging push verification."""
    fetch = get or (lambda path: gh_api(repo, path))
    branch = fetch("branches/staging")
    if not isinstance(branch, dict) or branch.get("protected") is not True:
        return False, "staging branch is not protected", None

    staging_sha = branch["commit"]["sha"]
    if expected_sha and staging_sha != expected_sha:
        return (
            False,
            f"staging head moved ({staging_sha[:9]} != expected {expected_sha[:9]})",
            staging_sha,
        )

    runs_payload = fetch(
        f"actions/runs?event=push&branch=staging&head_sha={staging_sha}&per_page=100"
    )
    workflow_runs = runs_payload.get("workflow_runs", []) if isinstance(runs_payload, dict) else []

    by_path: dict[str, list[dict]] = {}
    for run in workflow_runs:
        if (
            run.get("repository", {}).get("full_name") == repo
            and run.get("head_repository", {}).get("full_name") == repo
            and run.get("event") == "push"
            and run.get("head_branch") == "staging"
            and run.get("head_sha") == staging_sha
        ):
            by_path.setdefault(run.get("path", ""), []).append(run)

    missing_or_pending: list[str] = []
    for workflow_path in STAGING_REQUIRED_WORKFLOWS:
        candidates = sorted(
            by_path.get(workflow_path, []),
            key=lambda item: (item.get("run_number", 0), item.get("id", 0)),
            reverse=True,
        )
        if not candidates:
            missing_or_pending.append(f"{workflow_path} (not started)")
            continue
        latest = candidates[0]
        status = latest.get("status")
        conclusion = latest.get("conclusion")
        if status != "completed" or conclusion != "success":
            state = conclusion or status or "unknown"
            missing_or_pending.append(f"{workflow_path} ({state})")

    if missing_or_pending:
        return (
            False,
            "Waiting for staging push workflows: " + ", ".join(missing_or_pending),
            staging_sha,
        )

    return True, f"All {len(STAGING_REQUIRED_WORKFLOWS)} staging push workflows passed for {staging_sha[:9]}.", staging_sha


def has_active_branch_runs(
    repo: str,
    branch: str,
    head_sha: str,
    get: Callable[[str], object] | None = None,
) -> tuple[bool, list[str]]:
    """Return (active, names) when pull_request checks are actively running on branch@head_sha."""
    fetch = get or (lambda path: gh_api(repo, path))
    payload = fetch(
        f"actions/runs?event=pull_request&branch={branch}&head_sha={head_sha}&per_page=100"
    )
    workflow_runs = payload.get("workflow_runs", []) if isinstance(payload, dict) else []
    active: list[str] = []
    for run in workflow_runs:
        if (
            run.get("repository", {}).get("full_name") == repo
            and run.get("head_repository", {}).get("full_name") == repo
            and run.get("head_branch") == branch
            and run.get("head_sha") == head_sha
            and run.get("status") in ("queued", "in_progress", "waiting", "pending", "requested")
        ):
            active.append(str(run.get("name") or run.get("path") or run.get("id")))
    return (len(active) > 0, active)


def resolve_auto_merge(spec: PromotionSpec, requested: bool) -> bool:
    """Enforce policy: dev-to-staging can never auto-merge."""
    if not spec.allow_auto_merge:
        if requested:
            raise ValueError(f"Auto-merge is forbidden for {spec.direction}.")
        return False
    return requested


def build_pr_title(spec: PromotionSpec, source_sha: str) -> str:
    short = source_sha[:9]
    if spec.direction == "dev-to-staging":
        return f"Promote dev snapshot {short} to staging"
    return f"Promote verified staging release {short} to main"


def build_pr_body(
    spec: PromotionSpec,
    source_sha: str,
    target_sha: str,
    tree_sha: str,
    diff_stat: str,
) -> str:
    short_src = source_sha[:9]
    short_tgt = target_sha[:9]
    if spec.direction == "dev-to-staging":
        merge_policy = (
            "Manual human merge required (`dev` -> `staging` never auto-merges)."
        )
    else:
        merge_policy = (
            "All required protected `staging` push workflows passed for this exact tree. "
            "Squash auto-merge is enabled so `main` merges once required checks pass."
        )

    stat_lines = diff_stat.strip().splitlines()
    if len(stat_lines) > 40:
        stat_block = "\n".join(stat_lines[:35] + ["...", stat_lines[-1]])
    else:
        stat_block = "\n".join(stat_lines)

    return (
        f"Automated exact-tree promotion from `{spec.source}` (`{short_src}`) "
        f"onto `{spec.target}` (`{short_tgt}`).\n\n"
        f"- **Source revision:** `{source_sha}`\n"
        f"- **Base revision:** `{target_sha}`\n"
        f"- **Exact Git tree:** `{tree_sha}`\n"
        f"- **Merge policy:** {merge_policy}\n\n"
        f"```text\n{stat_block}\n```\n"
    )


def plan_promotion_commit(
    source_tree: str,
    target_sha: str,
    target_tree: str,
    existing_branch_parent: str | None,
    existing_branch_tree: str | None,
) -> str:
    """Return 'in_sync', 'up_to_date', or 'update'."""
    if source_tree == target_tree:
        return "in_sync"
    if existing_branch_parent == target_sha and existing_branch_tree == source_tree:
        return "up_to_date"
    return "update"


def _write_summary(lines: list[str]) -> None:
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not summary_path:
        return
    with open(summary_path, "a", encoding="utf-8") as handle:
        for line in lines:
            handle.write(line + "\n")


def promote(
    direction: str,
    repo: str,
    *,
    auto_merge: bool = False,
    expected_staging_sha: str | None = None,
    force_update: bool = False,
    dry_run: bool = False,
    run: Callable[..., str] = run_cmd,
) -> int:
    if direction not in SPECS:
        raise ValueError(f"Unsupported direction: {direction}")
    spec = SPECS[direction]
    enable_auto_merge = resolve_auto_merge(spec, auto_merge)

    if spec.require_protected_source_checks:
        ready, reason, verified_sha = verify_staging_push_workflows(
            repo,
            expected_sha=expected_staging_sha,
            get=lambda path: gh_api(repo, path, run=run),
        )
        print(reason)
        if not ready:
            _write_summary([f"### Promotion `{direction}` deferred", "", reason])
            return 0

    fetch_branches = [spec.source, spec.target]
    if direction == "dev-to-staging" and "main" not in fetch_branches:
        fetch_branches.append("main")
    run(["git", "fetch", "--no-tags", "origin", *fetch_branches])
    source_sha = run(["git", "rev-parse", f"origin/{spec.source}"])
    target_sha = run(["git", "rev-parse", f"origin/{spec.target}"])
    source_tree = run(["git", "rev-parse", f"origin/{spec.source}^{{tree}}"])
    target_tree = run(["git", "rev-parse", f"origin/{spec.target}^{{tree}}"])

    if spec.require_protected_source_checks and source_sha != verified_sha:
        raise RuntimeError("Staging moved after qualification")
    before, after = check_append_only(target_sha, source_sha)
    version = None
    if direction == "dev-to-staging":
        main_sha = run(["git", "rev-parse", "origin/main"])
        unbumped_tree, _ = versioned_tree(
            source_sha, target_sha, floor_refs=(main_sha,), bump_version=False
        )
        changed_vs_main = detect_changed_files(
            f"{main_sha}^{{tree}}", target_ref=unbumped_tree
        )
        bump_desktop = desktop_packages_affected(changed_vs_main)
        source_tree, version = versioned_tree(
            source_sha, target_sha, floor_refs=(main_sha,), bump_version=bump_desktop
        )

    existing_parent: str | None = None
    existing_tree: str | None = None
    existing_head: str | None = None
    remote_branch = run(["git", "ls-remote", "--heads", "origin", spec.branch])
    if remote_branch:
        run(["git", "fetch", "--no-tags", "origin", spec.branch])
        existing_head = run(["git", "rev-parse", f"origin/{spec.branch}"])
        parents_and_tree = run(
            ["git", "show", "-s", "--format=%P|%T", f"origin/{spec.branch}"]
        )
        parents_str, existing_tree = parents_and_tree.split("|", 1)
        parents = parents_str.split()
        existing_parent = parents[0] if len(parents) == 1 else None

    action = plan_promotion_commit(
        source_tree,
        target_sha,
        target_tree,
        existing_parent,
        existing_tree,
    )
    if action == "in_sync":
        msg = f"`{spec.source}` and `{spec.target}` already have identical trees ({source_tree[:12]})."
        print(msg)
        _write_summary([f"### Promotion `{direction}` skipped", "", msg])
        return 0

    diff_stat = run(["git", "diff", "--stat", target_sha, source_tree])
    title = build_pr_title(spec, source_sha)
    body = build_pr_body(spec, source_sha, target_sha, source_tree, diff_stat)

    if version:
        title += f" (v{version})"
        body = (f"Release **{version}** with **{len(after)-len(before)}** new database migrations. The promotion sets the application version before testing. "
                "Merging authorizes production migrations and signed distribution after qualification.\n\n"
                + body.replace("Automated exact-tree promotion", "Automated versioned promotion"))

    if action == "update":
        if (
            direction == "dev-to-staging"
            and existing_head
            and not force_update
            and not dry_run
        ):
            active, active_names = has_active_branch_runs(
                repo,
                spec.branch,
                existing_head,
                get=lambda path: gh_api(repo, path, run=run),
            )
            if active:
                msg = (
                    f"Deferring `{spec.branch}` refresh: active CI checks are still running on "
                    f"`{existing_head[:9]}` ({', '.join(active_names[:5])}). "
                    "Use workflow_dispatch (`--force-update`) to override."
                )
                print(msg)
                _write_summary([f"### Promotion `{direction}` deferred", "", msg])
                return 0
        commit_message = f"{title}\n\nSource: {source_sha}\nTree: {source_tree}\n"
        new_sha = run(
            ["git", "commit-tree", source_tree, "-p", target_sha],
            input_text=commit_message,
        )
        if dry_run:
            print(f"[dry-run] Would push {new_sha} to {spec.branch} and open/update PR to {spec.target}.")
            return 0
        lease = f"refs/heads/{spec.branch}:{existing_head or ''}"
        run(
            [
                "git",
                "push",
                f"--force-with-lease={lease}",
                "origin",
                f"{new_sha}:refs/heads/{spec.branch}",
            ]
        )
        head_sha = new_sha
    else:
        assert existing_head is not None
        head_sha = existing_head
        print(f"Promotion branch `{spec.branch}` already matches exact tree {source_tree[:12]} on {target_sha[:9]}.")
        if dry_run:
            print(f"[dry-run] Would ensure PR exists for {spec.branch} -> {spec.target}.")
            return 0

    existing_prs = json.loads(
        run(
            [
                "gh",
                "pr",
                "list",
                "--repo",
                repo,
                "--state",
                "open",
                "--base",
                spec.target,
                "--head",
                spec.branch,
                "--json",
                "number,url,autoMergeRequest",
            ]
        )
    )

    if existing_prs:
        pr_number = str(existing_prs[0]["number"])
        pr_url = existing_prs[0]["url"]
        already_auto = existing_prs[0].get("autoMergeRequest") is not None
        run(
            [
                "gh",
                "pr",
                "edit",
                pr_number,
                "--repo",
                repo,
                "--title",
                title,
                "--body",
                body,
            ]
        )
        print(f"Updated promotion PR #{pr_number}: {pr_url}")
    else:
        pr_url = run(
            [
                "gh",
                "pr",
                "create",
                "--repo",
                repo,
                "--base",
                spec.target,
                "--head",
                spec.branch,
                "--title",
                title,
                "--body",
                body,
            ]
        )
        pr_number = pr_url.rstrip("/").rsplit("/", 1)[-1]
        already_auto = False
        print(f"Created promotion PR #{pr_number}: {pr_url}")

    if enable_auto_merge and not already_auto:
        run(
            [
                "gh",
                "pr",
                "merge",
                pr_number,
                "--repo",
                repo,
                "--auto",
                "--squash",
                "--match-head-commit",
                head_sha,
            ]
        )
        print(f"Enabled squash auto-merge on PR #{pr_number} for head {head_sha[:9]}.")

    _write_summary(
        [
            f"### Promotion PR ready: `{spec.source}` -> `{spec.target}`",
            "",
            f"- **PR:** {pr_url}",
            f"- **Branch:** `{spec.branch}` (`{head_sha[:9]}`)",
            f"- **Exact tree:** `{source_tree}`",
            f"- **Auto-merge:** `{'enabled (squash)' if enable_auto_merge else 'disabled (manual merge required)'}`",
        ]
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Create or update Spellwake promotion PRs.")
    parser.add_argument("direction", choices=sorted(SPECS.keys()))
    parser.add_argument(
        "--repo",
        default=os.environ.get("GITHUB_REPOSITORY", "Spellwake/spellwake"),
    )
    parser.add_argument(
        "--auto-merge",
        action="store_true",
        help="Enable squash auto-merge (only permitted for staging-to-main).",
    )
    parser.add_argument(
        "--expected-staging-sha",
        default=os.environ.get("EXPECTED_STAGING_SHA") or None,
    )
    parser.add_argument(
        "--force-update",
        action="store_true",
        help="Force-update promote/dev-to-staging even when CI checks are currently running.",
    )
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    return promote(
        args.direction,
        args.repo,
        auto_merge=args.auto_merge,
        expected_staging_sha=args.expected_staging_sha,
        force_update=args.force_update,
        dry_run=args.dry_run,
    )


if __name__ == "__main__":
    sys.exit(main())
