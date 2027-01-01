import { useEffect, useState, type ReactElement } from "react";
import {
  Ban,
  EllipsisVertical,
  Flag,
  MessageSquare,
  ShieldCheck,
  UserPlus,
  X,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  Dialog,
  EmptyState,
  LoadingShape,
  LoadingState,
  SplitStageBackdrop,
  designPixels,
  toast,
  type MenuCommand,
} from "@spellwake/ui";
import type {
  PublicProfileSource,
  RankRow,
} from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { useShellLayout } from "../../lib/display-scale";
import { useCommand } from "../account/operation";
import { ReportPlayerDialog } from "../moderation/ReportPlayerDialog";
import * as stage from "../../components/stage-dialog.css";
import * as s from "./profile.css";

const count = new Intl.NumberFormat("en-US");
const plural = (amount: number, one: string, many: string): string =>
  `${count.format(amount)} ${amount === 1 ? one : many}`;

type TierTone =
  | "bronze"
  | "silver"
  | "gold"
  | "platinum"
  | "diamond"
  | "mythic"
  | "unranked";

function tierToneOf(tierName: string | null | undefined): TierTone {
  const base = tierName?.trim().toLowerCase().split(/\s+/)[0];
  switch (base) {
    case "bronze":
    case "silver":
    case "gold":
    case "platinum":
    case "diamond":
    case "mythic":
      return base;
    default:
      return "unranked";
  }
}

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

function patronSubtitleOf(sealId: string): string | null {
  if (sealId.startsWith("patreon-")) {
    const tier = sealId.slice("patreon-".length);
    return `Patron · ${tier.charAt(0).toUpperCase()}${tier.slice(1)}`;
  }
  return null;
}

function overallRecordLine(
  record: { wins: number; losses: number; draws: number } | null | undefined,
): { short: string; long: string } | null {
  if (!record) return null;
  const totalGames = record.wins + record.losses + record.draws;
  if (totalGames === 0) return null;
  const winRate = Math.round((record.wins / totalGames) * 100);
  const formatted = recordText(record);
  return {
    short: `${formatted.short} · ${winRate}% win rate`,
    long: `${formatted.long}, ${winRate}% win rate`,
  };
}

function Ranks({
  ranks,
}: {
  ranks: readonly RankRow[] | null;
}): ReactElement {
  const rows = ranks ?? [];

  return (
    <div
      className={s.ranks}
      role="region"
      aria-label="Ranks"
      tabIndex={0}
      data-empty={rows.length === 0 ? "true" : undefined}
    >
      {rows.length > 0 ? (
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
                <span
                  className={s.tierPill}
                  data-tier={tierToneOf(row.tier?.name)}
                >
                  {row.tier?.name ?? "Unranked"}
                </span>
                <span className={s.rating}>{count.format(row.rating)}</span>
              </li>
            );
          })}
        </ul>
      ) : ranks === null ? (
        <p className={s.note}>Ranks unavailable</p>
      ) : (
        <EmptyState title="No ranked matches" illustration="ranked" />
      )}
    </div>
  );
}

/**
 * A player's public profile on the Play dialog's two tones: their portrait
 * seal and what you can do with them in the dark chamber, and their season's
 * ranks in the lighter pane beside it.
 */
export function PublicProfileDialog({
  source,
  onClose,
}: {
  source: PublicProfileSource;
  onClose: () => void;
}): ReactElement {
  const isCompact = useShellLayout() === "compact";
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
  const patronSubtitle = ready ? patronSubtitleOf(ready.sealId) : null;
  const statusSubtitle = social?.isBlocked
    ? "Blocked"
    : social?.relationship === "incoming"
      ? "Wants to be friends"
      : social?.relationship === "outgoing"
        ? "Request sent"
        : null;
  const recordSummary = ready ? overallRecordLine(ready.overallRecord) : null;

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
          <ActionButton
            treatment="form"
            className={s.moreAction}
            disabled={command.isBusy}
            aria-label={`${ready.username}: more actions`}
          >
            <EllipsisVertical aria-hidden="true" />
          </ActionButton>
        }
      />
    ) : null;

  /** The one thing to do next with this player, if there is one. */
  const primary = social?.isBlocked ? (
    <ActionButton
      treatment="form"
      className={s.action}
      icon={<ShieldCheck />}
      disabled={command.isBusy}
      onClick={() => runSocial("unblock")}
    >
      Unblock
    </ActionButton>
  ) : social?.relationship === "incoming" ? (
    <>
      <ActionButton
        treatment="form"
        emphasis="primary"
        className={s.action}
        disabled={command.isBusy}
        onClick={() => runSocial("accept")}
      >
        Accept
      </ActionButton>
      <ActionButton
        treatment="form"
        className={s.action}
        disabled={command.isBusy}
        onClick={() => runSocial("decline")}
      >
        Decline
      </ActionButton>
    </>
  ) : message ? (
    <ActionButton
      treatment="form"
      emphasis="primary"
      className={s.action}
      icon={<MessageSquare />}
      disabled={command.isBusy}
      onClick={() =>
        void command.run(message).then((outcome) => {
          if (outcome?.status === "fail") toast.error(outcome.message);
        })
      }
    >
      Message
    </ActionButton>
  ) : social?.relationship === "outgoing" ? (
    <ActionButton
      treatment="form"
      className={s.action}
      icon={<X />}
      disabled={command.isBusy}
      onClick={() => runSocial("cancel")}
    >
      Cancel request
    </ActionButton>
  ) : social?.relationship === "none" ? (
    <ActionButton
      treatment="form"
      emphasis="primary"
      className={s.action}
      icon={<UserPlus />}
      disabled={command.isBusy}
      onClick={() => runSocial("add")}
    >
      Add friend
    </ActionButton>
  ) : null;

  return (
    <>
      <Dialog
        open
        chrome="bare"
        title={ready ? `${ready.username}’s profile` : "Player profile"}
        className={s.shell}
        busy={command.isBusy}
        onClose={onClose}
      >
        <div className={s.split} data-public-profile={source.status}>
          <div className={s.showcase}>
            <SplitStageBackdrop artUrl={ready?.portrait?.artUrl ?? null} />
            <span className={stage.glow} aria-hidden="true" />
            {ready ? (
              <>
                <div className={s.seal}>
                  <Portrait
                    portrait={ready.portrait}
                    sealId={ready.sealId}
                    diameter={isCompact ? 136 : 248}
                    interactive3D
                    seed={ready.accountId}
                    label={`${ready.username}’s portrait seal`}
                  />
                </div>
                <div className={s.identity}>
                  <h2 className={s.username}>{ready.username}</h2>
                  {statusSubtitle ? (
                    <p className={s.detail}>{statusSubtitle}</p>
                  ) : patronSubtitle ? (
                    <p className={s.detail} data-tone="patron">
                      {patronSubtitle}
                    </p>
                  ) : null}
                </div>
                {(primary || overflowMenu) && (
                  <div className={s.actions}>
                    {primary}
                    {overflowMenu}
                  </div>
                )}
              </>
            ) : (
              <div className={s.loading}>
                <LoadingShape
                  shape="portrait"
                  width={designPixels(isCompact ? 116 : 212)}
                  height={designPixels(isCompact ? 116 : 212)}
                />
                <LoadingShape width="160px" height="28px" />
              </div>
            )}
          </div>
          <div className={s.pane}>
            {ready ? (
              <>
                <header className={s.paneHeader}>
                  <h3 className={s.paneTitle}>
                    {ready.season ? `Season ${ready.season}` : "Season ranks"}
                  </h3>
                  {recordSummary && (
                    <p
                      className={s.recordSummary}
                      aria-label={recordSummary.long}
                    >
                      <span aria-hidden="true">{recordSummary.short}</span>
                    </p>
                  )}
                </header>
                <Ranks ranks={ready.ranks} />
              </>
            ) : (
              <LoadingState label="Loading profile">
                <LoadingShape width="140px" height="28px" />
                <div className={s.skeleton}>
                  {[0, 1, 2, 3].map((row) => (
                    <LoadingShape key={row} width="100%" height="36px" />
                  ))}
                </div>
              </LoadingState>
            )}
          </div>
        </div>
      </Dialog>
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
