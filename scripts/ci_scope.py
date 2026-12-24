"""Compute path-aware CI job scopes: fast targeted checks for PRs into dev,
full qualification for staging, main, and manual dispatches."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
import sys

REPO_ROOT = Path(__file__).resolve().parent.parent
BENCHMARK_JSON_PREFIX = "tests/domains/rules-engine/benchmarks/"
BENCHMARK_JSON_SUFFIX = ".benchmark.json"
BENCHMARK_ID_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*/[a-z0-9]+(?:-[a-z0-9]+)*$")


RUST_WORKSPACE_EXACT = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "scripts/rules_benchmarks.py",
    "scripts/reported_card_benchmarks.py",
    "scripts/verify_benchmark_shards.py",
    "scripts/ci_staging.py",
    "scripts/ci_scope.py",
    ".github/workflows/rust.yml",
}
RUST_WORKSPACE_PREFIXES = (
    ".cargo/",
    "crates/",
    "tests/domains/rules-engine/",
    "tests/reference/",
    "tests/support/",
    "formats/",
    "data/",
)

RUST_REFERENCE_EXACT = {
    "tests/support/prepare_ci_vocabulary.py",
}
RUST_REFERENCE_PREFIXES = (
    "crates/reference_tools/",
    "tests/reference/",
)

API_CONTRACTS_EXACT = {
    "package.json",
    "bun.lock",
    "scripts/ci_scope.py",
    ".github/workflows/application-api.yml",
}
API_CONTRACTS_PREFIXES = (
    "packages/application-contracts/",
)

API_APPLICATION_EXACT = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json",
    "scripts/ci_scope.py",
    ".github/workflows/application-api.yml",
}
API_APPLICATION_PREFIXES = (
    ".cargo/",
    "services/application/",
    "crates/",
    "supabase/",
    "formats/",
    "data/",
    "tests/support/",
)

WEB_VALIDATE_EXACT = {
    "package.json",
    "bun.lock",
    "eslint.config.mjs",
    "render-play.yaml",
    "render-site.yaml",
    "render.yaml",
    "scripts/ci_scope.py",
    ".github/workflows/tauri.yml",
}
WEB_VALIDATE_PREFIXES = (
    "apps/",
    "packages/",
    "benchmarks/browser-rendering/",
    "src-tauri/",
    ".github/actions/setup-spellwake/",
)

TAURI_NATIVE_EXACT = {
    "rust-toolchain.toml",
    "scripts/ci_scope.py",
    ".github/workflows/tauri.yml",
}
TAURI_NATIVE_PREFIXES = (
    "src-tauri/",
    ".github/actions/setup-spellwake/",
)

MOBILE_EMULATOR_EXACT = {
    "package.json",
    "bun.lock",
    "eslint.config.mjs",
    "render-play.yaml",
    "render.yaml",
    "scripts/ci_scope.py",
    "scripts/ci_staging.py",
    ".github/workflows/tauri.yml",
}
MOBILE_EMULATOR_PREFIXES = (
    "apps/play/",
    "packages/",
    ".github/actions/setup-spellwake/",
)

DESKTOP_PACKAGE_EXACT = {
    "package.json",
    "bun.lock",
    "eslint.config.mjs",
    "rust-toolchain.toml",
    "scripts/ci_scope.py",
    "scripts/ci_version.py",
    "scripts/ci_production.py",
    ".github/workflows/tauri.yml",
}
DESKTOP_PACKAGE_PREFIXES = (
    "apps/play/",
    "apps/site/",
    "packages/",
    "src-tauri/",
    ".github/actions/setup-spellwake/",
)


def _matches(paths: list[str], exact: set[str], prefixes: tuple[str, ...]) -> bool:
    for path in paths:
        if not path:
            continue
        if path in exact or any(path.startswith(prefix) for prefix in prefixes):
            return True
    return False


def _matches_script_ts(paths: list[str]) -> bool:
    for path in paths:
        if path.startswith("scripts/") and (path.endswith(".ts") or path.endswith(".mts")):
            return True
    return False


def detect_changed_files(
    base_ref: str = "HEAD^1",
    run=subprocess.check_output,
    *,
    target_ref: str = "HEAD",
) -> list[str] | None:
    """Return NUL-delimited changed files (without rename folding or CR normalization) between base_ref and target_ref."""
    try:
        raw = run(
            ["git", "diff", "-z", "--no-renames", "--name-only", base_ref, target_ref],
            timeout=30,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if isinstance(raw, str):
        raw_bytes = raw.encode("utf-8", errors="surrogateescape")
    else:
        raw_bytes = bytes(raw)
    return [os.fsdecode(entry) for entry in raw_bytes.split(b"\0") if entry]


def detect_pr_changed_files(run=subprocess.check_output) -> list[str] | None:
    """Return NUL-delimited changed files (without rename folding or CR normalization) for the PR merge commit."""
    return detect_changed_files("HEAD^1", run=run)


def _is_benchmark_pack_json(path: str) -> bool:
    return path.startswith(BENCHMARK_JSON_PREFIX) and path.endswith(BENCHMARK_JSON_SUFFIX)


def _expected_benchmark_id(rel_path: str) -> str | None:
    if not _is_benchmark_pack_json(rel_path):
        return None
    rest = rel_path[len(BENCHMARK_JSON_PREFIX) : -len(BENCHMARK_JSON_SUFFIX)]
    if not BENCHMARK_ID_RE.fullmatch(rest):
        return None
    return rest


def _compute_benchmark_mode(
    changed_files: list[str],
    rust_workspace: bool,
    repo_root: Path,
) -> tuple[str, str]:
    if not rust_workspace:
        return "none", ""
    rust_touched = [
        path
        for path in changed_files
        if path and _matches([path], RUST_WORKSPACE_EXACT, RUST_WORKSPACE_PREFIXES)
    ]
    if not rust_touched or not all(_is_benchmark_pack_json(p) for p in rust_touched):
        return "full", ""

    pack_ids: set[str] = set()
    for rel in rust_touched:
        expected_id = _expected_benchmark_id(rel)
        if expected_id is None:
            return "full", ""
        full_path = repo_root / rel
        if not full_path.is_file():
            # Deleted or missing pack: fail closed to full sharded benchmark suite.
            return "full", ""
        try:
            doc = json.loads(full_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return "full", ""
        bench_id = doc.get("id") if isinstance(doc, dict) else None
        if (
            not isinstance(bench_id, str)
            or not BENCHMARK_ID_RE.fullmatch(bench_id)
            or bench_id != expected_id
        ):
            # Malformed, untrusted, or path-mismatched ID: fail closed to full mode.
            return "full", ""
        pack_ids.add(bench_id)
    if not pack_ids:
        return "full", ""
    return "targeted", ",".join(sorted(pack_ids))


def _mobile_emulators_affected(changed_files: list[str] | None) -> bool:
    """Fail closed when changed files relative to main cannot be determined."""
    if changed_files is None:
        return True
    return _matches(changed_files, MOBILE_EMULATOR_EXACT, MOBILE_EMULATOR_PREFIXES)


def desktop_packages_affected(changed_files: list[str] | None) -> bool:
    """Fail closed when changed files relative to main cannot be determined."""
    if changed_files is None:
        return True
    return (
        _matches(changed_files, DESKTOP_PACKAGE_EXACT, DESKTOP_PACKAGE_PREFIXES)
        or _matches_script_ts(changed_files)
    )


def compute_scope(
    env: dict[str, str],
    changed_files: list[str] | None = None,
    *,
    repo_root: Path = REPO_ROOT,
    staging_mobile_verified: bool = False,
) -> dict[str, bool | str]:
    event = env.get("GITHUB_EVENT_NAME", "")
    base_ref = env.get("GITHUB_BASE_REF", "")
    ref = env.get("GITHUB_REF", "")
    is_dev_pr = event == "pull_request" and base_ref == "dev"
    is_promotion_pr = event == "pull_request" and base_ref in ("staging", "main")
    full = not is_dev_pr

    if is_promotion_pr:
        # Promotion PRs run full Rust, API, domain health, and Linux web/PWA qualification,
        # while deferring 4-OS desktop bundling and real mobile emulators to the protected
        # staging and main push runs (avoiding 4x redundant macOS/emulator builds per release).
        return {
            "full": True,
            "rust_workspace": True,
            "rust_reference": True,
            "rust_release_build": True,
            "benchmark_mode": "full",
            "targeted_benchmark_ids": "",
            "api_contracts": True,
            "api_application": True,
            "api_linux_release": True,
            "web_validate": True,
            "tauri_native_check": base_ref == "staging",
            "desktop_packages": False,
            "mobile_emulators": False,
        }

    if full:
        is_release_push = event == "push" and ref in ("refs/heads/staging", "refs/heads/main")
        if is_release_push:
            desktop_packages = desktop_packages_affected(changed_files)
            mobile_emulators = (
                False
                if (ref == "refs/heads/main" and staging_mobile_verified)
                else _mobile_emulators_affected(changed_files)
            )
        else:
            desktop_packages = True
            mobile_emulators = True
        return {
            "full": True,
            "rust_workspace": True,
            "rust_reference": True,
            "rust_release_build": True,
            "benchmark_mode": "full",
            "targeted_benchmark_ids": "",
            "api_contracts": True,
            "api_application": True,
            "api_linux_release": True,
            "web_validate": True,
            "tauri_native_check": False,
            "desktop_packages": desktop_packages,
            "mobile_emulators": mobile_emulators,
        }

    # Fail closed if changed files could not be determined for a dev PR,
    # while still keeping heavy release packaging/emulators deferred to staging/main.
    if changed_files is None:
        return {
            "full": False,
            "rust_workspace": True,
            "rust_reference": True,
            "rust_release_build": False,
            "benchmark_mode": "full",
            "targeted_benchmark_ids": "",
            "api_contracts": True,
            "api_application": True,
            "api_linux_release": False,
            "web_validate": True,
            "tauri_native_check": True,
            "desktop_packages": False,
            "mobile_emulators": False,
        }

    rust_workspace = _matches(changed_files, RUST_WORKSPACE_EXACT, RUST_WORKSPACE_PREFIXES)
    benchmark_mode, targeted_benchmark_ids = _compute_benchmark_mode(
        changed_files, rust_workspace, repo_root
    )

    return {
        "full": False,
        "rust_workspace": rust_workspace,
        "rust_reference": _matches(changed_files, RUST_REFERENCE_EXACT, RUST_REFERENCE_PREFIXES),
        "rust_release_build": False,
        "benchmark_mode": benchmark_mode,
        "targeted_benchmark_ids": targeted_benchmark_ids,
        "api_contracts": _matches(changed_files, API_CONTRACTS_EXACT, API_CONTRACTS_PREFIXES),
        "api_application": _matches(changed_files, API_APPLICATION_EXACT, API_APPLICATION_PREFIXES),
        "api_linux_release": False,
        "web_validate": (
            _matches(changed_files, WEB_VALIDATE_EXACT, WEB_VALIDATE_PREFIXES)
            or _matches_script_ts(changed_files)
        ),
        "tauri_native_check": _matches(changed_files, TAURI_NATIVE_EXACT, TAURI_NATIVE_PREFIXES),
        "desktop_packages": False,
        "mobile_emulators": False,
    }


def _check_staging_mobile_evidence(env: dict[str, str]) -> int | None:
    """Return the verified staging tauri.yml run ID on main push attempt 1, or None."""
    if (
        env.get("GITHUB_EVENT_NAME") != "push"
        or env.get("GITHUB_REF") != "refs/heads/main"
        or env.get("GITHUB_RUN_ATTEMPT") != "1"
        or env.get("GITHUB_REPOSITORY", "").lower() != "spellwake/spellwake"
        or not env.get("GH_TOKEN")
    ):
        return None
    try:
        import ci_staging

        tree = ci_staging.output("git", "rev-parse", "HEAD^{tree}")
        return ci_staging.mobile_emulators_verified(env["GITHUB_REPOSITORY"], tree)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        return None


def main() -> int:
    env = dict(os.environ)
    event = env.get("GITHUB_EVENT_NAME", "")
    base_ref = env.get("GITHUB_BASE_REF", "")
    ref = env.get("GITHUB_REF", "")
    is_dev_pr = event == "pull_request" and base_ref == "dev"
    is_staging_push = event == "push" and ref == "refs/heads/staging"
    is_main_push = event == "push" and ref == "refs/heads/main"

    if is_dev_pr or is_main_push:
        changed_files = detect_changed_files("HEAD^1")
    elif is_staging_push:
        # Compare exact tree against origin/main when fetched by the workflow; fail closed if absent.
        changed_files = detect_changed_files("refs/remotes/origin/main")
    else:
        changed_files = None

    staging_mobile_run = _check_staging_mobile_evidence(env) if is_main_push else None
    scope = compute_scope(
        env,
        changed_files,
        staging_mobile_verified=staging_mobile_run is not None,
    )

    output_path = env.get("GITHUB_OUTPUT")
    if output_path:
        with open(output_path, "a", encoding="utf-8") as handle:
            for key, value in scope.items():
                if isinstance(value, bool):
                    serialized = "true" if value else "false"
                else:
                    serialized = str(value)
                    if "\n" in serialized or "\r" in serialized:
                        raise ValueError(f"Refusing to emit multiline GITHUB_OUTPUT for {key!r}")
                handle.write(f"{key}={serialized}\n")

    mode = "full qualification" if scope["full"] else "fast PR -> dev gate"
    enabled = [k for k, v in scope.items() if isinstance(v, bool) and v and k != "full"]
    bench_mode = scope.get("benchmark_mode", "none")
    summary_line = (
        f"CI scope: **{mode}** | benchmark_mode: `{bench_mode}` | "
        f"enabled: {', '.join(enabled) if enabled else 'none (unaffected)'}"
    )
    print(summary_line)
    notes: list[str] = []
    if is_dev_pr and changed_files is None:
        notes.append("Warning: could not compute PR diff against HEAD^1; failing closed for fast-tier checks.")
    if staging_mobile_run is not None:
        notes.append(f"Reused verified mobile emulator results from staging run {staging_mobile_run}.")
    for note in notes:
        print(note)
    summary_path = env.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as handle:
            handle.write(summary_line + "\n")
            for note in notes:
                handle.write(note + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
