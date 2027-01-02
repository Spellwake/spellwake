"""Stage-local samples from the owned database only. Never reset shared counters."""

import asyncio
import json
import re
import subprocess
from typing import Any

# Return operation/function names only. Raw query text can contain secrets, even
# when pg_stat_statements normally replaces SQL literals with parameters.
STATEMENTS = """
SELECT coalesce(json_agg(s),'[]') FROM (
  SELECT queryid::text AS id, sum(calls) AS calls, sum(total_exec_time) AS ms,
    left(min(regexp_replace(query, '[[:space:]]+', ' ', 'g')), 2048) AS query
  FROM extensions.pg_stat_statements
  WHERE dbid = (SELECT oid FROM pg_database WHERE datname=current_database())
    AND userid IN (SELECT oid FROM pg_roles WHERE rolname IN
        ('authenticated','service_role','authenticator','supabase_auth_admin'))
  GROUP BY queryid
) s
"""


def hotspots(before: list[dict], after: list[dict]) -> list[dict]:
    previous = {row["id"]: row for row in before}
    result = []
    for row in after:
        old = previous.get(row["id"], {})
        calls = row["calls"] - old.get("calls", 0)
        ms = row["ms"] - old.get("ms", 0)
        if calls <= 0 or ms < 0:
            continue
        name = re.search(r'\bapp"?\."?([a-z_][a-z_0-9]*)', row["query"], re.IGNORECASE)
        verb = re.match(r"(select|insert|update|delete|with|call)\b", row["query"].strip(), re.IGNORECASE)
        label = verb[1].upper() if verb else "SQL"
        if name:
            label += " app." + name[1]
        result.append({"id": row["id"], "sql": label, "calls": calls, "ms": round(ms, 2)})
    return sorted(result, key=lambda row: row["ms"], reverse=True)[:10]


def mib(value: str) -> float:
    match = re.fullmatch(r"([\d.]+)([KMGT]?i?B)", value.strip())
    if not match:
        raise ValueError("Unknown docker memory unit")
    unit = match[2]
    return round(
        float(match[1])
        * (1024 if "i" in unit else 1000) ** " KMGT".index(unit[0] if unit != "B" else " ")
        / 2**20,
        2,
    )


class Monitor:
    """Use docker exec over the owned socket instead of exposing a database URI."""

    def __init__(self, container: str):
        self.container = container
        self.task: asyncio.Task | None = None
        self.before: list[dict] | None = None

    def docker(self, *args: str, sql: str | None = None) -> str:
        return subprocess.run(
            ["docker", *args], input=sql, text=True, check=True, capture_output=True, timeout=10
        ).stdout.strip()

    def query(self, sql: str) -> Any:
        return json.loads(
            self.docker(
                "exec",
                "-i",
                self.container,
                "psql",
                "-XqAt",
                "-U",
                "supabase_admin",
                "-d",
                "postgres",
                "-v",
                "ON_ERROR_STOP=1",
                sql=sql,
            )
        )

    def sample(self) -> None:
        active, total = self.query("""
            SELECT json_build_array(count(*) FILTER (WHERE state='active'), count(*))
            FROM pg_stat_activity WHERE backend_type='client backend' AND pid<>pg_backend_pid()
        """)
        cpu, ram = self.docker(
            "stats", "--no-stream", "--format", "{{.CPUPerc}} {{.MemUsage}}", self.container
        ).split()[:2]
        for name, n in {
            "active": active,
            "connections": total,
            "cpu_pct": float(cpu.rstrip("%")),
            "ram_mib": mib(ram),
        }.items():
            self.peaks[name] = max(self.peaks.get(name, 0), n)

    async def sample_loop(self) -> None:
        while True:
            await asyncio.to_thread(self.sample)
            if self.done.is_set():
                return
            await asyncio.sleep(0.25)

    async def begin(self) -> None:
        if self.before is None:
            self.before = await asyncio.to_thread(self.query, STATEMENTS)
        self.peaks: dict[str, float] = {}
        self.done = asyncio.Event()
        self.task = asyncio.create_task(self.sample_loop())

    async def finish(self) -> dict:
        self.done.set()
        await self.task
        after = await asyncio.to_thread(self.query, STATEMENTS)
        result = {**self.peaks, "hotspots": hotspots(self.before, after)}
        # The same snapshot ends one interval and starts the next. Players
        # continue running while the driver publishes each stage report.
        self.before = after
        return result

    async def close(self) -> None:
        if self.task:
            self.done.set()
            await self.task
