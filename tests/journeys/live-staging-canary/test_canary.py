"""Offline unit tests for Journey 6 (live-staging-canary) probe logic."""
from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

CANARY_DIR = Path(__file__).resolve().parent
if str(CANARY_DIR) not in sys.path:
    sys.path.insert(0, str(CANARY_DIR))

import canary  # noqa: E402


PROD_CANARY_ENV = {
    "SPELLWAKE_CANARY_API_URL": "https://api.spellwake.example",
    "SPELLWAKE_SUPABASE_URL": "https://auth.spellwake.example",
    "SPELLWAKE_SUPABASE_SECRET_KEY": "sb_secret_canary_test_token",
    "WEB_RELEASE_URL": "https://app.spellwake.example",
    "SPELLWAKE_CANARY_AI_WORKER_URL": "https://worker.spellwake.example",
}

STAGING_PLAYER_ENV = {
    "SPELLWAKE_CANARY_API_URL": "https://api.staging.spellwake.example",
    "SPELLWAKE_CANARY_SUPABASE_URL": "https://auth.staging.spellwake.example",
    "SPELLWAKE_CANARY_SUPABASE_ANON_KEY": "anon-test-key",
    "SPELLWAKE_CANARY_EMAIL": "canary@spellwake.example",
    "SPELLWAKE_CANARY_PASSWORD": "super-secret-canary-password",
}
ACCOUNT_ID = "11111111-1111-4111-8111-111111111111"


class CanaryUnitTests(unittest.TestCase):
    def test_missing_credentials_fails_closed(self) -> None:
        code, lines = canary.run_canary({})
        self.assertEqual(code, 1)
        self.assertTrue(any("JOURNEY_FAIL:" in line and "Missing required" in line for line in lines))

    def test_rejects_insecure_http_and_blank_latency_never_crashes(self) -> None:
        self.assertEqual(canary.parse_max_latency_ms({"SPELLWAKE_CANARY_MAX_LATENCY_MS": ""}), 5000)
        self.assertEqual(canary.parse_max_latency_ms({"SPELLWAKE_CANARY_MAX_LATENCY_MS": "-5"}), 5000)
        bad_env = dict(PROD_CANARY_ENV, SPELLWAKE_CANARY_API_URL="http://api.spellwake.example")
        code, lines = canary.run_canary(bad_env)
        self.assertEqual(code, 1)
        self.assertTrue(any("insecure" in line for line in lines))

    def test_cap_leak_detector_handles_uuids_archmage_counters_and_extra_keys(self) -> None:
        archmage = {
            "accountId": "35000000-5000-4075-8120-000000000250",
            "tierName": "Archmage",
            "dailyLimit": 60,
            "usedToday": 10,
            "remainingToday": 50,
            "displayUnlimited": False,
            "normalUnlimited": True,
            "basicCooldown": True,
            "resetsAt": "2026-12-13T00:00:35.000000Z",
        }
        self.assertFalse(canary.contains_leaked_basic_cap(archmage))
        benefactor = dict(
            archmage,
            tierName="Benefactor",
            dailyLimit=None,
            displayUnlimited=True,
            usedToday=120,
            remainingToday=None,
        )
        self.assertFalse(canary.contains_leaked_basic_cap(benefactor))
        self.assertTrue(canary.contains_leaked_basic_cap(dict(archmage, basicRemaining=12)))
        for cap in (35, 50, 75, 120, 250):
            self.assertTrue(canary.contains_leaked_basic_cap(dict(archmage, tierName=f"Free ({cap})")))

    def test_prod_hosted_canary_passes_all_7_non_captcha_probes(self) -> None:
        def fake_http(method: str, url: str, headers: dict[str, str], body: bytes | None, timeout: float):
            if url == "https://api.spellwake.example/health":
                return 200, json.dumps({"status": "success", "data": {"service": "spellwake-application", "gameplayEnabled": True}})
            if url.startswith("https://api.spellwake.example/v1/"):
                return 401, json.dumps({"status": "fail", "data": {"session": "unauthorized"}})
            if url == "https://auth.spellwake.example/auth/v1/settings":
                return 200, json.dumps({"external": {"email": True}})
            if url == "https://auth.spellwake.example/auth/v1/admin/users?page=1&per_page=1":
                return 200, json.dumps({"users": []})
            if url.startswith("https://auth.spellwake.example/rest/v1/format"):
                self.assertEqual(headers.get("Accept-Profile"), "app")
                return 200, json.dumps([{"key": "standard", "name": "Standard"}, {"key": "commander", "name": "Commander"}])
            if url == "https://app.spellwake.example/":
                return 200, "<!doctype html><html><head><title>Spellwake</title></head></html>"
            if url == "https://worker.spellwake.example/health":
                return 200, json.dumps({"ok": True, "protocolVersion": "ai-worker-v2"})
            return 404, "{}"

        code, lines = canary.run_canary(PROD_CANARY_ENV, http_request=fake_http)
        self.assertEqual(code, 0, lines)
        passes = [line for line in lines if line.startswith("JOURNEY_PASS:")]
        self.assertEqual(len(passes), 7)

    def test_optional_player_session_canary_passes_and_redacts_secrets_on_error(self) -> None:
        def fake_http(method: str, url: str, headers: dict[str, str], body: bytes | None, timeout: float):
            if url.endswith("/health"):
                return 200, json.dumps({"status": "success", "data": {"service": "spellwake-application", "gameplayEnabled": True}})
            if "Authorization" not in headers and "/v1/" in url and "auth" not in url:
                return 401, "{}"
            if "/auth/v1/token" in url:
                return 200, json.dumps({"access_token": "jwt-" + "a" * 40})
            if "/auth/v1/logout" in url:
                return 204, ""
            if url.endswith("/v1/session"):
                return 200, json.dumps({"status": "success", "data": {"state": "active", "accountId": ACCOUNT_ID}})
            if url.endswith("/v1/account"):
                return 200, json.dumps({"status": "success", "data": {"state": "active", "accountId": ACCOUNT_ID}})
            if url.endswith("/v1/account/ai-quota"):
                return 200, json.dumps({
                    "status": "success",
                    "data": {
                        "accountId": ACCOUNT_ID,
                        "tierName": "Free",
                        "dailyLimit": 3,
                        "usedToday": 0,
                        "remainingToday": 3,
                        "displayUnlimited": False,
                        "normalUnlimited": True,
                        "basicCooldown": False,
                        "resetsAt": "2026-12-13T00:00:00.000000Z",
                    },
                })
            if url.endswith("/v1/formats"):
                return 200, json.dumps({
                    "status": "success",
                    "data": {"items": [{"id": "22222222-2222-4222-8222-222222222222", "key": "standard", "name": "Standard"}]},
                })
            return 404, "{}"

        code, lines = canary.run_canary(STAGING_PLAYER_ENV, http_request=fake_http)
        self.assertEqual(code, 0, lines)
        passes = [line for line in lines if line.startswith("JOURNEY_PASS:")]
        self.assertEqual(len(passes), 6)

    def test_canary_fails_on_leaked_basic_cap_and_redacts_secret_key(self) -> None:
        def fake_http(method: str, url: str, headers: dict[str, str], body: bytes | None, timeout: float):
            if url.endswith("/health"):
                raise RuntimeError(f"boom {PROD_CANARY_ENV['SPELLWAKE_SUPABASE_SECRET_KEY']}")
            if "Authorization" not in headers and "/v1/" in url and "auth" not in url:
                return 401, "{}"
            if "/auth/v1/settings" in url:
                return 200, json.dumps({"external": {"email": True}})
            if "/auth/v1/admin/users" in url:
                return 200, json.dumps({"users": []})
            if "/rest/v1/format" in url:
                return 200, json.dumps([{"key": "standard", "name": "Standard"}, {"key": "commander", "name": "Commander"}])
            if url.endswith("/"):
                return 200, "<!doctype html><html></html>"
            return 200, json.dumps({"ok": True, "protocolVersion": "ai-worker-v2"})

        code, lines = canary.run_canary(PROD_CANARY_ENV, http_request=fake_http)
        self.assertEqual(code, 1)
        joined = "\n".join(lines)
        self.assertNotIn(PROD_CANARY_ENV["SPELLWAKE_SUPABASE_SECRET_KEY"], joined)
        self.assertIn("[REDACTED]", joined)


if __name__ == "__main__":
    unittest.main()
