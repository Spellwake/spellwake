"""Prepare the next version in the promotion PR, without committing to dev."""
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

CONFIG = "src-tauri/tauri.conf.json"
CARGO = "src-tauri/Cargo.toml"
LOCK = "src-tauri/Cargo.lock"


def parse(version):
    if not re.fullmatch(r"(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)", version):
        raise ValueError("Expected a numeric application version")
    parts = tuple(map(int, version.split(".")))
    if max(parts) > 65535:
        raise ValueError("Version exceeds the Windows installer range")
    return parts


def next_version(dev, staging):
    current = parse(staging)
    if parse(dev) > current:
        return dev
    major, minor, patch = current
    result = f"{major}.{minor}.{patch + 1}"
    parse(result)
    return result


def versioned_tree(source, target, floor_refs=(), *, bump_version=True):
    """Normalize only version fields to identify no-ops, then allocate one patch per merge."""
    with tempfile.TemporaryDirectory() as temp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(temp) / "index"))

        def git(*args, data=None):
            return subprocess.check_output(["git", *args], env=env, input=data)

        def read(ref, path):
            return git("show", f"{ref}:{path}").decode("utf8")

        git("read-tree", source)
        originals = {path: read(source, path) for path in (CONFIG, CARGO, LOCK)}
        dev = json.loads(originals[CONFIG])["version"]
        base = json.loads(read(target, CONFIG))["version"]
        parse(dev)
        parse(base)
        floor = base
        for ref in floor_refs:
            candidate = json.loads(read(ref, CONFIG))["version"]
            if parse(candidate) > parse(floor):
                floor = candidate

        def tree(version):
            patterns = {
                CONFIG: r'(^\s*"version"\s*:\s*")',
                CARGO: r'(\[package\]\nname = "spellwake-app"\nversion = ")',
                LOCK: r'(\[\[package\]\]\nname = "spellwake-app"\nversion = ")',
            }
            for path, prefix in patterns.items():
                new, count = re.subn(prefix + re.escape(dev) + '"',
                                    lambda m: m[1] + version + '"', originals[path], flags=re.M)
                if count != 1:
                    raise ValueError(f"Expected one matching package version in {path}")
                blob = git("hash-object", "-w", "--stdin", data=new.encode()).decode().strip()
                git("update-index", "--cacheinfo", f"100644,{blob},{path}")
            return git("write-tree").decode().strip()

        if parse(dev) <= parse(base):
            normalized = tree(base)
            if normalized == git("rev-parse", target + "^{tree}").decode().strip():
                return normalized, base
        if not bump_version and parse(dev) <= parse(floor):
            return tree(floor), floor
        version = next_version(dev, floor)
        return tree(version), version
