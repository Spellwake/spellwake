/** Report open engineering work once per distinct set of ordinary-format blockers. */
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { z } from "zod";
import {
  closeAlertsForPrefix,
  dispatchDeduplicatedAlert,
  type OperatorAlertPayload,
} from "./automation-alerts.ts";

const card = z.object({
  oracleId: z.string().min(1),
  name: z.string().min(1),
  reason: z.string().min(1),
});
const summary = z.object({
  honestCardSupport: z.object({
    requiredBaseFormatCards: z.number().int().positive(),
    stage2EngineBound: z.number().int().nonnegative(),
    unsupportedCards: z.array(card),
  }),
});
const prefix = "wotc-drift:catalog-support:";
const failurePrefix = "ops:catalog-refresh:";

/** Include cached failures and make repeated runs with the same issues idempotent. */
export function supportAlert(raw: unknown): OperatorAlertPayload | null {
  const {
    unsupportedCards: cards,
    requiredBaseFormatCards,
    stage2EngineBound,
  } = summary.parse(raw).honestCardSupport;
  if (cards.length + stage2EngineBound !== requiredBaseFormatCards) {
    throw new Error("Incomplete catalog blocker report");
  }
  if (!cards.length) return null;
  cards.sort((a, b) => a.oracleId.localeCompare(b.oracleId));
  const fingerprint = createHash("sha256")
    .update(JSON.stringify(cards))
    .digest("hex");
  const clean = (value: string) =>
    value.replace(/[`@<>\r\n]/g, " ").slice(0, 180);
  return {
    kind: "wotc_drift",
    severity: "warning",
    fingerprint: prefix + fingerprint,
    supersedesPrefix: prefix,
    title: `Spellwake has ${cards.length} legal cards blocked by the engine`,
    summary:
      "The latest card support audit found cards that need parser or rules work.",
    bodyMarkdown: [
      "The catalog support report artifact has the full list. Up to 30 cards are shown below.",
      ...cards
        .slice(0, 30)
        .map(
          (c) =>
            `- ${clean(c.name)} (${clean(c.oracleId)}) | ${clean(c.reason)}`,
        ),
    ].join("\n"),
  };
}

if (import.meta.main) {
  if (process.env["REFRESH_RESULT"] === "failure") {
    await dispatchDeduplicatedAlert({
      kind: "ops_sync_failure",
      severity: "critical",
      fingerprint: failurePrefix + "failed",
      title: "Spellwake catalog refresh failed",
      summary: "Check the live rules source and catalog audit logs.",
      bodyMarkdown:
        "A failed refresh cannot resolve existing card support alerts.",
    });
  } else {
    const alert = supportAlert(
      JSON.parse(
        await readFile(
          "catalog-refresh-out/catalog-support-summary.json",
          "utf8",
        ),
      ),
    );
    await closeAlertsForPrefix(
      "ops_sync_failure",
      failurePrefix,
      "The catalog refresh succeeded.",
    );
    if (alert) await dispatchDeduplicatedAlert(alert);
    else
      await closeAlertsForPrefix(
        "wotc_drift",
        prefix,
        "All ordinary legal cards passed compilation.",
      );
  }
}
