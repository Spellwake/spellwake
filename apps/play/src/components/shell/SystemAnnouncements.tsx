import { useEffect, useMemo, useRef, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import {
  ActionButton,
  Dialog,
  SplitStageBackdrop,
  toast,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import type { ApplicationServices } from "../../auth/services";
import type {
  Announcement,
  AnnouncementSubject,
} from "../../data/system-announcements";
import { scryfallImage } from "../../data/scryfall-images";
import {
  Check,
  ChevronRight,
  Eye,
  EyeOff,
  LockKeyhole,
  Minus,
  Plus,
} from "lucide-react";
import {
  resolveFormatShowcaseCard,
  scryfallSetSymbolUrl,
} from "../../routes/packs/pack-assets";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import {
  BALLOT_BUCKET_ORDER,
  BALLOT_BUCKET_QUOTAS,
  BALLOT_BUCKET_META,
} from "../../market/supply-sources";
import * as s from "./announcement-reveal.css";

const labels = {
  announcement: "Spellwake news",
  supply_vote: "Market → Supply",
  ban_update: "Ban list",
  format_update: "Format update",
  rotation: "Rotation",
  season_reveal: "Season reveal",
  watchlist_update: "Watchlist",
};
const date = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});

export function SystemAnnouncements() {
  const { state, services } = useAccount();
  const owner = state.status === "ready" ? state.session : null;
  if (!owner?.accountId || !services?.announcements) return null;
  return (
    <PendingAnnouncements
      key={owner.sessionId}
      accountId={owner.accountId}
      sessionId={owner.sessionId}
      client={services.announcements}
    />
  );
}

function PendingAnnouncements({
  accountId,
  sessionId,
  client,
}: {
  accountId: string;
  sessionId: string;
  client: NonNullable<ApplicationServices["announcements"]>;
}) {
  const [batch, setBatch] = useState<{
    current: Announcement;
    position: number;
    remaining: string[];
    ids: string[];
  } | null>(null);
  const current = batch?.current;
  const shown = useRef(new Set<string>());
  const { data, isFetching } = useQuery({
    queryKey: ["system-announcements", accountId, sessionId],
    queryFn: ({ signal }) => client.pending(accountId, signal),
    staleTime: 240_000,
    refetchInterval: 300_000,
    refetchOnWindowFocus: false,
  });
  const { mutate } = useMutation({
    mutationFn: (id: string) => client.acknowledge(accountId, id),
    retry: 2,
    onError: () =>
      toast.error("Couldn’t save this update as read. It may appear again."),
  });
  const { mutate: dismiss } = useMutation({
    mutationFn: (ids: string[]) => client.dismissBatch(accountId, ids),
    retry: 2,
    onError: () =>
      toast.error("Couldn’t dismiss these updates. They may appear again."),
  });
  // Freeze the running order. A background refresh can retire a pending item,
  // but new arrivals must not jump ahead of the player's next click.
  const pending = useMemo(
    () =>
      (data?.items ?? []).filter(
        (item) =>
          item.id !== current?.id &&
          !shown.current.has(item.id) &&
          (!item.closesAt || Date.parse(item.closesAt) > Date.now()),
      ),
    [current, data],
  );
  const remaining =
    batch?.remaining.flatMap((id) =>
      pending.filter((item) => item.id === id),
    ) ?? pending;
  const next = remaining[0];
  useEffect(() => {
    if (!next || current || isFetching) return;
    // Wait for route dialogs, drawers and focused input to finish. Never
    // acknowledge something that arrived while the tab was in the background.
    const present = () => {
      if (
        document.hidden ||
        document.querySelector(
          'dialog[open], [role="dialog"], [role="alertdialog"], input:focus, textarea:focus, [contenteditable="true"]:focus',
        )
      )
        return false;
      setBatch({
        current: next,
        ids: [...pending.map((item) => item.id), ...(data?.olderIds ?? [])],
        position: 1,
        remaining: pending.slice(1).map((item) => item.id),
      });
      return true;
    };
    let timer: number | undefined;
    const frame = requestAnimationFrame(() => {
      if (!present())
        timer = window.setInterval(() => {
          if (present()) window.clearInterval(timer);
        }, 500);
    });
    return () => {
      cancelAnimationFrame(frame);
      window.clearInterval(timer);
    };
  }, [next, current, isFetching, pending, data]);

  useEffect(() => {
    if (!current || shown.current.has(current.id)) return;
    shown.current.add(current.id);
    mutate(current.id);
  }, [current, mutate]);

  useEffect(() => {
    if (!current?.closesAt) return;
    const deadline = Date.parse(current.closesAt);
    // Browser timers cannot cover a whole quarter in one timeout.
    const timer = window.setInterval(() => {
      if (Date.now() >= deadline) setBatch(null);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [current]);

  if (!batch) return null;
  return (
    <AnnouncementDialog
      item={batch.current}
      position={batch.position}
      total={batch.position + remaining.length}
      onNext={
        next
          ? () =>
              setBatch({
                current: next,
                ids: batch.ids,
                position: batch.position + 1,
                remaining: remaining.slice(1).map((item) => item.id),
              })
          : undefined
      }
      onClose={() => {
        // Close, Escape and a drawer swipe have the same meaning. Hide the
        // snapshot locally while its account-wide receipt is in flight.
        if (batch.ids.length > 1) {
          for (const id of batch.ids) shown.current.add(id);
          dismiss(batch.ids);
        }
        setBatch(null);
      }}
    />
  );
}

function AnnouncementDialog({
  item,
  position = 1,
  total = 1,
  onNext,
  onClose,
}: {
  item: Announcement;
  position?: number;
  total?: number;
  onNext: (() => void) | undefined;
  onClose: () => void;
}) {
  const effective =
    item.effectiveAt &&
    Date.parse(item.effectiveAt) > Date.parse(item.publishAt)
      ? item.effectiveAt
      : null;
  const vote = item.kind === "supply_vote";
  const subjects = item.reveal?.items ?? [];
  const feature =
    !subjects.length &&
    item.printingId &&
    ["ban_update", "watchlist_update"].includes(item.kind);
  const artId =
    item.printingId ??
    subjects.find((x) => x.action === "Rotated in")?.printingId ??
    subjects[0]?.printingId;
  const art =
    (artId && scryfallImage(artId, "art_crop")) ||
    resolveFormatShowcaseCard(item.formatKey ?? "crucible").artUrl;
  const stageRef = useRef<HTMLElement>(null);
  useEffect(() => {
    // The shared dialog stays mounted while stepping through unread items.
    for (const pane of stageRef.current?.querySelectorAll(
      "[data-reveal-scroll], [data-reveal-scroll] > *",
    ) ?? [])
      pane.scrollTo(0, 0);
    stageRef.current?.closest("[data-dialog-body]")?.scrollTo(0, 0);
  }, [item.id]);
  const illustrated =
    !vote && !(subjects.length || feature || item.reveal?.brackets);
  return (
    <Dialog
      open
      chrome="bare"
      title={item.title}
      onClose={onClose}
      className={s.dialog}
    >
      <article
        ref={stageRef}
        className={s.stage}
        data-queued={total > 1}
        data-kind={item.kind}
      >
        <div className={s.chamber}>
          {illustrated ? (
            <Artwork key={item.id} src={art} className={s.art} />
          ) : (
            <SplitStageBackdrop artUrl={art} />
          )}
          <div
            key={"subject:" + item.id}
            className={s.subject}
            data-reveal-scroll=""
          >
            {vote ? (
              <SupplyPicks />
            ) : subjects.length > 0 ? (
              <div
                className={s.lineup}
                data-count={Math.min(5, subjects.length)}
                data-sets={!!subjects[0]?.code}
                // A sideways swipe moves along the row, not the drawer.
                data-vaul-no-drag={subjects.length > 2 ? "" : undefined}
              >
                {subjects.map((subject, i) => (
                  <figure
                    key={i}
                    className={s.figure}
                    data-action={subject.action}
                    style={assignInlineVars({
                      [s.delay]: Math.min(i, 5) * 70 + "ms",
                    })}
                  >
                    {subject.code ? (
                      <SetArt subject={subject} />
                    ) : (
                      <CardArt
                        id={subject.printingId}
                        action={subject.action}
                      />
                    )}
                    <figcaption className={s.caption}>
                      <span className={s.name}>{subject.name}</span>
                      <span className={s.status}>
                        {changeLabel(subject.action, !!effective)}
                      </span>
                    </figcaption>
                  </figure>
                ))}
              </div>
            ) : item.reveal?.brackets ? (
              <Brackets />
            ) : feature ? (
              <div className={s.feature}>
                <CardArt id={item.printingId} />
              </div>
            ) : null}
          </div>
        </div>
        <div className={s.pane}>
          <div
            className={s.copy}
            data-reveal-scroll=""
            aria-live="polite"
            aria-atomic="true"
          >
            <div key={item.id} className={s.content}>
              <header>
                <h2 className={s.title}>{item.title}</h2>
                <p className={s.meta}>
                  <span className={s.kind}>{labels[item.kind]}</span>
                  <span aria-hidden="true">·</span>
                  <time dateTime={item.publishAt}>
                    {date.format(new Date(item.publishAt))}
                  </time>
                </p>
              </header>
              {item.reveal?.brackets ? (
                <p className={s.summary}>
                  Sol Ring doesn’t count toward either limit.
                </p>
              ) : (
                (!item.reveal?.summaryInItems || !subjects.length) && (
                  <p className={s.summary}>{item.summary}</p>
                )
              )}
              {effective && (
                <time className={s.effective} dateTime={effective}>
                  Effective {date.format(new Date(effective))} UTC
                </time>
              )}
              {vote && item.closesAt && (
                <time className={s.effective} dateTime={item.closesAt}>
                  Voting closes {voteDeadline.format(new Date(item.closesAt))}{" "}
                  UTC
                </time>
              )}
            </div>
          </div>
          <footer className={s.footer}>
            {total > 1 && (
              <div
                className={s.steps}
                role="progressbar"
                aria-label="Updates"
                aria-valuemin={1}
                aria-valuemax={total}
                aria-valuenow={position}
                aria-valuetext={`Update ${position} of ${total}`}
              >
                {Array.from({ length: total }, (_, i) => (
                  <i
                    key={i}
                    data-step={
                      i + 1 === position
                        ? "current"
                        : i < position
                          ? "seen"
                          : "waiting"
                    }
                  />
                ))}
              </div>
            )}
            <ActionButton
              emphasis="primary"
              treatment="form"
              className={s.action}
              onClick={onNext ?? onClose}
            >
              {onNext ? "Next update" : "Got it"}
              {total > 1 && onNext && (
                <ChevronRight size={16} aria-hidden="true" />
              )}
            </ActionButton>
          </footer>
        </div>
      </article>
    </Dialog>
  );
}

const voteDeadline = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
  timeZone: "UTC",
});

function SupplyPicks() {
  return (
    <div className={s.picks}>
      {BALLOT_BUCKET_ORDER.map((bucket, i) => (
        <div
          key={bucket}
          className={s.pick}
          style={assignInlineVars({ [s.delay]: i * 70 + "ms" })}
        >
          <span className={s.quota}>{BALLOT_BUCKET_QUOTAS[bucket]}</span>
          <span className={s.name}>
            {BALLOT_BUCKET_META[bucket].shortLabel}
          </span>
        </div>
      ))}
    </div>
  );
}

type Change = AnnouncementSubject["action"];
const emblems = {
  "Now legal": Check,
  Restricted: LockKeyhole,
  Watching: Eye,
  "Off watchlist": EyeOff,
  Added: Plus,
  Removed: Minus,
};

function changeLabel(action: Change, upcoming: boolean) {
  if (!upcoming) return action;
  switch (action) {
    case "Banned":
      return "Ban scheduled";
    case "Now legal":
      return "Unban scheduled";
    case "Rotated in":
      return "Entering";
    case "Rotated out":
      return "Leaving";
    case "Watching":
      return "Joining watchlist";
    case "Off watchlist":
      return "Leaving watchlist";
    default:
      return action;
  }
}

function Artwork({
  src,
  className,
}: {
  src: string | null;
  className: string;
}) {
  const [failed, setFailed] = useState<string>();
  if (!src || failed === src) return null;
  return (
    <img
      className={className}
      src={src}
      alt=""
      draggable={false}
      onError={() => setFailed(src)}
    />
  );
}

function CardArt({ id, action }: { id: string | null; action?: Change }) {
  const Icon =
    action && action in emblems
      ? emblems[action as keyof typeof emblems]
      : null;
  return (
    <div className={s.card} aria-hidden="true">
      <img
        className={s.fallback}
        src={import.meta.env.BASE_URL + "logo.svg"}
        alt=""
      />
      <Artwork className={s.face} src={id && scryfallImage(id, "normal")} />
      {action === "Banned" ? (
        <span className={s.ban} />
      ) : (
        Icon && (
          <span className={s.seal}>
            <Icon strokeWidth={2.4} />
          </span>
        )
      )}
    </div>
  );
}

function SetArt({ subject }: { subject: AnnouncementSubject }) {
  const url = scryfallSetSymbolUrl(subject.code);
  return (
    <div className={s.set} aria-hidden="true">
      <Artwork
        className={s.landscape}
        src={
          subject.printingId && scryfallImage(subject.printingId, "art_crop")
        }
      />
      {url && (
        <span className={s.symbol}>
          <Artwork className={s.glyph} src={url} />
        </span>
      )}
    </div>
  );
}

// Only the December bracket announcement uses this illustrated breakdown.
function Brackets() {
  return (
    <div className={s.brackets}>
      <section className={s.bracketCut}>
        <strong>Bracket 4+</strong>One permanent fast mana Game Changer
      </section>
      <section>
        <strong>Bracket 5</strong>Four of those cards or seven Game Changers
        total
      </section>
    </div>
  );
}
