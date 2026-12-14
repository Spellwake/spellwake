import { describe, expect, test } from "bun:test";
import {
  buildCatalogClearSql,
  buildCatalogDumpArgs,
  CATALOG_SEED_TABLES,
  isLoopbackUrl,
  parseResetCliOptions,
  planReconcileDomains,
} from "./local-reset.ts";

describe("local-reset CLI, safety checks, and catalog seed plan", () => {
  test("parses default options and flags", () => {
    expect(parseResetCliOptions([])).toEqual({
      freshCatalog: false,
      refreshSnapshot: false,
      skipReconcile: false,
      showHelp: false,
    });
    expect(
      parseResetCliOptions([
        "--fresh-catalog",
        "--refresh-snapshot",
        "--no-reconcile",
        "-h",
      ]),
    ).toEqual({
      freshCatalog: true,
      refreshSnapshot: true,
      skipReconcile: true,
      showHelp: true,
    });
  });

  test("only permits loopback Supabase URLs", () => {
    expect(isLoopbackUrl("http://127.0.0.1:55431")).toBe(true);
    expect(isLoopbackUrl("http://localhost:55431")).toBe(true);
    expect(isLoopbackUrl("https://prod.supabase.co")).toBe(false);
    expect(isLoopbackUrl("not-a-url")).toBe(false);
  });

  test("catalog seed table set excludes all user, match, and custom-card tables", () => {
    const tables = new Set<string>(CATALOG_SEED_TABLES);
    expect(tables.has("app.card_definition")).toBe(true);
    expect(tables.has("app.qualified_release")).toBe(true);
    expect(tables.has("app.release_card_program")).toBe(true);
    expect(tables.has("app.account")).toBe(false);
    expect(tables.has("app.deck")).toBe(false);
    expect(tables.has("app.custom_card")).toBe(false);
    expect(tables.has("app.game")).toBe(false);

    const args = buildCatalogDumpArgs("test-container", "/tmp/out.dump");
    expect(args).toContain("pg_dump");
    expect(args).toContain("--data-only");
    expect(args).toContain("app.qualified_release");

    const sql = buildCatalogClearSql();
    expect(sql).toContain("SET session_replication_role = replica;");
    expect(sql).toContain("DELETE FROM app.format;");
    expect(sql).not.toContain("CASCADE");
  });

  test("plans minimal reconcile domains when catalog is restored vs full sync on fresh catalog", () => {
    expect(planReconcileDomains({ restoredCatalog: true })).toEqual({
      inlineDomains: ["commander_brackets", "canlander_points"],
      heavyDomains: ["crucible_releases", "ai_system_pool"],
    });
    expect(planReconcileDomains({ restoredCatalog: false })).toEqual({
      inlineDomains: [
        "scryfall_catalog",
        "commander_brackets",
        "canlander_points",
        "mtgjson_sealed",
        "sealed_msrp",
      ],
      heavyDomains: ["crucible_releases", "ai_system_pool"],
    });
  });
});
