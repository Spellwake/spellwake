"""Deploy a prebuilt Fly.io image while preserving operator-mounted raw machine files.

`flyctl deploy --config <fly.toml>` replaces each machine's `config.files` list with only
the `[[files]]` entries declared in `fly.toml`. When production runtime manifests (such as
dynamic admission or Commander release seed manifests) are mounted via `raw_value` on live
machines rather than secret-backed `[[files]]`, a plain `flyctl deploy` wipes them and
causes the application binary to fail startup configuration checks.

This helper inspects the current machines for the target Fly app, extracts any `raw_value`
files whose `guest_path` is not already declared in `fly.toml`, materializes them in an
ephemeral directory, and forwards them to `flyctl deploy` via `--file-local`.
"""

from __future__ import annotations

import argparse
import base64
import binascii
import hashlib
import http.client
import json
import os
import posixpath
import subprocess
import sys
import tempfile
import time
import tomllib
import uuid
from pathlib import Path
from typing import Any


def configured_guest_paths(config_path: Path) -> set[str]:
    """Return all `guest_path` values declared under `[[files]]` in `fly.toml`."""
    data = tomllib.loads(config_path.read_text(encoding="utf-8"))
    files = data.get("files", [])
    if not isinstance(files, list):
        return set()
    paths: set[str] = set()
    for entry in files:
        if isinstance(entry, dict):
            guest_path = entry.get("guest_path")
            if isinstance(guest_path, str) and guest_path.strip():
                paths.add(guest_path.strip())
    return paths


def validate_guest_path(guest_path: str) -> str:
    """Validate that a Fly machine `guest_path` is a safe absolute POSIX path."""
    if not isinstance(guest_path, str) or not guest_path.startswith("/"):
        raise ValueError(f"invalid guest_path (must be absolute): {guest_path!r}")
    if "=" in guest_path or any(ord(ch) < 32 or ord(ch) == 127 for ch in guest_path):
        raise ValueError(f"invalid guest_path (disallowed character): {guest_path!r}")
    parts = [part for part in guest_path.split("/") if part]
    if not parts or any(part in (".", "..") for part in parts):
        raise ValueError(f"invalid guest_path (unsafe segment): {guest_path!r}")
    normalized = posixpath.normpath(guest_path)
    if normalized != guest_path:
        raise ValueError(f"invalid guest_path (non-canonical): {guest_path!r}")
    return guest_path


def _machine_sort_key(machine: dict[str, Any]) -> tuple[int, int, str, str]:
    config = machine.get("config")
    metadata = config.get("metadata") if isinstance(config, dict) else None
    group = metadata.get("fly_process_group") if isinstance(metadata, dict) else None
    is_app_group = 1 if (group in (None, "", "app")) else 0
    is_started = 1 if machine.get("state") == "started" else 0
    updated_at = str(machine.get("updated_at") or "")
    machine_id = str(machine.get("id") or "")
    return (is_app_group, is_started, updated_at, machine_id)


def select_preserved_raw_files(
    machines: list[dict[str, Any]],
    configured_paths: set[str],
) -> list[tuple[str, bytes]]:
    """Collect decoded `(guest_path, bytes)` entries for live `raw_value` machine files."""
    if not isinstance(machines, list):
        raise ValueError("machine list payload must be a JSON array")

    ordered = sorted(
        (m for m in machines if isinstance(m, dict)),
        key=_machine_sort_key,
        reverse=True,
    )
    selected: dict[str, bytes] = {}
    for machine in ordered:
        config = machine.get("config")
        if not isinstance(config, dict):
            continue
        files = config.get("files")
        if not isinstance(files, list):
            continue
        for entry in files:
            if not isinstance(entry, dict):
                continue
            raw_value = entry.get("raw_value")
            if not isinstance(raw_value, str) or not raw_value:
                continue
            guest_path = validate_guest_path(entry.get("guest_path", ""))
            if guest_path in configured_paths or guest_path in selected:
                continue
            try:
                decoded = base64.b64decode(raw_value, validate=True)
            except (binascii.Error, ValueError) as exc:
                raise ValueError(f"invalid base64 raw_value for {guest_path}") from exc
            selected[guest_path] = decoded

    return sorted(selected.items(), key=lambda item: item[0])


def materialize_preserved_files(
    entries: list[tuple[str, bytes]],
    temp_dir: Path,
) -> list[tuple[str, Path]]:
    """Write preserved raw files into `temp_dir` and return `(guest_path, local_path)` pairs."""
    materialized: list[tuple[str, Path]] = []
    for index, (guest_path, payload) in enumerate(entries):
        digest = hashlib.sha256(payload).hexdigest()[:12]
        basename = posixpath.basename(guest_path)
        safe_name = "".join(ch if ch.isalnum() or ch in (".", "-", "_") else "_" for ch in basename)
        local_path = temp_dir / f"{index:02d}-{digest}-{safe_name}"
        local_path.write_bytes(payload)
        try:
            os.chmod(local_path, 0o600)
        except OSError:
            pass
        materialized.append((guest_path, local_path))
    return materialized


def build_deploy_command(
    *,
    app: str,
    config_path: Path,
    image_ref: str,
    strategy: str,
    wait_timeout: int,
    preserved_files: list[tuple[str, Path]],
) -> list[str]:
    """Build the `flyctl deploy` argv preserving all runtime raw files."""
    cmd = [
        "flyctl",
        "deploy",
        "--app",
        app,
        "--config",
        str(config_path),
        "--image",
        image_ref,
        "--strategy",
        strategy,
        "--wait-timeout",
        str(wait_timeout),
        "--yes",
    ]
    for guest_path, local_path in preserved_files:
        cmd.extend(["--file-local", f"{guest_path}={local_path}"])
    return cmd


def list_machines(app: str) -> list[dict[str, Any]]:
    """Query Fly.io for the app's current machines."""
    output = subprocess.check_output(
        ["flyctl", "machine", "list", "--app", app, "--json"],
        text=True,
        timeout=60,
    )
    payload = json.loads(output)
    if not isinstance(payload, list):
        raise ValueError("flyctl machine list --json did not return a JSON array")
    return payload


def handoff_ready(machines: list[dict[str, Any]], deployment: str) -> bool:
    """No retired writer may still be running, suspended, or able to restart."""
    current = [m for m in machines if m.get("state") != "destroyed"]
    return any(m.get("state") == "started" for m in current) and all(
        m.get("state") in {"started", "stopped", "suspended"}
        and ((m.get("config") or {}).get("env") or {}).get("SPELLWAKE_RAM_HANDOFF_ID") == deployment
        for m in current
    )


def confirm_ram_handoff(deployment: str, secret: str) -> None:
    """Only acknowledge this generation after Fly has retired every old machine."""
    for attempt in range(30):
        if handoff_ready(list_machines("spellwake-api"), deployment):
            # Never follow a redirect with the reconciliation credential.
            connection = http.client.HTTPSConnection("spellwake-api.fly.dev", timeout=10)
            try:
                connection.request(
                    "POST",
                    f"/v1/internal/ram-handoff/{deployment}",
                    body=b"",
                    headers={"x-spellwake-reconcile": secret},
                )
                response = connection.getresponse()
                if response.status == 200:
                    result = json.loads(response.read(4096))
                    if result.get("status") == "success" and result.get("data", {}).get("deployment") == deployment:
                        return
            except (OSError, http.client.HTTPException, ValueError):
                pass  # POST is idempotent, including a lost success response.
            finally:
                connection.close()
        if attempt < 29:
            time.sleep(2)
    raise RuntimeError("RAM handoff was not confirmed, new writers and clock workers remain fenced")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Deploy a prebuilt Fly.io image while preserving live raw_value files."
    )
    parser.add_argument("--app", required=True, help="Fly.io app name")
    parser.add_argument("--config", required=True, type=Path, help="Path to fly.toml")
    parser.add_argument("--image", required=True, help="Prebuilt Docker image reference")
    parser.add_argument(
        "--strategy", help="Fly deploy strategy (default: bluegreen for spellwake-api, rolling elsewhere)"
    )
    parser.add_argument("--wait-timeout", type=int, default=300, help="Fly deploy wait timeout (s)")
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Inspect live machines and print the deploy command without running flyctl deploy",
    )
    args = parser.parse_args(argv)

    deployment = str(uuid.uuid4()) if args.app == "spellwake-api" else None
    secret = os.environ.pop("SPELLWAKE_RECONCILE_SECRET", "")
    if deployment and not args.dry_run and not secret:
        parser.error("SPELLWAKE_RECONCILE_SECRET is required for the production RAM handoff")
    configured = configured_guest_paths(args.config)
    machines = list_machines(args.app)
    preserved = select_preserved_raw_files(machines, configured)

    if preserved:
        print(
            f"Preserving {len(preserved)} live Fly machine file(s) not declared in {args.config}:",
            file=sys.stderr,
        )
        for guest_path, payload in preserved:
            digest = hashlib.sha256(payload).hexdigest()[:12]
            print(f"  - {guest_path} ({len(payload)} bytes, sha256:{digest})", file=sys.stderr)
    else:
        print(
            f"No extra live raw_value machine files to preserve outside {args.config}.",
            file=sys.stderr,
        )

    with tempfile.TemporaryDirectory(prefix="fly-preserved-files-") as tmp:
        materialized = materialize_preserved_files(preserved, Path(tmp))
        cmd = build_deploy_command(
            app=args.app,
            config_path=args.config,
            image_ref=args.image,
            # Production scales down to one live machine. A rolling deploy
            # takes that machine offline before its replacement is healthy.
            strategy=args.strategy or ("bluegreen" if args.app == "spellwake-api" else "rolling"),
            wait_timeout=args.wait_timeout,
            preserved_files=materialized,
        )
        if deployment:
            cmd.extend(["--env", f"SPELLWAKE_RAM_HANDOFF_ID={deployment}"])
        if args.dry_run:
            print("DRY RUN:", json.dumps(cmd))
            return 0
        completed = subprocess.run(cmd, check=False)
        if deployment and completed.returncode == 0:
            confirm_ram_handoff(deployment, secret)
        return completed.returncode


if __name__ == "__main__":
    raise SystemExit(main())
