"""Unit tests for scripts/ci_fly_deploy.py."""

from __future__ import annotations

import base64
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from ci_fly_deploy import (
    build_deploy_command,
    configured_guest_paths,
    main,
    materialize_preserved_files,
    select_preserved_raw_files,
    validate_guest_path,
)


class FlyDeployPreservationTests(unittest.TestCase):
    @patch("ci_fly_deploy.list_machines", return_value=[])
    @patch("ci_fly_deploy.subprocess.run")
    def test_production_waits_for_new_capacity_before_cutover(self, run, _machines):
        config = Path(__file__).resolve().parent.parent / "services/application/fly.toml"
        run.return_value.returncode = 0
        for app, extra, expected in (
            ("spellwake-api", [], "bluegreen"),
            ("spellwake-test", [], "rolling"),
            ("spellwake-api", ["--strategy", "rolling"], "rolling"),
        ):
            with self.subTest(app=app, extra=extra):
                args = ["--app", app, "--config", str(config), "--image", "example:tested", *extra]
                self.assertEqual(main(args), 0)
                cmd = run.call_args.args[0]
                self.assertEqual(cmd[cmd.index("--strategy") + 1], expected)

    def test_reads_configured_guest_paths_from_repo_fly_toml(self) -> None:
        fly_toml = Path(__file__).resolve().parent.parent / "services" / "application" / "fly.toml"
        paths = configured_guest_paths(fly_toml)
        self.assertIn("/opt/spellwake/runtime/pilot-manifest.json", paths)

    def test_preserves_raw_files_and_skips_configured_secret_files(self) -> None:
        constructed = b'{"schema":"spellwake-admission-manifest-v1","cards":[]}'
        commander = b'{"schema":"spellwake-accepted-commander-v1","cards":[]}'
        machines = [
            {
                "id": "m-new",
                "state": "started",
                "updated_at": "2026-12-20T23:05:00Z",
                "config": {
                    "metadata": {"fly_process_group": "app"},
                    "files": [
                        {
                            "guest_path": "/opt/spellwake/runtime/pilot-manifest.json",
                            "secret_name": "SPELLWAKE_FLY_PILOT_MANIFEST",
                        },
                        {
                            "guest_path": "/opt/spellwake/runtime/constructed-manifest.json",
                            "raw_value": base64.b64encode(constructed).decode("ascii"),
                        },
                        {
                            "guest_path": "/opt/spellwake/runtime/commander-manifest.json",
                            "raw_value": base64.b64encode(commander).decode("ascii"),
                        },
                    ],
                },
            }
        ]
        result = select_preserved_raw_files(
            machines,
            {"/opt/spellwake/runtime/pilot-manifest.json"},
        )
        self.assertEqual(
            result,
            [
                ("/opt/spellwake/runtime/commander-manifest.json", commander),
                ("/opt/spellwake/runtime/constructed-manifest.json", constructed),
            ],
        )

    def test_prefers_started_newest_app_machine_when_multiple_exist(self) -> None:
        old_bytes = b"old"
        new_bytes = b"new"
        machines = [
            {
                "id": "m-old",
                "state": "stopped",
                "updated_at": "2026-12-20T23:10:00Z",
                "config": {
                    "metadata": {"fly_process_group": "app"},
                    "files": [
                        {
                            "guest_path": "/opt/spellwake/runtime/commander-manifest.json",
                            "raw_value": base64.b64encode(old_bytes).decode("ascii"),
                        }
                    ],
                },
            },
            {
                "id": "m-live",
                "state": "started",
                "updated_at": "2026-12-20T23:05:00Z",
                "config": {
                    "metadata": {"fly_process_group": "app"},
                    "files": [
                        {
                            "guest_path": "/opt/spellwake/runtime/commander-manifest.json",
                            "raw_value": base64.b64encode(new_bytes).decode("ascii"),
                        }
                    ],
                },
            },
        ]
        result = select_preserved_raw_files(machines, set())
        self.assertEqual(
            result,
            [("/opt/spellwake/runtime/commander-manifest.json", new_bytes)],
        )

    def test_empty_machines_returns_no_extra_file_flags(self) -> None:
        result = select_preserved_raw_files([], {"/opt/spellwake/runtime/pilot-manifest.json"})
        self.assertEqual(result, [])
        cmd = build_deploy_command(
            app="spellwake-api",
            config_path=Path("services/application/fly.toml"),
            image_ref="registry.fly.io/spellwake-api@sha256:abc",
            strategy="rolling",
            wait_timeout=300,
            preserved_files=[],
        )
        self.assertNotIn("--file-local", cmd)

    def test_rejects_unsafe_guest_paths_and_invalid_base64(self) -> None:
        for bad in ("relative/path.json", "/opt/../etc/passwd", "/opt/a=b.json", "/opt/a\nb.json"):
            with self.assertRaises(ValueError):
                validate_guest_path(bad)
        with self.assertRaises(ValueError):
            select_preserved_raw_files(
                [
                    {
                        "id": "m1",
                        "state": "started",
                        "config": {
                            "files": [
                                {
                                    "guest_path": "/opt/spellwake/runtime/a.json",
                                    "raw_value": "not-valid-base64!!!",
                                }
                            ]
                        },
                    }
                ],
                set(),
            )

    def test_materialize_and_build_command(self) -> None:
        payload = b'{"ok":true}'
        with tempfile.TemporaryDirectory() as tmp:
            materialized = materialize_preserved_files(
                [("/opt/spellwake/runtime/commander-manifest.json", payload)],
                Path(tmp),
            )
            self.assertEqual(len(materialized), 1)
            guest_path, local_path = materialized[0]
            self.assertEqual(guest_path, "/opt/spellwake/runtime/commander-manifest.json")
            self.assertEqual(local_path.read_bytes(), payload)

            cmd = build_deploy_command(
                app="spellwake-api",
                config_path=Path("services/application/fly.toml"),
                image_ref="registry.fly.io/spellwake-api@sha256:abc",
                strategy="rolling",
                wait_timeout=300,
                preserved_files=materialized,
            )
            self.assertIn("--file-local", cmd)
            idx = cmd.index("--file-local")
            self.assertEqual(cmd[idx + 1], f"{guest_path}={local_path}")


if __name__ == "__main__":
    unittest.main()
