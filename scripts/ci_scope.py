"""Compute path-aware CI job scopes: fast targeted checks for PRs into dev,
full qualification for staging, main, and manual dispatches."""

from __future__ import annotations

import os
import subprocess
import sys


RUST_WORKSPACE_EXACT = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "scripts/rules_benchmarks.py",
    "scripts/reported_card_benchmarks.py",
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


def _matches(paths: list[str], exact: set[str], prefixes: tuple[str, ...]) -> bool:
    for raw in paths:
        path = raw.strip().replace("\\", "/")
        if not path:
            continue
        if path in exact or any(path.startswith(prefix) for prefix in prefixes):
            return True
    return False


def _matches_script_ts(paths: list[str]) -> bool:
    for raw in paths:
        path = raw.strip().replace("\\", "/")
        if path.startswith("scripts/") and (path.endswith(".ts") or path.endswith(".mts")):
            return True
    return False


def detect_pr_changed_files(run=subprocess.check_output) -> list[str] | None:
    """Return changed files for the current pull_request merge commit, or None to fail closed."""
    try:
        out = run(["git", "diff", "--name-only", "HEAD^1", "HEAD"], text=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        return None
    return [line.strip() for line in out.splitlines() if line.strip()]


def compute_scope(env: dict[str, str], changed_files: list[str] | None = None) -> dict[str, bool]:
    event = env.get("GITHUB_EVENT_NAME", "")
    base_ref = env.get("GITHUB_BASE_REF", "")
    is_dev_pr = event == "pull_request" and base_ref == "dev"
    full = not is_dev_pr

    if full:
        return {
            "full": True,
            "rust_workspace": True,
            "rust_reference": True,
            "rust_release_build": True,
            "api_contracts": True,
            "api_application": True,
            "api_linux_release": True,
            "web_validate": True,
            "tauri_native_check": False,
            "desktop_packages": True,
            "mobile_emulators": True,
        }

    # Fail closed if changed files could not be determined for a dev PR,
    # while still keeping heavy release packaging/emulators deferred to staging/main.
    if changed_files is None:
        return {
            "full": False,
            "rust_workspace": True,
            "rust_reference": True,
            "rust_release_build": False,
            "api_contracts": True,
            "api_application": True,
            "api_linux_release": False,
            "web_validate": True,
            "tauri_native_check": True,
            "desktop_packages": False,
            "mobile_emulators": False,
        }

    return {
        "full": False,
        "rust_workspace": _matches(changed_files, RUST_WORKSPACE_EXACT, RUST_WORKSPACE_PREFIXES),
        "rust_reference": _matches(changed_files, RUST_REFERENCE_EXACT, RUST_REFERENCE_PREFIXES),
        "rust_release_build": False,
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


def main() -> int:
    env = dict(os.environ)
    is_dev_pr = env.get("GITHUB_EVENT_NAME") == "pull_request" and env.get("GITHUB_BASE_REF") == "dev"
    changed_files = detect_pr_changed_files() if is_dev_pr else None
    scope = compute_scope(env, changed_files)

    output_path = env.get("GITHUB_OUTPUT")
    if output_path:
        with open(output_path, "a", encoding="utf-8") as handle:
            for key, value in scope.items():
                handle.write(f"{key}={'true' if value else 'false'}\n")

    mode = "full qualification" if scope["full"] else "fast PR -> dev gate"
    enabled = [k for k, v in scope.items() if v and k != "full"]
    summary_line = f"CI scope: **{mode}** | enabled: {', '.join(enabled) if enabled else 'none (unaffected)'}"
    print(summary_line)
    if is_dev_pr and changed_files is None:
        print("Warning: could not compute PR diff against HEAD^1; failing closed for fast-tier checks.")
    summary_path = env.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as handle:
            handle.write(summary_line + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
