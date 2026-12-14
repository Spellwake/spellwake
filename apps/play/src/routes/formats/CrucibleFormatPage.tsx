import { useEffect, useRef, useState, type ReactElement } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { ActionButton, Dialog, Divider, SelectMenu } from "@spellwake/ui";
import {
  ArrowLeft,
  ArrowRight,
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  ChevronRight,
  ChevronDown,
  Paintbrush,
} from "@spellwake/ui/icons";
import { useAccount } from "../../auth/AccountProvider";
import { SetBadge } from "../../components/SetBadge";
import { HeaderFrame, DestinationNav } from "../../components/shell/AppHeader";
import { credit, creditIcon } from "../../components/shell/backdrop.css";
import {
  useCrucibleManifest,
  type CrucibleManifest,
} from "../../data/crucible-manifest";
import { scryfallImage } from "../../data/scryfall-images";
import { seasonCodeOf } from "../../league/league-sources";
import { resolveFormatShowcaseCard } from "../packs/pack-assets";
import { CrucibleApi } from "./CrucibleApi";
import * as s from "./crucible.css";

const tabs = [
  { value: "overview", label: "Overview" },
  { value: "banlist", label: "Banlist" },
  { value: "rotation", label: "Rotation" },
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

function RotationQuarter({
  manifest,
  block,
  code,
}: SectionProps & { block: Blocks[number]; code: string }) {
  const iso =
    manifest.rotationQueue.find((season) =>
      season.rotatingOutSetCodes.includes(code),
    )?.effectiveAt ??
    block.rotatesOutAt ??
    legacyRotationDate(block.rotatesOutLabel);
  if (!iso || !Number.isFinite(Date.parse(iso)))
    return (
      <span className={s.code} title={block.rotatesOutLabel}>
        TBA
      </span>
    );
  return (
    <time
      className={s.code}
      dateTime={iso}
      aria-label={`Rotates ${date(iso)} UTC`}
      title={`${code} · Rotates ${date(iso)} UTC`}
    >
      {seasonCodeOf(new Date(iso))}
    </time>
  );
}

// Banishing Light, Journey into Nyx #5. The full painting stays in the private preview.
const banishingLight = scryfallImage(
  "fbaa4800-30cc-4a80-a6cc-9a24ada9eb40",
  "art_crop",
);
const localArt = "/__dev-refs/composite-banishing-light";
const artSources = [1024, 1536, 2048, 3200, 4480]
  .map((width) => `${localArt}-${width}.webp ${width}w`)
  .join(", ");

function Overview({ manifest }: SectionProps) {
  const { deckRules, activeBlocks } = manifest;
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
          <span className={s.legend}>Rotates out</span>
        </h2>
        <ul className={s.sets}>
          {activeBlocks.flatMap((block) =>
            block.sets.map((set) => (
              <li
                className={s.pair}
                key={set.code}
                title={block.name + " · " + block.era}
              >
                <SetBadge
                  setCode={set.code}
                  setName={set.name}
                  variant="full"
                />
                <RotationQuarter
                  manifest={manifest}
                  block={block}
                  code={set.code}
                />
              </li>
            )),
          )}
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

function CardArt({
  printingId,
  full = false,
}: {
  printingId?: string | undefined;
  full?: boolean;
}) {
  const src =
    printingId && scryfallImage(printingId, full ? "normal" : "art_crop");
  if (!src) return null;
  return (
    <img
      key={src}
      className={full ? s.face : s.thumbnail}
      src={src}
      alt=""
      loading="lazy"
      onError={(e) => {
        e.currentTarget.hidden = true;
      }}
    />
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
      {!manifest.banlist.entries.length && (
        <p>No cards are banned this season.</p>
      )}
      {manifest.banlist.entries.map((entry) => (
        <article className={s.ruling} key={entry.cardName}>
          <CardArt printingId={entry.printingId} />
          <CardArt printingId={entry.printingId} full />
          <div>
            <h3 className={s.title}>{entry.cardName}</h3>
            <p>{entry.reason}</p>
          </div>
        </article>
      ))}
    </section>
  );
}

function Watchlist({ manifest, linked }: SectionProps & { linked: boolean }) {
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (linked) section.current?.scrollIntoView({ block: "start" });
  }, [linked]);
  const { entries } = manifest.watchlist;
  const [selected, setSelected] = useState<string | null>(null);
  const card = entries.find((entry) => entry.cardName === selected);
  return (
    <section ref={section}>
      <h2 className={s.heading}>
        Watchlist <Divider />
        <span className={s.legend}>Legal to play</span>
      </h2>
      {!entries.length && <p>No cards are under review.</p>}
      <div className={s.list}>
        {entries.map((entry) => (
          <button
            type="button"
            className={s.watch}
            key={entry.cardName}
            aria-haspopup="dialog"
            onClick={() => setSelected(entry.cardName)}
          >
            <CardArt printingId={entry.printingId} />
            <span className={s.watchLabel}>
              {entry.cardName}
              <ChevronRight size={16} />
            </span>
          </button>
        ))}
      </div>
      {card && (
        <Dialog open title={card.cardName} onClose={() => setSelected(null)}>
          <div className={s.review}>
            <CardArt printingId={card.printingId} full />
            <div>
              <span className={s.gold}>Legal in Crucible</span>
              <h3 className={s.title}>Under review</h3>
              <p>{card.reason}</p>
              <Divider />
              <span className={s.priority}>
                Review priority <strong>{card.priority}</strong>
              </span>
            </div>
          </div>
        </Dialog>
      )}
    </section>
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
        {label === "Leaving" && <ArrowDown size={20} />}
        {label === "Joining" && <ArrowUp size={20} />}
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
      <details className={s.details}>
        <summary className={s.more}>
          How rotation works <ChevronDown size={15} />
        </summary>
        <p>{rotation.summary}</p>
        <p>{rotation.quarterAlignment}</p>
      </details>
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

function OrganizedPlay({
  manifest,
  destination,
  pending,
}: SectionProps & { destination: string; pending: boolean }) {
  const navigate = useNavigate();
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
          <h3 className={s.title}>Upcoming tournaments</h3>
          <ActionButton
            emphasis="primary"
            onClick={() => navigate(destination)}
          >
            Open Spellwake <ArrowRight size={15} />
          </ActionButton>
        </div>
        {upcoming?.length ? (
          <ul
            className={s.schedule}
            aria-label="Tournaments in your local time"
          >
            {upcoming.map((event) => {
              const start = new Date(event.startsAt);
              return (
                <li className={s.event} key={event.startsAt}>
                  <span>{tournamentDay.format(start)}</span>
                  <time dateTime={event.startsAt}>
                    {event.state === "open" && "Open now · "}
                    {tournamentTime.format(start)}
                  </time>
                </li>
              );
            })}
          </ul>
        ) : (
          <p className={s.schedule} role="status">
            {upcoming
              ? "No upcoming tournaments."
              : pending
                ? "Loading tournaments…"
                : "The tournament calendar is temporarily unavailable."}
          </p>
        )}
      </section>
      <section>
        <h2 className={s.heading}>
          Paper Play &amp; Proxies <Divider />
        </h2>
        <p>
          Crucible welcomes proxies in tabletop tournaments. Organizers decide
          whether to allow them, so check the event rules before you build your
          deck.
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
  function switchView() {
    const next = new URLSearchParams(params);
    if (docs) next.delete("view");
    else next.set("view", "api");
    setParams(next, { preventScrollReset: true });
  }
  if (docs) {
    return (
      <section>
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
        {items.map((item) => (
          <article key={item.id} className={s.announcement}>
            <CardArt printingId={item.printingId} />
            <div className={s.story}>
              <time className={s.gold} dateTime={item.publishedAt}>
                {date(item.publishedAt)}
              </time>
              <h3 className={s.title}>{item.title}</h3>
              <p>{item.summary}</p>
            </div>
          </article>
        ))}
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
  const [art, setArt] = useState(
    import.meta.env.DEV ? `${localArt}-1024.webp` : banishingLight,
  );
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
        {art && (
          <img
            className={s.painting}
            src={art}
            srcSet={art === banishingLight ? undefined : artSources}
            sizes="(max-width: 940px) max(100vw, 680px), max(100vw, 137vh)"
            fetchPriority="high"
            alt=""
            onError={() =>
              setArt(art === banishingLight ? null : banishingLight)
            }
          />
        )}
        {art && (
          <div className={credit} data-ready="true">
            <Paintbrush className={creditIcon} strokeWidth={1.75} />
            <span>Banishing Light · Will Murai</span>
          </div>
        )}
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
            <h1 className={s.name}>{manifest.name}</h1>
            <p>{manifest.tagline}</p>
            <div className={s.calendar}>
              <div className={s.season}>{manifest.rotation.seasonLabel}</div>
              <button
                type="button"
                className={s.next}
                onClick={() => selectTab("rotation")}
              >
                Next rotation{" "}
                <span>{date(manifest.rotation.nextRotationAt)}</span>
              </button>
              {!api.body && !api.pending && (
                <span className={s.fallback} role="status">
                  Live data unavailable · Showing saved schedule
                </span>
              )}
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
    </>
  );
}
