import { useEffect, type ReactElement } from "react";
import { MessageSquare } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  EmptyState,
  LoadingShape,
  LoadingState,
  RankIdentity,
  SplitStageDialog,
  toast,
} from "@spellwake/ui";
import type {
  PublicProfileSource,
  RankRow,
} from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { seal2dUrl } from "../../account/seal-assets";
import { useCommand } from "../account/operation";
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

function Ranks({
  ranks,
}: {
  /** "blank" is a profile that could not be read at all: the body stays empty. */
  ranks: readonly RankRow[] | null | "blank";
}): ReactElement {
  const rows = ranks === "blank" || ranks === null ? [] : ranks;
  return (
    <div className={s.ranks} role="region" aria-label="Ranks" tabIndex={0}>
      {rows.length > 0 && (
        <ul className={s.rankList}>
          {rows.map((row) => {
            const text = recordText(row.record);
            return (
              <li className={s.rankRow} key={row.format}>
                <div className={s.rankFormat}>
                  <span className={s.formatName}>{row.format}</span>
                  <span className={s.record} aria-label={text.long}>
                    {text.short}
                  </span>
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
      )}
      {ranks === null ? (
        <p className={s.note}>Ranks unavailable</p>
      ) : (
        ranks !== "blank" &&
        ranks.length === 0 && (
          <EmptyState title="No ranked matches" illustration="ranked" />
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
  const command = useCommand();
  const hasFailed = source.status === "failed";
  const isStale = source.status === "ready" && source.isStale;
  useEffect(() => {
    if (hasFailed) toast.error("Couldn’t load profile.");
    else if (isStale) toast.error("Couldn’t refresh profile.");
  }, [hasFailed, isStale]);

  if (source.status === "unavailable")
    return (
      <Dialog
        open
        title="Player unavailable"
        chrome="bare"
        className={s.unavailableShell}
        onClose={onClose}
      >
        <p className={s.unavailable} data-public-profile="unavailable">
          Player unavailable
        </p>
      </Dialog>
    );

  const ready = source.status === "ready" ? source : null;
  const message = ready?.message ?? null;

  const showcase =
    source.status === "loading" ? (
      <div className={s.heroStack}>
        <LoadingShape shape="portrait" width="208px" height="208px" />
        <LoadingShape width="160px" height="28px" />
      </div>
    ) : ready ? (
      <div className={s.heroStack} data-public-profile={source.status}>
        <Portrait
          portrait={ready.portrait}
          sealId={ready.sealId}
          diameter={216}
          interactive3D
          label={`${ready.username}’s portrait seal`}
        />
        <h3 className={s.username}>{ready.username}</h3>
        {message && (
          <ActionButton
            treatment="compact-form"
            icon={<MessageSquare aria-hidden="true" />}
            pending={command.isBusy}
            onClick={() =>
              void command.run(message).then((outcome) => {
                if (outcome?.status === "fail") toast.error(outcome.message);
              })
            }
          >
            Message
          </ActionButton>
        )}
      </div>
    ) : null;

  return (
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
            </header>
            <Ranks ranks={ready ? ready.ranks : "blank"} />
          </>
        )}
      </div>
    </SplitStageDialog>
  );
}
