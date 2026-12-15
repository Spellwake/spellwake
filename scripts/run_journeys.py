#!/usr/bin/env python3
"""Run Spellwake Full-System Black-Box Journeys and emit honest README badges.

Each journey tests a wide vertical slice of the real stack (Postgres 17 +
migrations from scratch + Rust application/rules engine + Cloudflare AI Worker
harness + Playwright browser) alongside fast contract steps, asserting concrete
end-to-end outcomes.

Honesty invariants:
1. A step that records zero passing assertions never reports green (degrades to unknown).
2. Credential-gated live journeys (such as the staging canary) degrade honestly to
   `unknown` when hosted credentials are absent.
3. Every SQL journey runs in its own isolated UUID Postgres 17 database cloned from
   a freshly migrated template database created once per run, and all owned databases
   are dropped unconditionally on exit.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
import uuid
from contextlib import contextmanager
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
APP_DIR = ROOT / "services" / "application"
APP_MANIFEST = APP_DIR / "Cargo.toml"
REGISTRY_PATH = ROOT / "tests" / "registry.json"
DB_CONTAINER = "spellwake-application-db"

sys.path.insert(0, str(Path(__file__).resolve().parent))
import badge_svg  # noqa: E402

CARGO_RESULT_RE = re.compile(
    r"test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored;"
)
BUN_PASS_RE = re.compile(r"^\s*(\d+)\s+pass\b", re.MULTILINE)
BUN_FAIL_RE = re.compile(r"^\s*(\d+)\s+fail\b", re.MULTILINE)
JOURNEY_PASS_RE = re.compile(r"^(?:NOTICE:\s+)?JOURNEY_PASS:", re.MULTILINE)
JOURNEY_FAIL_RE = re.compile(r"^(?:NOTICE:\s+)?JOURNEY_FAIL:", re.MULTILINE)
DEFAULT_STEP_TIMEOUT_SECS = 600


@dataclass(frozen=True)
class JourneyStep:
    kind: str  # "postgres_sql" | "cargo" | "bun" | "playwright" | "python"
    label: str
    path: str | None = None
    args: tuple[str, ...] = ()
    cwd: Path = ROOT
    env_extra: dict[str, str] = field(default_factory=dict)
    expected_min_passes: int = 1


@dataclass(frozen=True)
class JourneySpec:
    slug: str
    label: str
    summary: str
    steps: tuple[JourneyStep, ...]
    hosted_credentials: tuple[str, ...] = ()
    requires_browser: bool = False
    requires_db: bool = False
    live_only: bool = False


def _resolve_cargo_bin() -> list[str]:
    """Use pinned gnullvm toolchain on Windows when MSVC link.exe is unavailable."""
    if os.name == "nt" and shutil.which("link.exe") is None:
        return ["cargo", "+1.99.1-x86_64-pc-windows-gnullvm"]
    return ["cargo"]


def _resolve_placeholder(value: str) -> str:
    return (
        value.replace("{ROOT}", str(ROOT))
        .replace("{APP_MANIFEST}", str(APP_MANIFEST))
        .replace("{PYTHON}", sys.executable)
    )


def load_journeys_from_registry(
    registry_path: Path = REGISTRY_PATH,
    repo_root: Path = ROOT,
) -> tuple[JourneySpec, ...]:
    registry = json.loads(registry_path.read_text(encoding="utf-8"))
    specs: list[JourneySpec] = []
    for entry in registry.get("journeys", []):
        manifest_path = repo_root / entry["journeyPath"]
        raw = json.loads(manifest_path.read_text(encoding="utf-8"))
        steps: list[JourneyStep] = []
        for s in raw.get("steps", []):
            cwd_raw = s.get("cwd", ".")
            cwd = repo_root if cwd_raw in ("", ".") else (repo_root / cwd_raw)
            steps.append(
                JourneyStep(
                    kind=str(s["kind"]),
                    label=str(s["label"]),
                    path=s.get("path"),
                    args=tuple(_resolve_placeholder(str(a)) for a in s.get("args", [])),
                    cwd=cwd,
                    env_extra={
                        str(k): _resolve_placeholder(str(v))
                        for k, v in (s.get("envExtra") or {}).items()
                    },
                    expected_min_passes=max(1, int(s.get("expectedMinPasses", 1))),
                )
            )
        specs.append(
            JourneySpec(
                slug=str(raw["slug"]),
                label=str(raw["label"]),
                summary=str(raw.get("summary", "")),
                steps=tuple(steps),
                hosted_credentials=tuple(str(c) for c in raw.get("hostedCredentials", [])),
                requires_browser=any(st.kind == "playwright" for st in steps)
                or bool(raw.get("requiresBrowser", False)),
                requires_db=any(st.kind == "postgres_sql" for st in steps)
                or bool(raw.get("requiresDb", False)),
                live_only=bool(raw.get("liveOnly", False)),
            )
        )
    return tuple(specs)


def postgres_container_ready() -> bool:
    try:
        out = subprocess.check_output(
            ["docker", "inspect", DB_CONTAINER],
            stderr=subprocess.DEVNULL,
            text=True,
        )
        info = json.loads(out)[0]
        image = str(info["Config"]["Image"])
        return (
            ("postgres:17" in image)
            and bool(info["State"]["Running"])
        )
    except (subprocess.CalledProcessError, FileNotFoundError, json.JSONDecodeError, KeyError, IndexError):
        return False


@contextmanager
def migrated_template_db():
    """Bootstrap one fresh Postgres 17 template database with all migrations."""
    template_db = f"sw_journey_tpl_{uuid.uuid4().hex[:10]}"
    docker = ["docker", "exec", "-i", DB_CONTAINER]
    subprocess.run(
        ["docker", "exec", DB_CONTAINER, "createdb", "-U", "postgres", template_db],
        check=True,
    )
    try:
        psql = docker + [
            "psql",
            "-U",
            "postgres",
            "-d",
            template_db,
            "-v",
            "ON_ERROR_STOP=1",
            "--quiet",
        ]
        bootstrap = (APP_DIR / "tests" / "bootstrap.sql").read_bytes().replace(b"\r\n", b"\n")
        subprocess.run(psql, input=bootstrap, check=True, capture_output=True)
        for mig in sorted((APP_DIR / "supabase" / "migrations").glob("*.sql")):
            res = subprocess.run(
                psql,
                input=mig.read_bytes().replace(b"\r\n", b"\n"),
                capture_output=True,
            )
            if res.returncode != 0:
                raise RuntimeError(
                    f"Migration {mig.name} failed during journey template bootstrap:\n"
                    f"{res.stderr.decode('utf-8', errors='replace')}"
                )
        yield template_db
    finally:
        subprocess.run(
            ["docker", "exec", DB_CONTAINER, "dropdb", "--force", "-U", "postgres", template_db],
            check=False,
            capture_output=True,
        )


def run_sql_journey_step(step: JourneyStep, template_db: str) -> dict[str, Any]:
    assert step.path is not None, f"postgres_sql step {step.label} missing path"
    sql_file = ROOT / step.path
    sql_bytes = sql_file.read_bytes().replace(b"\r\n", b"\n")
    db_name = f"sw_journey_{uuid.uuid4().hex[:10]}"
    started = time.monotonic()
    subprocess.run(
        [
            "docker",
            "exec",
            DB_CONTAINER,
            "createdb",
            "-U",
            "postgres",
            "-T",
            template_db,
            db_name,
        ],
        check=True,
        capture_output=True,
    )
    try:
        proc = subprocess.run(
            [
                "docker",
                "exec",
                "-i",
                DB_CONTAINER,
                "psql",
                "-U",
                "postgres",
                "-d",
                db_name,
                "-v",
                "ON_ERROR_STOP=1",
            ],
            input=sql_bytes,
            capture_output=True,
            check=False,
        )
    finally:
        subprocess.run(
            ["docker", "exec", DB_CONTAINER, "dropdb", "--force", "-U", "postgres", db_name],
            check=False,
            capture_output=True,
        )
    elapsed_ms = int((time.monotonic() - started) * 1000)
    combined = (
        (proc.stdout or b"").decode("utf-8", errors="replace")
        + "\n"
        + (proc.stderr or b"").decode("utf-8", errors="replace")
    )
    passed = len(JOURNEY_PASS_RE.findall(combined))
    failed = len(JOURNEY_FAIL_RE.findall(combined))
    if proc.returncode != 0 or failed > 0:
        status = "failing"
    elif passed == 0:
        status = "unknown"
    elif passed < step.expected_min_passes:
        status = "failing"
    else:
        status = "passing"
    tail = [line for line in combined.splitlines() if line.strip()][-12:]
    return {
        "kind": step.kind,
        "label": step.label,
        "status": status,
        "exitCode": proc.returncode,
        "passed": passed,
        "failed": failed,
        "elapsedMs": elapsed_ms,
        "outputTail": tail,
    }


def parse_step_counts(kind: str, output: str) -> tuple[int, int]:
    if kind == "cargo":
        passed = sum(int(m.group(2)) for m in CARGO_RESULT_RE.finditer(output))
        failed = sum(int(m.group(3)) for m in CARGO_RESULT_RE.finditer(output))
        return passed, failed
    if kind in ("bun", "playwright"):
        p_bun = sum(int(m.group(1)) for m in BUN_PASS_RE.finditer(output))
        f_bun = sum(int(m.group(1)) for m in BUN_FAIL_RE.finditer(output))
        p_j = len(JOURNEY_PASS_RE.findall(output))
        f_j = len(JOURNEY_FAIL_RE.findall(output))
        return max(p_bun, p_j), max(f_bun, f_j)
    if kind == "python":
        return len(JOURNEY_PASS_RE.findall(output)), len(JOURNEY_FAIL_RE.findall(output))
    return 0, 0


def run_command_step(step: JourneyStep) -> dict[str, Any]:
    env = os.environ.copy()
    env.setdefault("CARGO_TARGET_DIR", str(APP_DIR / "target"))
    if os.name == "nt":
        env.setdefault("CARGO_PROFILE_TEST_DEBUG", "0")
    env.update(step.env_extra)

    args = list(step.args)
    if step.kind == "cargo" and args and args[0] == "cargo":
        args = _resolve_cargo_bin() + args[1:]

    started = time.monotonic()
    try:
        proc = subprocess.run(
            args,
            cwd=step.cwd,
            env=env,
            capture_output=True,
            text=True,
            timeout=DEFAULT_STEP_TIMEOUT_SECS,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        elapsed_ms = int((time.monotonic() - started) * 1000)
        return {
            "kind": step.kind,
            "label": step.label,
            "status": "failing",
            "exitCode": 124,
            "passed": 0,
            "failed": 1,
            "elapsedMs": elapsed_ms,
            "outputTail": [f"Timed out after {DEFAULT_STEP_TIMEOUT_SECS}s: {exc}"],
        }
    except FileNotFoundError as exc:
        elapsed_ms = int((time.monotonic() - started) * 1000)
        return {
            "kind": step.kind,
            "label": step.label,
            "status": "failing",
            "exitCode": 127,
            "passed": 0,
            "failed": 1,
            "elapsedMs": elapsed_ms,
            "outputTail": [f"Command not found: {exc}"],
        }
    elapsed_ms = int((time.monotonic() - started) * 1000)
    combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
    passed, failed = parse_step_counts(step.kind, combined)
    if proc.returncode != 0 or failed > 0:
        status = "failing"
    elif passed == 0:
        status = "unknown"
    elif passed < step.expected_min_passes:
        status = "failing"
    else:
        status = "passing"
    tail = [line for line in combined.splitlines() if line.strip()][-12:]
    return {
        "kind": step.kind,
        "label": step.label,
        "status": status,
        "exitCode": proc.returncode,
        "passed": passed,
        "failed": failed,
        "elapsedMs": elapsed_ms,
        "outputTail": tail,
    }


def evaluate_journey(
    spec: JourneySpec,
    *,
    template_db: str | None,
    run_browser: bool,
    run_live: bool,
) -> dict[str, Any]:
    if spec.live_only:
        missing_creds = [c for c in spec.hosted_credentials if not os.environ.get(c, "").strip()]
        if not run_live or missing_creds:
            return {
                "slug": spec.slug,
                "label": spec.label,
                "summary": spec.summary,
                "status": "unknown",
                "badge": {
                    "label": "",
                    "message": "unknown · live creds",
                    "color": "lightgrey",
                    "ariaLabel": f"{spec.label}: unknown (requires hosted staging credentials)",
                },
                "passedChecks": 0,
                "failedChecks": 0,
                "missingCredentials": missing_creds,
                "steps": [],
            }

    if spec.requires_db and template_db is None:
        return {
            "slug": spec.slug,
            "label": spec.label,
            "summary": spec.summary,
            "status": "unknown",
            "badge": {
                "label": "",
                "message": "unknown · no db",
                "color": "lightgrey",
                "ariaLabel": f"{spec.label}: unknown (isolated Postgres 17 container not running)",
            },
            "passedChecks": 0,
            "failedChecks": 0,
            "steps": [],
        }

    if spec.requires_browser and not run_browser:
        return {
            "slug": spec.slug,
            "label": spec.label,
            "summary": spec.summary,
            "status": "unknown",
            "badge": {
                "label": "",
                "message": "skipped · browser",
                "color": "lightgrey",
                "ariaLabel": f"{spec.label}: skipped (pass --include-browser to run)",
            },
            "passedChecks": 0,
            "failedChecks": 0,
            "steps": [],
        }

    step_results: list[dict[str, Any]] = []
    for step in spec.steps:
        print(f"[{spec.slug}] Running {step.label}...", file=sys.stderr, flush=True)
        if step.kind == "postgres_sql":
            assert template_db is not None
            res = run_sql_journey_step(step, template_db)
        else:
            res = run_command_step(step)
        print(
            f"[{spec.slug}] {step.label}: {res['status']} "
            f"(passed={res['passed']}, failed={res['failed']}, {res['elapsedMs'] / 1000:.1f}s)",
            file=sys.stderr,
            flush=True,
        )
        step_results.append(res)

    total_passed = sum(r["passed"] for r in step_results)
    total_failed = sum(r["failed"] for r in step_results)
    any_failing = any(r["status"] == "failing" for r in step_results)
    any_unknown = any(r["status"] == "unknown" for r in step_results)

    if any_failing:
        status = "failing"
        msg = f"fail · {total_failed}" if total_failed > 0 else "fail · error"
        color = "red"
    elif not step_results or total_passed == 0 or any_unknown:
        status = "unknown"
        msg = "unknown"
        color = "lightgrey"
    else:
        status = "passing"
        msg = f"pass · {total_passed}"
        color = "green"

    return {
        "slug": spec.slug,
        "label": spec.label,
        "summary": spec.summary,
        "status": status,
        "badge": {
            "label": "",
            "message": msg,
            "color": color,
            "ariaLabel": f"{spec.label}: {msg}",
        },
        "passedChecks": total_passed,
        "failedChecks": total_failed,
        "steps": step_results,
    }


def write_journey_badges(report: dict[str, Any], badges_dir: Path) -> dict[str, Any]:
    endpoints: dict[str, Any] = {}
    for j in report["journeys"]:
        slug = j["slug"]
        b = j["badge"]
        endpoints[f"journey-{slug}"] = badge_svg.write_badge(
            badges_dir,
            f"journey-{slug}",
            b["label"],
            b["message"],
            b["color"],
            is_error=j["status"] == "failing",
            aria_label=b.get("ariaLabel"),
        )
    (badges_dir / "journey-endpoints.json").write_text(
        json.dumps(endpoints, indent=2) + "\n",
        encoding="utf-8",
    )
    return endpoints


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--journey", action="append", help="Run only selected journey slug(s)")
    parser.add_argument("--skip-db", action="store_true", help="Skip Postgres 17 journeys")
    parser.add_argument("--include-browser", action="store_true", help="Run Playwright browser journeys")
    parser.add_argument("--live", action="store_true", help="Run live staging canary if credentials exist")
    parser.add_argument("--output", type=Path, default=None, help="Optional JSON report path")
    parser.add_argument("--badges-dir", type=Path, default=None, help="Optional SVG badge output dir")
    args = parser.parse_args()

    all_journeys = load_journeys_from_registry()
    selected = (
        [j for j in all_journeys if j.slug in set(args.journey)]
        if args.journey
        else list(all_journeys)
    )
    if args.journey and not selected:
        print(f"No journeys matched: {args.journey}", file=sys.stderr)
        return 2

    needs_db = any(j.requires_db and not j.live_only for j in selected) and not args.skip_db
    db_ready = postgres_container_ready() if needs_db else False

    results: list[dict[str, Any]] = []
    if needs_db and db_ready:
        try:
            with migrated_template_db() as tpl:
                for spec in selected:
                    results.append(
                        evaluate_journey(
                            spec,
                            template_db=tpl,
                            run_browser=args.include_browser,
                            run_live=args.live,
                        )
                    )
        except Exception as exc:
            err_msg = str(exc)
            for spec in selected:
                if spec.requires_db and not spec.live_only:
                    results.append(
                        {
                            "slug": spec.slug,
                            "label": spec.label,
                            "summary": spec.summary,
                            "status": "failing",
                            "badge": {
                                "label": "",
                                "message": "fail · db bootstrap",
                                "color": "red",
                                "ariaLabel": f"{spec.label}: fail (database bootstrap error)",
                            },
                            "passedChecks": 0,
                            "failedChecks": 1,
                            "steps": [
                                {
                                    "kind": "postgres_sql",
                                    "label": "Postgres 17 template migration bootstrap",
                                    "status": "failing",
                                    "exitCode": 1,
                                    "passed": 0,
                                    "failed": 1,
                                    "elapsedMs": 0,
                                    "outputTail": [err_msg[-500:]],
                                }
                            ],
                        }
                    )
                else:
                    results.append(
                        evaluate_journey(
                            spec,
                            template_db=None,
                            run_browser=args.include_browser,
                            run_live=args.live,
                        )
                    )
    else:
        for spec in selected:
            results.append(
                evaluate_journey(
                    spec,
                    template_db=None,
                    run_browser=args.include_browser,
                    run_live=args.live,
                )
            )

    report = {
        "schemaVersion": 1,
        "generatedAt": datetime.now(timezone.utc).isoformat(),
        "postgresContainerDetected": db_ready,
        "journeys": results,
    }
    if args.output is not None:
        badge_svg.write_atomic_json(args.output, report)
    if args.badges_dir is not None:
        write_journey_badges(report, args.badges_dir)

    print(json.dumps(report, indent=2))
    return 1 if any(j["status"] == "failing" for j in results) else 0


if __name__ == "__main__":
    raise SystemExit(main())
