"""Run from the repository root with python -m services.application.tools.load_qualification."""

import argparse
import asyncio
import math
import re
import sys
from pathlib import Path

import aiohttp
from yarl import URL

from .runner import Run
from .workload import Roster


def origin(value: str, allow_production: bool) -> str:
    """Only an HTTP(S) origin. Use the same URL parser as the transport."""
    if not re.fullmatch(r"https?://[a-zA-Z0-9.\-\[\]:]+/?", value, re.IGNORECASE):
        raise ValueError("Supply a bare HTTP(S) API origin")
    url = URL(value)
    host = (url.raw_host or "").rstrip(".").lower()
    if not host or not url.port:
        raise ValueError("Missing API host or port")
    if host == "api.spellwake.com" and not allow_production:
        raise ValueError("Production requires --allow-production")
    if url.scheme != "https" and host not in {"localhost", "127.0.0.1", "::1"}:
        raise ValueError("Non-loopback targets require HTTPS")
    return str(url.origin())


def parse(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(
        description="Staged authenticated Spellwake capacity qualification", allow_abbrev=False
    )
    p.add_argument("--mode", choices=["local-small", "target"], default="local-small")
    p.add_argument("--api-url")
    p.add_argument("--players", type=Path, help="Private target roster JSON")
    p.add_argument("--allow-production", action="store_true")
    p.add_argument("--replicas", type=int)
    group = p.add_mutually_exclusive_group()
    group.add_argument("--stages", default="1000,3000,6000,9000")
    group.add_argument("--smoke", action="store_true")
    p.add_argument("--seconds", type=float, help="Hold after every user and stream is online")
    p.add_argument("--ramp-seconds", type=float)
    p.add_argument("--burst-reconnect", action="store_true")
    p.add_argument("--max-5xx-pct", type=float, default=0.5)
    p.add_argument("--max-p95-ms", type=float, default=1500)
    p.add_argument("--out-json", type=Path)
    args = p.parse_args(argv)
    if args.mode == "target":
        if not args.api_url or not args.players or args.replicas is not None:
            p.error("target requires --api-url and --players and does not accept --replicas")
        try:
            args.api_url = origin(args.api_url, args.allow_production)
        except ValueError as error:
            p.error(str(error))
        if args.out_json and args.out_json.resolve() == args.players.resolve():
            p.error("Report must be separate from the roster")
    else:
        if args.api_url or args.players or args.allow_production:
            p.error("local-small always provisions an isolated stack and its own players")
        if args.replicas is None:
            args.replicas = 1
        if args.replicas < 1:
            p.error("--replicas must be positive")
    try:
        args.stages = [50] if args.smoke else [int(s) for s in args.stages.split(",")]
    except ValueError:
        p.error("Expected comma-separated stage sizes")
    if args.stages != sorted(set(args.stages)) or args.stages[0] < 10:
        p.error("Stages must increase and include at least one ten-player group")
    if args.seconds is None:
        args.seconds = 5 if args.smoke else 180
    if args.ramp_seconds is None:
        args.ramp_seconds = 2 if args.smoke else 120
    if not 0 <= args.max_5xx_pct <= 100 or any(
        not math.isfinite(n) or n <= 0 for n in (args.seconds, args.ramp_seconds, args.max_p95_ms)
    ):
        p.error("Invalid duration or threshold")
    return args


async def main(args: argparse.Namespace) -> int:
    async with aiohttp.ClientSession(
        connector=aiohttp.TCPConnector(limit=0), cookie_jar=aiohttp.DummyCookieJar(), trust_env=False
    ) as http:
        if args.mode == "target":
            roster = Roster.read(args.players, args.stages[-1])
            results = await Run(args, args.api_url, roster, http).execute()
        else:
            from .local import local_small

            async with local_small(args, http) as (url, roster, db):
                results = await Run(args, url, roster, http, db).execute()
        return int(bool(results[-1]["breaker"]))


if __name__ == "__main__":
    try:
        sys.exit(asyncio.run(main(parse(sys.argv[1:]))))
    except (ValueError, KeyError, TypeError, OSError, aiohttp.ClientError) as error:
        sys.exit(
            f"Qualification setup failed ({type(error).__name__}). Check the roster and prerequisites."
        )
