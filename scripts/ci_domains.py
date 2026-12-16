"""Run isolated partitions of the domain registry and publish one ordered report."""
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

import health_checks as health

OUT = Path("domain-health-out")
PARTS = OUT / "parts"


def partitions(domains):
    core = [d.slug for d in domains if d.category == "core-engine"]
    app = [d.slug for d in domains if d.category != "core-engine"]
    return {"app-a": app[::2], "app-b": app[1::2], "rules": core}


def run(part):
    slugs = partitions(health.DOMAINS)[part]
    if not slugs:
        raise ValueError(f"Empty domain partition {part}")
    PARTS.mkdir(parents=True, exist_ok=True)
    command = [sys.executable, str(Path(health.__file__)), "--include-browser-e2e",
               "--output", str(PARTS / f"{part}.json")]
    if part != "rules":
        command.append("--skip-benchmarks")
    for slug in slugs:
        command.extend(["--domain", slug])
    return subprocess.call(command)


def combine(domains, reports):
    expected = partitions(domains)
    if reports.keys() != expected.keys():
        raise ValueError("Incomplete or unexpected domain partitions")
    results = {}
    for part, slugs in expected.items():
        report = reports[part]
        if (report["schemaVersion"] != 1 or report["registryPath"] != "tests/registry.json"
                or report["liveProvidersActivated"] is not False
                or report["postgresContainerDetected"] is not True):
            raise ValueError(f"Unexpected environment in {part}")
        if [d["slug"] for d in report["domains"]] != slugs:
            raise ValueError(f"Missing, duplicate or unexpected domains in {part}")
        if ("rulesBenchmarks" in report) != (part == "rules"):
            raise ValueError(f"Wrong benchmark coverage in {part}")
        for domain in report["domains"]:
            if domain["slug"] in results:
                raise ValueError("Duplicate domain in registry")
            results[domain["slug"]] = domain
    return {
        **reports["rules"],
        "generatedAt": datetime.now(timezone.utc).isoformat(),
        "domains": [results[d.slug] for d in domains],
    }


def publish():
    reports = {p.stem: json.loads(p.read_text()) for p in PARTS.glob("*.json")}
    report = combine(health.DOMAINS, reports)
    health.badge_svg.write_atomic_json(OUT / "health-status.json", report)
    health.write_domain_badges(report, OUT / "badges")
    return int(report["rulesBenchmarks"]["status"] == "failing" or
               any(d["localStatus"] == "failing" for d in report["domains"]))


if __name__ == "__main__":
    sys.exit(publish() if sys.argv[1] == "combine" else run(sys.argv[1]))
