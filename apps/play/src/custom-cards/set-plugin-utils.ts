import type {
  EngineHookRule,
  SetRulesPlugin,
} from "@spellwake/application-contracts";
import { hasActiveSetRulesPlugin } from "./card-printing";
import { normalizeTypeLine } from "./type-line";
import {
  normalizeOracleDashes,
  stripCardRichMarkup,
} from "./rich-text-markup";

export interface PluginInspectableFace {
  typeLine: string;
  oracleText: string;
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function engineHookKey(hook: EngineHookRule): string {
  if (hook.kind === "spliceOntoActivatedAbility") {
    return `${hook.kind}:${hook.keyword.trim().toLowerCase()}`;
  }
  return `${hook.kind}:${hook.clausePrefix.trim().toLowerCase()}`;
}

/** Generate singular + simple English plural forms for a custom creature type or subtype. */
function typeWordForms(raw: string): string[] {
  const lower = raw.trim().toLowerCase();
  if (!lower) return [];
  const forms = [lower, `${lower}s`];
  if (
    lower.endsWith("s") ||
    lower.endsWith("x") ||
    lower.endsWith("z") ||
    lower.endsWith("ch") ||
    lower.endsWith("sh")
  ) {
    forms.push(`${lower}es`);
  } else if (lower.length > 2 && lower.endsWith("y") && !/[aeiou]y$/.test(lower)) {
    forms.push(`${lower.slice(0, -1)}ies`);
  }
  return forms;
}

function isSpellOnlyTypeLine(typeLine: string): boolean {
  const lower = normalizeTypeLine(typeLine).toLowerCase();
  const hasSpell = /\b(instant|sorcery)\b/.test(lower);
  const hasPermanent =
    /\b(creature|artifact|enchantment|land|planeswalker|battle)\b/.test(lower);
  return hasSpell && !hasPermanent;
}

export function countSetRulesPluginEntries(
  plugin: SetRulesPlugin | null | undefined,
): number {
  if (!plugin) return 0;
  return (
    plugin.creatureTypes.length +
    (plugin.customSubtypes?.length ?? 0) +
    (plugin.customTokens?.length ?? 0) +
    plugin.keywordMacros.length +
    (plugin.engineHooks?.length ?? 0)
  );
}

/**
 * Merge `incoming` plugin rules into `existing`, deduplicating case-insensitively and respecting schema caps.
 * When `preferIncoming` is true (e.g. AI auto-standardize resolving a conflict), colliding rules are updated
 * in place instead of silently dropped.
 */
export function mergeSetRulesPlugins(
  existing: SetRulesPlugin | undefined,
  incoming: SetRulesPlugin,
  options?: { preferIncoming?: boolean },
): SetRulesPlugin {
  const preferIncoming = options?.preferIncoming === true;

  const creatureTypes = [...(existing?.creatureTypes ?? [])];
  for (const raw of incoming.creatureTypes) {
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const idx = creatureTypes.findIndex(
      (t) => t.trim().toLowerCase() === trimmed.toLowerCase(),
    );
    if (idx === -1) {
      if (creatureTypes.length < 64) creatureTypes.push(trimmed);
    } else if (preferIncoming) {
      creatureTypes[idx] = trimmed;
    }
  }

  const customSubtypes = [...(existing?.customSubtypes ?? [])];
  for (const raw of incoming.customSubtypes ?? []) {
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const idx = customSubtypes.findIndex(
      (t) => t.trim().toLowerCase() === trimmed.toLowerCase(),
    );
    if (idx === -1) {
      if (customSubtypes.length < 64) customSubtypes.push(trimmed);
    } else if (preferIncoming) {
      customSubtypes[idx] = trimmed;
    }
  }

  const customTokens = [...(existing?.customTokens ?? [])];
  for (const tok of incoming.customTokens ?? []) {
    const name = tok.name.trim();
    if (name.length < 2) continue;
    const idx = customTokens.findIndex(
      (t) => t.name.trim().toLowerCase() === name.toLowerCase(),
    );
    if (idx === -1) {
      if (customTokens.length < 64) customTokens.push(tok);
    } else if (preferIncoming) {
      customTokens[idx] = tok;
    }
  }

  const keywordMacros = [...(existing?.keywordMacros ?? [])];
  for (const rule of incoming.keywordMacros) {
    const kw = rule.keyword.trim();
    if (!kw) continue;
    const idx = keywordMacros.findIndex(
      (m) => m.keyword.trim().toLowerCase() === kw.toLowerCase(),
    );
    if (idx === -1) {
      if (keywordMacros.length < 64) keywordMacros.push(rule);
    } else if (preferIncoming) {
      keywordMacros[idx] = rule;
    }
  }

  const engineHooks = [...(existing?.engineHooks ?? [])];
  for (const hook of incoming.engineHooks ?? []) {
    const key = engineHookKey(hook);
    const idx = engineHooks.findIndex((e) => engineHookKey(e) === key);
    if (idx === -1) {
      if (engineHooks.length < 32) engineHooks.push(hook);
    } else if (preferIncoming) {
      engineHooks[idx] = hook;
    }
  }

  return {
    creatureTypes,
    customSubtypes,
    customTokens,
    keywordMacros,
    engineHooks,
  };
}

/** Extract only the subset of `plugin` rules actually referenced by `cardFaces`. */
export function extractUsedPluginRulesForFaces(
  plugin: SetRulesPlugin | undefined,
  cardFaces: readonly PluginInspectableFace[],
): SetRulesPlugin | null {
  if (!hasActiveSetRulesPlugin(plugin)) return null;

  const typeWords = new Set<string>();
  const oracleLines: string[] = [];
  const permanentOracleLines: string[] = [];

  for (const face of cardFaces) {
    const normalizedType = normalizeTypeLine(face.typeLine);
    for (const word of normalizedType.split(/\s+/)) {
      if (word) typeWords.add(word.toLowerCase());
    }
    const isSpellOnly = isSpellOnlyTypeLine(normalizedType);
    const normalizedOracle = normalizeOracleDashes(
      stripCardRichMarkup(face.oracleText),
    );
    for (const rawLine of normalizedOracle.split(/\r?\n/)) {
      const trimmed = rawLine.trim().toLowerCase();
      if (!trimmed) continue;
      oracleLines.push(trimmed);
      if (!isSpellOnly) {
        permanentOracleLines.push(trimmed);
      }
    }
  }

  // Match line-level keyword macros first (mirrors Rust expansion order).
  const lineMacros = plugin.keywordMacros.filter((m) => {
    if (m.inline) return false;
    const kw = m.keyword.trim().toLowerCase();
    if (kw.length === 0) return false;
    return oracleLines.some(
      (line) =>
        line === kw ||
        line.startsWith(`${kw} `) ||
        line.startsWith(`${kw}(`) ||
        line.startsWith(`${kw}-`) ||
        line.startsWith(`${kw}\u2013`) ||
        line.startsWith(`${kw}\u2014`),
    );
  });

  // Match inline keyword macros against both raw oracle lines and line-macro expansions.
  const linesForInlineMacros = [
    ...oracleLines,
    ...lineMacros.map((m) =>
      normalizeOracleDashes(m.expansion).trim().toLowerCase(),
    ),
  ];
  const inlineMacros = plugin.keywordMacros.filter((m) => {
    if (!m.inline) return false;
    const kw = m.keyword.trim().toLowerCase();
    if (kw.length === 0) return false;
    const re = new RegExp(
      `(?<![a-z0-9'-])${escapeRegExp(kw)}(?![a-z0-9'-])`,
      "i",
    );
    return linesForInlineMacros.some((line) => re.test(line));
  });

  // Preserve original plugin ordering for matched keyword macros.
  const matchedMacroSet = new Set([...lineMacros, ...inlineMacros]);
  const keywordMacros = plugin.keywordMacros.filter((m) =>
    matchedMacroSet.has(m),
  );

  // Match engine hooks before type scanning so hook effectOracle / sourceSubtype
  // can transitively carry required custom types/subtypes.
  const engineHooks = (plugin.engineHooks ?? []).filter((hook) => {
    if (hook.kind === "spliceOntoActivatedAbility") {
      const kw = hook.keyword.trim().toLowerCase();
      if (kw.length === 0) return false;
      const re = new RegExp(`^${escapeRegExp(kw)}\\s+\\{`, "i");
      return oracleLines.some((line) => re.test(line));
    }
    if (hook.kind === "tableActionTrigger") {
      const prefix = normalizeOracleDashes(hook.clausePrefix)
        .trim()
        .toLowerCase();
      return (
        prefix.length >= 8 &&
        permanentOracleLines.some((line) => line.startsWith(prefix))
      );
    }
    const prefix = normalizeOracleDashes(hook.clausePrefix)
      .trim()
      .toLowerCase();
    return (
      prefix.length >= 1 &&
      oracleLines.some((line) => line.startsWith(prefix))
    );
  });

  const searchableTokenLines = [
    ...oracleLines,
    ...keywordMacros.map((m) =>
      normalizeOracleDashes(m.expansion).trim().toLowerCase(),
    ),
    ...engineHooks.flatMap((h) =>
      h.kind === "tableActionTrigger"
        ? [normalizeOracleDashes(h.effectOracle).trim().toLowerCase()]
        : [],
    ),
  ];
  const customTokens = (plugin.customTokens ?? []).filter((tok) => {
    const name = tok.name.trim().toLowerCase();
    if (name.length < 2) return false;
    const re = new RegExp(
      `(?<![a-z0-9'-])${escapeRegExp(name)}\\s+tokens?(?![a-z0-9'-])`,
      "i",
    );
    return searchableTokenLines.some((line) => re.test(line));
  });

  // Include words from type lines, oracle text, carried macro expansions, carried token
  // definitions, and carried engine hook metadata (preserving hyphenated words like Cyber-Mage).
  const referencedTypeWords = new Set(typeWords);
  const typeScanSources = [
    ...searchableTokenLines,
    ...customTokens.map((tok) => tok.definition.trim().toLowerCase()),
    ...engineHooks.flatMap((h) => {
      if (h.kind === "spliceOntoActivatedAbility") {
        return [h.sourceSubtype.trim().toLowerCase()];
      }
      if (h.kind === "winGameReplacementFromHand" && h.matchCardType) {
        return [h.matchCardType.trim().toLowerCase()];
      }
      return [];
    }),
  ];
  for (const line of typeScanSources) {
    for (const rawWord of line.split(/[^a-z0-9'-]+/).filter(Boolean)) {
      const cleaned = rawWord.replace(/^-+|-+$/g, "");
      if (!cleaned) continue;
      referencedTypeWords.add(cleaned);
      if (cleaned.includes("-")) {
        for (const part of cleaned.split("-").filter(Boolean)) {
          referencedTypeWords.add(part);
        }
      }
    }
  }

  const creatureTypes = plugin.creatureTypes.filter((ct) =>
    typeWordForms(ct).some((form) => referencedTypeWords.has(form)),
  );
  const customSubtypes = (plugin.customSubtypes ?? []).filter((st) =>
    typeWordForms(st).some((form) => referencedTypeWords.has(form)),
  );

  if (
    creatureTypes.length === 0 &&
    customSubtypes.length === 0 &&
    customTokens.length === 0 &&
    keywordMacros.length === 0 &&
    engineHooks.length === 0
  ) {
    return null;
  }

  return {
    creatureTypes,
    customSubtypes,
    customTokens,
    keywordMacros,
    engineHooks,
  };
}

/**
 * When a card leaves `sourcePlugin`'s set, prune ONLY the rules that were used by
 * `movedCardFaces` and are no longer referenced by any card in `remainingCardsFaces`.
 * Unrelated rules in `sourcePlugin` are never touched.
 */
export function pruneOrphanedPluginRules(params: {
  sourcePlugin: SetRulesPlugin | undefined;
  movedCardFaces: readonly PluginInspectableFace[];
  remainingCardsFaces: readonly (readonly PluginInspectableFace[])[];
}): SetRulesPlugin | undefined {
  const { sourcePlugin, movedCardFaces, remainingCardsFaces } = params;
  if (!hasActiveSetRulesPlugin(sourcePlugin)) return sourcePlugin;

  const candidateRules = extractUsedPluginRulesForFaces(
    sourcePlugin,
    movedCardFaces,
  );
  if (!candidateRules) return sourcePlugin;

  const stillUsedCreatureTypes = new Set<string>();
  const stillUsedSubtypes = new Set<string>();
  const stillUsedTokens = new Set<string>();
  const stillUsedKeywords = new Set<string>();
  const stillUsedHooks = new Set<string>();

  for (const faces of remainingCardsFaces) {
    const used = extractUsedPluginRulesForFaces(sourcePlugin, faces);
    if (!used) continue;
    for (const ct of used.creatureTypes) {
      stillUsedCreatureTypes.add(ct.trim().toLowerCase());
    }
    for (const st of used.customSubtypes ?? []) {
      stillUsedSubtypes.add(st.trim().toLowerCase());
    }
    for (const tok of used.customTokens ?? []) {
      stillUsedTokens.add(tok.name.trim().toLowerCase());
    }
    for (const kw of used.keywordMacros) {
      stillUsedKeywords.add(kw.keyword.trim().toLowerCase());
    }
    for (const hook of used.engineHooks ?? []) {
      stillUsedHooks.add(engineHookKey(hook));
    }
  }

  const candidateCreatureTypes = new Set(
    candidateRules.creatureTypes.map((ct) => ct.trim().toLowerCase()),
  );
  const candidateSubtypes = new Set(
    (candidateRules.customSubtypes ?? []).map((st) => st.trim().toLowerCase()),
  );
  const candidateTokens = new Set(
    (candidateRules.customTokens ?? []).map((tok) =>
      tok.name.trim().toLowerCase(),
    ),
  );
  const candidateKeywords = new Set(
    candidateRules.keywordMacros.map((kw) => kw.keyword.trim().toLowerCase()),
  );
  const candidateHooks = new Set(
    (candidateRules.engineHooks ?? []).map(engineHookKey),
  );

  const nextPlugin: SetRulesPlugin = {
    creatureTypes: sourcePlugin.creatureTypes.filter((ct) => {
      const key = ct.trim().toLowerCase();
      return !candidateCreatureTypes.has(key) || stillUsedCreatureTypes.has(key);
    }),
    customSubtypes: (sourcePlugin.customSubtypes ?? []).filter((st) => {
      const key = st.trim().toLowerCase();
      return !candidateSubtypes.has(key) || stillUsedSubtypes.has(key);
    }),
    customTokens: (sourcePlugin.customTokens ?? []).filter((tok) => {
      const key = tok.name.trim().toLowerCase();
      return !candidateTokens.has(key) || stillUsedTokens.has(key);
    }),
    keywordMacros: sourcePlugin.keywordMacros.filter((kw) => {
      const key = kw.keyword.trim().toLowerCase();
      return !candidateKeywords.has(key) || stillUsedKeywords.has(key);
    }),
    engineHooks: (sourcePlugin.engineHooks ?? []).filter((hook) => {
      const key = engineHookKey(hook);
      return !candidateHooks.has(key) || stillUsedHooks.has(key);
    }),
  };

  return hasActiveSetRulesPlugin(nextPlugin) ? nextPlugin : undefined;
}
