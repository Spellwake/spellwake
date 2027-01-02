"""Run via unittest from the repository root. No hosted service or secret required."""

import asyncio
import io
import json
import unittest
from collections import Counter
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import uuid4

from aiohttp import web
from aiohttp.test_utils import TestServer

from .__main__ import main, origin, parse
from .local import proxy, replica
from .postgres import hotspots, mib
from .report import Metrics
from .runner import route
from .workload import HEARTBEAT, STREAM, action, matches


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
        with self.assertRaises(ValueError):
            origin("http://load.example", False)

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
            await asyncio.sleep(0.06)
        if path == "/health":
            return web.json_response({"status": "success", "data": {"gameplayEnabled": True}})
        owner = self.users[request.headers["Authorization"].removeprefix("Bearer ")]
        data = {}
        if path == "/v1/session":
            data = {"accountId": owner, "state": "active"}
        elif path == "/v1/events" and request.method == "POST":
            self.assertIn("hostDeckRevisionId", (await request.json())["params"])
            data = {"eventId": str(uuid4())}
        elif path.endswith("/start"):
            if owner not in self.games:
                self.games[owner] = {"gameId": str(uuid4()), "contextId": str(uuid4())}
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
            response = web.StreamResponse(headers={"Content-Type": "text/event-stream"})
            await response.prepare(request)
            self.open += 1
            try:
                for rev in range(100):
                    snapshot = {
                        "viewerSeatId": owner,
                        "basis": {**body, "revision": str(rev), "epoch": "1"},
                        "decisions": [],
                        "turn": {"prioritySeatIds": [owner]},
                    }
                    frame = {"status": "success", "data": {"kind": "snapshot", "snapshot": snapshot}}
                    await response.write(b"data: " + json.dumps(frame).encode() + b"\n\n")
                    await asyncio.sleep(0.5)
            except ConnectionError:
                pass
            finally:
                self.open -= 1
            return response
        elif path.endswith("/commands"):
            self.assertEqual((await request.json())["action"], {"kind": "pass"})
        return web.json_response({"status": "success", "data": data})

    async def invoke(self, *extra):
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
            status = await main(options)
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
            "--stages", "19,20", "--ramp-seconds", "1", "--seconds", "5"
        )
        self.assertEqual(status, 0, table)
        self.assertEqual([s["achieved_ccu"] for s in stages], [19, 20])
        self.assertEqual([s["open_sse"] for s in stages], [2, 4])
        self.assertEqual(self.hits["/v1/session"], 20)
        self.assertEqual(sum(s["routes"][STREAM]["requests"] for s in stages), 4)

    async def test_proxy(self):
        import aiohttp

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
