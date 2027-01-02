"""Run via unittest from the repository root. No hosted service or secret required."""

import asyncio
import io
import json
import signal
import time
import unittest
from collections import Counter
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from uuid import uuid4

import aiohttp
from aiohttp import web
from aiohttp.test_utils import TestServer

from . import local, workload
from .__main__ import main, origin, parse, run
from .local import proxy, replica
from .postgres import Monitor, hotspots, mib
from .report import Metrics
from .runner import Run, route
from .workload import HEARTBEAT, STREAM, Roster, action, matches, valid_ack


class Contracts(unittest.TestCase):
    def test_mix(self):
        self.assertEqual(HEARTBEAT, 65)
        for n in (50, 1000, 3000, 6000, 9000):
            self.assertEqual(2 * matches(n), n // 5)
            for i in range(8, n, 10):
                self.assertEqual(replica(i, 3), replica(i + 1, 3))

    def test_cli(self):
        args = parse([])
        self.assertEqual(args.stages, [1000, 3000, 6000, 9000])
        self.assertEqual((args.max_5xx_pct, args.max_p95_ms), (0.5, 1500))
        self.assertEqual(parse(["--smoke", "--replicas", "3"]).stages, [50])
        args = parse(
            [
                "--mode",
                "target",
                "--api-url",
                "https://load.example/",
                "--players",
                "private",
                "--stages",
                "20,40",
                "--burst-reconnect",
            ]
        )
        self.assertEqual(args.api_url, "https://load.example")
        self.assertEqual(args.stages, [20, 40])
        self.assertTrue(args.burst_reconnect)
        with redirect_stderr(io.StringIO()):
            for argv in (
                ["--api-url", "https://load.example"],
                ["--replicas", "0"],
                ["--mode", "target"],
                ["--stages", "10,10"],
                ["--stages", "30,20"],
                ["--smoke", "--stages", "10"],
                ["--max-5xx-pct", "nan"],
                ["--seconds", "inf"],
                ["--max-p95-ms", "-1"],
                ["--allow-prod"],
            ):
                with self.subTest(argv=argv), self.assertRaises(SystemExit):
                    parse(argv)

    def test_origin(self):
        for host in (
            "api.spellwake.com",
            "API.Spellwake.com.:443",
            "api.spellwake.com..",
            "Spellwake-API.FLY.dev.:443",
            "app.SPELLWAKE.com",
            "spellwake.com.",
            "www.spellwake.com",
            "patreon.spellwake.com",
            "play.spellwake.com",
            "spellwake-site.onrender.com",
            "spellwake-play.onrender.com",
            "spellwake-foundation.onrender.com",
            "region.spellwake-api.fly.dev",
            "198.51.100.12",
            "10.0.0.2:443",
            "[2001:db8::1]",
            "[::ffff:192.0.2.1]",
            "0xc0000201",
            "3221225985",
            "other@api.spellwake.com",
            "api%2espellwake.com",
            "other/path",
            "other?q=1",
            "other#api.spellwake.com",
            "api.spellwake.com\\@other",
            "api。spellwake.com",
        ):
            with self.subTest(host=host), self.assertRaises(ValueError):
                origin("https://" + host, False)
        self.assertEqual(origin("https://api.spellwake.com", True), "https://api.spellwake.com")
        for host in ("spellwake-api.fly.dev", "192.0.2.1", "[2001:db8::1]"):
            self.assertEqual(origin("https://" + host, True), "https://" + host)
        for host in ("127.0.0.2", "[::1]", "localhost"):
            self.assertEqual(origin("http://" + host, False), "http://" + host)
        with self.assertRaises(ValueError):
            origin("http://load.example", False)

    def test_provision_interrupt_reaches_cleanup(self):
        def interrupt():
            with self.assertRaises(RuntimeError):
                asyncio.get_running_loop()
            signal.raise_signal(signal.SIGINT)
            self.fail("SIGINT was deferred")

        self.addCleanup(
            signal.signal, signal.SIGINT, signal.signal(signal.SIGINT, signal.default_int_handler)
        )
        with (
            patch.object(local, "os") as system,
            patch.object(local, "CLI"),
            patch.object(local, "BINARY"),
            patch.object(local, "Small") as stack,
            patch.object(local.subprocess, "run") as bun,
        ):
            system.name = "posix"
            bun.return_value.stdout = b"{}"
            stack.return_value.__enter__.return_value.configure.side_effect = interrupt
            start = time.monotonic()
            with self.assertRaises(KeyboardInterrupt):
                run(parse(["--smoke"]))
            stack.return_value.__exit__.assert_called_once()
            self.assertLess(time.monotonic() - start, 2)

    def test_command_ack_correlation(self):
        seat = str(uuid4())
        basis = {"gameId": str(uuid4()), "contextId": str(uuid4()), "epoch": "2", "revision": "30"}
        command = {"requestId": str(uuid4()), "basis": basis}
        ack = {"actorSeatId": seat, "requestId": command["requestId"], "basis": dict(basis, revision="31")}
        self.assertTrue(valid_ack(ack, command, seat))
        for key in ("requestId", "actorSeatId"):
            self.assertFalse(valid_ack({**ack, key: str(uuid4())}, command, seat))
        for key, value in (
            ("gameId", str(uuid4())),
            ("contextId", str(uuid4())),
            ("epoch", "3"),
            ("revision", "30"),
            ("revision", "32"),
            ("revision", 31),
        ):
            self.assertFalse(valid_ack(dict(ack, basis={**ack["basis"], key: value}), command, seat))
        basis["revision"] = str(2**64 - 1)
        self.assertFalse(valid_ack(dict(ack, basis=dict(basis, revision=str(2**64))), command, seat))

    def test_report(self):
        m = Metrics()
        for x in range(1, 101):
            m.record("GET a" if x <= 50 else "GET b", {99: 429, 100: 503}.get(x, 200), x)
        row = m.summary(10)
        self.assertEqual([row[k] for k in ("p50_ms", "p95_ms", "p99_ms", "rps")], [50, 95, 99, 10])
        self.assertEqual(row["routes"]["GET a"]["p95_ms"], 48)
        self.assertEqual(row["status"], {"2xx": 98, "4xx": 1, "429": 1, "503": 1, "5xx": 1, "transport": 0})
        self.assertIsNone(m.breach(1, 95))
        self.assertEqual(m.breach(0.5, 95), ("5xx", "GET b"))
        self.assertEqual(m.breach(1, 94), ("p95", "GET b"))
        m.record("POST c", 0, 1000)
        self.assertEqual(m.breach(1, 95), ("transport", "POST c"))
        self.assertEqual(route("POST", f"/v1/games/{uuid4()}/stream"), STREAM)
        self.assertEqual(route("GET", "/v1/catalogue/cards?query=elf"), "GET /v1/catalogue/cards")

    def test_native_actions(self):
        choice = {
            "respondingSeatIds": ["a"],
            "decision": "d",
            "kind": "mulligan",
            "domain": {"kind": "options", "options": [{"label": "Keep hand", "handle": "k"}]},
        }
        view = {"viewerSeatId": "a", "decisions": [choice]}
        self.assertEqual(action(view)["response"], {"kind": "option", "option": "k"})
        view.update(viewerSeatId="b")
        self.assertIsNone(action(view))
        view.update(decisions=[], turn={"prioritySeatIds": ["b"]})
        self.assertEqual(action(view), {"kind": "pass"})
        view.update(landPlayOffers=["land"])
        self.assertEqual(action(view), {"kind": "play-land", "source": "land"})

    def test_postgres_delta(self):
        rows = [
            {"id": str(i), "query": "SELECT app.read_page('private')", "calls": 20, "ms": 100 + i}
            for i in range(12)
        ]
        top = hotspots([dict(rows[11], calls=19, ms=110)], rows)
        self.assertEqual((len(top), top[0]["id"], top[0]["ms"]), (10, "10", 110))
        self.assertNotIn("private", str(top))
        self.assertEqual(mib("1.5GiB"), 1536)
        self.assertEqual(mib("80MiB"), 80)


class Smoke(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.report = Path(folder.name) / "report.json"
        self.roster = Path(folder.name) / "players.json"
        self.users = {str(uuid4()): str(uuid4()) for _ in range(50)}
        self.roster.write_text(
            json.dumps(
                {
                    "formatId": str(uuid4()),
                    "tableProfileRevisionId": str(uuid4()),
                    "players": [{"token": t, "deckRevisionId": str(uuid4())} for t in self.users],
                }
            )
        )
        self.hits = Counter()
        self.failure = None
        self.open = 0
        self.fail_after_open = False
        self.redirect = False
        self.slow = False
        self.games = {}
        self.boards = {}
        self.stalled = False
        self.empty_ack = False
        self.hang_stream_error = False
        self.swap_identity = False
        self.signed_in = set()
        app = web.Application()
        app.router.add_route("*", "/{tail:.*}", self.handle)
        self.server = TestServer(app, handler_cancellation=True)
        await self.server.start_server()
        self.addAsyncCleanup(self.server.close)

    async def handle(self, request):
        path = request.path
        self.hits[path] += 1
        if path == self.failure:
            raise web.HTTPServiceUnavailable()
        if path == "/v1/session" and self.redirect:
            raise web.HTTPFound("/redirected")
        if self.fail_after_open and self.open and path.endswith("/commands"):
            raise web.HTTPServiceUnavailable()
        if self.slow and path != "/health":
            await asyncio.sleep(0.5)
        if path == "/health":
            return web.json_response({"status": "success", "data": {"gameplayEnabled": True}})
        owner = self.users[request.headers["Authorization"].removeprefix("Bearer ")]
        data = {}
        if path == "/v1/session":
            if self.swap_identity and owner in self.signed_in:
                owner = str(uuid4())
            self.signed_in.add(owner)
            data = {"accountId": owner, "state": "active"}
        elif path == "/v1/events" and request.method == "POST":
            self.assertIn("hostDeckRevisionId", (await request.json())["params"])
            data = {"eventId": str(uuid4())}
        elif path.endswith("/start"):
            if owner not in self.games:
                self.games[owner] = {"gameId": str(uuid4()), "contextId": str(uuid4())}
                self.boards[self.games[owner]["gameId"]] = {"revision": 0, "seats": []}
                data = {"preparing": True}
            else:
                data = self.games[owner]
        elif path == "/v1/me/active-session":
            data = {"activeMatch": {"opening": {"gameId": self.games[owner]["gameId"], "yourChoice": True}}}
        elif path.endswith("/opening-choice"):
            self.assertTrue((await request.json())["playFirst"])
        elif path.endswith("/stream"):
            self.assertEqual(request.method, "POST")
            body = await request.json()
            self.assertIsNone(body.pop("cursor"))
            self.assertIn(body, self.games.values())
            if self.hang_stream_error:
                response = web.StreamResponse(status=503)
                await response.prepare(request)
                await response.write(b"unavailable")
                await asyncio.sleep(30)
                return response
            board = self.boards[body["gameId"]]
            board["seats"].append(owner)
            response = web.StreamResponse(headers={"Content-Type": "text/event-stream"})
            await response.prepare(request)
            self.open += 1
            try:
                prior = None
                while True:
                    rev = board["revision"]
                    if len(board["seats"]) < 2 or prior == rev:
                        await response.write(b": keepalive\n\n")
                        await asyncio.sleep(0.1)
                        continue
                    prior = rev
                    snapshot = {
                        "viewerSeatId": owner,
                        "basis": {**body, "revision": str(rev), "epoch": "1"},
                        "decisions": [],
                        "turn": {"prioritySeatIds": [board["seats"][rev % 2]]},
                    }
                    frame = {"status": "success", "data": {"kind": "snapshot", "snapshot": snapshot}}
                    await response.write(b"data: " + json.dumps(frame).encode() + b"\n\n")
            except ConnectionError:
                pass
            finally:
                self.open -= 1
            return response
        elif path.endswith("/commands"):
            command = await request.json()
            self.assertEqual(command["action"], {"kind": "pass"})
            board = self.boards[command["basis"]["gameId"]]
            revision = board["revision"]
            self.assertEqual(owner, board["seats"][revision % 2])
            self.assertEqual(command["basis"]["revision"], str(revision))
            if not self.empty_ack:
                data = {
                    "requestId": command["requestId"],
                    "actorSeatId": owner,
                    "basis": dict(command["basis"], revision=str(revision + 1)),
                }
            if not self.stalled:
                board["revision"] += 1
        return web.json_response({"status": "success", "data": data})

    async def invoke(self, *extra, db=None):
        options = parse(
            [
                "--mode",
                "target",
                "--api-url",
                str(self.server.make_url("/")),
                "--players",
                str(self.roster),
                "--out-json",
                str(self.report),
                *extra,
            ]
        )
        output = io.StringIO()
        with redirect_stdout(output):
            if db is None:
                status = await main(options)
            else:
                options.smoke = True  # Short think times for two-stage telemetry tests.
                async with aiohttp.ClientSession() as http:
                    driver = Run(
                        options, options.api_url, Roster.read(self.roster, options.stages[-1]), http, db
                    )
                    stages = await driver.execute()
                    status = int(bool(stages[-1]["breaker"]))
        report = self.report.read_text()
        self.assertNotIn(next(iter(self.users)), report + output.getvalue())
        return status, json.loads(report)["stages"], output.getvalue()

    async def test_smoke(self):
        status, stages, table = await self.invoke("--smoke", "--burst-reconnect")
        self.assertEqual(status, 0, table)
        (row,) = stages
        self.assertEqual((row["achieved_ccu"], row["open_sse"], row["games_with_actions"]), (50, 10, 5))
        self.assertEqual(self.hits["/v1/session"], 55)
        self.assertEqual(row["reconnect"]["requests"], 5)
        self.assertEqual(row["reconnect"]["scope"], "session-only")
        self.assertIn("Session-only reconnect wave (GET /v1/session)", table)
        self.assertEqual(row["progressing_streams"], 10)
        self.assertGreater(row["hold"]["rps"], 0)
        self.assertEqual(self.hits["/v1/social/presence"], 50)
        self.assertIn("POST /v1/decks", row["routes"])
        self.assertIn("POST /v1/games/:id/commands", table)
        self.assertIn("p99 ms", table)
        self.assertIn("PASS", table)
        await asyncio.sleep(0.65)
        self.assertEqual(self.open, 0)

    async def test_abort_stops_ramp(self):
        self.failure = "/v1/events"
        status, stages, table = await self.invoke("--stages", "10,50")
        self.assertEqual(status, 1)
        (row,) = stages
        self.assertEqual(row["breaker"]["route"], "GET /v1/events")
        self.assertEqual(row["breaker"]["ccu"], 1)
        self.assertIn("ABORT at 1 CCU", table)

    async def test_unhealthy_preflight(self):
        self.failure = "/health"
        status, stages, _ = await self.invoke("--smoke")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["ccu"], 0)
        self.assertEqual(self.hits["/v1/session"], 0)

    async def test_stalled_stream_error_body(self):
        self.hang_stream_error = True
        with patch.object(workload, "COUNTDOWN", 0):
            async with asyncio.timeout(5):
                status, stages, _ = await self.invoke("--smoke", "--ramp-seconds", "0.5")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["route"], STREAM)
        self.assertGreater(stages[0]["routes"][STREAM]["status"]["503"], 0)

    async def test_empty_ack_aborts(self):
        self.empty_ack = True
        with patch.object(workload, "COUNTDOWN", 0):
            status, stages, _ = await self.invoke("--smoke", "--ramp-seconds", "0.5")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["reason"], "invalid command acknowledgement")
        self.assertEqual(stages[0]["games_with_actions"], 0)

    async def test_keepalive_only_after_one_ack(self):
        self.stalled = True
        with patch.object(workload, "COUNTDOWN", 0):
            status, stages, _ = await self.invoke("--smoke", "--seconds", "1", "--ramp-seconds", "0.5")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["routes"][workload.COMMANDS]["requests"], 5)
        self.assertEqual(stages[0]["breaker"]["reason"], "stalled game snapshot")

    async def test_reconnect_identity_mismatch(self):
        self.swap_identity = True
        with patch.object(workload, "COUNTDOWN", 0):
            status, stages, _ = await self.invoke("--smoke", "--burst-reconnect", "--seconds", "2")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["reason"], "reconnect identity mismatch")

    async def test_transition_traffic(self):
        for reason in ("5xx", "p95"):
            with self.subTest(reason=reason), patch.object(workload, "COUNTDOWN", 0):
                self.failure, self.slow = None, False
                self.games.clear()

                async def finish(reason=reason):
                    if reason == "5xx":
                        self.failure = "/v1/events"
                    else:
                        self.slow = True
                    await asyncio.sleep(2)
                    return {}

                db = unittest.mock.AsyncMock()
                db.finish.side_effect = finish
                status, stages, table = await self.invoke(
                    "--stages",
                    "10,20",
                    "--ramp-seconds",
                    "0.5",
                    "--seconds",
                    "2",
                    "--max-p95-ms",
                    "350",
                    db=db,
                )
                self.assertEqual(status, 1, table)
                (row,) = stages
                self.assertEqual(row["breaker"]["reason"], reason, table)
                self.assertEqual(row["breaker"]["ccu"], 10)
                if reason == "5xx":
                    self.assertGreater(row["routes"]["GET /v1/events"]["status"]["503"], 0)
                else:
                    self.assertGreater(row["p99_ms"], 350)
                db.finish.assert_awaited_once()

    async def test_sql_snapshots_share_boundary(self):
        monitor = Monitor("fixture")
        reads = [[{"id": "1", "query": "SELECT 1", "calls": n, "ms": n}] for n in (0, 4, 11)]
        with patch.object(monitor, "query", side_effect=reads), patch.object(monitor, "sample"):
            for expected in (4, 7):
                await monitor.begin()
                self.assertEqual((await monitor.finish())["hotspots"][0]["calls"], expected)

    async def test_slow_tail_stops_ramp(self):
        self.slow = True
        status, stages, _ = await self.invoke("--stages", "10,50", "--max-p95-ms", "25")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["reason"], "p95")
        self.assertEqual(len(stages), 1)

    async def test_redirect_never_followed(self):
        self.redirect = True
        status, stages, _ = await self.invoke("--smoke")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["route"], "GET /v1/session")
        self.assertEqual(self.hits["/redirected"], 0)

    async def test_reused_accounts_rejected(self):
        owner = str(uuid4())
        self.users = dict.fromkeys(self.users, owner)
        status, stages, _ = await self.invoke("--smoke")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["ccu"], 1)
        self.assertIn("duplicate", stages[0]["breaker"]["reason"])

    async def test_live_streams_drained_on_abort(self):
        self.fail_after_open = True
        status, stages, _ = await self.invoke("--smoke", "--ramp-seconds", "1")
        self.assertEqual(status, 1)
        self.assertEqual(stages[0]["breaker"]["route"], "POST /v1/games/:id/commands")
        self.assertGreater(stages[0]["breaker"]["open_sse"], 0)
        await asyncio.sleep(0.65)
        self.assertEqual(self.open, 0)

    async def test_continuous_ramp(self):
        status, stages, table = await self.invoke(
            "--stages", "19,20", "--ramp-seconds", "1", "--seconds", "10"
        )
        self.assertEqual(status, 0, table)
        self.assertEqual([s["achieved_ccu"] for s in stages], [19, 20])
        self.assertEqual([s["open_sse"] for s in stages], [2, 4])
        self.assertEqual(self.hits["/v1/session"], 20)
        self.assertEqual(sum(s["routes"][STREAM]["requests"] for s in stages), 4)

    async def test_proxy(self):

        async with (
            proxy([str(self.server.make_url("/")).rstrip("/")]) as base,
            aiohttp.ClientSession() as http,
        ):
            async with http.get(base + "/health") as response:
                self.assertTrue((await response.json())["data"]["gameplayEnabled"])
            async with http.get(
                base + "/v1/session",
                headers={"X-Load-Player": "0", "Authorization": "Bearer " + next(iter(self.users))},
            ) as response:
                self.assertEqual((await response.json())["data"]["state"], "active")
