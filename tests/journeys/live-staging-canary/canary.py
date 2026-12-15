#!/usr/bin/env python3
"""Journey 6: Live Hosted Canary (Production / Staging Black-Box Probe).

Probes live hosted Spellwake infrastructure end-to-end without weakening
Cloudflare Turnstile or polluting pre-launch production auth tables:
  1. Application API /health (HTTP 200, service identity, gameplayEnabled, latency)
  2. Fail-closed unauthenticated gate (/v1/account, /v1/formats, /v1/account/ai-quota -> HTTP 401)
  3. Supabase Auth /auth/v1/settings (HTTP 200, email provider enabled)
  4. Supabase Auth Admin control plane (/auth/v1/admin/users?page=1&per_page=1 -> HTTP 200)
  5. Supabase live Postgres catalog (/rest/v1/format, Accept-Profile: app -> HTTP 200 + live formats)
  6. Optional hosted Web Frontend (WEB_RELEASE_URL / SPELLWAKE_CANARY_WEB_URL -> HTTP 200 HTML)
  7. Optional Cloudflare AI Worker /health (ok=true + protocolVersion)
  8-11. Optional non-CAPTCHA player session canary (when SPELLWAKE_CANARY_EMAIL,
        SPELLWAKE_CANARY_PASSWORD, and SPELLWAKE_CANARY_SUPABASE_ANON_KEY are all set):
        password sign-in, /v1/session + /v1/account, /v1/account/ai-quota (strict allowlist +
        zero silent Basic cap leakage), /v1/formats, and best-effort logout.

Emits `JOURNEY_PASS:` / `JOURNEY_FAIL:` markers consumed by `scripts/run_journeys.py`.
"""
from __future__ import annotations

import json
import os
import re
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, Callable, Mapping

REQUIRED_ENV_VARS = (
    "SPELLWAKE_CANARY_API_URL",
    "SPELLWAKE_SUPABASE_URL",
    "SPELLWAKE_SUPABASE_SECRET_KEY",
)

ALLOWED_AI_QUOTA_KEYS = frozenset(
    {
        "accountId",
        "tierName",
        "displayUnlimited",
        "dailyLimit",
        "usedToday",
        "remainingToday",
        "normalUnlimited",
        "basicCooldown",
        "resetsAt",
    }
)

UUID_RE = re.compile(
    r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
    re.IGNORECASE,
)
ISO_TS_RE = re.compile(
    r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})",
    re.IGNORECASE,
)
SILENT_BASIC_CAP_RE = re.compile(r"\b(?:35|50|75|120|250)\b")
MAX_RESPONSE_BYTES = 1_048_576

HttpCallable = Callable[
    [str, str, dict[str, str], bytes | None, float],
    tuple[int, str],
]


class _NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    """Never follow HTTP redirects so Authorization/apikey headers cannot leak cross-host."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):  # type: ignore[override]
        return None


_NO_REDIRECT_OPENER = urllib.request.build_opener(_NoRedirectHandler())


def _resolve_supabase_url(env: Mapping[str, str]) -> str:
    return (
        env.get("SPELLWAKE_CANARY_SUPABASE_URL", "").strip()
        or env.get("SPELLWAKE_SUPABASE_URL", "").strip()
    )


def _resolve_web_url(env: Mapping[str, str]) -> str:
    return (
        env.get("SPELLWAKE_CANARY_WEB_URL", "").strip()
        or env.get("WEB_RELEASE_URL", "").strip()
    )


def missing_credentials(env: Mapping[str, str]) -> list[str]:
    missing: list[str] = []
    if not env.get("SPELLWAKE_CANARY_API_URL", "").strip():
        missing.append("SPELLWAKE_CANARY_API_URL")
    if not _resolve_supabase_url(env):
        missing.append("SPELLWAKE_SUPABASE_URL")
    has_service_key = bool(env.get("SPELLWAKE_SUPABASE_SECRET_KEY", "").strip())
    has_player_auth = all(
        env.get(k, "").strip()
        for k in (
            "SPELLWAKE_CANARY_SUPABASE_ANON_KEY",
            "SPELLWAKE_CANARY_EMAIL",
            "SPELLWAKE_CANARY_PASSWORD",
        )
    )
    if not has_service_key and not has_player_auth:
        missing.append("SPELLWAKE_SUPABASE_SECRET_KEY")
    return missing


def validate_endpoint_url(url: str, *, allow_local_http: bool = False) -> str | None:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme == "https" and parsed.netloc:
        return None
    if (
        allow_local_http
        and parsed.scheme == "http"
        and parsed.hostname in ("127.0.0.1", "localhost")
    ):
        return None
    return f"unsupported or insecure endpoint URL scheme: {parsed.scheme!r}"


def parse_max_latency_ms(env: Mapping[str, str]) -> int:
    raw = env.get("SPELLWAKE_CANARY_MAX_LATENCY_MS", "").strip()
    if not raw:
        return 5000
    try:
        val = int(raw)
    except ValueError:
        return 5000
    return val if val > 0 else 5000


def contains_leaked_basic_cap(payload: Any) -> bool:
    """Detect whether an AI quota payload leaks a silent Basic Bot daily cap or extra basic* keys."""
    if isinstance(payload, dict):
        extra_keys = set(payload.keys()) - ALLOWED_AI_QUOTA_KEYS
        if extra_keys:
            return True
        scrubbed = {
            k: v
            for k, v in payload.items()
            if k not in ("usedToday", "remainingToday")
        }
        text = json.dumps(scrubbed, sort_keys=True)
    else:
        text = payload if isinstance(payload, str) else json.dumps(payload, sort_keys=True)
    sanitized = UUID_RE.sub("", text)
    sanitized = ISO_TS_RE.sub("", sanitized)
    return bool(SILENT_BASIC_CAP_RE.search(sanitized))


def _redact(text: str, secrets: tuple[str, ...]) -> str:
    out = text
    for secret in secrets:
        if secret:
            out = out.replace(secret, "[REDACTED]")
    return out


def default_http_request(
    method: str,
    url: str,
    headers: dict[str, str],
    body: bytes | None = None,
    timeout: float = 15.0,
) -> tuple[int, str]:
    req_headers = {"User-Agent": "spellwake-canary/1.0"}
    req_headers.update(headers)
    req = urllib.request.Request(url, data=body, headers=req_headers, method=method)
    try:
        with _NO_REDIRECT_OPENER.open(req, timeout=timeout) as resp:
            return resp.status, resp.read(MAX_RESPONSE_BYTES).decode("utf-8", errors="replace")
    except urllib.error.HTTPError as err:
        raw = err.read(MAX_RESPONSE_BYTES).decode("utf-8", errors="replace") if err.fp else str(err)
        return err.code, raw


def _parse_json(raw: str) -> Any:
    try:
        return json.loads(raw)
    except json.JSONDecodeError:
        return None


def run_canary(
    env: Mapping[str, str],
    http_request: HttpCallable = default_http_request,
    timeout: float = 15.0,
) -> tuple[int, list[str]]:
    """Run all live canary probes and return (exit_code, output_lines)."""
    lines: list[str] = []
    missing = missing_credentials(env)
    if missing:
        lines.append(f"JOURNEY_FAIL: Missing required canary credentials: {', '.join(missing)}")
        return 1, lines

    api_url = env["SPELLWAKE_CANARY_API_URL"].strip().rstrip("/")
    sb_url = _resolve_supabase_url(env).rstrip("/")
    sb_secret = env.get("SPELLWAKE_SUPABASE_SECRET_KEY", "").strip()
    sb_anon = env.get("SPELLWAKE_CANARY_SUPABASE_ANON_KEY", "").strip()
    email = env.get("SPELLWAKE_CANARY_EMAIL", "").strip()
    password = env.get("SPELLWAKE_CANARY_PASSWORD", "").strip()
    web_url = _resolve_web_url(env).rstrip("/")
    worker_url = env.get("SPELLWAKE_CANARY_AI_WORKER_URL", "").strip().rstrip("/")
    max_latency_ms = parse_max_latency_ms(env)
    allow_local_http = env.get("SPELLWAKE_CANARY_ALLOW_LOCAL_HTTP", "").strip() == "1"

    secrets: list[str] = [s for s in (sb_secret, sb_anon, password) if s]

    def record_pass(msg: str) -> None:
        lines.append(f"JOURNEY_PASS: {_redact(msg, tuple(secrets))}")

    failures = 0

    def record_fail(msg: str) -> None:
        nonlocal failures
        failures += 1
        lines.append(f"JOURNEY_FAIL: {_redact(msg, tuple(secrets))}")

    endpoints = [("API", api_url), ("Supabase", sb_url)]
    if web_url:
        endpoints.append(("Web", web_url))
    if worker_url:
        endpoints.append(("AI Worker", worker_url))
    for label, url in endpoints:
        err = validate_endpoint_url(url, allow_local_http=allow_local_http)
        if err:
            record_fail(f"Invalid {label} endpoint configuration: {err}")
            return 1, lines

    # 1. Application API /health (HTTP 200 + canonical service identity + latency)
    t0 = time.monotonic()
    try:
        code, body = http_request("GET", f"{api_url}/health", {"Accept": "application/json"}, None, timeout)
        elapsed_ms = int((time.monotonic() - t0) * 1000)
        h_json = _parse_json(body)
        h_data = h_json.get("data") if isinstance(h_json, dict) else None
        valid_health = (
            isinstance(h_json, dict)
            and h_json.get("status") == "success"
            and isinstance(h_data, dict)
            and h_data.get("service") == "spellwake-application"
            and h_data.get("gameplayEnabled") is True
        )
        if code == 200 and valid_health and elapsed_ms <= max_latency_ms:
            record_pass(f"Step 1 Application API /health verified (spellwake-application, {elapsed_ms}ms)")
        else:
            record_fail(
                f"Step 1 Application API /health failed: HTTP {code} ({elapsed_ms}ms, validBody={valid_health})"
            )
    except Exception as exc:
        record_fail(f"Step 1 Application API /health transport error: {exc}")

    # 2. Fail-closed unauthenticated probe across protected API routes
    try:
        protected_routes = ("/v1/account", "/v1/formats", "/v1/account/ai-quota")
        statuses: dict[str, int] = {}
        for route in protected_routes:
            u_code, _ = http_request("GET", f"{api_url}{route}", {"Accept": "application/json"}, None, timeout)
            statuses[route] = u_code
        if all(code == 401 for code in statuses.values()):
            record_pass("Step 2 Unauthenticated API routes (/v1/account, /v1/formats, /v1/account/ai-quota) failed closed with HTTP 401")
        else:
            record_fail(f"Step 2 Unauthenticated fail-closed probe expected all HTTP 401, got {statuses}")
    except Exception as exc:
        record_fail(f"Step 2 Unauthenticated API probe transport error: {exc}")

    # 3-5. Hosted Supabase service-plane probes (zero Turnstile bypass, zero fake prod users)
    if sb_secret:
        sb_headers = {"apikey": sb_secret, "Accept": "application/json"}

        # 3. Supabase Auth settings health
        try:
            st_code, st_body = http_request("GET", f"{sb_url}/auth/v1/settings", sb_headers, None, timeout)
            st_json = _parse_json(st_body)
            ext = st_json.get("external") if isinstance(st_json, dict) else None
            if st_code == 200 and isinstance(ext, dict) and ext.get("email") is True:
                record_pass("Step 3 Hosted Supabase Auth /auth/v1/settings healthy (email provider active)")
            else:
                record_fail(f"Step 3 Hosted Supabase Auth /auth/v1/settings failed: HTTP {st_code}")
        except Exception as exc:
            record_fail(f"Step 3 Hosted Supabase Auth /auth/v1/settings transport error: {exc}")

        # 4. Supabase Auth Admin control plane
        try:
            ad_code, ad_body = http_request(
                "GET",
                f"{sb_url}/auth/v1/admin/users?page=1&per_page=1",
                sb_headers,
                None,
                timeout,
            )
            ad_json = _parse_json(ad_body)
            if ad_code == 200 and isinstance(ad_json, dict) and isinstance(ad_json.get("users"), list):
                record_pass("Step 4 Hosted Supabase Auth Admin control plane verified")
            else:
                record_fail(f"Step 4 Hosted Supabase Auth Admin check failed: HTTP {ad_code}")
        except Exception as exc:
            record_fail(f"Step 4 Hosted Supabase Auth Admin transport error: {exc}")

        # 5. Supabase live Postgres catalog read (app.format)
        try:
            cat_headers = dict(sb_headers, **{"Accept-Profile": "app"})
            cat_code, cat_body = http_request(
                "GET",
                f"{sb_url}/rest/v1/format?select=key,name&limit=20",
                cat_headers,
                None,
                timeout,
            )
            cat_json = _parse_json(cat_body)
            valid_formats = (
                isinstance(cat_json, list)
                and len(cat_json) > 0
                and all(
                    isinstance(row, dict)
                    and isinstance(row.get("key"), str)
                    and isinstance(row.get("name"), str)
                    for row in cat_json
                )
            )
            if cat_code == 200 and valid_formats:
                keys = {row["key"] for row in cat_json}
                if "standard" in keys and "commander" in keys:
                    record_pass(f"Step 5 Hosted Supabase Postgres app.format catalog healthy ({len(cat_json)} formats)")
                else:
                    record_fail(f"Step 5 Hosted Supabase app.format missing core formats (found: {sorted(keys)})")
            else:
                record_fail(f"Step 5 Hosted Supabase app.format query failed: HTTP {cat_code}")
        except Exception as exc:
            record_fail(f"Step 5 Hosted Supabase app.format transport error: {exc}")

    # 6. Hosted Web Frontend availability (Render static deployment)
    if web_url:
        try:
            w_code, w_body = http_request("GET", f"{web_url}/", {"Accept": "text/html"}, None, timeout)
            lower = w_body[:2048].lower()
            if w_code == 200 and ("<!doctype html" in lower or "<html" in lower):
                record_pass("Step 6 Hosted Web Frontend serving live HTML (HTTP 200)")
            else:
                record_fail(f"Step 6 Hosted Web Frontend check failed: HTTP {w_code}")
        except Exception as exc:
            record_fail(f"Step 6 Hosted Web Frontend transport error: {exc}")

    # 7. Cloudflare AI Worker /health
    if worker_url:
        try:
            ai_code, ai_body = http_request("GET", f"{worker_url}/health", {"Accept": "application/json"}, None, timeout)
            ai_json = _parse_json(ai_body)
            if (
                ai_code == 200
                and isinstance(ai_json, dict)
                and ai_json.get("ok") is True
                and isinstance(ai_json.get("protocolVersion"), str)
            ):
                record_pass(f"Step 7 Cloudflare AI Worker /health verified ({ai_json.get('protocolVersion')})")
            else:
                record_fail(f"Step 7 Cloudflare AI Worker /health failed: HTTP {ai_code}")
        except Exception as exc:
            record_fail(f"Step 7 Cloudflare AI Worker /health transport error: {exc}")

    # 8-11. Optional non-CAPTCHA player session probes (e.g. dedicated staging environment)
    if sb_anon and email and password:
        access_token: str | None = None
        try:
            auth_body = json.dumps({"email": email, "password": password}).encode("utf-8")
            code, body = http_request(
                "POST",
                f"{sb_url}/auth/v1/token?grant_type=password",
                {
                    "apikey": sb_anon,
                    "Content-Type": "application/json",
                    "Accept": "application/json",
                },
                auth_body,
                timeout,
            )
            parsed = _parse_json(body)
            token = parsed.get("access_token") if isinstance(parsed, dict) else None
            if code == 200 and isinstance(token, str) and len(token) > 20:
                access_token = token
                secrets.append(token)
                record_pass("Step 8 Supabase Auth password sign-in issued valid canary access token")
            else:
                record_fail(f"Step 8 Supabase Auth password sign-in failed: HTTP {code}")
        except Exception as exc:
            record_fail(f"Step 8 Supabase Auth password sign-in transport error: {exc}")

        if access_token:
            auth_headers = {
                "Authorization": f"Bearer {access_token}",
                "Accept": "application/json",
            }
            account_id: str | None = None
            try:
                try:
                    s_code, s_body = http_request("GET", f"{api_url}/v1/session", auth_headers, None, timeout)
                    a_code, a_body = http_request("GET", f"{api_url}/v1/account", auth_headers, None, timeout)
                    s_json = _parse_json(s_body)
                    a_json = _parse_json(a_body)
                    s_data = s_json.get("data") if isinstance(s_json, dict) else None
                    a_data = a_json.get("data") if isinstance(a_json, dict) else None
                    if (
                        s_code == 200
                        and a_code == 200
                        and isinstance(s_json, dict)
                        and s_json.get("status") == "success"
                        and isinstance(a_json, dict)
                        and a_json.get("status") == "success"
                        and isinstance(s_data, dict)
                        and isinstance(a_data, dict)
                        and s_data.get("state") == "active"
                        and a_data.get("state") == "active"
                        and isinstance(a_data.get("accountId"), str)
                        and s_data.get("accountId") == a_data.get("accountId")
                    ):
                        account_id = a_data["accountId"]
                        record_pass("Step 9 Authenticated /v1/session and /v1/account active with matching accountId")
                    else:
                        record_fail(f"Step 9 Authenticated session/account check failed: session={s_code}, account={a_code}")
                except Exception as exc:
                    record_fail(f"Step 9 Authenticated session/account transport error: {exc}")

                try:
                    q_code, q_body = http_request("GET", f"{api_url}/v1/account/ai-quota", auth_headers, None, timeout)
                    q_json = _parse_json(q_body)
                    q_data = q_json.get("data") if isinstance(q_json, dict) else None
                    valid_shape = (
                        q_code == 200
                        and isinstance(q_json, dict)
                        and q_json.get("status") == "success"
                        and isinstance(q_data, dict)
                        and isinstance(q_data.get("tierName"), str)
                        and isinstance(q_data.get("basicCooldown"), bool)
                        and q_data.get("normalUnlimited") is True
                        and isinstance(q_data.get("displayUnlimited"), bool)
                        and (not q_data.get("displayUnlimited") or q_data.get("dailyLimit") is None)
                        and (account_id is None or q_data.get("accountId") == account_id)
                    )
                    if valid_shape:
                        if contains_leaked_basic_cap(q_data):
                            record_fail("Step 10 /v1/account/ai-quota leaked a silent Basic Bot numeric cap or unauthorized field")
                        else:
                            record_pass("Step 10 Authenticated /v1/account/ai-quota matches strict allowlist with zero Basic cap leakage")
                    else:
                        record_fail(f"Step 10 /v1/account/ai-quota contract validation failed: HTTP {q_code}")
                except Exception as exc:
                    record_fail(f"Step 10 /v1/account/ai-quota transport error: {exc}")

                try:
                    f_code, f_body = http_request("GET", f"{api_url}/v1/formats", auth_headers, None, timeout)
                    f_json = _parse_json(f_body)
                    items = (f_json.get("data") or {}).get("items") if isinstance(f_json, dict) else None
                    valid_items = (
                        isinstance(f_json, dict)
                        and f_json.get("status") == "success"
                        and isinstance(items, list)
                        and len(items) > 0
                        and all(
                            isinstance(item, dict)
                            and isinstance(item.get("id"), str)
                            and isinstance(item.get("key"), str)
                            and isinstance(item.get("name"), str)
                            for item in items
                        )
                    )
                    if f_code == 200 and valid_items:
                        record_pass(f"Step 11 Authenticated /v1/formats catalog healthy ({len(items)} formats)")
                    else:
                        record_fail(f"Step 11 /v1/formats catalog failed: HTTP {f_code}")
                except Exception as exc:
                    record_fail(f"Step 11 /v1/formats catalog transport error: {exc}")
            finally:
                try:
                    http_request(
                        "POST",
                        f"{sb_url}/auth/v1/logout",
                        {"apikey": sb_anon, "Authorization": f"Bearer {access_token}"},
                        b"",
                        5.0,
                    )
                except Exception:
                    pass

    return (0 if failures == 0 else 1), lines


def main() -> int:
    code, lines = run_canary(os.environ)
    for line in lines:
        print(line, flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
