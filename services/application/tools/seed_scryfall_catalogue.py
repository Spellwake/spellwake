#!/usr/bin/env python3
"""
Canonical Scryfall Full-Catalogue Seeder (Dynamic, Idempotent, Reproducible).

Populates `app.card_set`, `app.card_definition` (1 row per oracle card for fast
grouped views like Collection / Deck Builder / Cube Builder), and `app.printing`
(1 row per exact printing + finish for per-printing views like Predictions,
Market Listings, and Buy Orders).

Applies the exact same non-product set exclusion policy as
`app.is_excluded_non_product_set` (keeping all sets with real sealed product,
including Un-sets ugl/unh/ust/und/unf and gold-border sets wc97-wc04/ced/cei/30a,
while excluding tokens, art series, minigames, playtest, Unknown Event, Heroes
of the Realm, and digital-only releases).

Usage:
  python services/application/tools/seed_scryfall_catalogue.py
  python services/application/tools/seed_scryfall_catalogue.py --container supabase_db_spellwake-application-local
  python services/application/tools/seed_scryfall_catalogue.py --refresh
"""

from __future__ import annotations

import argparse
import csv
import gzip
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path
from typing import Any

SCRYFALL_SETS_URL = "https://api.scryfall.com/sets"
SCRYFALL_BULK_INDEX_URL = "https://api.scryfall.com/bulk-data"
USER_AGENT = "SpellwakeCatalogueSeed/1.0 (+https://spellwake.com)"

POLICY_PATH = Path(__file__).resolve().parents[3] / "crates" / "contracts" / "catalogue-policy.v1.json"
POLICY = json.loads(POLICY_PATH.read_text(encoding="utf-8"))

INCLUDED_MEMORABILIA_CODES = frozenset(c.lower() for c in POLICY["includedCollectorMemorabiliaSetCodes"])
SQUARE_CORNER_CODES = frozenset(c.lower() for c in POLICY["squareCornerSetCodes"])
IN_GAME_ONLY = POLICY["inGameOnly"]
IN_GAME_SET_CODES = frozenset(
    c.lower()
    for c in (
        IN_GAME_ONLY["planechaseSetCodes"]
        + IN_GAME_ONLY["archenemySetCodes"]
        + IN_GAME_ONLY["pveChallengeSetCodes"]
    )
)
IN_GAME_SET_TYPES = frozenset(
    t.lower()
    for t in (
        IN_GAME_ONLY["tokenSetTypes"]
        + IN_GAME_ONLY["planechaseSetTypes"]
        + IN_GAME_ONLY["archenemySetTypes"]
    )
)
IN_GAME_LAYOUTS = frozenset(
    l.lower()
    for l in (
        IN_GAME_ONLY["tokenAndEmblemLayouts"]
        + IN_GAME_ONLY["planechaseLayouts"]
        + IN_GAME_ONLY["archenemyLayouts"]
    )
)
EXCLUDED_SET_CODES = frozenset(c.lower() for c in POLICY["excluded"]["setCodes"]) | IN_GAME_SET_CODES
EXCLUDED_SET_NAME_PREFIXES = tuple(p.lower() for p in IN_GAME_ONLY["tokenSetNamePrefixes"])
EXCLUDED_SET_NAME_SUFFIXES = tuple(
    s.lower() for s in (POLICY["excluded"]["setNameSuffixes"] + IN_GAME_ONLY["tokenSetNameSuffixes"])
)
EXCLUDED_SET_TYPES = frozenset(t.lower() for t in POLICY["excluded"]["setTypes"]) | IN_GAME_SET_TYPES
EXCLUDED_LAYOUTS = frozenset(l.lower() for l in POLICY["excluded"]["layouts"]) | IN_GAME_LAYOUTS

VALID_FINISHES = ("nonfoil", "foil", "etched")
VALID_RARITIES = frozenset({"common", "uncommon", "rare", "mythic", "special", "bonus"})


def is_excluded_set(code: str, name: str, set_type: str, digital: bool) -> bool:
    if POLICY.get("excludeDigital", True) and digital:
        return True
    code_l = (code or "").strip().lower()
    name_l = (name or "").strip().lower()
    type_l = (set_type or "").strip().lower()
    if code_l in EXCLUDED_SET_CODES:
        return True
    if any(name_l.startswith(prefix) for prefix in EXCLUDED_SET_NAME_PREFIXES):
        return True
    if any(name_l.endswith(suffix) for suffix in EXCLUDED_SET_NAME_SUFFIXES):
        return True
    if type_l == "memorabilia":
        return code_l not in INCLUDED_MEMORABILIA_CODES
    if type_l in EXCLUDED_SET_TYPES:
        return True
    return False


def fetch_json(url: str) -> Any:
    req = urllib.request.Request(
        url,
        headers={"User-Agent": USER_AGENT, "Accept": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.loads(resp.read().decode("utf-8"))


def download_file(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(dest.suffix + ".part")
    req = urllib.request.Request(
        url,
        headers={"User-Agent": USER_AGENT, "Accept": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as out:
        total = int(resp.headers.get("Content-Length") or 0)
        written = 0
        last_log = time.monotonic()
        while True:
            chunk = resp.read(1024 * 1024)
            if not chunk:
                break
            out.write(chunk)
            written += len(chunk)
            now = time.monotonic()
            if now - last_log >= 5.0:
                mb = written / (1024 * 1024)
                if total > 0:
                    pct = (written / total) * 100.0
                    print(f"  downloaded {mb:.1f} MiB ({pct:.0f}%)", flush=True)
                else:
                    print(f"  downloaded {mb:.1f} MiB", flush=True)
                last_log = now
    tmp.replace(dest)


def load_cached_or_download(cache_dir: Path, refresh: bool) -> tuple[list[dict[str, Any]], Path]:
    sets_path = cache_dir / "sets.json"
    bulk_path = cache_dir / "default-cards.jsonl.gz"

    max_age_sec = 24 * 3600
    now = time.time()

    if refresh or not sets_path.exists() or (now - sets_path.stat().st_mtime) > max_age_sec:
        print("Fetching Scryfall sets list...", flush=True)
        sets_payload = fetch_json(SCRYFALL_SETS_URL)
        sets_path.parent.mkdir(parents=True, exist_ok=True)
        sets_path.write_text(json.dumps(sets_payload), encoding="utf-8")
    else:
        print(f"Using cached Scryfall sets ({sets_path})", flush=True)
        sets_payload = json.loads(sets_path.read_text(encoding="utf-8"))

    if refresh or not bulk_path.exists() or (now - bulk_path.stat().st_mtime) > max_age_sec:
        print("Resolving Scryfall default_cards bulk artifact...", flush=True)
        index = fetch_json(SCRYFALL_BULK_INDEX_URL)
        entry = next(
            (item for item in index.get("data", []) if item.get("type") == "default_cards"),
            None,
        )
        download_uri = (entry or {}).get("jsonl_download_uri") or (entry or {}).get("download_uri")
        if not download_uri:
            raise RuntimeError("Could not locate default_cards download URI in Scryfall bulk-data index")
        if not download_uri.endswith(".gz"):
            bulk_path = cache_dir / "default-cards.json"
        print(f"Downloading default_cards from {download_uri}...", flush=True)
        download_file(download_uri, bulk_path)
    else:
        print(f"Using cached Scryfall default_cards ({bulk_path})", flush=True)

    return sets_payload.get("data", []), bulk_path


def iter_bulk_cards(bulk_path: Path):
    if bulk_path.suffix == ".gz":
        with gzip.open(bulk_path, "rt", encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if line:
                    yield json.loads(line)
    else:
        yield from json.loads(bulk_path.read_text(encoding="utf-8"))


def pg_array(values: list[str] | None) -> str:
    if not values:
        return "{}"
    escaped = []
    for v in values:
        s = str(v).replace("\\", "\\\\").replace('"', '\\"')
        escaped.append(f'"{s}"')
    return "{" + ",".join(escaped) + "}"


def is_universes_beyond(card: dict[str, Any]) -> bool:
    promos = card.get("promo_types") or []
    if any(isinstance(p, str) and p.lower() == "universesbeyond" for p in promos):
        return True
    stamp = card.get("security_stamp")
    return isinstance(stamp, str) and stamp.lower() == "triangle"


def extract_images(card: dict[str, Any]) -> tuple[str | None, str | None]:
    uris = card.get("image_uris")
    if isinstance(uris, dict):
        front = uris.get("normal") or uris.get("large") or uris.get("small")
        return (front if isinstance(front, str) else None), None
    faces = card.get("card_faces")
    if isinstance(faces, list) and faces:
        f0 = faces[0].get("image_uris") if isinstance(faces[0], dict) else None
        f1 = faces[1].get("image_uris") if len(faces) > 1 and isinstance(faces[1], dict) else None
        front = (f0.get("normal") or f0.get("large")) if isinstance(f0, dict) else None
        back = (f1.get("normal") or f1.get("large")) if isinstance(f1, dict) else None
        return (
            front if isinstance(front, str) else None,
            back if isinstance(back, str) else None,
        )
    return None, None


def extract_colors(card: dict[str, Any]) -> list[str]:
    colors = card.get("colors")
    if isinstance(colors, list):
        return [c for c in colors if isinstance(c, str)]
    faces = card.get("card_faces")
    if isinstance(faces, list):
        seen: list[str] = []
        for face in faces:
            if isinstance(face, dict) and isinstance(face.get("colors"), list):
                for c in face["colors"]:
                    if isinstance(c, str) and c not in seen:
                        seen.append(c)
        return seen
    return []


def extract_flavor_name(card: dict[str, Any]) -> str:
    oracle_name = (card.get("name") or "").replace("\0", "").strip().lower()
    is_reversible = (card.get("layout") or "").strip().lower() == "reversible_card"

    def _extract_field(field: str) -> str:
        root = card.get(field)
        if isinstance(root, str):
            cleaned = root.replace("\0", "").strip()
            if cleaned and cleaned.lower() != oracle_name:
                return cleaned[:256]
        faces = card.get("card_faces")
        if isinstance(faces, list):
            has_face_val = any(
                isinstance(face, dict)
                and isinstance(face.get(field), str)
                and face[field].replace("\0", "").strip()
                for face in faces
            )
            if has_face_val:
                parts: list[str] = []
                if is_reversible:
                    seen: set[str] = set()
                    for face in faces:
                        if not isinstance(face, dict):
                            continue
                        raw = face.get(field)
                        face_name = (face.get("name") or "").replace("\0", "").strip().lower()
                        if isinstance(raw, str):
                            cleaned = raw.replace("\0", "").strip()
                            if (
                                cleaned
                                and cleaned.lower() != face_name
                                and cleaned.lower() not in seen
                            ):
                                seen.add(cleaned.lower())
                                parts.append(cleaned)
                else:
                    for face in faces:
                        if not isinstance(face, dict):
                            continue
                        raw = face.get(field) or face.get("name")
                        if isinstance(raw, str):
                            cleaned = raw.replace("\0", "").strip()
                            if cleaned:
                                parts.append(cleaned)
                if parts:
                    joined = " // ".join(parts)[:256]
                    if joined.lower() != oracle_name:
                        return joined
        return ""

    flavor = _extract_field("flavor_name")
    if flavor:
        return flavor
    lang = (card.get("lang") or "en").strip().lower()
    if lang == "en":
        return _extract_field("printed_name")
    return ""


def run_psql(container: str, sql: str) -> str:
    proc = subprocess.run(
        [
            "docker", "exec", "-i", container,
            "psql", "-U", "postgres", "-d", "postgres",
            "-v", "ON_ERROR_STOP=1",
        ],
        input=sql.encode("utf-8"),
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr.decode("utf-8", errors="replace"))
        raise RuntimeError(f"psql exited with {proc.returncode}")
    return proc.stdout.decode("utf-8", errors="replace")


def docker_cp(src: Path, container: str, dest: str) -> None:
    proc = subprocess.run(
        ["docker", "cp", str(src), f"{container}:{dest}"],
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr.decode("utf-8", errors="replace"))
        raise RuntimeError(f"docker cp failed for {src}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Seed full Scryfall paper catalogue into Spellwake Postgres.")
    parser.add_argument(
        "--container",
        default=os.environ.get("SPELLWAKE_DB_CONTAINER", "supabase_db_spellwake-application-local"),
        help="Target Postgres Docker container name.",
    )
    parser.add_argument(
        "--cache-dir",
        default=str(Path.home() / ".cache" / "sw-scryfall-seed"),
        help="Local cache directory for downloaded Scryfall JSON files.",
    )
    parser.add_argument(
        "--refresh",
        action="store_true",
        help="Force re-download of Scryfall sets and default_cards bulk data.",
    )
    args = parser.parse_args()

    cache_dir = Path(args.cache_dir)
    sets_raw, bulk_path = load_cached_or_download(cache_dir, args.refresh)

    # 1. Build eligible sets map (by lowercase set code)
    eligible_sets: dict[str, dict[str, Any]] = {}
    for entry in sets_raw:
        code = (entry.get("code") or "").strip().lower()
        name = (entry.get("name") or "").strip()
        set_type = (entry.get("set_type") or "").strip().lower()
        digital = bool(entry.get("digital"))
        ext_id = entry.get("id")
        if not code or not name or not ext_id or len(code) > 16:
            continue
        if is_excluded_set(code, name, set_type, digital):
            continue
        eligible_sets[code] = {
            "external_set_ref": f"scryfall:set:{code}",
            "name": name,
            "code": code,
            "set_type": set_type or None,
            "released_at": entry.get("released_at") or None,
            "icon_svg_url": entry.get("icon_svg_uri") or None,
            "card_count": int(entry["card_count"]) if isinstance(entry.get("card_count"), int) else None,
        }

    print(f"Eligible paper sets: {len(eligible_sets):,}", flush=True)

    # 2. Stream/parse default_cards into definitions + printings
    print("Streaming default_cards bulk artifact...", flush=True)

    definitions: dict[str, dict[str, Any]] = {}
    ub_tracker: dict[str, list[bool]] = {}
    printings_rows: list[tuple[Any, ...]] = []
    seen_printing_keys: set[tuple[str, str]] = set()
    used_set_codes: set[str] = set()
    raw_count = 0

    for card in iter_bulk_cards(bulk_path):
        raw_count += 1
        if not isinstance(card, dict):
            continue
        if card.get("digital"):
            continue
        games = card.get("games") or []
        if "paper" not in games:
            continue
        layout = (card.get("layout") or "").strip().lower()
        if layout in EXCLUDED_LAYOUTS:
            continue

        set_code = (card.get("set") or "").strip().lower()
        if set_code not in eligible_sets:
            continue

        oracle_id = card.get("oracle_id")
        if not oracle_id:
            # Reversible cards store oracle_id on card_faces[0]
            faces = card.get("card_faces")
            if isinstance(faces, list) and faces and isinstance(faces[0], dict):
                oracle_id = faces[0].get("oracle_id")
        if not oracle_id:
            continue

        printing_id = card.get("id")
        name = (card.get("name") or "").strip()
        if not printing_id or not name:
            continue

        oracle_ref = f"scryfall:oracle:{oracle_id}"
        ext_printing_ref = f"scryfall:{printing_id}"
        ub = is_universes_beyond(card)
        ub_tracker.setdefault(oracle_ref, []).append(ub)

        if oracle_ref not in definitions:
            cmc = card.get("cmc")
            mana_val = f"{float(cmc):.2f}" if isinstance(cmc, (int, float)) else ""
            mana_cost = (card.get("mana_cost") or "").strip()
            if not mana_cost:
                card_faces = card.get("card_faces")
                if isinstance(card_faces, list) and card_faces and isinstance(card_faces[0], dict):
                    mana_cost = (card_faces[0].get("mana_cost") or "").strip()
            edhrec = card.get("edhrec_rank")
            definitions[oracle_ref] = {
                "oracle_ref": oracle_ref,
                "name": name,
                "is_game_changer": bool(card.get("game_changer")),
                "type_line": (card.get("type_line") or "").strip(),
                "mana_cost": mana_cost,
                "mana_value": mana_val,
                "colors": extract_colors(card),
                "color_identity": [c for c in (card.get("color_identity") or []) if isinstance(c, str)],
                "edhrec_rank": int(edhrec) if isinstance(edhrec, int) else None,
            }
        else:
            if card.get("game_changer"):
                definitions[oracle_ref]["is_game_changer"] = True
            edhrec = card.get("edhrec_rank")
            if isinstance(edhrec, int):
                cur = definitions[oracle_ref].get("edhrec_rank")
                if cur is None or edhrec < cur:
                    definitions[oracle_ref]["edhrec_rank"] = edhrec

        rarity = (card.get("rarity") or "common").strip().lower()
        if rarity not in VALID_RARITIES:
            rarity = "common"

        raw_finishes = card.get("finishes") or []
        finishes = [f for f in raw_finishes if f in VALID_FINISHES]
        if not finishes:
            finishes = ["nonfoil"]

        collector_number = (card.get("collector_number") or "").strip()[:128] or ""
        language = (card.get("lang") or "en").strip()[:16] or "en"
        promo_types = [p for p in (card.get("promo_types") or []) if isinstance(p, str)]
        frame_effects = [f for f in (card.get("frame_effects") or []) if isinstance(f, str)]
        border_color = (card.get("border_color") or "").strip() or ""
        square_corners = set_code in SQUARE_CORNER_CODES
        flavor_name = extract_flavor_name(card)
        front_img, back_img = extract_images(card)

        prices = card.get("prices") if isinstance(card.get("prices"), dict) else {}
        used_set_codes.add(set_code)
        for finish in finishes:
            key = (ext_printing_ref, finish)
            if key in seen_printing_keys:
                continue
            seen_printing_keys.add(key)
            if finish == "foil":
                raw_price = prices.get("usd_foil") or prices.get("usd")
            elif finish == "etched":
                raw_price = prices.get("usd_etched") or prices.get("usd_foil") or prices.get("usd")
            else:
                raw_price = prices.get("usd") or prices.get("usd_foil")
            price_str = ""
            if isinstance(raw_price, str) and raw_price.strip():
                try:
                    price_str = f"{float(raw_price):.2f}"
                except ValueError:
                    price_str = ""
            printings_rows.append((
                oracle_ref,
                set_code,
                ext_printing_ref,
                rarity,
                finish,
                front_img or "",
                collector_number,
                language,
                "t" if ub else "f",
                pg_array(promo_types),
                border_color,
                layout,
                "t" if square_corners else "f",
                back_img or "",
                pg_array(frame_effects),
                price_str,
                flavor_name,
                name.replace("\0", "").strip()[:256],
            ))

    print(
        f"Prepared {len(used_set_codes):,} sets, {len(definitions):,} unique cards, "
        f"{len(printings_rows):,} exact printings+finishes",
        flush=True,
    )

    # 3. Write CSVs and COPY into Postgres temp staging tables in one fast transaction
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp = Path(tmpdir)
        sets_csv = tmp / "sets.csv"
        defs_csv = tmp / "defs.csv"
        printings_csv = tmp / "printings.csv"

        with open(sets_csv, "w", encoding="utf-8", newline="") as f:
            w = csv.writer(f)
            for code in sorted(used_set_codes):
                s = eligible_sets[code]
                w.writerow([
                    s["external_set_ref"],
                    s["name"],
                    s["code"],
                    s["set_type"] or "",
                    s["released_at"] or "",
                    s["icon_svg_url"] or "",
                    "" if s["card_count"] is None else str(s["card_count"]),
                ])

        with open(defs_csv, "w", encoding="utf-8", newline="") as f:
            w = csv.writer(f)
            for oracle_ref, d in definitions.items():
                ub_flags = ub_tracker.get(oracle_ref, [])
                ub_only = bool(ub_flags) and all(ub_flags)
                w.writerow([
                    d["oracle_ref"],
                    d["name"],
                    "t" if d["is_game_changer"] else "f",
                    "t" if ub_only else "f",
                    d["type_line"],
                    d["mana_cost"],
                    d["mana_value"],
                    pg_array(d["colors"]),
                    pg_array(d["color_identity"]),
                    "" if d["edhrec_rank"] is None else str(d["edhrec_rank"]),
                ])

        with open(printings_csv, "w", encoding="utf-8", newline="") as f:
            w = csv.writer(f)
            w.writerows(printings_rows)

        docker_cp(sets_csv, args.container, "/tmp/sw_seed_sets.csv")
        docker_cp(defs_csv, args.container, "/tmp/sw_seed_defs.csv")
        docker_cp(printings_csv, args.container, "/tmp/sw_seed_printings.csv")

    sql = r"""
    BEGIN;

    CREATE TEMP TABLE stg_sets (
      external_set_ref text,
      name text,
      code text,
      set_type text,
      released_at date,
      icon_svg_url text,
      card_count integer
    ) ON COMMIT DROP;

    CREATE TEMP TABLE stg_defs (
      oracle_ref text,
      name text,
      is_game_changer boolean,
      ub_only_oracle boolean,
      type_line text,
      mana_cost text,
      mana_value numeric(10,2),
      colors text[],
      color_identity text[],
      edhrec_rank integer
    ) ON COMMIT DROP;

    CREATE TEMP TABLE stg_printings (
      oracle_ref text,
      set_code text,
      external_printing_ref text,
      rarity text,
      finish text,
      image_ref text,
      collector_number text,
      language text,
      is_universes_beyond boolean,
      promo_types text[],
      border_color text,
      layout text,
      square_corners boolean,
      back_image_ref text,
      frame_effects text[],
      reference_price_usd numeric(12,2),
      flavor_name text,
      printing_name text
    ) ON COMMIT DROP;

    \copy stg_sets FROM '/tmp/sw_seed_sets.csv' WITH (FORMAT csv, NULL '');
    \copy stg_defs FROM '/tmp/sw_seed_defs.csv' WITH (FORMAT csv, NULL '');
    \copy stg_printings FROM '/tmp/sw_seed_printings.csv' WITH (FORMAT csv, NULL '');

    -- Upsert sets (respecting both external_set_ref and lower(code) unique indexes)
    INSERT INTO app.card_set (external_set_ref, name, code, set_type, released_at, icon_svg_url, card_count)
    SELECT s.external_set_ref, s.name, s.code, s.set_type, s.released_at, s.icon_svg_url, s.card_count
    FROM stg_sets s
    WHERE NOT EXISTS (
      SELECT 1 FROM app.card_set e
      WHERE e.external_set_ref = s.external_set_ref OR lower(e.code) = lower(s.code)
    )
    ON CONFLICT DO NOTHING;

    UPDATE app.card_set e
    SET
      set_type = COALESCE(s.set_type, e.set_type),
      released_at = COALESCE(s.released_at, e.released_at),
      icon_svg_url = COALESCE(s.icon_svg_url, e.icon_svg_url),
      card_count = COALESCE(s.card_count, e.card_count)
    FROM stg_sets s
    WHERE lower(e.code) = lower(s.code)
      AND (
        e.set_type IS DISTINCT FROM COALESCE(s.set_type, e.set_type)
        OR e.released_at IS DISTINCT FROM COALESCE(s.released_at, e.released_at)
        OR e.icon_svg_url IS DISTINCT FROM COALESCE(s.icon_svg_url, e.icon_svg_url)
        OR e.card_count IS DISTINCT FROM COALESCE(s.card_count, e.card_count)
      );

    -- Insert new card definitions (1 row per oracle card)
    INSERT INTO app.card_definition (
      oracle_ref, name, is_game_changer, ub_only_oracle,
      type_line, mana_cost, mana_value, colors, color_identity, edhrec_rank
    )
    SELECT
      d.oracle_ref, d.name, d.is_game_changer, d.ub_only_oracle,
      d.type_line, NULLIF(btrim(d.mana_cost), ''), d.mana_value, d.colors, d.color_identity, d.edhrec_rank
    FROM stg_defs d
    ON CONFLICT (oracle_ref) DO NOTHING;

    UPDATE app.card_definition e
    SET edhrec_rank = COALESCE(d.edhrec_rank, e.edhrec_rank),
        mana_cost = COALESCE(NULLIF(btrim(d.mana_cost), ''), e.mana_cost)
    FROM stg_defs d
    WHERE e.oracle_ref = d.oracle_ref
      AND (
        (d.edhrec_rank IS NOT NULL AND e.edhrec_rank IS DISTINCT FROM d.edhrec_rank)
        OR (NULLIF(btrim(d.mana_cost), '') IS NOT NULL AND e.mana_cost IS DISTINCT FROM NULLIF(btrim(d.mana_cost), ''))
      );

    -- Insert every exact printing + finish
    INSERT INTO app.printing (
      definition_id, set_id, external_printing_ref, rarity, finish,
      image_ref, collector_number, language, is_universes_beyond,
      promo_types, border_color, layout, square_corners, back_image_ref,
      frame_effects, reference_price_usd, flavor_name
    )
    SELECT
      cd.id,
      cs.id,
      p.external_printing_ref,
      p.rarity,
      p.finish,
      p.image_ref,
      p.collector_number,
      p.language,
      p.is_universes_beyond,
      p.promo_types,
      p.border_color,
      p.layout,
      p.square_corners,
      p.back_image_ref,
      p.frame_effects,
      p.reference_price_usd,
      CASE
        WHEN NULLIF(btrim(p.flavor_name), '') IS NOT NULL
          AND lower(btrim(p.flavor_name)) <> lower(cd.name)
        THEN btrim(p.flavor_name)
        WHEN NULLIF(btrim(p.printing_name), '') IS NOT NULL
          AND COALESCE(p.layout, '') <> 'reversible_card'
          AND lower(btrim(p.printing_name)) <> lower(cd.name)
        THEN btrim(p.printing_name)
        ELSE NULL
      END
    FROM stg_printings p
    JOIN app.card_definition cd ON cd.oracle_ref = p.oracle_ref
    JOIN app.card_set cs ON lower(cs.code) = lower(p.set_code)
    ON CONFLICT (external_printing_ref, finish) DO NOTHING;

    UPDATE app.printing e
    SET
      reference_price_usd = COALESCE(p.reference_price_usd, e.reference_price_usd),
      flavor_name = CASE
        WHEN NULLIF(btrim(p.flavor_name), '') IS NOT NULL
          AND lower(btrim(p.flavor_name)) <> lower(cd.name)
        THEN btrim(p.flavor_name)
        WHEN NULLIF(btrim(p.printing_name), '') IS NOT NULL
          AND COALESCE(p.layout, '') <> 'reversible_card'
          AND lower(btrim(p.printing_name)) <> lower(cd.name)
        THEN btrim(p.printing_name)
        ELSE NULL
      END
    FROM stg_printings p
    JOIN app.card_definition cd ON cd.oracle_ref = p.oracle_ref
    WHERE e.external_printing_ref = p.external_printing_ref
      AND e.finish = p.finish
      AND (
        (p.reference_price_usd IS NOT NULL AND e.reference_price_usd IS DISTINCT FROM p.reference_price_usd)
        OR (
          e.flavor_name IS DISTINCT FROM (
            CASE
              WHEN NULLIF(btrim(p.flavor_name), '') IS NOT NULL
                AND lower(btrim(p.flavor_name)) <> lower(cd.name)
              THEN btrim(p.flavor_name)
              WHEN NULLIF(btrim(p.printing_name), '') IS NOT NULL
                AND COALESCE(p.layout, '') <> 'reversible_card'
                AND lower(btrim(p.printing_name)) <> lower(cd.name)
              THEN btrim(p.printing_name)
              ELSE NULL
            END
          )
        )
      );

    COMMIT;

    SELECT
      (SELECT count(*) FROM app.card_set) AS sets,
      (SELECT count(*) FROM app.card_definition) AS card_definitions,
      (SELECT count(*) FROM app.printing) AS printings;
    """

    print("Loading into Postgres via COPY...", flush=True)
    out = run_psql(args.container, sql)
    print(out.strip(), flush=True)

    # Clean up temp CSV files inside container
    subprocess.run(
        ["docker", "exec", args.container, "rm", "-f", "/tmp/sw_seed_sets.csv", "/tmp/sw_seed_defs.csv", "/tmp/sw_seed_printings.csv"],
        check=False,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
