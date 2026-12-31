import { useEffect, useId, useRef, useState, type ReactElement } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import {
  ActionButton,
  Divider,
  SelectMenu,
  SplitStageDialog,
} from "@spellwake/ui";
import {
  ArrowLeft,
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  ArrowUpRightFromSquare,
  ChevronRight,
  Paintbrush,
  PartyHorn,
} from "@spellwake/ui/icons";
import { useAccount } from "../../auth/AccountProvider";
import { SetBadge } from "../../components/SetBadge";
import { HeaderFrame, DestinationNav } from "../../components/shell/AppHeader";
import { credit, creditIcon } from "../../components/shell/backdrop.css";
import { crucibleArtPath, crucibleArtWidths } from "../../data/crucible-art";
import { crucibleCardListUrl } from "../../data/crucible-card-list";
import {
  useCrucibleManifest,
  type CrucibleManifest,
} from "../../data/crucible-manifest";
import { scryfallImage } from "../../data/scryfall-images";
import { setDisplayName } from "../../league/event-calendar";
import { seasonCodeOf } from "../../league/league-sources";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { useContentWarningBlurred } from "../cards/card-preview-policy";
import { resolveFormatShowcaseCard } from "../packs/pack-assets";
import { CrucibleApi } from "./CrucibleApi";
import * as s from "./crucible.css";

const tabs = [
  { value: "overview", label: "Overview" },
  { value: "philosophy", label: "Philosophy" },
  { value: "rotation", label: "Rotation" },
  { value: "banlist", label: "Banlist" },
  { value: "updates", label: "Updates" },
  { value: "events", label: "Organized Play" },
] as const;

type Section = (typeof tabs)[number]["value"];
type Blocks = CrucibleManifest["activeBlocks"];
type SectionProps = { manifest: CrucibleManifest };

const dateFormat = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});

function date(iso: string): string {
  const parsed = Date.parse(iso);
  return Number.isFinite(parsed) ? dateFormat.format(parsed) : iso;
}

// Early v2 responses only supplied a season label ending in "(Jul 1, 2027)".
function legacyRotationDate(label: string) {
  const match = /\(([A-Z][a-z]{2} \d{1,2}, \d{4})\)$/.exec(label);
  if (!match) return undefined;
  const timestamp = Date.parse(`${match[1]} UTC`);
  return Number.isFinite(timestamp)
    ? new Date(timestamp).toISOString()
    : undefined;
}

function legalSetsByRotation({
  activeBlocks,
  rotationQueue,
}: CrucibleManifest) {
  return activeBlocks
    .flatMap((block) => {
      const blockDate =
        block.rotatesOutAt ?? legacyRotationDate(block.rotatesOutLabel);
      return block.sets.map((set) => {
        const iso =
          rotationQueue.find((season) =>
            season.rotatingOutSetCodes.includes(set.code),
          )?.effectiveAt ?? blockDate;
        const timestamp = iso ? Date.parse(iso) : NaN;
        const rotatesAt = Number.isFinite(timestamp) ? timestamp : null;
        return { block, set, rotatesAt };
      });
    })
    .sort(
      (a, b) =>
        (a.rotatesAt ?? Number.MAX_SAFE_INTEGER) -
        (b.rotatesAt ?? Number.MAX_SAFE_INTEGER),
    );
}

function RotationQuarter({
  rotatesAt,
  block,
  code,
}: {
  rotatesAt: number | null;
  block: Blocks[number];
  code: string;
}) {
  if (rotatesAt === null)
    return (
      <span className={s.code} title={block.rotatesOutLabel}>
        TBA
      </span>
    );
  const rotation = new Date(rotatesAt);
  const label = `Rotates ${dateFormat.format(rotation)} UTC`;
  return (
    <time
      className={s.code}
      dateTime={rotation.toISOString()}
      aria-label={label}
      title={`${code} · ${label}`}
    >
      {seasonCodeOf(rotation)}
    </time>
  );
}

// Banishing Light, Journey into Nyx #5.
const defaultArt = import.meta.env.BASE_URL + crucibleArtPath(crucibleArtWidths[0]);
const artSources = crucibleArtWidths
  .map((width) => `${import.meta.env.BASE_URL}${crucibleArtPath(width)} ${width}w`)
  .join(", ");

function Overview({ manifest }: SectionProps) {
  const { deckRules } = manifest;
  const rules = [
    ["Main deck", `${deckRules.minMain}+ cards`],
    ["Sideboard", `Up to ${deckRules.maxSideboard}`],
    ["Max copies", `${deckRules.maxCopies} per card`],
    ["Starting life", deckRules.startingLife],
    [
      "Match",
      deckRules.matchStructure === "bo3"
        ? "Best of three"
        : deckRules.matchStructure.toUpperCase(),
    ],
  ] as const;

  return (
    <>
      <section>
        <h2 className={s.heading}>
          Legal sets <Divider />
          <span className={s.legend}>Rotates</span>
        </h2>
        <ul className={s.sets}>
          {legalSetsByRotation(manifest).map(({ block, set, rotatesAt }) => (
            <li
              className={s.pair}
              key={set.code}
              title={block.name + " · " + block.era}
            >
              <SetBadge setCode={set.code} setName={set.name} variant="full" />
              <RotationQuarter
                rotatesAt={rotatesAt}
                block={block}
                code={set.code}
              />
            </li>
          ))}
        </ul>
      </section>
      <section>
        <h2 className={s.heading}>
          Format rules <Divider />
        </h2>
        <dl className={s.rules}>
          {rules.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </section>
    </>
  );
}

function Philosophy() {
  return (
    <>
      <section className={s.philosophy}>
        <h2 className={s.heading}>
          Philosophy <Divider />
        </h2>
        <p>
          Crucible is a curated, rotating 60-card format built around the size
          and pace of &ldquo;golden age&rdquo; Standard. With six to eight sets
          drawn from different eras of Magic so unfamiliar mechanics and
          archetypes collide. Every card uses its paper-true Oracle text, with
          no digital-only cards or rebalances.
        </p>
      </section>
      <section className={s.philosophy}>
        <h3 className={s.subheading}>
          Principles <Divider />
        </h3>
        <ul className={s.principles}>
          <li>
            <strong>Uncharted pairings.</strong> We generally pair blocks and
            core sets that were never legal in Standard together, creating
            archetypes that never existed in paper.
          </li>
          <li>
            <strong>Deliberate mana.</strong> We are careful about mana bases,
            especially fetchlands alongside fetchable untapped duals, so
            splashing carries a real cost and color identity matters.
          </li>
          <li>
            <strong>New life for classic sets.</strong> In massive eternal
            pools, many older blocks and mechanics rarely see the light of day.
            A tighter, curated pool lets overlooked sets shine in unexpected
            combinations.
          </li>
        </ul>
      </section>
      <section className={s.philosophy}>
        <h3 className={s.subheading}>
          Stewardship <Divider />
        </h3>
        <p>
          Crucible is curated and maintained by <strong>Spellwake</strong>. Each
          quarter, one block rotates out and a new one enters for a full year,
          keeping the metagame moving without constant churn. The public
          Watchlist signals cards under active review, and banlist changes take
          effect immediately alongside a written rationale when a card warps
          competitive play.
        </p>
      </section>
    </>
  );
}

function CardArt({
  printingId,
  cardName,
}: {
  printingId?: string | undefined;
  cardName: string;
}) {
  const src = printingId && scryfallImage(printingId, "art_crop");
  const blurred = useContentWarningBlurred(cardName);
  const [failed, setFailed] = useState(false);
  if (!src || failed) return null;
  return (
    <img
      key={src}
      className={s.thumbnail}
      style={blurred ? { filter: "blur(10px)", transform: "scale(1.08)" } : undefined}
      src={src}
      alt=""
      loading="lazy"
      onError={() => setFailed(true)}
    />
  );
}

function EmptyCardList({ children }: { children: string }) {
  return (
    <p className={s.emptyList}>
      <span>{children}</span>
      <PartyHorn size="1.15em" aria-hidden="true" />
    </p>
  );
}

function Banlist({ manifest }: SectionProps) {
  return (
    <section>
      <h2 className={s.heading}>
        Banlist <Divider />
        {manifest.banlist.entries.length > 0 && (
          <time className={s.legend} dateTime={manifest.banlist.effectiveAt}>
            Effective {date(manifest.banlist.effectiveAt)}
          </time>
        )}
      </h2>
      {manifest.banlist.entries.length > 0 ? (
        <CardList list={manifest.banlist} />
      ) : (
        <EmptyCardList>No cards are banned yet</EmptyCardList>
      )}
    </section>
  );
}

function Watchlist({ manifest, linked }: SectionProps & { linked: boolean }) {
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (linked) section.current?.scrollIntoView({ block: "start" });
  }, [linked]);
  return (
    <section ref={section}>
      <h2 className={s.heading}>
        Watchlist <Divider />
        <span className={s.legend}>Legal to play</span>
      </h2>
      {manifest.watchlist.entries.length ? (
        <CardList list={manifest.watchlist} />
      ) : (
        <EmptyCardList>No cards are watchlisted yet</EmptyCardList>
      )}
    </section>
  );
}

type RulingList = CrucibleManifest["banlist" | "watchlist"];

function CardList({ list }: { list: RulingList }) {
  const entries: RulingList["entries"][number][] = list.entries;
  const [selected, setSelected] = useState<string | null>(null);
  const card = entries.find((entry) => entry.cardName === selected);
  const selectedBlurred = useContentWarningBlurred(card?.cardName ?? "");
  return (
    <div className={s.list}>
      {entries.map((entry) => (
        <button
          type="button"
          className={s.watch}
          key={entry.cardName}
          aria-haspopup="dialog"
          onClick={() => setSelected(entry.cardName)}
        >
          <span className={s.watchArt}>
            <CardArt printingId={entry.printingId} cardName={entry.cardName} />
          </span>
          <span className={s.watchLabel}>
            {entry.cardName}
            <ChevronRight size={16} />
          </span>
        </button>
      ))}
      {card && (
        <SplitStageDialog
          open
          title={card.cardName}
          onClose={() => setSelected(null)}
          className={s.cardDialog}
          backdropArtUrl={
            !selectedBlurred && card.printingId
              ? scryfallImage(card.printingId, "art_crop")
              : null
          }
          showcase={
            <CardPreviewStage
              url={
                card.printingId
                  ? scryfallImage(card.printingId, "normal")
                  : null
              }
              name={card.cardName}
              size="dialog"
              interactiveFoil
              zoomable
              showControls
              hideFinishTag
            />
          }
        >
          <div className={s.review}>
            <span className={s.gold}>
              {"priority" in card
                ? "Watchlist · Legal to play"
                : "Banned in Crucible"}
            </span>
            <h3 className={s.title}>{card.cardName}</h3>
            <Divider />
            <p>{card.reason}</p>
            <Divider />
            <div className={s.priority}>
              {"priority" in card ? (
                <>
                  Review priority <strong>{card.priority}</strong>
                </>
              ) : (
                <>
                  Effective{" "}
                  <time dateTime={list.effectiveAt}>
                    {date(list.effectiveAt)}
                  </time>
                </>
              )}
            </div>
          </div>
        </SplitStageDialog>
      )}
    </div>
  );
}

function SetGroup({
  label,
  blocks,
  empty = "None",
}: {
  label: "Leaving" | "Joining" | "Staying";
  blocks: Blocks;
  empty?: string;
}) {
  const sets = blocks.flatMap((block) => block.sets);
  return (
    <div className={label === "Staying" ? s.staying : s.change}>
      <dt className={s.title}>
        {label === "Leaving" && <ArrowUp size={20} />}
        {label === "Joining" && <ArrowDown size={20} />}
        {label}
        {label === "Staying" && <Divider />}
      </dt>
      <dd>
        {sets.length
          ? sets.map((set) => (
              <SetBadge
                key={set.code}
                setCode={set.code}
                setName={set.name}
                variant="full"
              />
            ))
          : empty}
      </dd>
    </div>
  );
}

function Rotation({ manifest }: SectionProps) {
  const { rotation, rotationQueue } = manifest;
  const [expanded, setExpanded] = useState(false);
  const explanationId = useId();
  return (
    <div className={s.columns}>
      <section>
        <h2 className={s.heading}>
          Rotation <Divider />
        </h2>
        {!rotationQueue.length && (
          <p>The next season has yet to be announced.</p>
        )}
        {rotationQueue.map((season) => (
          <article key={season.seasonId} className={s.seasonChange}>
            <div className={s.seasonHeading}>
              <h3 className={s.quarter} title={season.seasonLabel}>
                {seasonCodeOf(new Date(season.effectiveAt))}
              </h3>
              <Divider orientation="vertical" />
              <time dateTime={season.effectiveAt}>
                {date(season.effectiveAt)}
              </time>
            </div>
            <dl className={s.transition}>
              <SetGroup label="Leaving" blocks={season.rotatingOutBlocks} />
              <SetGroup
                label="Joining"
                blocks={season.incomingBlocks}
                empty={
                  season.status === "to_be_announced"
                    ? "To be announced"
                    : "None"
                }
              />
              <SetGroup label="Staying" blocks={season.stayingBlocks} />
            </dl>
          </article>
        ))}
      </section>
      <section>
        <h2>
          <button
            className={s.more}
            type="button"
            aria-expanded={expanded}
            aria-controls={explanationId}
            onClick={() => setExpanded((open) => !open)}
          >
            How rotation works
            <Divider />
            <span className={s.foldChevron} aria-hidden="true" />
          </button>
        </h2>
        <div id={explanationId} className={s.disclosure} inert={!expanded}>
          <div>
            <p>{rotation.summary}</p>
            <p>{rotation.quarterAlignment}</p>
          </div>
        </div>
      </section>
    </div>
  );
}

const tournamentDay = new Intl.DateTimeFormat(undefined, {
  weekday: "short",
  month: "short",
  day: "numeric",
});
const tournamentTime = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
  timeZoneName: "short",
});

function crucibleEventDisplay(
  event: NonNullable<CrucibleManifest["upcomingEvents"]>[number],
  manifest: CrucibleManifest,
): {
  label: string;
  sets: readonly { code: string; name: string }[];
} {
  const rawTitle = event.title?.trim() ?? "";
  const stripped = rawTitle.replace(/^crucible\b[\s·:-]*/i, "").trim();
  const baseLabel = stripped || "Tournament";
  const primaryCode = event.setCode?.trim().toUpperCase();
  if (!primaryCode || primaryCode === "MYSTERY" || primaryCode === "CHAOS") {
    return {
      label: primaryCode === "CHAOS" ? `${baseLabel} · Chaos Mix` : baseLabel,
      sets: [],
    };
  }

  const activeSetByCode = new Map(
    manifest.activeBlocks
      .flatMap((block) => block.sets)
      .map((set) => [set.code.toUpperCase(), set] as const),
  );
  const resolveSet = (code: string) => ({
    code,
    name: activeSetByCode.get(code)?.name ?? setDisplayName(code) ?? code,
  });

  const orderedCodes: string[] = [];
  if (event.packMix && event.packMix.length > 0) {
    for (const raw of event.packMix) {
      const code = raw.trim().toUpperCase();
      if (code && !orderedCodes.includes(code)) orderedCodes.push(code);
    }
    orderedCodes.sort((a, b) => {
      const aDate = activeSetByCode.get(a)?.releasedAt ?? "";
      const bDate = activeSetByCode.get(b)?.releasedAt ?? "";
      return aDate && bDate ? aDate.localeCompare(bDate) : 0;
    });
  } else {
    const block = manifest.activeBlocks.find((b) =>
      b.sets.some((set) => set.code.toUpperCase() === primaryCode),
    );
    const idx =
      block?.sets.findIndex((set) => set.code.toUpperCase() === primaryCode) ??
      -1;
    if (block && idx > 0) {
      for (const set of block.sets.slice(0, idx + 1)) {
        orderedCodes.push(set.code.toUpperCase());
      }
    } else {
      orderedCodes.push(primaryCode);
    }
  }

  return {
    label: baseLabel,
    sets: orderedCodes.map(resolveSet),
  };
}

function OrganizedPlay({
  manifest,
  destination,
  pending,
}: SectionProps & { destination: string; pending: boolean }) {
  const showcase = resolveFormatShowcaseCard(manifest.formatKey);
  const upcoming = manifest.upcomingEvents;
  return (
    <>
      <section>
        <h2 className={s.heading}>
          Organized Play <Divider />
        </h2>
        <div className={s.playBanner}>
          {showcase.artUrl && (
            <img
              src={showcase.artUrl}
              alt=""
              onError={(event) => {
                event.currentTarget.hidden = true;
              }}
            />
          )}
          <h3 className={s.title}>Upcoming events</h3>
          <ActionButton
            emphasis="primary"
            onClick={() =>
              window.open(destination, "_blank", "noopener,noreferrer")
            }
          >
            Open Spellwake <ArrowUpRight size={15} />
          </ActionButton>
        </div>
        {upcoming?.length ? (
          <ul className={s.schedule} aria-label="Events in your local time">
            {upcoming.map((event) => {
              const start = new Date(event.startsAt);
              const { label, sets } = crucibleEventDisplay(event, manifest);
              return (
                <li
                  className={s.event}
                  key={`${event.startsAt}-${event.title ?? event.formatKey ?? "crucible"}`}
                >
                  <span className={s.eventName}>
                    <span>{label}</span>
                    {sets.length > 0 && (
                      <>
                        <span className={s.eventDash} aria-hidden="true">
                          &ndash;
                        </span>
                        <span className={s.eventSets}>
                          {sets.map((set) => (
                            <SetBadge
                              key={set.code}
                              setCode={set.code}
                              setName={set.name}
                              variant="icon"
                              size="md"
                            />
                          ))}
                        </span>
                      </>
                    )}
                  </span>
                  <time dateTime={event.startsAt}>
                    {event.state === "open" && (
                      <span className={s.openNow}>Open now · </span>
                    )}
                    {tournamentDay.format(start)} ·{" "}
                    {tournamentTime.format(start)}
                  </time>
                </li>
              );
            })}
          </ul>
        ) : (
          <p className={s.schedule} role="status">
            {upcoming
              ? "No upcoming events."
              : pending
                ? "Loading events…"
                : "The event calendar is temporarily unavailable."}
          </p>
        )}
      </section>
      <section>
        <h2 className={s.heading}>
          Paper Play &amp; Proxies <Divider />
        </h2>
        <p>
          <strong>
            Crucible welcomes proxies in tabletop tournaments but encourages
            using real cards when it&apos;s practical. Organizers decide whether
            to allow proxies, so check the event rules before you build your
            deck.
          </strong>
        </p>
      </section>
    </>
  );
}

function Updates({ api }: { api: ReturnType<typeof useCrucibleManifest> }) {
  const [params, setParams] = useSearchParams();
  const docs = params.get("view") === "api";
  const items = [...api.manifest.announcements].sort(
    (a, b) => Date.parse(b.publishedAt) - Date.parse(a.publishedAt),
  );
  const cardNameByPrintingId = new Map<string, string>();
  for (const entry of [
    ...api.manifest.banlist.entries,
    ...api.manifest.watchlist.entries,
  ]) {
    if (entry.printingId) {
      cardNameByPrintingId.set(entry.printingId, entry.cardName);
    }
  }
  function switchView() {
    const next = new URLSearchParams(params);
    if (docs) next.delete("view");
    else next.set("view", "api");
    setParams(next, { preventScrollReset: true });
  }
  if (docs) {
    return (
      <section key="api">
        <div className={s.newsHeader}>
          <h2 className={s.heading}>
            Public API <Divider />
          </h2>
          <button type="button" className={s.textLink} onClick={switchView}>
            <ArrowLeft size={14} /> Announcements
          </button>
        </div>
        <CrucibleApi api={api} />
      </section>
    );
  }
  return (
    <section className={s.announcements}>
      <h2 className={s.heading}>
        Announcements <Divider />
      </h2>
      <div
        className={s.news}
        role="region"
        aria-label="Announcements"
        tabIndex={0}
      >
        {!items.length && <p>No announcements yet.</p>}
        {items.map((item) => {
          const resolvedCardName = item.printingId
            ? cardNameByPrintingId.get(item.printingId)
            : undefined;
          return (
            <article key={item.id} className={s.announcement}>
              {resolvedCardName ? (
                <CardArt
                  printingId={item.printingId}
                  cardName={resolvedCardName}
                />
              ) : null}
              <div className={s.story}>
                <time className={s.gold} dateTime={item.publishedAt}>
                  {date(item.publishedAt)}
                </time>
                <h3 className={s.title}>{item.title}</h3>
                <p>{item.summary}</p>
              </div>
            </article>
          );
        })}
      </div>
      <footer className={s.apiFooter}>
        <Divider />
        <button type="button" className={s.textLink} onClick={switchView}>
          Public API <ArrowUpRight size={15} />
        </button>
        <Divider />
      </footer>
    </section>
  );
}

/** Public guide with shareable section links. */
export function CrucibleFormatPage(): ReactElement {
  const [artReady, setArtReady] = useState(false);
  const { state } = useAccount();
  const [params] = useSearchParams();
  const api = useCrucibleManifest({
    watchingEvents: params.get("tab") === "events",
  });
  const { manifest } = api;
  const navigate = useNavigate();
  const linkedWatchlist = params.get("tab") === "watchlist";
  const selected = linkedWatchlist ? "banlist" : params.get("tab");
  const current = tabs.find((tab) => tab.value === selected) ?? tabs[0];
  const signedIn = state.status === "ready" && state.session.accountId !== null;
  function sectionPath(section: Section) {
    const next = new URLSearchParams(params);
    next.delete("view");
    if (section === "overview") next.delete("tab");
    else next.set("tab", section);
    return next.size ? `/crucible?${next}` : "/crucible";
  }
  function selectTab(section: Section) {
    navigate(sectionPath(section), { preventScrollReset: true });
  }
  return (
    <>
      <div className={s.backdrop}>
        <img
          className={s.painting}
          sizes="(max-width: 940px) max(110vw, 932px), max(100vw, 137vh)"
          srcSet={artSources}
          src={defaultArt}
          fetchPriority="high"
          alt=""
          hidden={!artReady}
          onLoad={() => setArtReady(true)}
          onError={() => setArtReady(false)}
        />
      </div>
      <HeaderFrame className={s.bar}>
        <DestinationNav
          label="Crucible"
          items={tabs.map(({ value, label }) => ({
            id: value,
            label,
            path: sectionPath(value),
          }))}
          currentId={current.value}
        />
        <div className={s.mobileNav}>
          <SelectMenu
            label="Crucible section"
            variant="toolbar"
            options={tabs}
            value={current.value}
            onValueChange={(value) => {
              const section = tabs.find((tab) => tab.value === value);
              if (section) selectTab(section.value);
            }}
          />
        </div>
        <a
          className={s.cardListLink}
          href={crucibleCardListUrl(manifest)}
          target="_blank"
          rel="noopener noreferrer"
          aria-label="Card List on Scryfall (opens in a new tab)"
        >
          Card List <ArrowUpRightFromSquare size="0.85em" aria-hidden="true" />
        </a>
      </HeaderFrame>
      <div
        className={s.page}
        key={(params.get("tab") ?? current.value) + (params.get("view") ?? "")}
      >
        <div className={s.spread}>
          <div
            className={s.caption}
            data-compact={current.value !== "overview"}
          >
            {s.captionBlur.map((layer) => (
              <span key={layer} className={layer} aria-hidden="true" />
            ))}
            <div className={s.masthead}>
              <h1 className={s.name}>{manifest.name}</h1>
              <p className={s.tagline}>
                <Divider tone="accent" />
                <span>{manifest.tagline}</span>
                <Divider tone="accent" />
              </p>
              <div className={s.calendar}>
                <div className={s.season}>{manifest.rotation.seasonLabel}</div>
                <Divider />
                <button
                  type="button"
                  className={s.next}
                  onClick={() => selectTab("rotation")}
                >
                  Next rotation
                  <time dateTime={manifest.rotation.nextRotationAt}>
                    {date(manifest.rotation.nextRotationAt)}
                    <ChevronRight size="1em" aria-hidden="true" />
                  </time>
                </button>
              </div>
            </div>
          </div>
          <div
            role="region"
            tabIndex={0}
            aria-label={current.label}
            className={s.content}
            data-news={
              current.value === "updates" && params.get("view") !== "api"
            }
          >
            {current.value === "overview" && <Overview manifest={manifest} />}
            {current.value === "philosophy" && <Philosophy />}
            {current.value === "banlist" && (
              <>
                <Banlist manifest={manifest} />
                <Watchlist manifest={manifest} linked={linkedWatchlist} />
              </>
            )}
            {current.value === "rotation" && <Rotation manifest={manifest} />}
            {current.value === "events" && (
              <OrganizedPlay
                manifest={manifest}
                pending={api.pending}
                destination={signedIn ? "/league/events" : "/sign-in"}
              />
            )}
            {current.value === "updates" && <Updates api={api} />}
          </div>
        </div>
      </div>
      {artReady && (
        <div className={credit} data-ready="true">
          <Paintbrush
            className={creditIcon}
            strokeWidth={1.75}
            aria-hidden="true"
          />
          <a
            className={s.artistLink}
            href="https://www.willmurai.com/"
            target="_blank"
            rel="noopener noreferrer"
            aria-label="Will Murai (opens in a new tab)"
          >
            Will Murai
          </a>
        </div>
      )}
    </>
  );
}
