#!/usr/bin/env python3
"""Public repository boundary, hygiene, and Supabase RLS invariant guard.

Runs both locally (via pre-commit with `--staged`) and in GitHub Actions CI.
Exits non-zero if any private artifact path, local user path, private doc
reference, live secret token, or Supabase RLS/PostgREST regression is detected.
"""
from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

FORBIDDEN_PREFIXES = (
    "docs/",
    "work/",
    ".agents/",
    ".claude/",
    ".codex/",
    ".impeccable/",
    ".quzzar-system-design/",
    ".release-assets/",
)

FORBIDDEN_EXACT_PATHS = {
    "PRODUCT.md",
    "AGENTS.md",
    "CLAUDE.md",
    "skills-lock.json",
}

FORBIDDEN_BASENAMES = {
    ".env",
    ".env.local",
    ".env.production",
    ".env.development",
    ".env.staging",
    "crucible-queue.json",
    "crucible-promote.ts",
}

FORBIDDEN_EXTENSIONS = (
    ".jks",
    ".keystore",
    ".p12",
    ".p8",
    ".mobileprovision",
)

SKIP_CONTENT_PATHS = {
    "scripts/check_public_boundary.py",
    ".gitignore",
    # Immutable SHA-256-pinned historical Forge qualification fixture (`INPUT_SHA256`).
    "crates/reference_tools/src/ordinary_game/library_top/prepared/inputs-v1.json",
}

SKIP_CONTENT_EXTENSIONS = (
    ".lock",
    ".png",
    ".jpg",
    ".jpeg",
    ".webp",
    ".gif",
    ".ico",
    ".woff",
    ".woff2",
    ".ttf",
    ".otf",
    ".glb",
    ".hdr",
    ".bin",
    ".mp4",
    ".webm",
    ".mp3",
    ".wav",
    ".ogg",
    ".gz",
    ".zip",
    ".pdf",
)

CONTENT_RULES: list[tuple[str, str]] = [
    ("local Windows user path", r"(?i:\b[A-Z]:[/\\]{1,2}Users[/\\]{1,2}[^/\\\s\"'`<>|]+)"),
    ("local macOS user path", r"(?<![A-Za-z0-9_.-])/Users/[A-Za-z0-9._-]+/"),
    ("private docs/ file reference", r"(?<![A-Za-z0-9_./-])docs/[A-Za-z0-9_./-]+\.(?:md|json|ts)\b"),
    ("private PRODUCT.md reference", r"\bPRODUCT\.md\b"),
    ("live Stripe secret key", r"\b(?:sk|rk)_live_[A-Za-z0-9]{12,}\b"),
    ("live GitHub token", r"\b(?:ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b"),
    ("live Supabase secret key", r"\bsb_secret_[A-Za-z0-9_-]{20,}\b"),
    ("private cryptographic key block", r"-----BEGIN (?:RSA |EC |DSA |OPENSSH )?PRIVATE KEY-----"),
]

# Fast single-pass prefilter regex; only files matching it get line-by-line rule attribution.
COMBINED_CONTENT_RE = re.compile("|".join(f"(?:{pat})" for _, pat in CONTENT_RULES))
COMPILED_CONTENT_RULES = [(label, re.compile(pat)) for label, pat in CONTENT_RULES]

INTERNAL_ONLY_TABLES = {
    "app.crucible_scheduled_release",
    "app.ai_system_pool_entry",
    "app.moderation_audit_log",
    "app.disposable_email_domain",
}


def run_git(args: list[str]) -> str:
    return subprocess.check_output(
        ["git", *args],
        cwd=REPO_ROOT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


def run_git_bytes(args: list[str]) -> bytes:
    return subprocess.check_output(["git", *args], cwd=REPO_ROOT)


def _decode_nul_paths(raw: bytes) -> list[str]:
    return [os.fsdecode(entry) for entry in raw.split(b"\0") if entry]


def list_target_files(staged: bool) -> list[str]:
    if staged:
        raw = run_git_bytes(
            ["diff", "--cached", "-z", "--no-renames", "--name-only", "--diff-filter=ACMR"]
        )
    else:
        raw = run_git_bytes(["ls-files", "-z"])
    return _decode_nul_paths(raw)


def read_file_text(rel_path: str, staged: bool) -> str | None:
    if staged:
        try:
            raw = subprocess.check_output(
                ["git", "show", f":{rel_path}"],
                cwd=REPO_ROOT,
            )
        except subprocess.CalledProcessError:
            return None
        if b"\x00" in raw[:8192]:
            return None
        return raw.decode("utf-8", errors="replace")
    full = REPO_ROOT / rel_path
    if not full.is_file():
        return None
    raw = full.read_bytes()
    if b"\x00" in raw[:8192]:
        return None
    return raw.decode("utf-8", errors="replace")


def check_paths(files: list[str]) -> list[str]:
    errors: list[str] = []
    for rel in files:
        base = os.path.basename(rel)
        if rel in FORBIDDEN_EXACT_PATHS:
            errors.append(f"[path] Forbidden private file tracked/staged: {rel}")
            continue
        if any(rel.startswith(prefix) for prefix in FORBIDDEN_PREFIXES):
            errors.append(f"[path] Forbidden private directory tracked/staged: {rel}")
            continue
        if base in FORBIDDEN_BASENAMES:
            errors.append(f"[path] Forbidden secret/private basename tracked/staged: {rel}")
            continue
        if base.startswith(".env.") and base != ".env.example":
            errors.append(f"[path] Forbidden environment file tracked/staged: {rel}")
            continue
        if rel.lower().endswith(FORBIDDEN_EXTENSIONS):
            errors.append(f"[path] Forbidden signing/keystore file tracked/staged: {rel}")
    return errors


def list_changed_files_from_base(diff_base: str) -> set[str] | None:
    """Return NUL-delimited paths changed since `diff_base` (or None on error to fail closed)."""
    try:
        raw = run_git_bytes(["diff", "-z", "--no-renames", "--name-only", diff_base])
    except (OSError, subprocess.SubprocessError):
        return None
    return set(_decode_nul_paths(raw))


def check_contents(
    files: list[str],
    staged: bool,
    *,
    changed_benchmarks_only: set[str] | None = None,
) -> list[str]:
    errors: list[str] = []
    for rel in files:
        if rel in SKIP_CONTENT_PATHS:
            continue
        low = rel.lower()
        if low.endswith(SKIP_CONTENT_EXTENSIONS) or low.startswith("bun.lock"):
            continue
        if (
            changed_benchmarks_only is not None
            and low.endswith(".benchmark.json")
            and rel not in changed_benchmarks_only
        ):
            continue
        text = read_file_text(rel, staged)
        if text is None:
            continue
        if not COMBINED_CONTENT_RE.search(text):
            continue
        for lineno, line in enumerate(text.splitlines(), 1):
            if not COMBINED_CONTENT_RE.search(line):
                continue
            for label, pattern in COMPILED_CONTENT_RULES:
                if pattern.search(line):
                    snippet = line.strip()[:120]
                    errors.append(f"[content] {rel}:{lineno} ({label}): {snippet}")
    return errors


def strip_dollar_quoted_bodies(sql: str) -> str:
    """Remove PL/pgSQL dollar-quoted function/DO bodies so DDL regexes stay linear-time."""
    out: list[str] = []
    i = 0
    n = len(sql)
    tag_re = re.compile(r"\$[a-zA-Z0-9_]*\$")
    while i < n:
        m = tag_re.search(sql, i)
        if not m:
            out.append(sql[i:])
            break
        out.append(sql[i : m.start()])
        tag = m.group(0)
        end = sql.find(tag, m.end())
        if end == -1:
            out.append(sql[m.start() :])
            break
        out.append(" '' ")
        i = end + len(tag)
    return "".join(out)


def migration_version_errors(paths: list[str]) -> list[str]:
    versions: dict[str, str] = {}
    errors = []
    for path in paths:
        name = Path(path).name
        version, sep, _ = name.partition("_")
        if not sep or not version.isdigit():
            errors.append(f"[migration] Missing numeric version prefix in {name}")
        elif version in versions:
            errors.append(f"[migration] Duplicate version {version} in {versions[version]} and {name}")
        else:
            versions[version] = name
    return errors


def check_supabase_migrations(staged: bool) -> list[str]:
    pattern = "services/application/supabase/migrations/*.sql"
    mig_paths = sorted(_decode_nul_paths(run_git_bytes(["ls-files", "-z", "--", pattern])))
    if not mig_paths:
        return []

    # Only paths differing from the index require a separate blob read.
    unstaged = (
        set(_decode_nul_paths(run_git_bytes(["diff", "--name-only", "-z", "--", pattern])))
        if staged
        else set()
    )

    re_create_table = re.compile(
        r"\bcreate\s+table\s+(?:if\s+not\s+exists\s+)?([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)",
        re.I,
    )
    re_drop_table = re.compile(
        r"\bdrop\s+table\s+(?:if\s+exists\s+)?([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)",
        re.I,
    )
    re_enable_rls = re.compile(
        r"\balter\s+table\s+(?:if\s+exists\s+)?(?:only\s+)?([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)\s+enable\s+row\s+level\s+security",
        re.I,
    )
    re_create_view = re.compile(
        r"\bcreate\s+(?:or\s+replace\s+)?view\s+([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)\s*(?:with\s*\(([^)]*)\))?",
        re.I,
    )
    re_drop_view = re.compile(
        r"\bdrop\s+view\s+(?:if\s+exists\s+)?([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)",
        re.I,
    )
    re_alter_view = re.compile(
        r"\balter\s+view\s+(?:if\s+exists\s+)?([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)\s+set\s*\(([^)]*)\)",
        re.I,
    )
    re_public_obj = re.compile(
        r"\bcreate\s+(?:or\s+replace\s+)?(?:table|view|function)\s+(?:if\s+not\s+exists\s+)?(public\.[a-zA-Z0-9_]+)",
        re.I,
    )
    re_public_bucket = re.compile(
        r"\binsert\s+into\s+storage\.buckets\s*\([^)]*\bpublic\b[^)]*\)\s*values\s*\([^;]*\btrue\b",
        re.I,
    )
    re_grant_head = re.compile(r"^\s*(grant|revoke)\b", re.I)
    re_grant_split = re.compile(r"\s+\b(to|from)\b\s+", re.I)
    re_on_split = re.compile(r"\s+\bon\b\s+", re.I)

    tables: dict[str, dict[str, object]] = {}
    views: dict[str, dict[str, object]] = {}
    public_objects: list[str] = []
    anon_grants: list[str] = []
    internal_table_grants: dict[str, set[str]] = {t: set() for t in INTERNAL_ONLY_TABLES}
    public_buckets: list[str] = []

    for rel in mig_paths:
        text = read_file_text(rel, staged=rel in unstaged)
        if text is None:
            continue
        clean = re.sub(r"--[^\n]*", "", text)
        clean = re.sub(r"/\*.*?\*/", "", clean, flags=re.S)
        bn = os.path.basename(rel)

        if re_public_bucket.search(clean):
            public_buckets.append(bn)

        ddl = strip_dollar_quoted_bodies(clean)

        for m in re_public_obj.finditer(ddl):
            public_objects.append(f"{bn}: {m.group(1)}")

        for m in re_create_table.finditer(ddl):
            t = m.group(1).lower()
            tables.setdefault(t, {"rls": False, "file": bn})
        for m in re_drop_table.finditer(ddl):
            tables.pop(m.group(1).lower(), None)
        for m in re_enable_rls.finditer(ddl):
            t = m.group(1).lower()
            if t in tables:
                tables[t]["rls"] = True

        for m in re_create_view.finditer(ddl):
            v = m.group(1).lower()
            opts = (m.group(2) or "").lower()
            views[v] = {"security_invoker": "security_invoker" in opts, "file": bn}
        for m in re_drop_view.finditer(ddl):
            views.pop(m.group(1).lower(), None)
        for m in re_alter_view.finditer(ddl):
            v = m.group(1).lower()
            opts = (m.group(2) or "").lower()
            if v in views and "security_invoker" in opts:
                views[v]["security_invoker"] = True

        for stmt in ddl.split(";"):
            hm = re_grant_head.match(stmt)
            if not hm:
                continue
            act = hm.group(1).upper()
            on_parts = re_on_split.split(stmt, maxsplit=1)
            if len(on_parts) != 2:
                continue
            tf_parts = re_grant_split.split(on_parts[1], maxsplit=1)
            if len(tf_parts) != 3:
                continue
            objs_raw = " ".join(tf_parts[0].split())
            roles = {r.strip().lower() for r in tf_parts[2].split(",") if r.strip()}
            if act == "GRANT" and "anon" in roles:
                anon_grants.append(f"{bn}: GRANT ON {objs_raw[:90]} TO {','.join(sorted(roles))}")
            objs_norm = re.sub(r"^(?:table)\s+", "", objs_raw, flags=re.I)
            for obj in objs_norm.split(","):
                o = obj.strip().lower()
                if o in internal_table_grants:
                    if act == "REVOKE":
                        internal_table_grants[o] -= roles
                        if "public" in roles:
                            internal_table_grants[o].discard("anon")
                            internal_table_grants[o].discard("authenticated")
                    elif act == "GRANT":
                        internal_table_grants[o] |= (roles & {"anon", "authenticated", "public"})

    errors = migration_version_errors(mig_paths)
    for t, info in sorted(tables.items()):
        if t.startswith("app.") and not info["rls"]:
            errors.append(f"[supabase-rls] Table missing ENABLE ROW LEVEL SECURITY: {t} ({info['file']})")
    for v, info in sorted(views.items()):
        if v.startswith("app.") and not info["security_invoker"]:
            errors.append(f"[supabase-rls] View missing security_invoker=true: {v} ({info['file']})")
    for obj in public_objects:
        errors.append(f"[supabase-rls] Object created in public schema: {obj}")
    for g in anon_grants:
        errors.append(f"[supabase-rls] Forbidden GRANT to anon: {g}")
    for t, roles in sorted(internal_table_grants.items()):
        if roles:
            errors.append(f"[supabase-rls] Internal-only table {t} has active grants to {sorted(roles)}")
    for b in public_buckets:
        errors.append(f"[supabase-rls] Storage bucket created with public=true in {b}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--staged",
        action="store_true",
        help="Scan staged git index entries (for pre-commit hooks).",
    )
    parser.add_argument(
        "--diff-base",
        default=None,
        help="Optional git ref (e.g. HEAD^1 on PR merge commits). Unchanged *.benchmark.json files are skipped during content scanning while all other tracked files, paths, and migrations remain fully scanned; fails closed if git diff fails.",
    )
    args = parser.parse_args()

    files = list_target_files(staged=args.staged)
    changed_benchmarks_only: set[str] | None = None
    if args.diff_base and not args.staged:
        changed_benchmarks_only = list_changed_files_from_base(args.diff_base)
    errors: list[str] = []
    errors.extend(check_paths(files))
    errors.extend(
        check_contents(
            files,
            staged=args.staged,
            changed_benchmarks_only=changed_benchmarks_only,
        )
    )
    errors.extend(check_supabase_migrations(staged=args.staged))

    if errors:
        print("Public boundary / Supabase security guard FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    if args.staged:
        scope = f"{len(files)} staged files"
    elif changed_benchmarks_only is not None:
        scope = f"{len(files)} tracked files (diff-scoped benchmark content scan vs {args.diff_base})"
    else:
        scope = f"{len(files)} tracked files"
    print(f"Public boundary & Supabase RLS guard passed ({scope}).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
