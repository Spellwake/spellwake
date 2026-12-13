import { useState, type ReactElement } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ActionButton, EmptyState, LoadingState, toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import * as s from "./moderation.css";

type ModerationTab = "reports" | "appeals" | "audit";
type RestrictionScope =
  | "messaging"
  | "matchmaking"
  | "event_participation"
  | "hosting"
  | "full_suspension";

const DURATION_PRESETS = [
  { label: "15 minutes", minutes: 15 },
  { label: "1 hour", minutes: 60 },
  { label: "24 hours", minutes: 1440 },
  { label: "7 days", minutes: 10080 },
  { label: "30 days", minutes: 43200 },
] as const;

export function ModerationPage(): ReactElement {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const [tab, setTab] = useState<ModerationTab>("reports");
  const [statusFilter, setStatusFilter] = useState("open");
  const [search, setSearch] = useState("");
  const [selectedReportId, setSelectedReportId] = useState<string | null>(null);
  const [noteDraft, setNoteDraft] = useState("");
  const [outcome, setOutcome] = useState<"dismiss" | "warning" | "temporary_ban">(
    "warning",
  );
  const [scope, setScope] = useState<RestrictionScope>("messaging");
  const [durationMinutes, setDurationMinutes] = useState<number>(60);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  const meQuery = useQuery({
    queryKey: ["moderation-me", owner?.accountId],
    enabled: Boolean(owner && services),
    queryFn: async ({ signal }) => {
      if (!owner || !services) return false;
      const res = await services.api.readModeratorMe(
        await ownerBearer(services, owner),
        signal,
      );
      return res.status === "success" && res.data.isModerator;
    },
  });

  const isModerator = meQuery.data === true;

  const reportsQuery = useQuery({
    queryKey: ["moderation-reports", statusFilter, search, owner?.accountId],
    enabled: isModerator && tab === "reports",
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.moderationListReports(
        await ownerBearer(services, owner),
        {
          status: statusFilter,
          ...(search.trim() ? { q: search.trim() } : {}),
        },
        signal,
      );
      return res.status === "success" ? res.data.items : [];
    },
  });

  const detailQuery = useQuery({
    queryKey: ["moderation-case", selectedReportId, owner?.accountId],
    enabled: isModerator && Boolean(selectedReportId) && tab === "reports",
    queryFn: async ({ signal }) => {
      if (!owner || !services || !selectedReportId) return null;
      const res = await services.api.moderationCaseDetail(
        await ownerBearer(services, owner),
        selectedReportId,
        signal,
      );
      return res.status === "success" ? res.data : null;
    },
  });

  const appealsQuery = useQuery({
    queryKey: ["moderation-appeals", owner?.accountId],
    enabled: isModerator && tab === "appeals",
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.moderationListAppeals(
        await ownerBearer(services, owner),
        "all",
        signal,
      );
      return res.status === "success" ? res.data.items : [];
    },
  });

  const auditQuery = useQuery({
    queryKey: ["moderation-audit", owner?.accountId],
    enabled: isModerator && tab === "audit",
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.moderationAuditLog(
        await ownerBearer(services, owner),
        signal,
      );
      return res.status === "success" ? res.data.items : [];
    },
  });

  if (meQuery.isPending) {
    return (
      <section className={s.page}>
        <LoadingState label="Checking moderation access">{null}</LoadingState>
      </section>
    );
  }

  if (!isModerator) {
    return (
      <section className={s.page}>
        <EmptyState title="Moderation access required" />
      </section>
    );
  }

  async function refreshAll() {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: ["moderation-reports"] }),
      queryClient.invalidateQueries({ queryKey: ["moderation-case"] }),
      queryClient.invalidateQueries({ queryKey: ["moderation-appeals"] }),
      queryClient.invalidateQueries({ queryKey: ["moderation-audit"] }),
    ]);
  }

  async function handleAssign() {
    if (!owner || !services || !selectedReportId) return;
    setBusy("assign");
    try {
      const res = await services.api.moderationAssignCase(
        await ownerBearer(services, owner),
        selectedReportId,
      );
      if (res.status === "success") {
        toast.success("Case assigned.");
        await refreshAll();
      } else toast.error("Could not assign case.");
    } finally {
      setBusy(null);
    }
  }

  async function handleAddNote() {
    if (!owner || !services || !selectedReportId || !noteDraft.trim()) return;
    setBusy("note");
    try {
      const res = await services.api.moderationAddNote(
        await ownerBearer(services, owner),
        selectedReportId,
        noteDraft.trim(),
      );
      if (res.status === "success") {
        setNoteDraft("");
        toast.success("Note recorded.");
        await refreshAll();
      } else toast.error("Could not save note.");
    } finally {
      setBusy(null);
    }
  }

  async function handleResolve() {
    if (!owner || !services || !selectedReportId) return;
    setBusy("resolve");
    try {
      const res = await services.api.moderationResolveCase(
        await ownerBearer(services, owner),
        selectedReportId,
        {
          outcome,
          ...(outcome !== "dismiss" ? { scope, reason: reason.trim() } : {}),
          ...(outcome === "temporary_ban" ? { durationMinutes } : {}),
        },
      );
      if (res.status === "success") {
        setReason("");
        toast.success("Decision recorded.");
        await refreshAll();
      } else {
        const msg =
          res.status === "fail"
            ? Object.values(res.data).find((v) => typeof v === "string")
            : null;
        toast.error(msg || "Could not apply decision.");
      }
    } finally {
      setBusy(null);
    }
  }

  async function handleLift(restrictionId: string) {
    if (!owner || !services) return;
    setBusy(`lift:${restrictionId}`);
    try {
      const res = await services.api.moderationLiftRestriction(
        await ownerBearer(services, owner),
        restrictionId,
        "Lifted early by moderator",
      );
      if (res.status === "success") {
        toast.success("Restriction lifted.");
        await refreshAll();
      } else toast.error("Could not lift restriction.");
    } finally {
      setBusy(null);
    }
  }

  async function handleDecideAppeal(
    appealId: string,
    decision: "upheld" | "reversed",
  ) {
    if (!owner || !services) return;
    setBusy(`appeal:${appealId}`);
    try {
      const res = await services.api.moderationDecideAppeal(
        await ownerBearer(services, owner),
        appealId,
        decision,
      );
      if (res.status === "success") {
        toast.success(
          decision === "reversed"
            ? "Appeal approved and restriction lifted."
            : "Appeal upheld.",
        );
        await refreshAll();
      } else toast.error("Could not decide appeal.");
    } finally {
      setBusy(null);
    }
  }

  const detail = detailQuery.data as Record<string, unknown> | null;
  const reportObj = detail?.report as Record<string, unknown> | undefined;
  const evidenceList = (detail?.evidence as Array<Record<string, unknown>>) ?? [];
  const notesList = (detail?.notes as Array<Record<string, unknown>>) ?? [];
  const priorList =
    (detail?.priorRestrictions as Array<Record<string, unknown>>) ?? [];
  const lobbyTimeline = detail?.lobbyTimeline as
    | Record<string, unknown>
    | null
    | undefined;

  return (
    <section className={s.page} aria-label="Moderation workspace">
      <header className={s.header}>
        <h1 className={s.title}>Moderation</h1>
        <div className={s.tabList} role="tablist" aria-label="Moderation sections">
          {(["reports", "appeals", "audit"] as const).map((next) => (
            <button
              key={next}
              type="button"
              role="tab"
              aria-selected={tab === next}
              className={s.tabButton}
              onClick={() => setTab(next)}
            >
              {next === "reports"
                ? "Reports"
                : next === "appeals"
                  ? "Appeals"
                  : "Audit log"}
            </button>
          ))}
        </div>
      </header>

      {tab === "reports" && (
        <div className={s.workspace}>
          <div className={s.panel}>
            <div className={s.toolbar}>
              <select
                className={s.select}
                aria-label="Filter status"
                value={statusFilter}
                onChange={(e) => setStatusFilter(e.target.value)}
              >
                <option value="open">Open</option>
                <option value="in_review">In review</option>
                <option value="resolved_action">Action taken</option>
                <option value="resolved_warning">Warning issued</option>
                <option value="dismissed">Dismissed</option>
                <option value="all">All</option>
              </select>
              <input
                type="search"
                aria-label="Search reports by player or reference"
                className={s.select}
                placeholder="Search player or ref…"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>

            {reportsQuery.isPending ? (
              <LoadingState label="Loading reports">{null}</LoadingState>
            ) : (reportsQuery.data ?? []).length === 0 ? (
              <EmptyState title="No reports match" />
            ) : (
              (reportsQuery.data ?? []).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={s.caseRow}
                  data-selected={selectedReportId === item.id}
                  onClick={() => setSelectedReportId(item.id)}
                >
                  <div className={s.rowMeta}>
                    <strong>{item.reportedUsername}</strong>
                    <span className={s.pill}>{item.status}</span>
                  </div>
                  <div className={s.rowMeta}>
                    <span>{item.reason}</span>
                    <span>{item.referenceCode}</span>
                  </div>
                </button>
              ))
            )}
          </div>

          <div className={s.panel}>
            {!selectedReportId ? (
              <EmptyState title="Select a report to review" />
            ) : detailQuery.isPending || !reportObj ? (
              <LoadingState label="Loading case">{null}</LoadingState>
            ) : (
              <div className={s.stack}>
                <div className={s.header}>
                  <div>
                    <h2 className={s.sectionHeading}>
                      {String(reportObj.reportedUsername)} ·{" "}
                      {String(reportObj.referenceCode)}
                    </h2>
                    <div className={s.rowMeta}>
                      <span>
                        Reason: {String(reportObj.reason)} · Surface:{" "}
                        {String(reportObj.sourceSurface)} · Status:{" "}
                        {String(reportObj.status)}
                      </span>
                    </div>
                  </div>
                  <ActionButton
                    treatment="compact-form"
                    pending={busy === "assign"}
                    onClick={() => void handleAssign()}
                  >
                    Assign to me
                  </ActionButton>
                </div>

                {typeof reportObj.explanation === "string" &&
                  reportObj.explanation.length > 0 && (
                    <div className={s.previewBox}>
                      <strong>Reporter note</strong>
                      <span>{reportObj.explanation}</span>
                    </div>
                  )}

                {lobbyTimeline && (
                  <div className={s.stack}>
                    <h3 className={s.sectionHeading}>Lobby behavioral timeline</h3>
                    <div className={s.metricGrid}>
                      <div className={s.metricCard}>
                        Stop clicks
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.stopClickCount ?? 0)}
                        </span>
                      </div>
                      <div className={s.metricCard}>
                        Unready (s)
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.unreadySeconds ?? 0)}
                        </span>
                      </div>
                      <div className={s.metricCard}>
                        Others waiting (s)
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.othersWaitingSeconds ?? 0)}
                        </span>
                      </div>
                      <div className={s.metricCard}>
                        Auto resets
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.autoReadinessResetCount ?? 0)}
                        </span>
                      </div>
                      <div className={s.metricCard}>
                        Interrupts
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.countdownInterruptCount ?? 0)}
                        </span>
                      </div>
                      <div className={s.metricCard}>
                        Deck changes
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.deckChangeCount ?? 0)}
                        </span>
                      </div>
                      <div className={s.metricCard}>
                        Server failures
                        <span className={s.metricValue}>
                          {String(lobbyTimeline.serverFailureCount ?? 0)}
                        </span>
                      </div>
                    </div>
                    {Array.isArray(lobbyTimeline.timeline) &&
                      lobbyTimeline.timeline.length > 0 && (
                        <div className={s.messageList} aria-label="Chronological lobby events">
                          {(
                            lobbyTimeline.timeline as Array<
                              Record<string, unknown>
                            >
                          ).map((ev) => (
                            <div key={String(ev.id)} className={s.rowMeta}>
                              <span>
                                <strong>{String(ev.action)}</strong>{" "}
                                ({String(ev.cause ?? "server")})
                              </span>
                              <span>{String(ev.occurredAt ?? "")}</span>
                            </div>
                          ))}
                        </div>
                      )}
                  </div>
                )}

                {evidenceList.length > 0 && (
                  <div className={s.stack}>
                    <h3 className={s.sectionHeading}>Submitted evidence</h3>
                    {evidenceList
                      .filter((ev) => ev.kind !== "lobby_timeline_snapshot")
                      .map((ev) => {
                        const excerpt = ev.excerpt as
                          | Record<string, unknown>
                          | undefined;
                        return (
                          <div key={String(ev.id)} className={s.previewBox}>
                            <div className={s.rowMeta}>
                              <strong>
                                {String(ev.senderUsername ?? "Unknown")}
                              </strong>
                              <span>
                                {ev.isContext ? "Context" : "Reported message"}
                              </span>
                            </div>
                            <span>{String(excerpt?.body ?? "")}</span>
                          </div>
                        );
                      })}
                  </div>
                )}

                <div className={s.stack}>
                  <h3 className={s.sectionHeading}>Prior restrictions</h3>
                  {priorList.length === 0 ? (
                    <span className={s.label}>None recorded</span>
                  ) : (
                    priorList.map((pr) => (
                      <div key={String(pr.id)} className={s.previewBox}>
                        <div className={s.rowMeta}>
                          <strong>
                            {String(pr.actionKind)} · {String(pr.scope)}
                          </strong>
                          <span>
                            {pr.liftedAt
                              ? "Lifted"
                              : pr.expiresAt
                                ? `Expires ${String(pr.expiresAt)}`
                                : "Warning"}
                          </span>
                        </div>
                        <span>{String(pr.reason)}</span>
                        {!pr.liftedAt &&
                          pr.actionKind === "temporary_ban" &&
                          (!pr.expiresAt ||
                            Date.parse(String(pr.expiresAt)) > Date.now()) && (
                          <div className={s.actionRow}>
                            <ActionButton
                              treatment="compact-form"
                              pending={busy === `lift:${String(pr.id)}`}
                              onClick={() => void handleLift(String(pr.id))}
                            >
                              Lift early
                            </ActionButton>
                          </div>
                        )}
                      </div>
                    ))
                  )}
                </div>

                <div className={s.stack}>
                  <h3 className={s.sectionHeading}>Internal notes</h3>
                  {notesList.map((n) => (
                    <div key={String(n.id)} className={s.previewBox}>
                      <strong>{String(n.authorUsername)}</strong>
                      <span>{String(n.body)}</span>
                    </div>
                  ))}
                  <textarea
                    className={s.textarea}
                    aria-label="Internal review note"
                    placeholder="Add internal review note…"
                    value={noteDraft}
                    onChange={(e) => setNoteDraft(e.target.value)}
                  />
                  <div className={s.actionRow}>
                    <ActionButton
                      treatment="compact-form"
                      pending={busy === "note"}
                      disabled={!noteDraft.trim()}
                      onClick={() => void handleAddNote()}
                    >
                      Save note
                    </ActionButton>
                  </div>
                </div>

                <div className={s.stack}>
                  <h3 className={s.sectionHeading}>Decision</h3>
                  <div className={s.toolbar}>
                    <select
                      className={s.select}
                      aria-label="Resolution outcome"
                      value={outcome}
                      onChange={(e) =>
                        setOutcome(
                          e.target.value as
                            | "dismiss"
                            | "warning"
                            | "temporary_ban",
                        )
                      }
                    >
                      <option value="dismiss">Dismiss report</option>
                      <option value="warning">Issue warning</option>
                      <option value="temporary_ban">Apply temporary ban</option>
                    </select>
                    {outcome !== "dismiss" && (
                      <select
                        className={s.select}
                        aria-label="Restriction scope"
                        value={scope}
                        onChange={(e) =>
                          setScope(e.target.value as RestrictionScope)
                        }
                      >
                        <option value="messaging">Messaging</option>
                        <option value="matchmaking">Matchmaking</option>
                        <option value="event_participation">
                          Event participation
                        </option>
                        <option value="hosting">Hosting</option>
                        <option value="full_suspension">Full suspension</option>
                      </select>
                    )}
                    {outcome === "temporary_ban" && (
                      <select
                        className={s.select}
                        aria-label="Ban duration"
                        value={durationMinutes}
                        onChange={(e) =>
                          setDurationMinutes(Number(e.target.value))
                        }
                      >
                        {DURATION_PRESETS.map((p) => (
                          <option key={p.minutes} value={p.minutes}>
                            {p.label}
                          </option>
                        ))}
                      </select>
                    )}
                  </div>
                  {outcome !== "dismiss" && (
                    <textarea
                      className={s.textarea}
                      aria-label="Player-facing reason"
                      placeholder="Player-visible reason for warning or restriction…"
                      value={reason}
                      onChange={(e) => setReason(e.target.value)}
                    />
                  )}
                  <div className={s.actionRow}>
                    <ActionButton
                      emphasis="primary"
                      treatment="form"
                      pending={busy === "resolve"}
                      disabled={
                        outcome !== "dismiss" && reason.trim().length < 3
                      }
                      onClick={() => void handleResolve()}
                    >
                      Record decision
                    </ActionButton>
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {tab === "appeals" && (
        <div className={s.panel}>
          {appealsQuery.isPending ? (
            <LoadingState label="Loading appeals">{null}</LoadingState>
          ) : (appealsQuery.data ?? []).length === 0 ? (
            <EmptyState title="No appeals" />
          ) : (
            (appealsQuery.data ?? []).map((ap) => (
              <div key={String(ap.id)} className={s.previewBox}>
                <div className={s.rowMeta}>
                  <strong>
                    {String(ap.username)} · {String(ap.scope)}
                  </strong>
                  <span className={s.pill}>{String(ap.status)}</span>
                </div>
                <span>Original reason: {String(ap.restrictionReason)}</span>
                <span>Appeal: {String(ap.explanation)}</span>
                {ap.status === "pending" && (
                  <div className={s.actionRow}>
                    <ActionButton
                      emphasis="primary"
                      treatment="compact-form"
                      pending={busy === `appeal:${String(ap.id)}`}
                      onClick={() =>
                        void handleDecideAppeal(String(ap.id), "reversed")
                      }
                    >
                      Reverse & lift
                    </ActionButton>
                    <ActionButton
                      treatment="compact-form"
                      pending={busy === `appeal:${String(ap.id)}`}
                      onClick={() =>
                        void handleDecideAppeal(String(ap.id), "upheld")
                      }
                    >
                      Uphold
                    </ActionButton>
                  </div>
                )}
              </div>
            ))
          )}
        </div>
      )}

      {tab === "audit" && (
        <div className={s.panel}>
          {auditQuery.isPending ? (
            <LoadingState label="Loading audit log">{null}</LoadingState>
          ) : (auditQuery.data ?? []).length === 0 ? (
            <EmptyState title="No audit events" />
          ) : (
            (auditQuery.data ?? []).map((entry) => (
              <div key={String(entry.id)} className={s.previewBox}>
                <div className={s.rowMeta}>
                  <strong>
                    {String(entry.actorUsername)} · {String(entry.action)}
                  </strong>
                  <span>{String(entry.createdAt)}</span>
                </div>
                {typeof entry.targetUsername === "string" && (
                  <span>Target: {entry.targetUsername}</span>
                )}
              </div>
            ))
          )}
        </div>
      )}
    </section>
  );
}
