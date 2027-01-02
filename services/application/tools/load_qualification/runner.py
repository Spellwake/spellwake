"""Continuous ramp. Authenticated players and native streams survive stage changes."""

import asyncio
import json
import re
import time
from collections import Counter
from collections.abc import AsyncIterator, Coroutine
from contextlib import asynccontextmanager
from uuid import UUID

import aiohttp

from .report import Metrics, markdown
from .workload import (
    BROWSE,
    STREAM,
    VERSION,
    Player,
    Roster,
    browse,
    match,
    matches,
    presence,
)

BROWSING = {"/v1/" + page.split("?")[0] for page in (*BROWSE, "events")}


class Stop(Exception):
    """A failed operation already captured in the stage report."""


def route(method: str, path: str) -> str:
    return method + " " + re.sub(r"/[0-9a-f-]{36}(?=/|$)", "/:id", path.split("?")[0])


class Run:
    def __init__(self, options, url: str, roster: Roster, http: aiohttp.ClientSession, db=None):
        self.options, self.url, self.roster, self.http, self.db = options, url, roster, http, db
        self.tasks: set[asyncio.Task] = set()
        self.accounts: set[str] = set()
        self.identity: dict[int, str] = {}
        self.streams: set[int] = set()
        self.acted: Counter[str] = Counter()
        self.advanced: set[int] = set()
        self.last_progress: dict[int, float] = {}
        self.stop = asyncio.Event()
        self.stopped_at: float | None = None
        self.breaker = None
        self.metrics = Metrics()
        self.window = Metrics()
        self.local = options.mode == "local-small"
        self.waiting_host: asyncio.Task | None = None
        self.hold: Metrics | None = None

    def trip(self, reason: str, name: str) -> None:
        if not self.stop.is_set():
            self.stopped_at = time.monotonic()
            self.breaker = {
                "ccu": len(self.accounts),
                "reason": reason,
                "route": name,
                "open_sse": len(self.streams),
            }
            self.stop.set()
            # A slow telemetry query must never delay stopping player traffic.
            for task in self.tasks:
                if task is not asyncio.current_task():
                    task.cancel()

    def spawn(self, coroutine: Coroutine, name: str) -> asyncio.Task:
        def finished(task: asyncio.Task) -> None:
            self.tasks.discard(task)
            if not task.cancelled() and (exc := task.exception()) and not isinstance(exc, Stop):
                self.trip(type(exc).__name__, name)

        task = asyncio.create_task(coroutine)
        self.tasks.add(task)
        task.add_done_callback(finished)
        return task

    async def drain(self) -> None:
        pending = list(self.tasks)
        for task in pending:
            task.cancel()
        await asyncio.gather(*pending, return_exceptions=True)

    def record(self, name: str, code: int, started: float) -> None:
        ms = (time.monotonic() - started) * 1000
        for metrics in (self.metrics, self.window):
            metrics.record(name, code, ms)
        if self.hold:
            self.hold.record(name, code, ms)

    @asynccontextmanager
    async def request(
        self, player: Player, path: str, body: dict | None, stream: bool = False
    ) -> AsyncIterator[aiohttp.ClientResponse]:
        if self.stop.is_set():
            raise Stop()
        method = "GET" if body is None else "POST"
        name = route(method, path)
        headers = player.headers(self.local)
        if stream:
            headers["Accept"] = "text/event-stream"
        started = time.monotonic()
        measured = False
        try:
            async with self.http.request(
                method,
                self.url + path,
                json=body,
                headers=headers,
                allow_redirects=False,
                timeout=aiohttp.ClientTimeout(total=None if stream else 20, connect=10, sock_read=15),
                read_bufsize=524288 if stream else 65536,
            ) as response:
                if not stream:
                    await response.read()
                self.record(name, response.status, started)
                measured = True
                if stream and response.status != 200:
                    # No error body is needed. Close at headers even on an endless trickle.
                    response.close()
                    self.trip(f"HTTP {response.status}", name)
                    raise Stop()
                if not 200 <= response.status < 300:
                    # A failed dependency cannot yield meaningful follow-up traffic.
                    if response.status >= 500:
                        breach = self.metrics.breach(self.options.max_5xx_pct, self.options.max_p95_ms)
                        if breach:
                            self.trip(*breach)
                        elif method == "GET" and path.split("?")[0] in BROWSING:
                            yield response
                            return
                    self.trip(f"HTTP {response.status}", name)
                    raise Stop()
                yield response
        except (aiohttp.ClientError, TimeoutError) as exc:
            if not measured:
                self.record(name, 0, started)
            self.trip(type(exc).__name__, name)
            raise Stop() from None

    async def call(self, player: Player, path: str, body: dict | None = None) -> dict:
        async with self.request(player, path, body) as response:
            if response.status >= 500:
                return {}
            try:
                value = await response.json()
                if value["status"] == "success":
                    return value["data"]
            except (ValueError, KeyError, TypeError, aiohttp.ContentTypeError):
                pass
            self.trip("invalid response", route(response.method, path))
            raise Stop()

    @asynccontextmanager
    async def stream(self, player: Player, path: str, body: dict) -> AsyncIterator[aiohttp.StreamReader]:
        async with self.request(player, path, body, stream=True) as response:
            if response.content_type != "text/event-stream":
                self.trip("invalid stream", STREAM)
                raise Stop()
            try:
                yield response.content
            finally:
                self.streams.discard(player.index)

    async def health(self) -> None:
        try:
            async with self.http.get(
                self.url + "/health", allow_redirects=False, timeout=aiohttp.ClientTimeout(total=3)
            ) as response:
                value = await response.json()
                if (
                    response.status == 200
                    and value["status"] == "success"
                    and value["data"]["gameplayEnabled"] is True
                ):
                    return
        except (aiohttp.ClientError, TimeoutError, ValueError, KeyError, TypeError):
            pass
        self.trip("unhealthy", "GET /health")

    async def login(self, player: Player) -> None:
        session = await self.call(player, "/v1/session")
        if session.get("state") != "active" or not session.get("accountId"):
            self.trip("inactive account", "GET /v1/session")
            raise Stop()
        account = str(UUID(session["accountId"]))
        if account in self.accounts:
            self.trip("inactive or duplicate account", "GET /v1/session")
            raise Stop()
        self.accounts.add(account)
        self.identity[player.index] = account
        self.spawn(presence(self, player), "POST /v1/social/presence")

    async def watchdog(self) -> None:
        """Check windows independently of stage, telemetry and reconnect waits."""
        next_health = time.monotonic() + 5
        while not self.stop.is_set():
            await asyncio.sleep(1)
            self.check(self.window)
            self.window = Metrics()
            if self.last_progress and time.monotonic() - min(self.last_progress.values()) > 15:
                self.trip("stalled game snapshot", STREAM)
            if not self.stop.is_set() and time.monotonic() >= next_health:
                self.spawn(self.health(), "GET /health")
                next_health = time.monotonic() + 5

    async def admit(self, first: int, size: int) -> None:
        players = self.roster.players[first : first + size]
        for player in players:
            await self.login(player)
        if first % 10 == 9:
            # The previous stage ended with an unmatched host browsing the lobby.
            self.waiting_host.cancel()
            await match(self, self.roster.players[first - 1], players[0])
        elif size == 2:
            await match(self, *players)
        else:
            if first % 10 == 8:
                self.waiting_host = asyncio.current_task()
            await browse(self, players[0])

    async def ramp(self, previous: int, target: int) -> None:
        # The last two players in every ten join together, even at odd stage sizes.
        start = time.monotonic()
        index = previous
        while index < target and not self.stop.is_set():
            due = start + self.options.ramp_seconds * (index - previous) / (target - previous)
            await asyncio.sleep(max(0, due - time.monotonic()))
            size = 2 if index % 10 == 8 and index + 1 < target else 1
            self.spawn(self.admit(index, size), "match admission" if size == 2 else "browsing")
            index += size

    async def reconnect(self, target: int) -> dict:
        started = time.monotonic()
        wave = Metrics()

        async def verify(player: Player) -> None:
            before = time.monotonic()
            data = await self.call(player, "/v1/session")
            if data.get("state") != "active" or data.get("accountId") != self.identity[player.index]:
                self.trip("reconnect identity mismatch", "GET /v1/session")
                return
            wave.record("GET /v1/session", 200, (time.monotonic() - before) * 1000)

        pending = {self.spawn(verify(p), "GET /v1/session") for p in self.roster.players[: target // 10]}
        while pending and not self.stop.is_set():
            _, pending = await asyncio.wait(pending, timeout=0.25)
            self.check(wave)
            self.check(self.window)
        return {"scope": "session-only", **wave.summary(time.monotonic() - started)}

    def check(self, metrics: Metrics) -> None:
        if breach := metrics.breach(self.options.max_5xx_pct, self.options.max_p95_ms):
            self.trip(*breach)

    async def stage(self, previous: int, target: int) -> dict:
        self.metrics = Metrics()
        self.hold = None
        self.acted.clear()
        self.advanced.clear()
        start = time.monotonic()
        if self.db:
            await self.db.begin()
        await self.health()
        if not self.stop.is_set():
            self.spawn(self.ramp(previous, target), "ramp")
        ready = None
        burst = None
        deadline = start + self.options.ramp_seconds + 45
        while not self.stop.is_set():
            now = time.monotonic()
            if ready is None and len(self.accounts) == target and len(self.streams) == 2 * matches(target):
                ready = now
                self.hold = Metrics()
                self.acted.clear()
                self.advanced.clear()
            if ready is None and now > deadline:
                self.trip(
                    "admission timeout", STREAM if len(self.accounts) == target else "GET /v1/session"
                )
                break
            if ready is not None:
                if self.options.burst_reconnect and not burst and now >= ready + self.options.seconds / 2:
                    burst = await self.reconnect(target)
                if now >= ready + self.options.seconds:
                    break
            try:
                await asyncio.wait_for(self.stop.wait(), 1)
            except TimeoutError:
                pass

        if not self.stop.is_set():
            await self.health()
        # A stage owns all completions until its report is frozen. Do not yield
        # between the last checks and the next stage's metrics handoff.
        postgres = await self.db.finish() if self.db else None
        self.check(self.window)
        self.check(self.metrics)
        if self.hold:
            self.check(self.hold)
        if len(self.streams) != 2 * matches(target):
            self.trip("incomplete streams", STREAM)
        if len(self.advanced) < 2 * matches(target):
            self.trip("stalled game snapshot", STREAM)
        active_games = sum(n >= 2 for n in self.acted.values())
        if active_games < matches(target):
            self.trip("insufficient game actions", "POST /v1/games/:id/commands")
        end = self.stopped_at or time.monotonic()
        result = {
            **self.metrics.summary(end - start),
            "target_ccu": target,
            "achieved_ccu": len(self.accounts),
            "open_sse": self.breaker["open_sse"] if self.breaker else len(self.streams),
            "hold_seconds": round(end - ready, 3) if ready else 0,
            "hold": self.hold.summary(end - ready) if ready else None,
            "reconnect": burst,
            "games_with_actions": active_games,
            "progressing_streams": len(self.advanced),
            "breaker": self.breaker,
        }
        if self.stop.is_set() or target == self.options.stages[-1]:
            await self.drain()
        if postgres is not None:
            result["postgres"] = postgres
        return result

    async def execute(self) -> list[dict]:
        results = []
        previous = 0
        try:
            self.spawn(self.watchdog(), "GET /health")
            for target in self.options.stages:
                result = await self.stage(previous, target)
                results.append(result)
                print(markdown(result), flush=True)
                if self.options.out_json:
                    self.options.out_json.write_text(
                        json.dumps(
                            {
                                "mode": self.options.mode,
                                "version": VERSION,
                                "replicas": self.options.replicas,
                                "ramp_seconds": self.options.ramp_seconds,
                                "seconds": self.options.seconds,
                                "burst_reconnect": self.options.burst_reconnect,
                                "max_5xx_pct": self.options.max_5xx_pct,
                                "max_p95_ms": self.options.max_p95_ms,
                                "stages": results,
                            },
                            indent=2,
                        )
                        + "\n",
                        encoding="utf-8",
                    )
                if self.stop.is_set():
                    break
                previous = target
        finally:
            await self.drain()
        return results
