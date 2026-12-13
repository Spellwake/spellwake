import { useMemo, useState, type ReactElement } from "react";
import { ActionButton, Dialog, toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import * as s from "./moderation.css";

export type ReportSourceSurface =
  | "lobby_seat"
  | "lobby_chat"
  | "game_seat"
  | "table_chat"
  | "direct_message"
  | "profile";

export type ReportReason =
  | "harassment"
  | "abusive_language"
  | "threats"
  | "discrimination"
  | "spam"
  | "inappropriate_messages"
  | "preventing_game_start"
  | "repeated_countdown_stop"
  | "lobby_disruption"
  | "other_misconduct";

export interface ReportableMessageOption {
  id: string;
  body: string;
  sentAt: string;
}

const REPORT_REASONS: ReadonlyArray<{ value: ReportReason; label: string }> = [
  { value: "harassment", label: "Harassment" },
  { value: "abusive_language", label: "Abusive language" },
  { value: "threats", label: "Threats" },
  { value: "discrimination", label: "Discrimination" },
  { value: "spam", label: "Spam" },
  { value: "inappropriate_messages", label: "Inappropriate messages" },
  { value: "preventing_game_start", label: "Preventing game start" },
  { value: "repeated_countdown_stop", label: "Repeated countdown interruption" },
  { value: "lobby_disruption", label: "Intentional lobby disruption" },
  { value: "other_misconduct", label: "Other misconduct" },
];

export function ReportPlayerDialog({
  open,
  reportedAccountId,
  reportedUsername,
  sourceSurface,
  eventId,
  matchId,
  conversationId,
  selectableMessages = [],
  onBlockSeparately,
  onClose,
}: {
  open: boolean;
  reportedAccountId: string;
  reportedUsername: string;
  sourceSurface: ReportSourceSurface;
  eventId?: string | null;
  matchId?: string | null;
  conversationId?: string | null;
  selectableMessages?: readonly ReportableMessageOption[];
  onBlockSeparately?: (() => void) | undefined;
  onClose: () => void;
}): ReactElement {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const [reason, setReason] = useState<ReportReason>(
    sourceSurface === "lobby_seat" ? "lobby_disruption" : "harassment",
  );
  const [explanation, setExplanation] = useState("");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  const [submitting, setSubmitting] = useState(false);
  const [receipt, setReceipt] = useState<{
    referenceCode: string;
    deduplicated: boolean;
  } | null>(null);

  const selectedList = useMemo(
    () => selectableMessages.filter((m) => selectedIds.has(m.id)),
    [selectableMessages, selectedIds],
  );

  const toggleMessage = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else if (next.size < 10) next.add(id);
      return next;
    });
  };

  async function handleSubmit() {
    if (!owner || !services || submitting) return;
    setSubmitting(true);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.submitPlayerReport(token, {
        reportedAccountId,
        sourceSurface,
        reason,
        explanation: explanation.trim() || null,
        eventId: eventId ?? null,
        matchId: matchId ?? null,
        conversationId: conversationId ?? null,
        messageIds: Array.from(selectedIds),
      });
      if (res.status === "success") {
        setReceipt({
          referenceCode: res.data.referenceCode,
          deduplicated: res.data.deduplicated,
        });
        toast.success("Report submitted privately.");
      } else {
        const detail =
          res.status === "fail"
            ? Object.values(res.data).find((v) => typeof v === "string")
            : null;
        toast.error(detail || "Couldn’t submit report.");
      }
    } catch {
      toast.error("Couldn’t submit report.");
    } finally {
      setSubmitting(false);
    }
  }

  const handleClose = () => {
    setReceipt(null);
    setExplanation("");
    setSelectedIds(new Set());
    onClose();
  };

  if (receipt) {
    return (
      <Dialog
        open={open}
        size="compact"
        title="Report received"
        subtitle="Your report is private and will be reviewed."
        onClose={handleClose}
        actions={
          <>
            {onBlockSeparately && (
              <ActionButton
                treatment="compact-form"
                onClick={() => {
                  handleClose();
                  onBlockSeparately();
                }}
              >
                Block {reportedUsername}
              </ActionButton>
            )}
            <ActionButton
              emphasis="primary"
              treatment="form"
              onClick={handleClose}
            >
              Done
            </ActionButton>
          </>
        }
      >
        <div className={s.stack}>
          <div className={s.previewBox}>
            <span>Reference</span>
            <span className={s.receiptCode}>{receipt.referenceCode}</span>
            {receipt.deduplicated && (
              <span>Matches a report you recently submitted for this table.</span>
            )}
          </div>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open={open}
      size="standard"
      title={`Report ${reportedUsername}`}
      subtitle="Private moderation report"
      busy={submitting}
      onClose={handleClose}
      actions={
        <>
          <ActionButton
            treatment="compact-form"
            disabled={submitting}
            onClick={handleClose}
          >
            Cancel
          </ActionButton>
          <ActionButton
            emphasis="primary"
            treatment="form"
            pending={submitting}
            disabled={submitting || !owner}
            onClick={() => void handleSubmit()}
          >
            Submit report
          </ActionButton>
        </>
      }
    >
      <div className={s.stack}>
        <label className={s.fieldGroup}>
          <span className={s.label}>Reason</span>
          <select
            className={s.select}
            value={reason}
            onChange={(e) => setReason(e.target.value as ReportReason)}
          >
            {REPORT_REASONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        </label>

        {selectableMessages.length > 0 && (
          <div className={s.fieldGroup}>
            <span className={s.label}>
              Include messages ({selectedIds.size}/10)
            </span>
            <div className={s.messageList}>
              {selectableMessages.map((msg) => (
                <label key={msg.id} className={s.messageRow}>
                  <input
                    type="checkbox"
                    checked={selectedIds.has(msg.id)}
                    onChange={() => toggleMessage(msg.id)}
                  />
                  <span>{msg.body}</span>
                </label>
              ))}
            </div>
          </div>
        )}

        <label className={s.fieldGroup}>
          <span className={s.label}>Details (optional)</span>
          <textarea
            className={s.textarea}
            maxLength={1000}
            value={explanation}
            onChange={(e) => setExplanation(e.target.value)}
            placeholder="Brief description of what happened…"
          />
        </label>

        <div className={s.previewBox}>
          <strong>What will be shared with moderators</strong>
          <span>Player: {reportedUsername}</span>
          <span>
            Reason: {REPORT_REASONS.find((r) => r.value === reason)?.label}
          </span>
          {eventId && <span>Lobby readiness & countdown timeline for this table</span>}
          {selectedList.length > 0 && (
            <span>
              {selectedList.length} selected message
              {selectedList.length === 1 ? "" : "s"} (plus up to 2 surrounding messages)
            </span>
          )}
          <span>Your identity is never shown to the reported player.</span>
        </div>
      </div>
    </Dialog>
  );
}
