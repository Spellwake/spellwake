#!/usr/bin/env python3
"""
Canonical Initial Launch Supply Seeder (Local Dev Seed == Launch Baseline).

Compiles the full MTGJSON v5 sealed product catalog (`SetList.json`) and seeds
Spellwake's tiered Initial Launch Supply (`120 * forecast` pack-equivalents)
across EVERY eligible released paper set:

  - Tier 1 (55% = 66.0 * forecast): 20 Standard & Active Flagship sets
    (Foundations + current Standard expansions + 4 evergreen pillars:
    MH3, CMM, INR, J25), gated across 3 monthly waves (Day 1 / 31 / 61).
  - Tier 2 (30% = 36.0 * forecast): Modern & Pioneer booster archive (2003-2024),
    100% unlocked Day 1.
  - Tier 3 (8%  =  9.6 * forecast): Classic & Vintage vault (1993-2003),
    weighted inversely by historical print-run rarity, 100% unlocked Day 1.
  - Tier 4 (7%  =  8.4 * forecast): Commander precon releases (`commander`).

Each stocked set receives ONE shared Smooth V2 `app.set_supply_pool` AND every
authentic retail sealed product for that set from MTGJSON v5 (`app.sealed_product`:
Play/Draft/Set/Collector/Jumpstart Boosters, Booster Boxes, Bundles, Prerelease
Packs, Commander Decks, Starter Kits, Box Sets, etc.).

Also writes `apps/play/public/data/all-mtg-sealed-index.json` for client-side
sealed product lookup.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.request
from dataclasses import dataclass
from datetime import date, datetime, timezone
from pathlib import Path
from typing import Any

TIER1_PILLARS = {"mh3", "cmm", "inr", "j25"}
EXCLUDED_BOOSTER_CODES = {
    "plst",  # The List (insert-only inside parent packs)
    "big",   # The Big Score (insert-only inside OTJ Play Boosters)
    "h1r",   # Modern Horizons 1 Timeshifts (insert-only subcode)
    "h2r",   # Modern Horizons 2 Timeshifts (insert-only subcode)
    "fbb",   # Foreign Black Border (non-English duplicate printing)
    "4bb",   # Fourth Edition Foreign Black Border
    "bchr",  # Chronicles Foreign Black Border
    "ren",   # Renaissance (foreign reprint)
    "rin",   # Rinascimento (foreign reprint)
    "sld",   # Secret Lair Drop (990+ individual drops; exceeds 1 MiB single-RPC shop payload)
}
SPECIALTY_RETAIL_SET_TYPES = {
    "funny",
    "starter",
    "duel_deck",
    "box",
    "from_the_vault",
    "planechase",
    "archenemy",
    "spellbook",
    "premium_deck",
    "arsenal",
}
STANDARD_CUTOFF = date(2024, 8, 1)  # Bloomburrow (BLB) onward
MODERN_CUTOFF = date(2003, 7, 28)   # 8th Edition onward
VINTAGE_EARLY_CUTOFF = date(1995, 1, 1)  # 1993-1994 ultra-scarce print runs
PLAY_BOOSTER_CUTOFF = date(2024, 2, 9)   # MKM onward switched to Play Boosters

MTGJSON_SETLIST_URL = "https://mtgjson.com/api/v5/SetList.json"


@dataclass(frozen=True)
class CardSet:
    id: str
    code: str
    name: str
    set_type: str
    released_at: date


def sha256_ref(payload: str) -> str:
    return "sha256:" + hashlib.sha256(payload.encode("utf-8")).hexdigest()


def run_psql(container: str, sql: str) -> str:
    proc = subprocess.run(
        [
            "docker",
            "exec",
            "-i",
            container,
            "psql",
            "-U",
            "postgres",
            "-d",
            "postgres",
            "-v",
            "ON_ERROR_STOP=1",
            "-t",
            "-A",
        ],
        input=sql,
        text=True,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr)
        raise SystemExit(f"psql failed with exit code {proc.returncode}")
    return proc.stdout


def sql_str(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def relative_ratio_bps(s: CardSet) -> int:
    if s.set_type == "masters":
        return 2500
    if s.set_type == "draft_innovation":
        return 6500
    return 10000


def price_modifier(s: CardSet) -> tuple[int, int]:
    """MSRP-proportional multiplier relative to 1,000-coin Play/Draft base."""
    if s.set_type == "masters":
        return (2, 1)
    if s.set_type == "draft_innovation":
        name_lower = s.name.lower()
        if "horizons" in name_lower or "commander legends" in name_lower or "mystery" in name_lower:
            return (3, 2)
        return (1, 1)
    return (1, 1)


def booster_product_name(s: CardSet) -> str:
    name_lower = s.name.lower()
    if "jumpstart" in name_lower:
        return f"{s.name} Jumpstart Booster"
    if s.released_at >= PLAY_BOOSTER_CUTOFF:
        return f"{s.name} Play Booster"
    if s.released_at < MODERN_CUTOFF:
        return f"{s.name} Booster Pack"
    return f"{s.name} Draft Booster"


def allocate_tier_quantities(
    sets: list[CardSet],
    weights: list[float],
    total_budget: int,
    min_qty: int = 25,
) -> dict[str, int]:
    if not sets:
        return {}
    weight_sum = sum(weights)
    raw = [max(min_qty, int(round(total_budget * (w / weight_sum)))) for w in weights]
    return {s.code: q for s, q in zip(sets, raw)}


def slugify_sku(set_code: str, name: str, suffix: str = "") -> str:
    raw = f"{set_code.lower()}-{name.lower()}"
    slug = re.sub(r"[^a-z0-9]+", "-", raw).strip("-")
    if suffix:
        slug = f"{slug[:86]}-{suffix}"
    slug = slug[:94].rstrip("-")
    if len(slug) < 3:
        slug = f"{set_code.lower()}-sku"
    return slug


def classify_mtgjson_product(
    raw: dict[str, Any],
    set_code: str,
    set_type: str,
    released_at: date | None,
) -> dict[str, Any] | None:
    """
    Map an MTGJSON v5 `sealedProduct` entry onto Spellwake's canonical
    `app.sealed_product` schema. Returns None for wholesale master cases/cartons
    or non-retail packaging that shouldn't clutter the player Supply Shop.
    """
    name = (raw.get("name") or "").strip()
    if not name:
        return None
    name_l = name.lower()
    cat = (raw.get("category") or "").lower()
    sub = (raw.get("subtype") or "").lower()

    # Skip wholesale master cases / display cartons and MTGO redemption sets
    if (
        "case" in cat
        or name_l.endswith(" case")
        or " case " in name_l
        or "carton" in name_l
        or "mtgo" in name_l
        or "redemption" in name_l
    ):
        return None
    # Skip empty display boxes / sleeves / spindowns / non-card merch
    if cat in ("other", "subset") and not any(
        k in name_l for k in ("booster", "deck", "bundle", "box", "kit", "pack", "lair", "collection")
    ):
        return None

    is_masters = set_type == "masters"
    is_premium_set = is_masters or (
        set_type == "draft_innovation"
        and any(k in name_l for k in ("horizons", "commander legends", "double", "remastered"))
    )
    pack_mult = 2.0 if is_masters else (1.5 if is_premium_set else 1.0)

    # Determine canonical product_line, physical_model_kind, pack_count, pack_equiv, msrp_cents
    product_line = "draft_booster"
    model_kind = "booster_pack"
    pack_count: int | None = 1
    card_count: int | None = raw.get("cardCount") if isinstance(raw.get("cardCount"), int) and raw.get("cardCount", 0) > 0 else None
    is_container = False
    pack_equiv = 1
    msrp_cents = int(round(500 * pack_mult))

    if "secret lair" in name_l or sub == "secret_lair" or set_code.lower() == "sld":
        if sub == "commander" or "commander deck" in name_l:
            product_line = "commander_deck"
            model_kind = "commander_precon_box"
            pack_count = None
            card_count = card_count or 100
            pack_equiv = 9
            msrp_cents = 4500
        else:
            product_line = "secret_lair"
            model_kind = "secret_lair_sleeve"
            pack_count = None
            card_count = card_count or 5
            pack_equiv = 8
            msrp_cents = 4000
    elif "booster battle pack" in name_l:
        product_line = "starter_kit"
        model_kind = "starter_kit_box"
        pack_count = None
        card_count = card_count or 60
        pack_equiv = 3
        msrp_cents = 1500
    elif any(k in name_l for k in ("3-booster", "3 booster", "draft pack", "blister pack", "multipack")):
        is_container = True
        product_line = "prerelease_pack"
        model_kind = "prerelease_pack"
        pack_count = 4 if "4 pack" in name_l else 3
        pack_equiv = pack_count
        msrp_cents = int(round(pack_count * 500 * pack_mult))
    elif any(k in name_l for k in ("box topper", "promo pack", "showdown", "buy a box", "apac lands", "euro lands")):
        product_line = "promo_pack"
        model_kind = "booster_pack"
        is_foil_promo = "foil" in name_l and "non-foil" not in name_l
        pack_equiv = 2 if is_foil_promo else 1
        msrp_cents = 1000 if is_foil_promo else 500
    elif any(k in name_l for k in ("land pack", "prerelease booster", "bundle booster", "booster kit")):
        product_line = "play_booster"
        model_kind = "booster_pack"
        pack_equiv = 1
        msrp_cents = int(round(500 * pack_mult))
    elif cat == "booster_pack" or ("booster" in name_l and "box" not in name_l and "display" not in name_l and "bundle" not in name_l and "prerelease" not in name_l):
        if "sample pack" in name_l:
            product_line = "collector_booster"
            model_kind = "booster_pack"
            pack_equiv = 1
            msrp_cents = 500
        elif sub == "collector" or "collector" in name_l:
            product_line = "collector_booster"
            model_kind = "booster_pack"
            pack_equiv = 5
            msrp_cents = 2500
        elif sub == "jumpstart" or "jumpstart" in name_l:
            product_line = "jumpstart_booster"
            model_kind = "booster_pack"
            pack_equiv = 1
            msrp_cents = 500
        elif sub == "set" or "set booster" in name_l:
            product_line = "set_booster"
            model_kind = "booster_pack"
            pack_equiv = 1
            msrp_cents = int(round(550 * pack_mult))
        elif sub == "play" or "play booster" in name_l or (released_at and released_at >= PLAY_BOOSTER_CUTOFF):
            product_line = "play_booster"
            model_kind = "booster_pack"
            pack_equiv = 1
            msrp_cents = int(round(500 * pack_mult))
        elif sub == "theme" or "theme booster" in name_l:
            product_line = "theme_booster"
            model_kind = "booster_pack"
            pack_equiv = 2
            msrp_cents = 750
        elif "promo" in name_l:
            product_line = "promo_pack"
            model_kind = "booster_pack"
            is_foil_promo = "foil" in name_l and "non-foil" not in name_l
            pack_equiv = 2 if is_foil_promo else 1
            msrp_cents = 1000 if is_foil_promo else 500
        else:
            product_line = "draft_booster"
            model_kind = "booster_pack"
            pack_equiv = 1
            msrp_cents = int(round(500 * pack_mult))
    elif cat == "booster_box" or ("booster box" in name_l or "booster display" in name_l or "mythic edition" in name_l):
        is_container = True
        product_line = "booster_box"
        model_kind = "booster_box"
        # 10% bulk discount vs. buying constituent packs individually.
        if sub == "collector" or "collector" in name_l:
            pack_count = 12
            pack_equiv = 60
            msrp_cents = 27000  # 12 * $25 * 0.90 -> 54,000 coins
        elif "mythic edition" in name_l:
            pack_count = 24
            pack_equiv = 48
            msrp_cents = 25000
        elif "jumpstart" in name_l:
            pack_count = 18 if set_code.upper() in ("DMU", "BRO", "ONE", "MOM", "LTR") else 24
            pack_equiv = pack_count
            msrp_cents = int(round(pack_count * 500 * 0.90))  # 16,200 or 21,600 coins
        elif "set booster box" in name_l:
            if set_code.upper() == "CLB":
                pack_count = 18
                pack_equiv = 18
                msrp_cents = 16200  # 32,400 coins
            elif set_code.upper() in ("CMM", "MH2", "DMR"):
                pack_count = 24
                pack_equiv = 24
                msrp_cents = 21600  # 43,200 coins
            else:
                pack_count = 30
                pack_equiv = 30
                msrp_cents = int(round(30 * 500 * pack_mult * 0.90))
        elif is_masters:
            pack_count = 24
            pack_equiv = 24
            msrp_cents = 21600  # 24 * $10 * 0.90 -> 43,200 coins
        elif released_at and released_at >= PLAY_BOOSTER_CUTOFF:
            pack_count = 30
            pack_equiv = 30
            msrp_cents = int(round(15000 * pack_mult * 0.90))  # 27,000 coins standard
        else:
            pack_count = 36
            pack_equiv = 36
            msrp_cents = int(round(18000 * pack_mult * 0.90))  # 32,400 coins standard
    elif any(k in name_l for k in ("beginner box", "game night", "planechase", "archenemy", "draft night", "clue edition", "explorers of ixalan", "battle royale")):
        is_container = False
        product_line = "multiplayer_box"
        model_kind = "multiplayer_board_box"
        pack_count = None
        card_count = card_count or (200 if "beginner box" in name_l else 180)
        pack_equiv = 9
        msrp_cents = 4500
    elif sub == "duel" or "duel deck" in name_l or " vs. " in name_l or " vs " in name_l:
        pack_count = None
        product_line = "duel_deck"
        model_kind = "starter_kit_box"
        card_count = card_count or 120
        pack_equiv = 4
        msrp_cents = 2000
    elif any(k in name_l for k in ("starter kit", "two-player", "two player", "clash pack")):
        pack_count = None
        product_line = "starter_kit"
        model_kind = "starter_kit_box"
        card_count = card_count or 120
        pack_equiv = 4
        msrp_cents = 2000
    elif sub == "tournament" or "tournament pack" in name_l or ("starter deck" in name_l and "commander" not in name_l):
        product_line = "tournament_pack"
        model_kind = "vintage_deck_box"
        pack_count = None
        card_count = card_count or 60
        pack_equiv = 4
        msrp_cents = 2000
    elif cat == "limited_aid_tool" or sub == "prerelease" or "prerelease" in name_l:
        is_container = True
        product_line = "prerelease_pack"
        model_kind = "prerelease_pack"
        pack_count = 6
        pack_equiv = 6
        msrp_cents = 3000
    elif "toolkit" in name_l or cat == "bundle" or "bundle" in name_l or "fat pack" in name_l or "gift box" in name_l:
        is_container = "toolkit" not in name_l
        # 5% bulk discount vs. buying constituent packs individually (40 set/foil basic lands are a bonus).
        if any(k in name_l for k in ("gift", "compleat", "chocobo", "codex", "arcanum", "beam me up")) or sub == "gift_bundle":
            product_line = "gift_bundle"
            model_kind = "bundle_box"
            pack_count = 10
            pack_equiv = 14
            msrp_cents = int(round((4500 * pack_mult + 2500) * 0.95))  # 13,300 coins standard
        else:
            product_line = "bundle"
            model_kind = "bundle_box"
            pack_count = None if "toolkit" in name_l else 9
            pack_equiv = 5 if "toolkit" in name_l else 9
            msrp_cents = 2500 if "toolkit" in name_l else int(round(4500 * pack_mult * 0.95))
    elif sub in ("commander", "brawl") or any(k in name_l for k in ("commander deck", "commander kit", "commander pack", "brawl deck")) or (cat == "deck" and "commander" in name_l):
        pack_count = None
        product_line = "commander_deck"
        model_kind = "commander_precon_box"
        card_count = card_count or 100
        pack_equiv = 9
        msrp_cents = 4500
    elif cat == "deck" or "deck" in name_l or "intro pack" in name_l:
        pack_count = None
        product_line = "precon_deck"
        model_kind = "vintage_deck_box"
        card_count = card_count or 60
        pack_equiv = 3
        msrp_cents = 1500
    elif cat == "box_set" or "box" in name_l or "collection" in name_l or "vault" in name_l or "anthology" in name_l or "spellbook" in name_l:
        is_container = False
        product_line = "anthology_box" if any(k in name_l for k in ("from the vault", "spellbook", "anthology")) else "box_set"
        model_kind = "collector_vault_box"
        pack_count = None
        card_count = card_count or 135
        pack_equiv = 9
        msrp_cents = 4500
    else:
        return None

    # Scale "Set of N" multi-item containers so price, pack_equiv, and pack_count reflect N items.
    set_of_m = re.search(r"\bset of (\d+)\b", name_l)
    if set_of_m and product_line in (
        "commander_deck",
        "precon_deck",
        "prerelease_pack",
        "theme_booster",
        "box_set",
        "duel_deck",
        "starter_kit",
        "secret_lair",
    ):
        n_items = max(2, min(12, int(set_of_m.group(1))))
        is_container = True
        pack_count = 6 * n_items if product_line == "prerelease_pack" else n_items
        pack_equiv *= n_items
        msrp_cents *= n_items

    # Refine coarse product lines onto dedicated 3D silhouettes (100% parity with resolveSealedModelKind).
    refine_str = f"{name_l} {sub}".lower()
    if product_line == "booster_box" and "collector" in refine_str:
        model_kind = "collector_display_box"
    elif product_line == "precon_deck" and (
        "planeswalker" in refine_str or "intro pack" in refine_str
    ):
        model_kind = "planeswalker_window_box"
    elif product_line == "theme_booster":
        model_kind = "theme_booster"
    elif product_line == "box_set" and "scene box" in refine_str:
        model_kind = "scene_box"
    elif product_line in ("box_set", "anthology_box") and (
        "from the vault" in refine_str
        or "signature spellbook" in refine_str
        or "spellbook" in refine_str
    ):
        model_kind = "spellbook_vault"

    base_price_coins = max(1000, int(round((msrp_cents * 1000) / 500)))
    return {
        "name": name[:200],
        "uuid": raw.get("uuid"),
        "product_line": product_line,
        "physical_model_kind": model_kind,
        "pack_count": pack_count,
        "card_count": card_count,
        "is_container": is_container,
        "pack_equivalent_units": pack_equiv,
        "msrp_usd_cents": msrp_cents,
        "base_price_coins": base_price_coins,
        "release_date": raw.get("releaseDate"),
    }


def fetch_mtgjson_setlist() -> list[dict[str, Any]]:
    req = urllib.request.Request(
        MTGJSON_SETLIST_URL,
        headers={"User-Agent": "Spellwake-InitialSupplySeeder/1.0"},
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        payload = json.loads(resp.read().decode("utf-8"))
    return payload.get("data", [])


def write_sealed_index_json(mtgjson_sets: list[dict[str, Any]], out_path: Path) -> int:
    products: list[dict[str, Any]] = []
    sets_with_products = 0
    seen_skus: set[str] = set()

    for s in mtgjson_sets:
        code = (s.get("code") or "").upper()
        name = s.get("name") or code
        stype = (s.get("type") or "expansion").lower()
        rdate_str = s.get("releaseDate")
        rdate = None
        if rdate_str:
            try:
                rdate = date.fromisoformat(rdate_str)
            except ValueError:
                rdate = None
        year = rdate.year if rdate else 2024
        sealed_list = s.get("sealedProduct") or []
        if not sealed_list:
            continue
        added_for_set = 0
        for idx, raw in enumerate(sealed_list):
            info = classify_mtgjson_product(raw, code, stype, rdate)
            if not info:
                continue
            sku = slugify_sku(code, info["name"])
            if sku in seen_skus:
                sku = slugify_sku(code, info["name"], str(idx + 1))
            seen_skus.add(sku)
            products.append(
                {
                    "skuKey": sku,
                    "uuid": info["uuid"],
                    "setCode": code,
                    "setName": name,
                    "title": info["name"],
                    "releaseYear": year,
                    "era": (
                        "vintage" if year <= 1998 else "classic" if year <= 2003 else "modern" if year <= 2019 else "contemporary"
                    ),
                    "productLine": info["product_line"],
                    "physicalModelKind": info["physical_model_kind"],
                    "legalityScope": "casual_un_set" if stype == "funny" else "tournament_legal",
                    "packCount": info["pack_count"],
                    "cardCount": info["card_count"],
                    "isContainer": info["is_container"],
                    "msrpUsdCents": info["msrp_usd_cents"],
                    "basePriceCoins": info["base_price_coins"],
                    "packEquivalentUnits": info["pack_equivalent_units"],
                    "accentColor": "#e2c489",
                    "description": f"{name} — {info['product_line'].replace('_', ' ').title()}",
                }
            )
            added_for_set += 1
        if added_for_set > 0:
            sets_with_products += 1

    out_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "generatedAt": datetime.now(timezone.utc).isoformat(),
        "source": MTGJSON_SETLIST_URL,
        "totalSets": len(mtgjson_sets),
        "setsWithSealedProducts": sets_with_products,
        "totalProducts": len(products),
        "products": products,
    }
    out_path.write_text(json.dumps(payload, separators=(",", ":")), encoding="utf-8")
    return len(products)


def seed_quarterly_ballot(container: str, dry_run: bool = False) -> None:
    """Ensure the upcoming UTC quarter season exists and has an open supply ballot."""
    now = datetime.now(timezone.utc)
    next_quarter = ((now.month - 1) // 3) + 2
    next_year = now.year
    if next_quarter > 4:
        next_quarter = 1
        next_year += 1

    season_sql = f"""
    WITH target AS (
      SELECT
        {next_year}::bigint AS yr,
        {next_quarter}::bigint AS qtr,
        make_timestamptz({next_year}, {next_quarter} * 3 - 2, 1, 0, 0, 0, 'UTC') AS start_ts
    ),
    ensured AS (
      INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
      SELECT
        yr,
        qtr,
        start_ts,
        ((start_ts AT TIME ZONE 'UTC') + interval '3 mons') AT TIME ZONE 'UTC',
        'policy:quarterly-supply-v1',
        'scheduled'
      FROM target
      ON CONFLICT (year, quarter) DO NOTHING
      RETURNING id
    )
    SELECT id::text FROM ensured
    UNION ALL
    SELECT id::text FROM app.season WHERE year = {next_year} AND quarter = {next_quarter}
    LIMIT 1;
    """
    season_id = run_psql(container, season_sql).strip()
    if not season_id:
        print("Could not resolve upcoming season for supply ballot.")
        return

    existing = run_psql(
        container,
        f"""
        SELECT count(*)
        FROM app.command_receipt
        WHERE principal_key = 'supply-season:{season_id}'
          AND scope = 'supply_ballot_open_v1'
          AND state = 'accepted';
        """,
    ).strip()
    if existing != "0":
        print(f"Supply ballot already open for {next_year} Q{next_quarter} ({season_id}).")
        return

    rows_raw = run_psql(
        container,
        """
        SELECT DISTINCT ON (s.id)
          s.id::text,
          coalesce(s.code, ''),
          s.name,
          coalesce(s.set_type, ''),
          coalesce(s.released_at::text, ''),
          r.id::text
        FROM app.booster_recipe r
        JOIN app.booster_product p ON p.id = r.product_id
        JOIN app.card_set s ON s.id = p.set_id
        WHERE r.qualified_at IS NOT NULL
          AND r.opening_qualified_at IS NOT NULL
          AND NOT app.is_excluded_non_product_set(s.code, s.name)
        ORDER BY s.id, r.id;
        """,
    )
    cutoff_deep = f"{now.year - 5:04d}-{now.month:02d}-{now.day:02d}"
    candidates: list[dict[str, object]] = []
    for line in rows_raw.splitlines():
        if not line.strip():
            continue
        parts = line.split("|")
        if len(parts) < 6:
            continue
        set_id, _code, _name, set_type, released_at, recipe_id = parts[:6]
        if set_type in (
            "masters",
            "draft_innovation",
            "commander",
            "funny",
            "jumpstart",
            "starter",
            "duel_deck",
            "box",
            "from_the_vault",
            "planechase",
            "archenemy",
            "spellbook",
            "premium_deck",
            "arsenal",
        ):
            slot_kind = "supplemental"
        elif released_at and released_at <= cutoff_deep:
            slot_kind = "deep_cut"
        else:
            slot_kind = "premier"
        mod_ref = "sha256:" + hashlib.sha256(f"ballot-mod:{recipe_id}".encode()).hexdigest()
        candidates.append(
            {
                "setId": set_id,
                "slotKind": slot_kind,
                "products": [
                    {
                        "recipeId": recipe_id,
                        "weight": "1",
                        "normalQuantity": "1000",
                        "modifierN": "1",
                        "modifierD": "1",
                        "modifierRef": mod_ref,
                    }
                ],
            }
        )

    if len(candidates) < 5:
        print(f"Skipping supply ballot open: only {len(candidates)} qualified sets found (need >= 5).")
        return

    source_ref = "sha256:" + hashlib.sha256(
        f"spellwake-ballot:{next_year}Q{next_quarter}:{len(candidates)}".encode()
    ).hexdigest()
    tie_seed = hashlib.sha256(f"spellwake-tie:{next_year}Q{next_quarter}".encode()).hexdigest()
    manifest = {
        "version": "supply-ballot-v1",
        "supplyCoefficient": "100",
        "sourceRef": source_ref,
        "tieSeed": tie_seed,
        "candidates": candidates,
    }
    if dry_run:
        print(f"[dry-run] Would open {next_year} Q{next_quarter} supply ballot with {len(candidates)} candidates.")
        return

    manifest_json = json.dumps(manifest, separators=(",", ":"))
    result = run_psql(
        container,
        f"SELECT app.open_supply_ballot({sql_str(season_id)}::uuid, {sql_str(manifest_json)}::jsonb);",
    )
    print(f"Opened {next_year} Q{next_quarter} supply ballot ({season_id}) with {len(candidates)} candidates: {result}")


def main() -> None:
    parser = argparse.ArgumentParser(description="Seed canonical Initial Launch Supply.")
    parser.add_argument(
        "--container",
        default="supabase_db_spellwake-application-local",
        help="Docker container name running Postgres",
    )
    parser.add_argument(
        "--forecast",
        type=int,
        default=1000,
        help="Launch quarter MAU forecast (default: 1000 -> 120,000 pack-equivalents)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print allocation plan without mutating Postgres",
    )
    parser.add_argument(
        "--ballot-only",
        action="store_true",
        help="Only ensure the upcoming quarterly supply ballot is open",
    )
    args = parser.parse_args()

    if args.ballot_only:
        seed_quarterly_ballot(args.container, dry_run=args.dry_run)
        return

    print("Fetching MTGJSON v5 SetList.json...")
    mtgjson_sets = fetch_mtgjson_setlist()
    mtgjson_by_code = {(s.get("code") or "").lower(): s for s in mtgjson_sets if s.get("code")}

    repo_root = Path(__file__).resolve().parents[3]
    index_path = repo_root / "apps" / "play" / "public" / "data" / "all-mtg-sealed-index.json"
    if not args.dry_run:
        indexed_count = write_sealed_index_json(mtgjson_sets, index_path)
        print(f"Wrote {indexed_count:,} retail sealed products -> {index_path}")

    # 1. Load all released eligible booster, commander, and retail specialty sets from local Postgres
    rows_raw = run_psql(
        args.container,
        """
        SELECT s.id, lower(s.code), s.name, s.set_type, s.released_at::text
        FROM app.card_set s
        WHERE s.released_at IS NOT NULL
          AND s.released_at <= CURRENT_DATE
          AND s.set_type IN (
            'expansion', 'core', 'masters', 'draft_innovation', 'commander',
            'funny', 'starter', 'duel_deck', 'box', 'from_the_vault',
            'planechase', 'archenemy', 'spellbook', 'premium_deck', 'arsenal'
          )
          AND NOT app.is_excluded_non_product_set(s.code, s.name)
          AND EXISTS (SELECT 1 FROM app.printing p WHERE p.set_id = s.id)
        ORDER BY s.released_at DESC, lower(s.code) ASC;
        """,
    )

    booster_sets: list[CardSet] = []
    commander_sets: list[CardSet] = []
    specialty_sets: list[CardSet] = []
    for line in rows_raw.splitlines():
        if not line.strip():
            continue
        sid, code, name, stype, rdate = line.split("|")
        if code in EXCLUDED_BOOSTER_CODES:
            continue
        cs = CardSet(
            id=sid,
            code=code,
            name=name,
            set_type=stype,
            released_at=date.fromisoformat(rdate),
        )
        if stype == "commander":
            commander_sets.append(cs)
        elif stype in SPECIALTY_RETAIL_SET_TYPES:
            # Only stock retail specialty sets that actually have sealed products in MTGJSON
            # (filters out non-retail funny promos / digital-only starter codes).
            if (mtgjson_by_code.get(code) or {}).get("sealedProduct"):
                specialty_sets.append(cs)
        else:
            booster_sets.append(cs)

    # 2. Partition booster sets into Tier 1 / Tier 2 / Tier 3
    tier1: list[CardSet] = []
    tier2: list[CardSet] = []
    tier3: list[CardSet] = []

    for s in booster_sets:
        is_current_standard = (
            s.released_at >= STANDARD_CUTOFF and s.set_type in ("expansion", "core")
        )
        is_current_supplemental = (
            s.released_at >= date(2025, 1, 1) and s.set_type == "draft_innovation"
        )
        if is_current_standard or is_current_supplemental or s.code in TIER1_PILLARS:
            tier1.append(s)
        elif s.released_at >= MODERN_CUTOFF:
            tier2.append(s)
        else:
            tier3.append(s)

    total_budget = 120 * args.forecast
    t1_budget = int(round(total_budget * 0.55))
    t2_budget = int(round(total_budget * 0.28))
    t3_budget = int(round(total_budget * 0.08))
    t4_budget = int(round(total_budget * 0.05))
    t5_budget = total_budget - t1_budget - t2_budget - t3_budget - t4_budget

    t1_weights = [relative_ratio_bps(s) / 10000.0 for s in tier1]
    t2_weights = [relative_ratio_bps(s) / 10000.0 for s in tier2]
    t3_weights = [
        0.35 if s.released_at < VINTAGE_EARLY_CUTOFF else 1.0
        for s in tier3
    ]

    t1_alloc = allocate_tier_quantities(tier1, t1_weights, t1_budget, min_qty=30)
    t1_alloc = {code: max(30, int(round(q / 3.0)) * 3) for code, q in t1_alloc.items()}
    t2_alloc = allocate_tier_quantities(tier2, t2_weights, t2_budget, min_qty=25)
    t3_alloc = allocate_tier_quantities(tier3, t3_weights, t3_budget, min_qty=25)
    per_cmd_pool = max(45, int(round(t4_budget / max(1, len(commander_sets)))))
    per_spec_pool = max(30, int(round(t5_budget / max(1, len(specialty_sets)))))

    print(f"Initial Launch Supply Plan (forecast={args.forecast} MAU, target={total_budget:,} pack-equiv):")
    print(f"  Tier 1 (Standard & Flagships): {len(tier1):3d} sets | {sum(t1_alloc.values()):7,} pack-equiv (3 monthly waves)")
    print(f"  Tier 2 (Modern/Pioneer):       {len(tier2):3d} sets | {sum(t2_alloc.values()):7,} pack-equiv (100% Day 1)")
    print(f"  Tier 3 (Classic/Vintage):      {len(tier3):3d} sets | {sum(t3_alloc.values()):7,} pack-equiv (100% Day 1)")
    print(f"  Tier 4 (Commander Precons):    {len(commander_sets):3d} sets | {per_cmd_pool * len(commander_sets):7,} pack-equiv (100% Day 1)")
    print(f"  Tier 5 (Specialty & Un-Sets):  {len(specialty_sets):3d} sets | {per_spec_pool * len(specialty_sets):7,} pack-equiv (100% Day 1)")

    if args.dry_run:
        return

    # 3. Seed ALL authentic retail sealed products (from MTGJSON v5) + shared per-set pools
    #    for EVERY stocked set (Tier 1 + Tier 2 + Tier 3 + Tier 4 + Tier 5)!
    sql_chunks: list[str] = ["BEGIN;"]
    seen_skus: set[str] = set()
    sealed_sku_count = 0
    pool_count = 0

    all_set_entries: list[tuple[CardSet, int, int, int]] = []
    for s in tier1:
        q = t1_alloc[s.code]
        all_set_entries.append((s, q, q, relative_ratio_bps(s)))
    for s in tier2:
        q = t2_alloc[s.code]
        all_set_entries.append((s, q, q, relative_ratio_bps(s)))
    for s in tier3:
        q = t3_alloc[s.code]
        all_set_entries.append((s, q, q, relative_ratio_bps(s)))
    for s in commander_sets:
        # In-print 2024+ companion Commander sets (and M3C) use the canonical 65% supplemental
        # baseline (2,409 pack-units) instead of the historical out-of-print Tier 4 pool (~191).
        cmd_pool = 2409 if (s.released_at >= STANDARD_CUTOFF or s.code == "m3c") else per_cmd_pool
        all_set_entries.append((s, cmd_pool, cmd_pool, 6500))
    for s in specialty_sets:
        # Current-era 2025+ retail box sets (e.g. SLZ) use the 50% baseline (1,854 pack-units)
        # so they are not capped at the 5.0x Alpha vintage scarcity multiplier.
        spec_pool = 1854 if s.released_at >= date(2025, 1, 1) else per_spec_pool
        all_set_entries.append((s, spec_pool, spec_pool, 5000))

    for s, pool_qty, unlocked_qty, ratio_bps in all_set_entries:
        mtg_set = mtgjson_by_code.get(s.code)
        raw_sealed = (mtg_set or {}).get("sealedProduct") or []
        set_products: list[dict[str, Any]] = []

        for idx, raw in enumerate(raw_sealed):
            info = classify_mtgjson_product(raw, s.code, s.set_type, s.released_at)
            if not info:
                continue
            sku = slugify_sku(s.code, info["name"])
            if sku in seen_skus:
                sku = slugify_sku(s.code, info["name"], str(idx + 1))
            seen_skus.add(sku)
            info["sku_key"] = sku
            set_products.append(info)

        # Fallback if MTGJSON doesn't have sealedProduct rows for a brand-new or specialty set yet
        if not set_products:
            mod_n, mod_d = price_modifier(s)
            base_pack = int(round(1000 * mod_n / mod_d))
            if s.set_type == "commander":
                sku = slugify_sku(s.code, f"{s.name} Commander Deck")
                if sku not in seen_skus:
                    seen_skus.add(sku)
                    set_products.append(
                        {
                            "sku_key": sku,
                            "name": f"{s.name} Commander Deck",
                            "product_line": "commander_deck",
                            "physical_model_kind": "commander_precon_box",
                            "pack_count": None,
                            "card_count": 100,
                            "is_container": False,
                            "pack_equivalent_units": 9,
                            "msrp_usd_cents": 4500,
                            "base_price_coins": 9000,
                        }
                    )
            else:
                bname = booster_product_name(s)
                line = "play_booster" if s.released_at >= PLAY_BOOSTER_CUTOFF else "draft_booster"
                box_packs = 24 if s.set_type == "masters" else (30 if s.released_at >= PLAY_BOOSTER_CUTOFF else 36)
                for p in (
                    {
                        "sku_key": slugify_sku(s.code, bname),
                        "name": bname,
                        "product_line": line,
                        "physical_model_kind": "booster_pack",
                        "pack_count": 1,
                        "card_count": 14,
                        "is_container": False,
                        "pack_equivalent_units": 1,
                        "msrp_usd_cents": int(round(500 * mod_n / mod_d)),
                        "base_price_coins": base_pack,
                    },
                    {
                        "sku_key": slugify_sku(s.code, f"{s.name} Booster Box"),
                        "name": f"{s.name} Booster Box",
                        "product_line": "booster_box",
                        "physical_model_kind": "booster_box",
                        "pack_count": box_packs,
                        "card_count": None,
                        "is_container": True,
                        "pack_equivalent_units": box_packs,
                        "msrp_usd_cents": box_packs * int(round(500 * mod_n / mod_d)),
                        "base_price_coins": box_packs * base_pack,
                    },
                ):
                    if p["sku_key"] not in seen_skus:
                        seen_skus.add(p["sku_key"])
                        set_products.append(p)

        for p in set_products:
            recipe_json = json.dumps(
                [
                    {
                        "kind": p["product_line"],
                        "setCode": s.code.upper(),
                        **({"count": p["pack_count"]} if p["pack_count"] else {}),
                        **({"cards": p["card_count"]} if p["card_count"] else {}),
                    }
                ],
                separators=(",", ":"),
            )
            pack_cnt_sql = "NULL" if p["pack_count"] is None else str(p["pack_count"])
            card_cnt_sql = "NULL" if p["card_count"] is None else str(p["card_count"])
            is_cont_sql = "true" if p["is_container"] else "false"
            legality_scope = "casual_un_set" if s.set_type == "funny" else "tournament_legal"
            sql_chunks.append(
                f"""
                INSERT INTO app.sealed_product (
                  sku_key, set_id, set_code, title, product_line, physical_model_kind,
                  msrp_usd_cents, base_price_coins, pack_equivalent_units, recipe_json,
                  active, legality_scope, pack_count, card_count, is_container
                ) VALUES (
                  {sql_str(p['sku_key'])}, {sql_str(s.id)}::uuid, {sql_str(s.code.upper())},
                  {sql_str(p['name'])}, {sql_str(p['product_line'])}, {sql_str(p['physical_model_kind'])},
                  {p['msrp_usd_cents']}, {p['base_price_coins']}, {p['pack_equivalent_units']},
                  {sql_str(recipe_json)}::jsonb, true, {sql_str(legality_scope)},
                  {pack_cnt_sql}, {card_cnt_sql}, {is_cont_sql}
                ) ON CONFLICT (sku_key) DO NOTHING;
                """
            )
            sealed_sku_count += 1

        release_ref = f"launch-baseline-v2:{s.code}:pool"
        sql_chunks.append(
            f"""
            SELECT app.publish_set_supply_pool(
              {sql_str(s.code.upper())}::text,
              {pool_qty}::bigint,
              {pool_qty}::bigint,
              {ratio_bps}::integer,
              {unlocked_qty}::bigint,
              'baseline'::text,
              {sql_str(release_ref)}::text
            );
            """
        )
        pool_count += 1

    # Retire any old v1 pools superseded by v2 so each set has 1 active pool,
    # and remove/deactivate legacy generic synthetic SKUs duplicated by MTGJSON rows.
    sql_chunks.append(
        """
        UPDATE app.set_supply_pool
        SET state = 'retired', updated_at = clock_timestamp()
        WHERE release_ref LIKE 'launch-baseline-v1:%' AND state = 'active';

        UPDATE app.sealed_product sp
        SET active = false
        WHERE sp.active
          AND sp.sku_key ~ ('^' || lower(sp.set_code) || '-(booster-box|bundle|commander-deck)$')
          AND EXISTS (
            SELECT 1 FROM app.sealed_product real_sp
            WHERE upper(real_sp.set_code) = upper(sp.set_code)
              AND real_sp.product_line = sp.product_line
              AND real_sp.id <> sp.id
              AND real_sp.active
              AND real_sp.sku_key !~ ('^' || lower(sp.set_code) || '-(booster-box|bundle|commander-deck)$')
          );

        DELETE FROM app.sealed_product sp
        WHERE NOT sp.active
          AND sp.sku_key ~ ('^' || lower(sp.set_code) || '-(booster-box|bundle|commander-deck)$')
          AND NOT EXISTS (SELECT 1 FROM app.asset_definition d WHERE d.sealed_product_id = sp.id)
          AND NOT EXISTS (SELECT 1 FROM app.booster_product bp WHERE bp.sealed_product_id = sp.id);
        """
    )
    sql_chunks.append("COMMIT;")

    run_psql(args.container, "\n".join(sql_chunks))
    print(f"Seeded {sealed_sku_count:,} authentic retail sealed SKUs across {pool_count} active per-set Supply pools.")
    seed_quarterly_ballot(args.container, dry_run=args.dry_run)


if __name__ == "__main__":
    main()
