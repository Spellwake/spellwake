import { useState, type ReactElement } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ActionButton, Dialog, toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import * as u from "../../components/utility-dialog.css";
import * as s from "./moderation-dialogs.css";
import { noticeBar, noticeText } from "./moderation.css";

const SCOPE_LABELS: Record<string, string> = {
  messaging: "Messaging",
  matchmaking: "Matchmaking",
  event_participation: "Events & Lobbies",
  hosting: "Hosting Tables",
  full_suspension: "Full Account Suspension",
};

function scopeLabel(scope: string): string {
  return SCOPE_LABELS[scope] ?? scope;
}

function actionKindLabel(kind: string): string {
  if (kind === "temporary_ban") return "Temporary ban";
  if (kind === "warning") return "Warning";
  return kind;
}

function formatExpiry(expiresAt: string | null): string {
  if (!expiresAt) return "Warning (no active suspension)";
  const ms = Date.parse(expiresAt);
  if (!Number.isFinite(ms)) return "Temporary";
  return `Active until ${new Date(ms).toLocaleString()}`;
}

export function AccountRestrictionsNotice(): ReactElement | null {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const [dialogOpen, setDialogOpen] = useState(false);
  const [appealTargetId, setAppealTargetId] = useState<string | null>(null);
  const [appealText, setAppealText] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const restrictionsQuery = useQuery({
    queryKey: ["my-restrictions", owner?.accountId],
    enabled: Boolean(owner && services),
    staleTime: 30_000,
    refetchInterval: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.readMyAccountRestrictions(
        await ownerBearer(services, owner),
        signal,
      );
      return res.status === "success" ? res.data.restrictions : [];
    },
  });

  const visibleItems = (restrictionsQuery.data ?? []).filter(
    (item) =>
      item.isActive ||
      (item.actionKind === "warning" && !item.liftedAt),
  );
  if (!owner || visibleItems.length === 0) return null;

  const activeBans = visibleItems.filter((item) => item.isActive);
  const hasFullSuspension = activeBans.some(
    (item) => item.scope === "full_suspension",
  );

  async function handleSubmitAppeal(restrictionId: string) {
    if (!owner || !services || submitting || appealText.trim().length < 5) {
      return;
    }
    setSubmitting(true);
    try {
      const res = await services.api.submitRestrictionAppeal(
        await ownerBearer(services, owner),
        restrictionId,
        appealText.trim(),
      );
      if (res.status === "success") {
        toast.success("Appeal submitted for review.");
        setAppealTargetId(null);
        setAppealText("");
        await queryClient.invalidateQueries({
          queryKey: ["my-restrictions", owner.accountId],
        });
      } else {
        const msg =
          res.status === "fail"
            ? Object.values(res.data).find((v) => typeof v === "string")
            : null;
        toast.error(msg || "Couldn’t submit appeal.");
      }
    } catch {
      toast.error("Couldn’t submit appeal.");
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <>
      <div
        role="status"
        aria-live="polite"
        className={noticeBar}
        data-restriction-notice="active"
      >
        <span className={noticeText}>
          {hasFullSuspension
            ? "Your account has an active temporary suspension."
            : activeBans.length > 0
              ? `Active account restriction (${activeBans.map((i) => scopeLabel(i.scope)).join(", ")}).`
              : `Account warning (${visibleItems.map((i) => scopeLabel(i.scope)).join(", ")}).`}
        </span>
        <ActionButton
          treatment="compact-form"
          onClick={() => setDialogOpen(true)}
        >
          View details & appeal
        </ActionButton>
      </div>

      <Dialog
        open={dialogOpen}
        size="standard"
        className={u.shell}
        title="Account restrictions"
        titleBadge={
          <span className={u.titleEyebrow}>
            {activeBans.length > 0 ? `${activeBans.length} active` : "Warning"}
          </span>
        }
        subtitle="Active restrictions expire automatically. You may submit an appeal for staff review."
        onClose={() => {
          setDialogOpen(false);
          setAppealTargetId(null);
        }}
        actions={
          <ActionButton
            treatment="form"
            className={u.primaryAction}
            onClick={() => {
              setDialogOpen(false);
              setAppealTargetId(null);
            }}
          >
            Close
          </ActionButton>
        }
      >
        <div className={u.stack}>
          {visibleItems.map((item) => {
            const isAppealing = appealTargetId === item.id;
            const appealStatus = item.appeal?.status ?? null;
            const canAppeal =
              item.isActive &&
              appealStatus !== "pending" &&
              appealStatus !== "upheld";
            return (
              <div key={item.id} className={s.restriction}>
                <div className={s.row}>
                  <h3 className={s.scope}>{scopeLabel(item.scope)}</h3>
                  <span
                    className={s.pill}
                    data-tone={item.isActive ? "danger" : "warning"}
                  >
                    {actionKindLabel(item.actionKind)}
                  </span>
                </div>
                <p className={s.reason}>{item.reason}</p>
                <div className={s.row}>
                  <span className={s.expiry}>{formatExpiry(item.expiresAt)}</span>
                  {appealStatus && (
                    <span className={s.pill}>Appeal: {appealStatus}</span>
                  )}
                </div>
                {canAppeal && !isAppealing && (
                  <div className={s.appealActions}>
                    <ActionButton
                      treatment="compact-form"
                      onClick={() => {
                        setAppealTargetId(item.id);
                        setAppealText("");
                      }}
                    >
                      Submit appeal
                    </ActionButton>
                  </div>
                )}
                {isAppealing && (
                  <div className={s.appeal}>
                    <label
                      className={u.label}
                      htmlFor={`appeal-note-${item.id}`}
                    >
                      Appeal explanation
                    </label>
                    <textarea
                      id={`appeal-note-${item.id}`}
                      className={u.textarea}
                      maxLength={2000}
                      value={appealText}
                      onChange={(e) => setAppealText(e.target.value)}
                      placeholder="Explain why you believe this restriction should be reconsidered…"
                    />
                    <div className={s.appealActions}>
                      <ActionButton
                        treatment="compact-form"
                        onClick={() => setAppealTargetId(null)}
                      >
                        Cancel
                      </ActionButton>
                      <ActionButton
                        emphasis="primary"
                        treatment="compact-form"
                        pending={submitting}
                        disabled={submitting || appealText.trim().length < 5}
                        onClick={() => void handleSubmitAppeal(item.id)}
                      >
                        Send appeal
                      </ActionButton>
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </Dialog>
    </>
  );
}
