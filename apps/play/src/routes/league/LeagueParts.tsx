import { useEffect, type ReactElement } from "react";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type { LeagueSource } from "../../league/league-sources";

const NOTICE_MS = 5000;

/** A read's passive notice: no close and no action, it leaves by itself. */
export function LeagueNotice({
  source,
}: {
  source: LeagueSource;
}): ReactElement | null {
  const notice = source.status === "ready" ? source.notice : null;
  const dismiss = source.status === "ready" ? source.dismissNotice : null;
  useEffect(() => {
    if (!notice || !dismiss) return;
    const timer = window.setTimeout(dismiss, NOTICE_MS);
    return () => window.clearTimeout(timer);
  }, [notice, dismiss]);
  useToastFeedback(
    notice
      ? [{ id: "league-read", tone: "error", text: notice, onDismiss: dismiss ?? undefined }]
      : [],
  );
  return null;
}

export const GAP_COPY = {
  "signed-out": "Sign in to see your ranks.",
  unregistered: "Finish creating your account to see your ranks.",
} as const;
