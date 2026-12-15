#!/usr/bin/env bun
/**
 * Spellwake Design-Token Guardrail
 *
 * Prevents UI stylesheets (*.css.ts) from drifting away from canonical
 * @spellwake/ui/tokens (t.glass.*, t.type.*, t.ink.*, t.status.*, t.chrome.*).
 *
 * Usage:
 *   bun run check:tokens <file1.css.ts> [file2.css.ts ...]
 *   bun run check:tokens --changed    # checks git-modified *.css.ts files
 *   bun run check:tokens --all        # audits all *.css.ts files
 *
 * Genuine art/mana/rank-tier exceptions can annotate a line with:
 *   /* token-allow: <reason> *\/
 */

import { execSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";

interface Violation {
  file: string;
  line: number;
  rule: "glass-blur" | "glass-fill" | "font-size" | "text-color" | "radius" | "shadow";
  snippet: string;
  hint: string;
}

const SKIP_FILES = new Set([
  "packages/ui/src/controls.css.ts",
  "apps/play/src/components/shell/glass.css.ts",
  "apps/play/src/components/shell/shell.css.ts",
]);

const ROOTS = ["apps/play/src", "packages/ui/src"];

function walkCssFiles(dir: string, out: string[] = []): string[] {
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir)) {
    const full = path.join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) walkCssFiles(full, out);
    else if (entry.endsWith(".css.ts")) out.push(full);
  }
  return out;
}

function getChangedCssFiles(): string[] {
  const output = execSync("git status --porcelain", { encoding: "utf8" });
  const files: string[] = [];
  for (const raw of output.split(/\r?\n/)) {
    if (!raw.trim()) continue;
    const status = raw.slice(0, 2);
    if (status.includes("D")) continue;
    const rel = raw.slice(3).trim().replace(/^"|"$/g, "");
    if (rel.endsWith(".css.ts") && existsSync(rel)) files.push(rel);
  }
  return files;
}

function normalizeRel(filePath: string): string {
  return path.relative(process.cwd(), path.resolve(filePath)).replaceAll("\\", "/");
}

const BACKDROP_BLUR_RE = /(?:WebkitBackdropFilter|backdropFilter)\s*:\s*["'][^"']*blur\(/i;
const DARK_GLASS_RGBA_RE =
  /(?:background|backgroundColor)\s*:\s*["']rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*([0-9.]+)\s*\)["']/;
const RAW_FONT_SIZE_RE =
  /(?:fontSize\s*:\s*["'][0-9.]+px["']|font\s*:\s*[`"'][^`"']*\b[0-9.]+px\/)/;
const RAW_TEXT_COLOR_HEX_RE = /\bcolor\s*:\s*["']#[0-9a-fA-F]{3,8}["']/;
const RAW_RADIUS_RE = /\bborderRadius\s*:\s*["']([1-9][0-9.]*px)["']/;
const RAW_DROP_SHADOW_RE = /\bboxShadow\s*:\s*["']0\s+\d+px\s+\d+px\s+rgba\(\s*0\s*,\s*0\s*,\s*0\s*,/;

function checkFile(filePath: string): Violation[] {
  const rel = normalizeRel(filePath);
  if (SKIP_FILES.has(rel)) return [];

  const text = readFileSync(filePath, "utf8");
  const lines = text.split(/\r?\n/);
  const violations: Violation[] = [];

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]!;
    if (line.includes("token-allow:")) continue;
    const trimmed = line.trim();
    if (trimmed.startsWith("//") || trimmed.startsWith("*")) continue;

    if (BACKDROP_BLUR_RE.test(line)) {
      violations.push({
        file: rel,
        line: i + 1,
        rule: "glass-blur",
        snippet: trimmed,
        hint: "Use t.glass.blurPanel or t.glass.blurControl from @spellwake/ui/tokens (no raw blur() or saturate()).",
      });
    }

    const rgbaMatch = DARK_GLASS_RGBA_RE.exec(line);
    if (rgbaMatch) {
      const r = Number(rgbaMatch[1]);
      const g = Number(rgbaMatch[2]);
      const b = Number(rgbaMatch[3]);
      const a = Number(rgbaMatch[4]);
      if (r <= 40 && g <= 45 && b <= 65 && a >= 0.35 && a <= 0.96) {
        violations.push({
          file: rel,
          line: i + 1,
          rule: "glass-fill",
          snippet: trimmed,
          hint: "Use t.glass.panel, t.glass.control, t.glass.elevated, or t.glass.recessed from @spellwake/ui/tokens.",
        });
      }
    }

    if (RAW_FONT_SIZE_RE.test(line)) {
      violations.push({
        file: rel,
        line: i + 1,
        rule: "font-size",
        snippet: trimmed,
        hint: "Use t.type.xs / sm / md / lg / xl / display / hero from @spellwake/ui/tokens.",
      });
    }

    if (RAW_TEXT_COLOR_HEX_RE.test(line)) {
      violations.push({
        file: rel,
        line: i + 1,
        rule: "text-color",
        snippet: trimmed,
        hint: "Use t.ink.* or t.status.* from @spellwake/ui/tokens.",
      });
    }

    if (RAW_RADIUS_RE.test(line)) {
      violations.push({
        file: rel,
        line: i + 1,
        rule: "radius",
        snippet: trimmed,
        hint: "Use t.radius.sm / md / lg / xl / pill from @spellwake/ui/tokens.",
      });
    }

    if (RAW_DROP_SHADOW_RE.test(line)) {
      violations.push({
        file: rel,
        line: i + 1,
        rule: "shadow",
        snippet: trimmed,
        hint: "Use t.shadow.card / panel / modal from @spellwake/ui/tokens.",
      });
    }
  }

  return violations;
}

const args = process.argv.slice(2);
let targets: string[] = [];

if (args.length === 0 || args.includes("--changed")) {
  targets = getChangedCssFiles();
} else if (args.includes("--all")) {
  targets = ROOTS.flatMap((root) => walkCssFiles(root));
} else {
  targets = args.filter((a) => !a.startsWith("--") && existsSync(a));
}

if (targets.length === 0) {
  console.log("check-design-tokens: no target .css.ts files to check.");
  process.exit(0);
}

const allViolations = targets.flatMap(checkFile);

if (allViolations.length === 0) {
  console.log(`check-design-tokens: OK (${targets.length} file${targets.length === 1 ? "" : "s"} checked, 0 violations).`);
  process.exit(0);
}

const byRule = new Map<string, number>();
for (const v of allViolations) {
  byRule.set(v.rule, (byRule.get(v.rule) ?? 0) + 1);
  console.error(`${v.file}:${v.line} [${v.rule}] ${v.snippet}`);
  console.error(`  -> ${v.hint}`);
}

const summary = [...byRule.entries()].map(([k, n]) => `${k}=${n}`).join(", ");
console.error(`\ncheck-design-tokens: ${allViolations.length} violation(s) across ${targets.length} file(s) (${summary}).`);
process.exit(1);
