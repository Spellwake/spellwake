"""Play wire contracts for browsing, two-seat event admission and native play."""

import asyncio
import json
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING
from uuid import UUID, uuid4

if TYPE_CHECKING:
    from .runner import Run

VERSION = json.loads(
    (Path(__file__).resolve().parents[4] / "src-tauri/tauri.conf.json").read_text(encoding="utf-8")
)["version"]
BROWSE = (
    "account",
    "decks?limit=100",
    "inventory",
    "cosmetics",
    "catalogue/cards",
    "supply/shop",
    "social/status",
    "catalogue/cards",
)
SEARCH = ("swamp", "island", "goblin", "dragon", "forest", "angel", "elf", "lotus")
HEARTBEAT = 65
STREAM = "POST /v1/games/:id/stream"


def matches(ccu: int) -> int:
    """Each complete group of ten contributes one pair. Existing roles stay fixed."""
    return ccu // 10


@dataclass(frozen=True)
class Player:
    index: int
    token: str
    revision: str

    def headers(self, local: bool) -> dict[str, str]:
        headers = {"Authorization": "Bearer " + self.token, "X-Spellwake-Version": VERSION}
        if local:
            headers["X-Load-Player"] = str(self.index)
        return headers


@dataclass(frozen=True)
class Roster:
    format_id: str
    profile_id: str
    players: list[Player]

    @classmethod
    def read(cls, path: Path, count: int) -> "Roster":
        raw = json.loads(path.read_text(encoding="utf-8"))
        players = [
            Player(i, row["token"], str(UUID(row["deckRevisionId"])))
            for i, row in enumerate(raw["players"][:count])
        ]
        if (
            len(players) != count
            or len({p.token for p in players}) != count
            or any(
                not p.token.isascii() or not p.token.isprintable() or not p.token or " " in p.token
                for p in players
            )
        ):
            raise ValueError("Expected distinct bearer tokens for the full ramp")
        return cls(str(UUID(raw["formatId"])), str(UUID(raw["tableProfileRevisionId"])), players)

    def table(self, host: Player) -> dict:
        return {
            "requestId": str(uuid4()),
            "params": {
                "title": "Commander Pod",
                "playMode": "open",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": self.profile_id,
                "formatId": self.format_id,
                "targetSeats": 2,
                "visibility": "open",
                "hostDeckRevisionId": host.revision,
            },
        }


async def presence(run: "Run", player: Player) -> None:
    while True:
        started = asyncio.get_running_loop().time()
        await run.call(player, "/v1/social/presence", {"status": "online"})
        await asyncio.sleep(max(0, HEARTBEAT + started - asyncio.get_running_loop().time()))


async def browse(run: "Run", player: Player) -> None:
    # Deterministic offsets decorrelate screens, searches and writes across users.
    i = player.index
    interval = 1 if run.options.smoke else 10
    tick = 0
    while True:
        await run.call(player, "/v1/events?limit=50")
        await asyncio.sleep(interval / 2)
        page = BROWSE[(i + tick) % len(BROWSE)]
        if page == "catalogue/cards":
            page += "?query=" + SEARCH[(i // 3 + tick) % len(SEARCH)] + "&limit=40"
        await run.call(player, "/v1/" + page)
        if (i + tick) % 30 == 0:
            await run.call(
                player,
                "/v1/decks",
                {
                    "requestId": str(uuid4()),
                    "name": f"Test deck {i} {tick}",
                    "mode": "open",
                    "formatId": run.roster.format_id,
                },
            )
        tick += 1
        await asyncio.sleep(interval / 2)


def action(snapshot: dict) -> dict | None:
    """Use only offered handles for this viewer and revision."""
    seat = snapshot["viewerSeatId"]
    for choice in snapshot["decisions"]:
        if seat not in choice["respondingSeatIds"]:
            continue
        domain = choice["domain"]
        if choice["kind"] == "mulligan":
            keep = next(o for o in domain["options"] if o["label"].lower().startswith("keep"))
            response = {"kind": "option", "option": keep["handle"]}
        elif choice["kind"] in ("declare-attackers", "declare-blockers"):
            response = {"kind": choice["kind"].removeprefix("declare-"), "assignments": []}
        elif domain["kind"] == "objects":
            response = {"kind": "objects", "objects": domain["objects"][: int(domain["minimum"])]}
        else:
            raise ValueError("Unsupported game decision")
        return {"kind": "choose", "decision": choice["decision"], "response": response}
    if seat in (snapshot.get("turn") or {}).get("prioritySeatIds", []):
        if snapshot.get("landPlayOffers"):
            return {"kind": "play-land", "source": snapshot["landPlayOffers"][0]}
        return {"kind": "pass"}
    return None


async def play(run: "Run", player: Player, game: str, context: str) -> None:
    path = f"/v1/games/{game}"
    prior = None
    async with run.stream(
        player, path + "/stream", {"gameId": game, "contextId": context, "cursor": None}
    ) as body:
        while True:
            line = await asyncio.wait_for(body.readline(), timeout=15)
            if not line:
                run.trip("SSE EOF", STREAM)
                return
            if not line.startswith(b"data:"):
                continue
            frame = json.loads(line[5:])["data"]
            snapshot = frame["snapshot"]
            basis = snapshot["basis"]
            if basis["gameId"] != game or basis["contextId"] != context:
                raise ValueError("Unexpected stream scope")
            run.streams.add(player.index)
            if basis == prior:
                continue
            prior = basis
            if intent := action(snapshot):
                await asyncio.sleep(0.2 if run.options.smoke else 2 + player.index % 3)
                await run.call(
                    player,
                    path + "/commands",
                    {"requestId": str(uuid4()), "basis": basis, "action": intent},
                )
                run.acted.add(game)


async def match(run: "Run", host: Player, guest: Player) -> None:
    created = await run.call(host, "/v1/events", run.roster.table(host))
    path = "/v1/events/" + str(UUID(created["eventId"]))
    await run.call(guest, path + "/join", {"requestId": str(uuid4()), "deckRevisionId": guest.revision})
    for player in (host, guest):
        await run.call(player, path + "/ready", {"ready": True})
    await asyncio.sleep(5.15)  # Server-owned readiness countdown.
    for _ in range(20):
        launch = await run.call(host, path + "/start", {})
        if launch.get("contextId"):
            game, context = str(UUID(launch["gameId"])), str(UUID(launch["contextId"]))
            for player in (host, guest):
                run.spawn(play(run, player, game, context), STREAM)
            return
        active = await run.call(host, "/v1/me/active-session")
        opening = (active.get("activeMatch") or {}).get("opening")
        if opening and not opening.get("preparing") and not opening.get("firstSeatId"):
            chooser = host if opening["yourChoice"] else guest
            game = str(UUID(opening["gameId"]))
            await run.call(chooser, f"/v1/games/{game}/opening-choice", {"gameId": game, "playFirst": True})
        await asyncio.sleep(0.5)
    run.trip("match did not open", "POST /v1/events/:id/start")
