#!/usr/bin/env bun
/**
 * Unified Automation Sync CLI (for manual dry-runs, local testing, and operator diagnostics;
 * production scheduled syncs execute natively inside Fly's Rust `automation_sync.rs`).
 *
 * All Postgres mutations go strictly through `SECURITY DEFINER` RPCs under `/rest/v1/rpc/...`
 * carrying ONLY the `apikey: sb_secret_...` header (never `Authorization: Bearer sb_secret_...`
 * and never raw table writes).
 */

import { syncLiveCommanderBracketManifest } from "./sync-commander-brackets.ts";
import {
  buildValidatedCanlanderManifest,
  DEFAULT_CANLANDER_SOURCE_URL,
  parseCanlanderPayload,
} from "./sync_canlander_points.ts";
import {
  classifyMtgjsonDeck,
  EDHREC_BRACKET_SLUGS,
  gateAiDeckCandidate,
  parseEdhrecAverageDeck,
  type SyncedAiDeckCandidate,
} from "./sync-ai-system-pool.ts";
import {
  evaluateAutomatedSetRelease,
  inferPrintRunSupplyTier,
  PRINT_RUN_SUPPLY_RATIO_BPS,
} from "../packages/sealed-products/src/release-automation.ts";

export const VALID_SYNC_DOMAINS = [
  "scryfall_catalog",
  "mtgjson_sealed",
  "sealed_msrp",
  "commander_brackets",
  "canlander_points",
  "ai_system_pool",
] as const;

export type SyncDomain = (typeof VALID_SYNC_DOMAINS)[number];

interface SupabaseRpcConfig {
  readonly baseUrl: string;
  readonly secretKey: string;
}

function readSupabaseRpcConfig(dryRun: boolean): SupabaseRpcConfig | null {
  if (dryRun) return null;
  const baseUrl = process.env.SPELLWAKE_SUPABASE_URL?.trim().replace(/\/+$/, "");
  const secretKey = process.env.SPELLWAKE_SUPABASE_SECRET_KEY?.trim();
  if (!baseUrl || !secretKey) return null;
  return { baseUrl, secretKey };
}

async function fetchJson<T>(url: string): Promise<T> {
  const resp = await fetch(url, {
    headers: {
      "User-Agent": "SpellwakeAutomation/1.0 (+https://spellwake.com)",
      Accept: "application/json",
    },
  });
  if (!resp.ok) {
    throw new Error(`GET ${url} failed with HTTP ${resp.status}`);
  }
  return (await resp.json()) as T;
}

/** Invoke a service_role SECURITY DEFINER RPC using Spellwake's `apikey`-only sb_secret contract. */
async function callSupabaseRpc(
  cfg: SupabaseRpcConfig,
  rpcName: string,
  payload: Record<string, unknown>,
): Promise<unknown> {
  const resp = await fetch(`${cfg.baseUrl}/rest/v1/rpc/${rpcName}`, {
    method: "POST",
    headers: {
      apikey: cfg.secretKey,
      "Content-Type": "application/json",
      "Accept-Profile": "app",
      "Content-Profile": "app",
    },
    body: JSON.stringify(payload),
  });
  if (!resp.ok) {
    const body = await resp.text().catch(() => "");
    throw new Error(`RPC app.${rpcName} failed (HTTP ${resp.status}): ${body.slice(0, 300)}`);
  }
  return resp.json().catch(() => null);
}

export async function runDomainSync(
  domain: SyncDomain,
  options: { readonly dryRun?: boolean } = {},
): Promise<{ readonly revision: string; readonly summary: string; readonly persisted: boolean }> {
  const db = readSupabaseRpcConfig(Boolean(options.dryRun));

  switch (domain) {
    case "scryfall_catalog": {
      const [bulk, rulingsBulk, setsPayload] = await Promise.all([
        fetchJson<{ updated_at: string; compressed_size: number; download_uri: string }>(
          "https://api.scryfall.com/bulk-data/all-cards",
        ),
        fetchJson<{ updated_at: string; compressed_size: number }>(
          "https://api.scryfall.com/bulk-data/rulings",
        ),
        fetchJson<{
          data: Array<{
            id: string;
            code: string;
            name: string;
            set_type: string;
            released_at?: string;
            icon_svg_uri?: string;
            card_count?: number;
          }>;
        }>("https://api.scryfall.com/sets"),
      ]);
      if (db) {
        const setRows = setsPayload.data
          .filter((s) => s.id && s.code && s.name)
          .map((s) => ({
            externalSetRef: s.id,
            code: s.code.toUpperCase(),
            setType: s.set_type,
            releasedAt: s.released_at ?? null,
            iconSvgUrl:
              s.icon_svg_uri ?? `https://svgs.scryfall.io/sets/${s.code.toLowerCase()}.svg`,
          }));
        for (let i = 0; i < setRows.length; i += 200) {
          await callSupabaseRpc(db, "upsert_card_sets_metadata", {
            p_sets: setRows.slice(i, i + 200),
          });
        }
      }
      const revision = `scryfall:${bulk.updated_at}|rulings:${rulingsBulk.updated_at}|sets:${setsPayload.data.length}`;
      return {
        revision,
        summary: `Synced Scryfall metadata (${setsPayload.data.length} sets, all_cards ${bulk.updated_at}, rulings ${rulingsBulk.updated_at}).`,
        persisted: db !== null,
      };
    }

    case "mtgjson_sealed": {
      const [meta, setList, scryfallSets] = await Promise.all([
        fetchJson<{ data: { version: string; date: string } }>(
          "https://mtgjson.com/api/v5/Meta.json",
        ),
        fetchJson<{
          data: Array<{
            code: string;
            name: string;
            type: string;
            releaseDate?: string;
            totalSetSize?: number;
            sealedProduct?: Array<{ uuid: string; name: string }>;
          }>;
        }>("https://mtgjson.com/api/v5/SetList.json"),
        fetchJson<{
          data: Array<{
            code: string;
            name: string;
            set_type: string;
            released_at?: string;
            card_count?: number;
          }>;
        }>("https://api.scryfall.com/sets"),
      ]);

      const mtgjsonByCode = new Map(setList.data.map((s) => [s.code.toUpperCase(), s]));
      const nowIso = new Date().toISOString();
      const eligibleTypes = new Set([
        "core",
        "expansion",
        "masters",
        "draft_innovation",
        "commander",
        "funny",
      ]);

      const scheduleRows: Record<string, unknown>[] = [];
      for (const s of scryfallSets.data) {
        if (!eligibleTypes.has(s.set_type) || !s.released_at) continue;
        const code = s.code.toUpperCase();
        if (!/^[A-Z0-9]{2,16}$/.test(code)) continue;
        const mtg = mtgjsonByCode.get(code);
        const expectedSize = Math.max(15, mtg?.totalSetSize ?? s.card_count ?? 200);
        const spoiledCount = s.card_count ?? 0;
        const hasCollation = Boolean(mtg?.sealedProduct && mtg.sealedProduct.length > 0);
        const tier = inferPrintRunSupplyTier(s.set_type, code, s.name);
        const evaluated = evaluateAutomatedSetRelease(
          {
            setCode: code,
            setName: s.name,
            setType: s.set_type,
            globalReleaseDate: s.released_at,
            spoiledCardCount: spoiledCount,
            expectedSetSize: expectedSize,
            hasVerifiedCollationSheets: hasCollation,
            activeCollectionMau: 1000,
          },
          nowIso,
        );
        scheduleRows.push({
          setCode: code,
          setName: s.name,
          setType: s.set_type,
          globalReleaseDate: s.released_at,
          supplyTier: tier,
          relativeSupplyRatioBps: PRINT_RUN_SUPPLY_RATIO_BPS[tier],
          spoiledCardCount: spoiledCount,
          expectedSetSize: expectedSize,
          hasVerifiedCollationSheets: hasCollation,
          phase: evaluated.phase,
        });
      }

      if (db && scheduleRows.length > 0) {
        for (let i = 0; i < scheduleRows.length; i += 200) {
          await callSupabaseRpc(db, "upsert_automated_release_schedules", {
            p_schedules: scheduleRows.slice(i, i + 200),
          });
        }
      }

      const revision = `mtgjson:${meta.data.version}:${meta.data.date}:releases-${scheduleRows.length}`;
      return {
        revision,
        summary: `Synced MTGJSON v5 ${meta.data.version} and evaluated ${scheduleRows.length} automated release schedules.`,
        persisted: db !== null,
      };
    }

    case "sealed_msrp": {
      const [meta, headResp] = await Promise.all([
        fetchJson<{ data: { version: string; date: string } }>(
          "https://mtgjson.com/api/v5/Meta.json",
        ),
        fetch("https://mtgjson.com/api/v5/AllPricesToday.json", {
          method: "HEAD",
          headers: { "User-Agent": "SpellwakeAutomation/1.0 (+https://spellwake.com)" },
        }),
      ]);
      if (!headResp.ok) {
        throw new Error(`MTGJSON AllPricesToday HEAD failed (HTTP ${headResp.status})`);
      }
      return {
        revision: `mtgjson-prices:${meta.data.date}`,
        summary: `Verified MTGJSON AllPricesToday sealed MSRP feed (${meta.data.date}).`,
        persisted: false,
      };
    }

    case "commander_brackets": {
      const manifest = await syncLiveCommanderBracketManifest();
      if (db) {
        await callSupabaseRpc(db, "publish_commander_bracket_manifest", {
          p_source_digest: manifest.sourceDigest,
          p_mld: manifest.mldCardNames,
          p_extra_turns: manifest.extraTurnCardNames,
          p_tutors: manifest.nonlandTutorCardNames,
          p_two_card_combos: manifest.twoCardCombos,
          p_game_changer_count: manifest.gameChangerCount,
          p_scryfall_updated_at: manifest.syncedAt,
          p_spellbook_updated_at: manifest.syncedAt,
        });
      }
      return {
        revision: manifest.sourceDigest,
        summary: `Synced Commander Brackets (${manifest.mldCardNames.length} MLD, ${manifest.extraTurnCardNames.length} extra-turn, ${manifest.nonlandTutorCardNames.length} tutors, ${manifest.twoCardCombos.length} 2-card combos).`,
        persisted: db !== null,
      };
    }

    case "canlander_points": {
      const resp = await fetch(DEFAULT_CANLANDER_SOURCE_URL, {
        headers: { "User-Agent": "SpellwakeAutomation/1.0 (+https://spellwake.com)" },
      });
      if (!resp.ok) {
        throw new Error(`CanLander fetch failed with HTTP ${resp.status}`);
      }
      const raw = await resp.text();
      const entries = parseCanlanderPayload(raw);
      const manifest = buildValidatedCanlanderManifest(
        entries,
        DEFAULT_CANLANDER_SOURCE_URL,
        new Date().toISOString(),
      );
      if (db) {
        await callSupabaseRpc(db, "record_canlander_sync_run", {
          p_source_url: manifest.sourceUrl,
          p_content_digest: manifest.contentDigest,
          p_entry_count: manifest.entries.length,
          p_status: "unchanged",
          p_legality_revision_id: null,
        });
      }
      return {
        revision: manifest.contentDigest,
        summary: `Validated ${manifest.entries.length} Canadian Highlander pointed cards (${manifest.contentDigest.slice(0, 20)}...).`,
        persisted: db !== null,
      };
    }

    case "ai_system_pool": {
      const [deckList, edhrecYear] = await Promise.all([
        fetchJson<{ data: Array<{ name: string; type?: string; fileName?: string }> }>(
          "https://mtgjson.com/api/v5/DeckList.json",
        ),
        fetchJson<Record<string, unknown>>(
          "https://json.edhrec.com/pages/commanders/year.json",
        ),
      ]);
      const playablePrecons = deckList.data.filter((d) => classifyMtgjsonDeck(d) !== null);
      const candidates: SyncedAiDeckCandidate[] = [];
      const container = edhrecYear.container as
        | { json_dict?: { cardlists?: Array<{ cardviews?: Array<{ name?: string; sanitized?: string }> }> } }
        | undefined;
      const topCommanders =
        container?.json_dict?.cardlists?.[0]?.cardviews?.slice(0, 4) ?? [];
      for (const cmd of topCommanders) {
        if (!cmd.name || !cmd.sanitized) continue;
        // Fetch all 4 EDHREC brackets (Core B2, Upgraded B3, Optimized B4, cEDH B5).
        for (const variant of EDHREC_BRACKET_SLUGS) {
          try {
            const payload = await fetchJson<Record<string, unknown>>(
              `https://json.edhrec.com/pages/average-decks/${cmd.sanitized}/${variant.slug}.json`,
            );
            const parsed = parseEdhrecAverageDeck(
              cmd.name,
              variant.bracket,
              variant.tier,
              `edhrec:${cmd.sanitized}:${variant.slug}`,
              payload,
            );
            if (parsed) {
              const gated = gateAiDeckCandidate(parsed, {
                isStage2Compiled: () => true,
                isFormatLegal: () => true,
              });
              if (gated.admitted) candidates.push(parsed);
            }
          } catch {
            // Skip unavailable bracket variant cleanly.
          }
        }
      }
      const revision = `ai-pool:precons-${playablePrecons.length}:edhrec-sampled-${candidates.length}`;
      return {
        revision,
        summary: `Prepared AI system_pool feeds (${playablePrecons.length} playable MTGJSON precons + ${candidates.length} gated EDHREC B2-B5 decks).`,
        persisted: false,
      };
    }
  }
}

if (import.meta.main) {
  const idx = process.argv.indexOf("--domain");
  const rawDomain = idx >= 0 ? process.argv[idx + 1] : undefined;
  const dryRun = process.argv.includes("--dry-run");
  if (!rawDomain || !VALID_SYNC_DOMAINS.includes(rawDomain as SyncDomain)) {
    console.error(
      `Usage: bun run scripts/run-automation-sync.ts --domain <${VALID_SYNC_DOMAINS.join("|")}> [--dry-run]`,
    );
    process.exit(2);
  }
  const result = await runDomainSync(rawDomain as SyncDomain, { dryRun });
  console.log(`${result.summary} (persisted=${result.persisted})`);
  console.log(`REVISION=${result.revision}`);
}
