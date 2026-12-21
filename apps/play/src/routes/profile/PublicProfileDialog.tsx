import { useEffect, useState, type ReactElement } from "react";
import {
  Ban,
  Check,
  EllipsisVertical,
  Flag,
  MessageSquare,
  ShieldCheck,
  UserPlus,
  X,
} from "@spellwake/ui/icons";
import {
  ActionMenu,
  ConfirmationDialog,
  Dialog,
  EmptyState,
  LoadingShape,
  LoadingState,
  RankIdentity,
  SplitStageDialog,
  toast,
  type MenuCommand,
} from "@spellwake/ui";
import type {
  PublicProfileSource,
  RankRow,
} from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { useShellLayout } from "../../lib/display-scale";
import { seal2dUrl } from "../../account/seal-assets";
import { useCommand } from "../account/operation";
import { ReportPlayerDialog } from "../moderation/ReportPlayerDialog";
import * as s from "./profile.css";

const UNRANKED = seal2dUrl("default-unbadged");
const count = new Intl.NumberFormat("en-US");
const plural = (amount: number, one: string, many: string): string =>
  `${count.format(amount)} ${amount === 1 ? one : many}`;

/** A season record in words, and by letter for a narrow table. */
export function recordText(record: RankRow["record"]): {
  long: string;
  short: string;
} {
  if (!record) return { long: "No matches", short: "No matches" };
  const { wins, losses, draws } = record;
  if (wins + losses + draws === 0)
    return { long: "No matches", short: "No matches" };
  return {
    long: [
      plural(wins, "win", "wins"),
      plural(losses, "loss", "losses"),
      ...(draws > 0 ? [plural(draws, "draw", "draws")] : []),
    ].join(" · "),
    short: [`${wins}W`, `${losses}L`, ...(draws > 0 ? [`${draws}D`] : [])].join(
      " · ",
    ),
  };
}

function peakRankOf(rows: readonly RankRow[]): RankRow | null {
  if (rows.length === 0) return null;
  return rows.reduce((best, row) => (row.rating > best.rating ? row : best));
}

function heroSubtitleOf(
  sealId: string,
  ranks: readonly RankRow[] | null,
): string | null {
  if (sealId.startsWith("patreon-")) {
    const tier = sealId.slice("patreon-".length);
    return `Patron · ${tier.charAt(0).toUpperCase()}${tier.slice(1)}`;
  }
  const peak = ranks ? peakRankOf(ranks) : null;
  if (peak?.tier?.name) {
    return `${peak.tier.name} · ${count.format(peak.rating)}`;
  }
  return null;
}

function Ranks({
  ranks,
  overallRecord,
}: {
  ranks: readonly RankRow[] | null;
  overallRecord?: { wins: number; losses: number; draws: number } | null;
}): ReactElement {
  const rows = ranks ?? [];
  const peak = peakRankOf(rows);
  const seasonRecord = overallRecord ?? peak?.record ?? rows[0]?.record ?? null;
  const totalGames = seasonRecord
    ? seasonRecord.wins + seasonRecord.losses + seasonRecord.draws
    : 0;
  const winRate =
    seasonRecord && totalGames > 0
      ? `${Math.round((seasonRecord.wins / totalGames) * 100)}%`
      : "No matches";

  return (
    <div className={s.ranks} role="region" aria-label="Ranks" tabIndex={0}>
      {rows.length > 0 && (
        <>
          <div className={s.summaryStrip}>
            <div className={s.summaryCell}>
              <span className={s.summaryLabel}>Peak rank</span>
              <span className={s.summaryValueAccent}>
                {peak?.tier?.name ?? "Unplaced"}
              </span>
            </div>
            <div className={s.summaryCell}>
              <span className={s.summaryLabel}>Record</span>
              <span className={s.summaryValue}>
                {seasonRecord ? recordText(seasonRecord).short : "No matches"}
              </span>
            </div>
            <div className={s.summaryCell}>
              <span className={s.summaryLabel}>Win rate</span>
              <span className={s.summaryValue}>{winRate}</span>
            </div>
          </div>
          <ul className={s.rankList}>
            {rows.map((row) => {
              const text = row.record ? recordText(row.record) : null;
              return (
                <li className={s.rankRow} key={row.format}>
                  <div className={s.rankFormat}>
                    <span className={s.formatName}>{row.format}</span>
                    {text && (
                      <span className={s.record} aria-label={text.long}>
                        {text.short}
                      </span>
                    )}
                  </div>
                  <div className={s.rankMeta}>
                    <RankIdentity
                      presentation="profile"
                      tier={row.tier?.name ?? "Unranked"}
                      emblemSrc={row.tier?.emblemUrl ?? UNRANKED}
                    />
                    <span className={s.rating}>{count.format(row.rating)}</span>
                  </div>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {ranks === null ? (
        <p className={s.note}>Ranks unavailable</p>
      ) : (
        ranks.length === 0 && (
          <div className={s.emptyState}>
            <EmptyState title="No ranked matches" illustration="ranked" />
          </div>
        )
      )}
    </div>
  );
}

/**
 * A player's public profile on the shared SplitStageDialog shell: interactive
 * 3D portrait seal and Message action in the atmospheric left chamber, and
 * hairline-divided season ranks on the right, matching Account Settings.
 */
export function PublicProfileDialog({
  source,
  onClose,
}: {
  source: PublicProfileSource;
  onClose: () => void;
}): ReactElement {
  const isCompact = useShellLayout() === "compact";
  const portraitDiameter = isCompact ? 136 : 216;
  const command = useCommand();
  const [confirmAction, setConfirmAction] = useState<
    "remove" | "block" | null
  >(null);
  const [reportOpen, setReportOpen] = useState(false);
  const isStale = source.status === "ready" && source.isStale;
  useEffect(() => {
    if (isStale) toast.error("Couldn’t refresh profile.");
  }, [isStale]);

  if (source.status === "unavailable" || source.status === "failed") {
    const title = source.status === "failed" ? "Couldn’t load profile." : "Player unavailable";
    return (
      <Dialog
        open
        title={title}
        chrome="bare"
        className={s.unavailableShell}
        onClose={onClose}
      >
        <p className={s.unavailable} data-public-profile={source.status}>
          {title}
        </p>
      </Dialog>
    );
  }

  const ready = source.status === "ready" ? source : null;
  const message = ready?.message ?? null;
  const social = ready?.social ?? null;
  const rankSubtitle = ready
    ? heroSubtitleOf(ready.sealId, ready.ranks)
    : null;
  const statusSubtitle = social?.isBlocked
    ? "Blocked"
    : social?.relationship === "incoming"
      ? "Wants to be friends"
      : social?.relationship === "outgoing"
        ? "Request sent"
        : null;
  const formatCount =
    ready && ready.ranks && ready.ranks.length > 0 ? ready.ranks.length : 0;

  const runSocial = (
    action:
      | "add"
      | "accept"
      | "decline"
      | "cancel"
      | "remove"
      | "block"
      | "unblock",
  ) => {
    if (!social) return;
    void command.run(() => social.act(action)).then((outcome) => {
      if (outcome?.status === "fail") toast.error(outcome.message);
    });
  };

  const overflowCommands: MenuCommand[] = ready && social
    ? [
        ...(!social.isBlocked && social.relationship === "none" && message
          ? [
              {
                id: "add",
                label: "Add friend",
                leading: <UserPlus />,
              },
            ]
          : []),
        ...(!social.isBlocked && social.relationship === "outgoing" && message
          ? [
              {
                id: "cancel",
                label: "Cancel request",
                leading: <X />,
              },
            ]
          : []),
        ...(!social.isBlocked && social.relationship === "friend"
          ? [
              {
                id: "remove",
                label: "Remove friend",
                leading: <X />,
              },
            ]
          : []),
        ...(!social.isBlocked
          ? [
              {
                id: "block",
                label: "Block",
                leading: <Ban />,
                danger: true,
                dividerBefore:
                  social.relationship === "friend" ||
                  ((social.relationship === "none" ||
                    social.relationship === "outgoing") &&
                    Boolean(message)),
              },
            ]
          : []),
        ...(ready.accountId
          ? [
              {
                id: "report",
                label: "Report player",
                leading: <Flag />,
                danger: true,
              },
            ]
          : []),
      ]
    : [];

  const isPrimaryComposite =
    !social?.isBlocked &&
    social?.relationship !== "incoming" &&
    (Boolean(message) || social?.relationship === "none");
  const isIncomingRequest =
    !social?.isBlocked && social?.relationship === "incoming";

  const overflowMenu =
    overflowCommands.length > 0 && ready ? (
      <ActionMenu
        label={`${ready.username}: actions`}
        disabled={command.isBusy}
        commands={overflowCommands}
        onCommand={(id) => {
          if (id === "add") runSocial("add");
          else if (id === "cancel") runSocial("cancel");
          else if (id === "remove") setConfirmAction("remove");
          else if (id === "block") setConfirmAction("block");
          else if (id === "report") setReportOpen(true);
        }}
        trigger={
          <button
            type="button"
            className={
              isIncomingRequest
                ? s.heroOverflowBtn
                : isPrimaryComposite
                  ? s.heroSplitMenuPrimary
                  : s.heroSplitMenuGhost
            }
            disabled={command.isBusy}
            aria-label={`${ready.username}: more actions`}
          >
            <EllipsisVertical size={16} aria-hidden="true" />
          </button>
        }
      />
    ) : null;

  const showcase =
    source.status === "loading" ? (
      <div className={s.heroStack}>
        <LoadingShape
          shape="portrait"
          width={isCompact ? "132px" : "208px"}
          height={isCompact ? "132px" : "208px"}
        />
        <LoadingShape width="160px" height="28px" />
      </div>
    ) : ready ? (
      <div className={s.heroStack} data-public-profile={source.status}>
        <Portrait
          portrait={ready.portrait}
          sealId={ready.sealId}
          diameter={portraitDiameter}
          interactive3D
          label={`${ready.username}’s portrait seal`}
        />
        <h3 className={s.username}>{ready.username}</h3>
        {statusSubtitle ? (
          <p className={s.heroSubtitleMuted}>{statusSubtitle}</p>
        ) : rankSubtitle ? (
          <p className={s.heroSubtitle}>{rankSubtitle}</p>
        ) : null}
        {(message || social) && (
          <div className={s.heroActions}>
            {isIncomingRequest ? (
              <div className={s.heroActionBar}>
                <div className={s.heroActionRow}>
                  <button
                    type="button"
                    className={s.heroPrimaryBtn}
                    disabled={command.isBusy}
                    onClick={() => runSocial("accept")}
                  >
                    <Check size={15} aria-hidden="true" />
                    Accept
                  </button>
                  <button
                    type="button"
                    className={s.heroGhostBtn}
                    disabled={command.isBusy}
                    onClick={() => runSocial("decline")}
                  >
                    <X size={15} aria-hidden="true" />
                    Decline
                  </button>
                </div>
                {overflowMenu}
              </div>
            ) : (
              <div
                className={overflowMenu ? s.heroSplit : s.heroActionBar}
                data-tone={isPrimaryComposite ? "primary" : "ghost"}
              >
                {social?.isBlocked ? (
                  <button
                    type="button"
                    className={
                      overflowMenu ? s.heroSplitGhostMain : s.heroGhostBtn
                    }
                    disabled={command.isBusy}
                    onClick={() => runSocial("unblock")}
                  >
                    <ShieldCheck size={15} aria-hidden="true" />
                    Unblock
                  </button>
                ) : message ? (
                  <button
                    type="button"
                    className={
                      overflowMenu ? s.heroSplitPrimaryMain : s.heroPrimaryBtn
                    }
                    disabled={command.isBusy}
                    onClick={() =>
                      void command.run(message).then((outcome) => {
                        if (outcome?.status === "fail")
                          toast.error(outcome.message);
                      })
                    }
                  >
                    <MessageSquare size={15} aria-hidden="true" />
                    Message
                  </button>
                ) : social?.relationship === "outgoing" ? (
                  <button
                    type="button"
                    className={
                      overflowMenu ? s.heroSplitGhostMain : s.heroGhostBtn
                    }
                    disabled={command.isBusy}
                    onClick={() => runSocial("cancel")}
                  >
                    <X size={15} aria-hidden="true" />
                    Cancel request
                  </button>
                ) : social?.relationship === "none" ? (
                  <button
                    type="button"
                    className={
                      overflowMenu ? s.heroSplitPrimaryMain : s.heroPrimaryBtn
                    }
                    disabled={command.isBusy}
                    onClick={() => runSocial("add")}
                  >
                    <UserPlus size={15} aria-hidden="true" />
                    Add friend
                  </button>
                ) : null}
                {overflowMenu}
              </div>
            )}
          </div>
        )}
      </div>
    ) : null;

  return (
    <>
      <SplitStageDialog
        open
        title={ready ? `${ready.username}’s profile` : "Player profile"}
        showCloseButton
        className={s.shell}
        busy={command.isBusy}
        backdropArtUrl={ready?.portrait?.artUrl ?? null}
        showcase={showcase}
        onClose={onClose}
      >
      <div className={s.rightPane} data-public-profile={source.status}>
        {source.status === "loading" ? (
          <LoadingState label="Loading profile">
            <LoadingShape width="140px" height="28px" />
            <div className={s.skeleton}>
              {[0, 1, 2, 3].map((row) => (
                <LoadingShape key={row} width="100%" height="44px" />
              ))}
            </div>
          </LoadingState>
        ) : (
          <>
            <header className={s.rightHeader}>
              <h2 className={s.sectionTitle}>
                {ready?.season ? `Season ${ready.season}` : "Season ranks"}
              </h2>
              {formatCount > 0 && (
                <span className={s.sectionCount}>
                  {plural(formatCount, "format", "formats")}
                </span>
              )}
            </header>
            <Ranks ranks={source.ranks} overallRecord={source.overallRecord ?? null} />
          </>
        )}
      </div>
    </SplitStageDialog>
    {ready && confirmAction && (
      <ConfirmationDialog
        open
        title={
          confirmAction === "block"
            ? `Block ${ready.username}?`
            : `Remove ${ready.username}?`
        }
        description={
          confirmAction === "block"
            ? "They won’t be able to message you or send friend requests."
            : "You can add them as a friend again later."
        }
        confirmLabel={
          confirmAction === "block" ? "Block" : "Remove friend"
        }
        cancelLabel="Cancel"
        tone="danger"
        pending={command.isBusy}
        onConfirm={() => {
          const action = confirmAction;
          setConfirmAction(null);
          runSocial(action);
        }}
        onCancel={() => setConfirmAction(null)}
      />
    )}
    {ready?.accountId && reportOpen && (
      <ReportPlayerDialog
        open={reportOpen}
        reportedAccountId={ready.accountId}
        reportedUsername={ready.username}
        sourceSurface="profile"
        onBlockSeparately={
          social && !social.isBlocked
            ? () => setConfirmAction("block")
            : undefined
        }
        onClose={() => setReportOpen(false)}
      />
    )}
    </>
  );
}
