"""Owned POSIX/Docker Supabase stack, account provisioning and sticky loopback proxy."""

import asyncio
import json
import os
import secrets
import socket
import subprocess
import time
from collections.abc import AsyncIterator, Iterator
from contextlib import asynccontextmanager, contextmanager
from dataclasses import dataclass
from pathlib import Path
from uuid import UUID, uuid4

import aiohttp
from aiohttp import web

from ..disposable_supabase import CLI, ROOT, DisposableSupabase
from .postgres import Monitor
from .workload import Player, Roster

BINARY = ROOT / "target/release/application_api"
HELPER = Path(__file__).with_name("catalogue.mjs")


class Small(DisposableSupabase):
    def prepare(self) -> None:
        super().prepare()
        # The sign-in fixture uses the real hook. Only setup needs a higher OTP quota.
        with (self.stage / "supabase/config.toml").open("a", encoding="utf-8") as file:
            file.write("\n[auth.rate_limit]\ntoken_verifications = 100000\n")

    @property
    def db(self) -> str:
        return "supabase_db_" + self.project

    def configure(self) -> None:
        if self.sql("SELECT (SELECT count(*) FROM auth.users)+(SELECT count(*) FROM app.match)") != "0":
            raise RuntimeError("Refusing to seed a populated project")
        self.command(["bun", str(HELPER), self.db], timeout=900)
        self.command(
            [
                "docker",
                "exec",
                "-i",
                self.db,
                "psql",
                "-XqAt",
                "-v",
                "ON_ERROR_STOP=1",
                "-U",
                "supabase_admin",
                "-d",
                "postgres",
            ],
            b"""
            CREATE EXTENSION IF NOT EXISTS pg_stat_statements WITH SCHEMA extensions;
            ALTER SYSTEM SET max_connections = 90;
            ALTER SYSTEM SET shared_buffers = '512MB';
            ALTER ROLE authenticated SET statement_timeout = '8s';
            ALTER ROLE anon SET statement_timeout = '3s';
            INSERT INTO storage.buckets(id,name,public)
              VALUES ('native-game-artifacts','native-game-artifacts',false) ON CONFLICT DO NOTHING;
            ANALYZE;
        """,
            timeout=300,
        )
        self.command(["docker", "update", "--cpus=2", "--memory=2g", "--memory-swap=2g", self.db])
        self.command(["docker", "restart", self.db])
        settings = self.inspect(self.db, "{{json .HostConfig}}")
        if settings["NanoCpus"] != 2_000_000_000 or settings["Memory"] != 2**31:
            raise RuntimeError("Database resource limits differ")
        for _ in range(60):
            try:
                if self.sql("SHOW max_connections") == "90":
                    return
            except RuntimeError:
                pass
            time.sleep(1)
        raise RuntimeError("Postgres did not restart with the expected settings")


def replica(index: int, replicas: int) -> int:
    # Route both seats of a game to the same RAM owner.
    return (index // 10 + index % 10 // 2) % replicas


@asynccontextmanager
async def proxy(servers: list[str]) -> AsyncIterator[str]:
    async with aiohttp.ClientSession(
        connector=aiohttp.TCPConnector(limit=0),
        cookie_jar=aiohttp.DummyCookieJar(),
        timeout=aiohttp.ClientTimeout(total=None, sock_read=20),
    ) as http:

        async def handle(request: web.Request) -> web.StreamResponse:
            if request.path == "/moderation":
                return web.json_response(
                    {
                        "model": "jev-latest",
                        "answers": {"decision": {"type": "choice", "choice": "allow", "confidence": 0.99}},
                    }
                )
            if request.path == "/health":
                for server in servers:
                    async with http.get(server + "/health", allow_redirects=False) as response:
                        if response.status != 200 or not (await response.json())["data"]["gameplayEnabled"]:
                            raise web.HTTPServiceUnavailable()
                return web.json_response({"status": "success", "data": {"gameplayEnabled": True}})
            index = int(request.headers["X-Load-Player"])
            headers = {
                k: request.headers[k]
                for k in ("Content-Type", "Accept", "Authorization", "X-Spellwake-Version")
                if k in request.headers
            }
            # Model distinct client addresses at the trusted local proxy only.
            headers["X-Forwarded-For"] = f"fd00::{index // 65536:x}:{index % 65536:x}"
            url = servers[replica(index, len(servers))] + request.raw_path
            async with http.request(
                request.method, url, data=await request.read(), headers=headers, allow_redirects=False
            ) as response:
                out = web.StreamResponse(
                    status=response.status,
                    headers={"Content-Type": response.headers.get("Content-Type", "application/json")},
                )
                await out.prepare(request)
                async for chunk in response.content.iter_any():
                    await out.write(chunk)
                return out

        app = web.Application()
        app.router.add_route("*", "/{tail:.*}", handle)
        runner = web.AppRunner(app, access_log=None, handler_cancellation=True, shutdown_timeout=2)
        await runner.setup()
        try:
            await web.TCPSite(runner, "127.0.0.1", 0, backlog=4096).start()
            yield f"http://127.0.0.1:{runner.addresses[0][1]}"
        finally:
            await runner.cleanup()


@dataclass
class Project:
    stack: Small
    assets: dict[str, str]
    roster: Roster
    entries: list[dict]


def fixtures(stack: Small, assets: dict[str, str]) -> Project:
    fmt, profile = json.loads(
        stack.sql("""
        SELECT json_build_array((SELECT id FROM app.format WHERE key='commander'),
          (SELECT id FROM app.table_profile_revision WHERE key='duel_1v1'
           AND engine_supported AND revision_ref='v1'))
    """)
    )
    cards = json.loads(
        stack.sql("""
        SELECT json_object_agg(name, json_build_array(id,printing)) FROM (
            SELECT DISTINCT ON (d.name) d.name, d.id, p.id AS printing
            FROM app.card_definition d JOIN app.printing p ON p.definition_id=d.id
            WHERE d.name IN ('Ayara, First of Locthwain','Swamp')
            ORDER BY d.name, (p.language='en') DESC, (p.finish='nonfoil') DESC, p.id
        ) cards
    """)
    )
    entries = [
        {
            "definitionId": cards[name][0],
            "printingId": cards[name][1],
            "section": section,
            "quantity": quantity,
        }
        for name, section, quantity in (
            ("Ayara, First of Locthwain", "commander", "1"),
            ("Swamp", "main", "99"),
        )
    ]
    return Project(stack, assets, Roster(str(UUID(fmt)), str(UUID(profile)), []), entries)


async def seed(project: Project, http: aiohttp.ClientSession, url: str, count: int) -> Roster:
    """Use the managed signup flow, API registration and Play's Commander test deck."""
    stack, roster = project.stack, project.roster

    async def post(base: str, path: str, headers: dict, body: dict) -> dict:
        async with http.post(
            base + path,
            headers=headers,
            json=body,
            allow_redirects=False,
            timeout=aiohttp.ClientTimeout(total=30),
        ) as response:
            if not 200 <= response.status < 300:
                raise RuntimeError(f"Fixture request {path} failed (HTTP {response.status})")
            value = await response.json()
            return value["data"] if base == url else value

    async def register(i: int) -> Player:
        auth = stack.status["API_URL"] + "/auth/v1"
        email = f"player{i}@example.invalid"
        link = await post(
            auth,
            "/admin/generate_link",
            {"apikey": stack.status["SECRET_KEY"]},
            {"type": "magiclink", "email": email},
        )
        properties = link.get("properties", link)
        login = await post(
            auth,
            "/verify",
            {"apikey": stack.status["PUBLISHABLE_KEY"]},
            {"email": email, "token": properties["email_otp"], "type": properties["verification_type"]},
        )
        player = Player(i, login["access_token"], "")
        headers = player.headers(True)
        await post(url, "/v1/account", headers, {"username": f"Player{i:06}"})
        deck = await post(
            url,
            "/v1/decks/import",
            headers,
            {
                "requestId": str(uuid4()),
                "name": "Commander",
                "formatId": roster.format_id,
                "mode": "open",
                "entries": project.entries,
            },
        )
        return Player(i, player.token, str(UUID(deck["revisionId"])))

    for i in range(0, count, 8):
        async with asyncio.TaskGroup() as group:
            batch = [group.create_task(register(j)) for j in range(i, min(i + 8, count))]
        roster.players.extend(task.result() for task in batch)
    # Populate the directory even after measured pairs leave the lobby.
    for host in roster.players[: min(count, 500) : 10]:
        await post(url, "/v1/events", host.headers(True), roster.table(host))
    return roster


@contextmanager
def provision() -> Iterator[Project]:
    """Keep startup and teardown under the main thread's normal SIGINT handler."""
    if os.name != "posix" or not CLI.is_file() or not BINARY.is_file():
        raise RuntimeError(
            "local-small requires POSIX, the cached qualification CLI and release application_api"
        )
    result = subprocess.run(["bun", str(HELPER)], capture_output=True, check=True)
    assets = json.loads(result.stdout)
    with Small(storage=True, jwt_expiry_seconds=86400) as stack:
        stack.configure()
        yield fixtures(stack, assets)


@asynccontextmanager
async def local_small(
    options, http: aiohttp.ClientSession, project: Project
) -> AsyncIterator[tuple[str, Roster, Monitor]]:
    stack, assets = project.stack, project.assets
    servers: list[str] = []
    async with proxy(servers) as url:
        base = stack.status["API_URL"]
        for i in range(options.replicas):
            with socket.socket() as listener:
                listener.bind(("127.0.0.1", 0))
                bind = f"127.0.0.1:{listener.getsockname()[1]}"
            servers.append("http://" + bind)
            process = stack.start_background(
                [str(BINARY)],
                {
                    **assets,
                    "SPELLWAKE_API_BIND": bind,
                    "SPELLWAKE_SUPABASE_URL": base,
                    "SPELLWAKE_AUTH_ISSUER": base + "/auth/v1",
                    "SPELLWAKE_SUPABASE_PUBLISHABLE_KEY": stack.status["PUBLISHABLE_KEY"],
                    "SPELLWAKE_SUPABASE_SECRET_KEY": stack.status["SECRET_KEY"],
                    "SPELLWAKE_NATIVE_HOST_OWNER": f"qualification-{i}",
                    "SPELLWAKE_DYNAMIC_COMMANDER_REFRESH": "1",
                    "SPELLWAKE_NATIVE_RECOVERY_MAX_RECORDS": "10000",
                    "SPELLWAKE_NATIVE_RECOVERY_MAX_BYTES": "67108864",
                    "SPELLWAKE_LIVE_GAME_RAM_MODE": "on",
                    "SPELLWAKE_TRUST_PROXY": "xff",
                    "SPELLWAKE_JEV_ENDPOINT": url + "/moderation",
                    "TYPESAFE_API_KEY": secrets.token_hex(32),
                    "SPELLWAKE_EVENT_BOTS": "off",
                    "SPELLWAKE_CRUCIBLE_MANIFEST": str(ROOT.parents[1] / "formats/crucible/manifest.json"),
                    "RUST_LOG": "warn",
                },
            )
            async with asyncio.timeout(300):
                while process.poll() is None:
                    try:
                        async with http.get(servers[-1] + "/health", allow_redirects=False) as response:
                            if (
                                response.status == 200
                                and (await response.json())["data"]["gameplayEnabled"]
                            ):
                                break
                    except aiohttp.ClientConnectionError:
                        pass
                    await asyncio.sleep(0.5)
                else:
                    raise RuntimeError("Replica startup failed. Check private qualification logs.")
        roster = await seed(project, http, url, options.stages[-1])
        db = Monitor(stack.db)
        try:
            yield url, roster, db
        finally:
            await db.close()
