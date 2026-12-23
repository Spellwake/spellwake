import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { isolatedConfig } from "./interaction-lab.ts";

const config = readFileSync(
  resolve(import.meta.dir, "../services/application/supabase/config.toml"),
  "utf8",
);

test("isolated browser games remap every local Supabase service and keep the normal settings", () => {
  const result = isolatedConfig(config, "spellwake-audit-0123abcd");
  expect(result).toContain('project_id = "spellwake-audit-0123abcd"');
  expect(result).not.toContain("spellwake-application-local");
  expect(result).not.toMatch(/^(?:shadow_)?port = 5543/m);
  expect(result.match(/^(?:shadow_)?port = 4748[0-4]$/gm)?.sort()).toEqual([
    "port = 47481",
    "port = 47482",
    "port = 47483",
    "port = 47484",
    "shadow_port = 47480",
  ]);
});

test("a regular project, unexpected port layout or malformed project cannot be used as a lab", () => {
  for (const project of [
    "spellwake-application-local",
    "",
    "spellwake-audit-12345678/other",
    "spellwake-audit-" + "a".repeat(25),
  ])
    expect(() => isolatedConfig(config, project)).toThrow();
  expect(() =>
    isolatedConfig(config.replace("55432", "3002"), "spellwake-audit-0123abcd"),
  ).toThrow();
});
