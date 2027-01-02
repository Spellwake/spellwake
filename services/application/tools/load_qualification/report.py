"""Bounded millisecond histograms and route-level circuit attribution."""

from collections import Counter, defaultdict
from dataclasses import dataclass, field
from math import ceil
from typing import Any


@dataclass
class Histogram:
    latency: Counter[int] = field(default_factory=Counter)
    status: Counter[str] = field(default_factory=Counter)

    def add(self, code: int, ms: float) -> None:
        self.latency[ceil(ms)] += 1
        self.status[f"{code // 100}xx" if code else "transport"] += 1
        if code in (429, 503):
            self.status[str(code)] += 1

    def summary(self) -> dict[str, Any]:
        count = self.latency.total()
        times = sorted(self.latency.items())
        status = {key: self.status[key] for key in ("2xx", "4xx", "429", "503", "5xx", "transport")}
        result = {"requests": count, "status": {**status, **self.status}}
        for p in (50, 95, 99):
            rank = ceil(count * p / 100)
            for ms, n in times:
                rank -= n
                if rank <= 0:
                    result[f"p{p}_ms"] = ms
                    break
        return result


class Metrics:
    def __init__(self) -> None:
        self.overall = Histogram()
        self.routes: dict[str, Histogram] = defaultdict(Histogram)

    def record(self, route: str, code: int, ms: float) -> None:
        self.overall.add(code, ms)
        self.routes[route].add(code, ms)

    def breach(self, max_errors: float, max_ms: float) -> tuple[str, str] | None:
        n = self.overall.latency.total()
        if not n:
            return None
        if self.overall.status["5xx"] * 100 > max_errors * n:
            return "5xx", max(self.routes, key=lambda r: self.routes[r].status["5xx"])
        if self.overall.status["transport"]:
            return "transport", max(self.routes, key=lambda r: self.routes[r].status["transport"])
        # Attribute the tail to the route contributing the most over-budget samples.
        slow = {r: sum(n for ms, n in h.latency.items() if ms > max_ms) for r, h in self.routes.items()}
        if sum(slow.values()) * 100 > 5 * n:
            return "p95", max(slow, key=slow.get)
        return None

    def summary(self, elapsed: float) -> dict[str, Any]:
        total = self.overall.summary()
        return {
            **total,
            "seconds": round(elapsed, 3),
            "rps": round(total["requests"] / max(elapsed, 0.001), 2),
            "routes": {r: h.summary() for r, h in sorted(self.routes.items())},
        }


def markdown(stage: dict) -> str:
    broken = stage["breaker"]
    verdict = (
        f"ABORT at {broken['ccu']:,} CCU ({broken['reason']}, {broken['route']})" if broken else "PASS"
    )
    lines = [
        f"### {stage['target_ccu']:,} CCU · {verdict}",
        (
            f"{stage['achieved_ccu']:,} authenticated · {stage['open_sse']:,} open streams · "
            f"{stage['rps']} RPS · {stage['seconds']} s"
        ),
        "",
        "| Route | Count | p50 ms | p95 ms | p99 ms | 2xx | 4xx | 429 | 503 | 5xx | Network |",
        "|:--|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|",
    ]
    for name, row in [("Overall", stage), *stage["routes"].items()]:
        values = [
            name,
            row["requests"],
            *(row.get(f"p{p}_ms", "-") for p in (50, 95, 99)),
            *(row["status"].get(code, 0) for code in ("2xx", "4xx", "429", "503", "5xx", "transport")),
        ]
        lines.append("| " + " | ".join(map(str, values)) + " |")
    if hold := stage.get("hold"):
        lines.extend(
            [
                "",
                (
                    f"At full load for {hold['seconds']} s · {hold['rps']} RPS · "
                    f"p95 {hold.get('p95_ms', '-')} ms · {stage['games_with_actions']} active games · "
                    f"{stage['progressing_streams']} advancing streams"
                ),
            ]
        )
    if wave := stage.get("reconnect"):
        lines.append(
            f"\nSession-only reconnect wave (GET /v1/session) · {wave['requests']} verified · "
            f"p95 {wave.get('p95_ms', '-')} ms · {wave['seconds']} s"
        )
    if db := stage.get("postgres"):
        lines.extend(
            [
                "",
                (
                    f"Postgres peaks · {db['cpu_pct']}% CPU · {db['ram_mib']} MiB · "
                    f"{db['active']} active / {db['connections']} connections"
                ),
                "",
                "| Query ID | SQL | Calls | Execution ms |",
                "|---|---|---:|---:|",
            ]
        )
        for row in db["hotspots"]:
            lines.append(f"| {row['id']} | {row['sql']} | {row['calls']} | {row['ms']} |")
    return "\n".join(lines) + "\n"
