#!/usr/bin/env bun
/**
 * Shared deduplicated alerting transport for Spellwake automation:
 * - Opens/finds a deduplicated GitHub Issue (keyed by embedded fingerprint marker).
 * - Sends a Resend email following the Quzzar Resend convention
 *   (`RESEND_API_KEY`, `EMAIL_FROM`, `EMAIL_REPLY_TO`, `ALERT_EMAIL_TO`, `Idempotency-Key`).
 */

import { createHash } from "node:crypto";

export const RESEND_API_URL = "https://api.resend.com/emails";
export const DEFAULT_EMAIL_FROM = "Spellwake Alerts <alerts@spellwake.com>";

function parseResendReceiptId(raw: unknown): string {
  if (
    raw &&
    typeof raw === "object" &&
    typeof (raw as Record<string, unknown>).id === "string" &&
    ((raw as Record<string, unknown>).id as string).trim().length > 0
  ) {
    return (raw as Record<string, unknown>).id as string;
  }
  throw new Error("Resend receipt missing valid id.");
}

export type AlertKind = "wotc_drift" | "ops_sync_failure";
export type AlertSeverity = "info" | "warning" | "critical";

export interface OperatorAlertPayload {
  readonly fingerprint: string;
  readonly kind: AlertKind;
  readonly severity: AlertSeverity;
  readonly title: string;
  readonly summary: string;
  readonly bodyMarkdown: string;
  /**
   * Optional fingerprint prefix (e.g. `"wotc-drift:keywords:"`) identifying the alert
   * category. Any other open GitHub issues with the same label carrying a different
   * fingerprint under this prefix will be automatically closed as superseded.
   */
  readonly supersedesPrefix?: string;
}

export interface AlertDispatchResult {
  readonly fingerprint: string;
  readonly githubIssueNumber: number | null;
  readonly githubIssueUrl: string | null;
  readonly githubIssueCreated: boolean;
  readonly closedSupersededIssueNumbers?: readonly number[];
  readonly resendEmailId: string | null;
}

export type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

export function alertLabelForKind(kind: AlertKind): string {
  return kind === "wotc_drift" ? "wotc-drift" : "ops-alert";
}

export function resendIdempotencyKey(fingerprint: string): string {
  const hash = createHash("sha256").update(fingerprint, "utf8").digest("hex");
  return `spellwake-alert-${hash.slice(0, 32)}`;
}

export function escapeHtml(input: string): string {
  return input
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

export function renderAlertHtml(
  alert: OperatorAlertPayload,
  issueUrl: string | null,
): string {
  const title = escapeHtml(alert.title);
  const summary = escapeHtml(alert.summary);
  const body = escapeHtml(alert.bodyMarkdown);
  const cta = issueUrl
    ? `<p style="margin:16px 0;"><a href="${escapeHtml(issueUrl)}" style="display:inline-block;padding:10px 16px;background:#c89f53;color:#111;text-decoration:none;font-weight:600;border-radius:6px;">Open GitHub Issue</a></p>`
    : "";
  return [
    "<!doctype html><html><body style=\"font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;background:#121318;color:#ece7dc;padding:24px;\">",
    '<div style="max-width:640px;margin:0 auto;background:#1a1c24;border:1px solid #2e3140;border-radius:10px;padding:24px;">',
    `<h2 style="margin:0 0 8px 0;color:#f3d28f;">${title}</h2>`,
    `<p style="margin:0 0 16px 0;color:#d0c9bb;">${summary}</p>`,
    cta,
    `<pre style="white-space:pre-wrap;background:#111319;border:1px solid #2a2d3a;border-radius:6px;padding:14px;color:#d8d2c5;font-size:13px;">${body}</pre>`,
    "</div></body></html>",
  ].join("");
}

/**
 * Send one email via Resend API using the shared Quzzar env contract.
 * Returns the Resend receipt ID.
 */
export async function sendResendEmail(
  message: {
    readonly to: string;
    readonly subject: string;
    readonly html: string;
    readonly text: string;
    readonly idempotencyKey?: string;
  },
  env: Record<string, string | undefined> = process.env,
  fetchImpl: FetchLike = fetch,
): Promise<string> {
  const apiKey = env.RESEND_API_KEY?.trim();
  if (!apiKey) {
    throw new Error("RESEND_API_KEY is not configured.");
  }
  if (!message.text.trim()) {
    throw new Error("Email plain-text content is required.");
  }
  const from = env.EMAIL_FROM?.trim() || DEFAULT_EMAIL_FROM;
  const replyTo = env.EMAIL_REPLY_TO?.trim();
  const headers: Record<string, string> = {
    Authorization: `Bearer ${apiKey}`,
    "Content-Type": "application/json",
  };
  if (message.idempotencyKey) {
    headers["Idempotency-Key"] = message.idempotencyKey;
  }
  const body: Record<string, unknown> = {
    from,
    to: [message.to],
    subject: message.subject,
    html: message.html,
    text: message.text,
  };
  if (replyTo) {
    body.reply_to = replyTo;
  }
  const response = await fetchImpl(RESEND_API_URL, {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    throw new Error(`Resend delivery failed (HTTP ${response.status}).`);
  }
  return parseResendReceiptId(await response.json());
}

interface GithubIssueSummary {
  number?: number;
  html_url?: string;
  body?: string | null;
  pull_request?: unknown;
}

function githubHeaders(ghToken: string, jsonBody = false): Record<string, string> {
  const headers: Record<string, string> = {
    Authorization: `Bearer ${ghToken}`,
    Accept: "application/vnd.github+json",
    "X-GitHub-Api-Version": "2022-11-28",
    "User-Agent": "SpellwakeAlerts/1.0 (+https://spellwake.com)",
  };
  if (jsonBody) {
    headers["Content-Type"] = "application/json";
  }
  return headers;
}

async function closeGithubIssueWithComment(
  ghRepo: string,
  ghToken: string,
  issueNumber: number,
  comment: string,
  fetchImpl: FetchLike,
): Promise<void> {
  await fetchImpl(`https://api.github.com/repos/${ghRepo}/issues/${issueNumber}/comments`, {
    method: "POST",
    headers: githubHeaders(ghToken, true),
    body: JSON.stringify({ body: comment }),
  });
  const closeResp = await fetchImpl(
    `https://api.github.com/repos/${ghRepo}/issues/${issueNumber}`,
    {
      method: "PATCH",
      headers: githubHeaders(ghToken, true),
      body: JSON.stringify({ state: "closed", state_reason: "completed" }),
    },
  );
  if (!closeResp.ok) {
    throw new Error(`GitHub issue close failed for #${issueNumber} (HTTP ${closeResp.status}).`);
  }
}

/**
 * Close any open GitHub issues under `kind` whose embedded fingerprint marker starts
 * with `fingerprintPrefix` (e.g. `"wotc-drift:keywords:"`), optionally skipping one
 * active issue number.
 */
export async function closeAlertsForPrefix(
  kind: AlertKind,
  fingerprintPrefix: string,
  reasonComment: string,
  env: Record<string, string | undefined> = process.env,
  fetchImpl: FetchLike = fetch,
  keepIssueNumber: number | null = null,
): Promise<number[]> {
  const ghToken = env.GITHUB_TOKEN?.trim() || env.SPELLWAKE_GITHUB_TOKEN?.trim();
  const ghRepo = env.GITHUB_REPOSITORY?.trim() || "Spellwake/spellwake";
  if (!ghToken || !ghRepo) {
    return [];
  }
  const label = alertLabelForKind(kind);
  const listUrl = `https://api.github.com/repos/${ghRepo}/issues?state=open&labels=${encodeURIComponent(label)}&per_page=100`;
  const listResp = await fetchImpl(listUrl, {
    method: "GET",
    headers: githubHeaders(ghToken),
  });
  if (!listResp.ok) {
    throw new Error(`GitHub issue lookup failed (HTTP ${listResp.status}).`);
  }
  const existingList = (await listResp.json()) as GithubIssueSummary[];
  const prefixMarker = `<!-- spellwake-alert:${fingerprintPrefix}`;
  const closed: number[] = [];
  for (const issue of existingList) {
    if (
      issue.pull_request ||
      !issue.number ||
      issue.number === keepIssueNumber ||
      !(issue.body ?? "").includes(prefixMarker)
    ) {
      continue;
    }
    await closeGithubIssueWithComment(ghRepo, ghToken, issue.number, reasonComment, fetchImpl);
    closed.push(issue.number);
  }
  return closed;
}

/**
 * Deduplicated dispatch: checks for an existing open GitHub Issue carrying the
 * fingerprint marker; only creates a new issue & sends a Resend email when unseen
 * (or when GitHub is unconfigured and Resend is configured).
 */
export async function dispatchDeduplicatedAlert(
  alert: OperatorAlertPayload,
  env: Record<string, string | undefined> = process.env,
  fetchImpl: FetchLike = fetch,
): Promise<AlertDispatchResult> {
  if (!alert.fingerprint.trim() || !alert.title.trim()) {
    throw new Error("Alert fingerprint and title are required.");
  }

  const marker = `<!-- spellwake-alert:${alert.fingerprint} -->`;
  const bodyWithMarker = alert.bodyMarkdown.includes(marker)
    ? alert.bodyMarkdown
    : `${alert.bodyMarkdown.trimEnd()}\n\n${marker}\n`;

  const ghToken = env.GITHUB_TOKEN?.trim() || env.SPELLWAKE_GITHUB_TOKEN?.trim();
  const ghRepo = env.GITHUB_REPOSITORY?.trim() || "Spellwake/spellwake";

  let githubIssueNumber: number | null = null;
  let githubIssueUrl: string | null = null;
  let githubIssueCreated = false;
  const closedSupersededIssueNumbers: number[] = [];

  if (ghToken && ghRepo) {
    const label = alertLabelForKind(alert.kind);
    const listUrl = `https://api.github.com/repos/${ghRepo}/issues?state=open&labels=${encodeURIComponent(label)}&per_page=100`;
    const listResp = await fetchImpl(listUrl, {
      method: "GET",
      headers: githubHeaders(ghToken),
    });
    if (!listResp.ok) {
      throw new Error(`GitHub issue lookup failed (HTTP ${listResp.status}).`);
    }
    const existingList = (await listResp.json()) as GithubIssueSummary[];
    const match = existingList.find(
      (issue) => !issue.pull_request && (issue.body ?? "").includes(marker),
    );
    const closeSuperseded = async (activeNumber: number) => {
      if (!alert.supersedesPrefix) return;
      const prefixMarker = `<!-- spellwake-alert:${alert.supersedesPrefix}`;
      for (const issue of existingList) {
        if (
          issue.pull_request ||
          !issue.number ||
          issue.number === activeNumber ||
          !(issue.body ?? "").includes(prefixMarker)
        ) {
          continue;
        }
        await closeGithubIssueWithComment(
          ghRepo,
          ghToken,
          issue.number,
          `Superseded by #${activeNumber} (${alert.fingerprint}).`,
          fetchImpl,
        );
        closedSupersededIssueNumbers.push(issue.number);
      }
    };

    if (match?.number && match.html_url) {
      githubIssueNumber = match.number;
      githubIssueUrl = match.html_url;
      await closeSuperseded(githubIssueNumber);
      // Already alerted while this issue remains open: do not re-email!
      return {
        fingerprint: alert.fingerprint,
        githubIssueNumber,
        githubIssueUrl,
        githubIssueCreated: false,
        closedSupersededIssueNumbers,
        resendEmailId: null,
      };
    }

    const createResp = await fetchImpl(`https://api.github.com/repos/${ghRepo}/issues`, {
      method: "POST",
      headers: githubHeaders(ghToken, true),
      body: JSON.stringify({
        title: alert.title,
        body: bodyWithMarker,
        labels: [alertLabelForKind(alert.kind)],
      }),
    });
    if (!createResp.ok) {
      throw new Error(`GitHub issue create failed (HTTP ${createResp.status}).`);
    }
    const created = (await createResp.json()) as { number: number; html_url: string };
    githubIssueNumber = created.number;
    githubIssueUrl = created.html_url;
    githubIssueCreated = true;
    await closeSuperseded(githubIssueNumber);
  }

  let resendEmailId: string | null = null;
  const alertEmailTo = env.ALERT_EMAIL_TO?.trim();
  if (env.RESEND_API_KEY?.trim() && alertEmailTo) {
    const html = renderAlertHtml(alert, githubIssueUrl);
    const text = githubIssueUrl
      ? `${alert.summary}\n\nGitHub Issue: ${githubIssueUrl}\n\n${alert.bodyMarkdown}`
      : `${alert.summary}\n\n${alert.bodyMarkdown}`;
    resendEmailId = await sendResendEmail(
      {
        to: alertEmailTo,
        subject: alert.title,
        html,
        text,
        idempotencyKey: resendIdempotencyKey(alert.fingerprint),
      },
      env,
      fetchImpl,
    );
  }

  return {
    fingerprint: alert.fingerprint,
    githubIssueNumber,
    githubIssueUrl,
    githubIssueCreated,
    closedSupersededIssueNumbers,
    resendEmailId,
  };
}
