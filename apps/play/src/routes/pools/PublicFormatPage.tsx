import { useEffect, useState } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { ActionButton, EmptyState, SelectMenu } from "@spellwake/ui";
import { ArrowUpRightFromSquare } from "@spellwake/ui/icons";
import { HeaderFrame, DestinationNav } from "../../components/shell/AppHeader";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { CopyField } from "../../components/CopyField";
import { SetBadge } from "../../components/SetBadge";
import { formatPageTitle } from "../page-title";
import { syncDocumentMeta } from "../document-meta";
import { FormatFan, SlotArt } from "./CardPools";
import { resolveFanSlots } from "./fan-slots";
import { FormatApiPanel } from "./FormatApiPanel";
import { diffFormatRevisions, formatCardListUrl } from "./format-links";
import {
  usePublicFormat,
  type PublicFormatData,
  type PublicFormatRevision,
} from "./public-format-data";
import * as s from "./public-format.css";

const TABS = [
  { value: "overview", label: "Overview" },
  { value: "history", label: "History" },
  { value: "api", label: "API" },
] as const;

type Tab = (typeof TABS)[number]["value"];

const DATE_FMT = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});

function formatDate(iso: string): string {
  const ts = Date.parse(iso);
  return Number.isFinite(ts) ? DATE_FMT.format(ts) : iso;
}

function OverviewSection({ format }: { format: PublicFormatData }) {
  const r = format.rules;
  const excluded = [
    r.noUB && "Universes Beyond",
    r.noCommander && "Commander sets",
  ]
    .filter(Boolean)
    .join(", ");

  return (
    <div className={s.surface}>
      <div className={s.rulesGrid}>
        {r.baseName && (
          <div className={s.ruleRow}>
            <span className={s.ruleLabel}>Base format</span>
            <span>{r.baseName}</span>
          </div>
        )}
        <div className={s.ruleRow}>
          <span className={s.ruleLabel}>Sets</span>
          {r.sets.length > 0 ? (
            <div className={s.setChips}>
              {r.sets.map((code) => (
                <span key={code} className={s.setChip}>
                  <SetBadge setCode={code} size="sm" />
                  <span>{code.toUpperCase()}</span>
                </span>
              ))}
            </div>
          ) : (
            <span>All sets</span>
          )}
        </div>
        {(r.from || r.until) && (
          <div className={s.ruleRow}>
            <span className={s.ruleLabel}>Released</span>
            <span>
              {r.from || "Any"} – {r.until || "Today"}
            </span>
          </div>
        )}
        {r.rarities.length > 0 && (
          <div className={s.ruleRow}>
            <span className={s.ruleLabel}>Rarity</span>
            <span>{r.rarities.join(", ")}</span>
          </div>
        )}
        <div className={s.ruleRow}>
          <span className={s.ruleLabel}>Basic lands</span>
          <span>{r.basicLands ? "Always included" : "Follow set rules"}</span>
        </div>
        {excluded && (
          <div className={s.ruleRow}>
            <span className={s.ruleLabel}>Excluded</span>
            <span>{excluded}</span>
          </div>
        )}
        {r.allow.length > 0 && (
          <div className={s.ruleRow}>
            <span className={s.ruleLabel}>Included</span>
            <span>{r.allow.join(", ")}</span>
          </div>
        )}
        {r.bans.length > 0 && (
          <div className={s.ruleRow}>
            <span className={s.ruleLabel}>Banned</span>
            <span>{r.bans.join(", ")}</span>
          </div>
        )}
      </div>
    </div>
  );
}

function HistorySection({
  format,
}: {
  format: PublicFormatData;
}) {
  const history: readonly PublicFormatRevision[] =
    format.history.length > 0
      ? format.history
      : [
          {
            version: format.version,
            name: format.name,
            count: format.count,
            rules: format.rules,
            createdAt: format.createdAt ?? "",
          },
        ];

  const byVersion = new Map(history.map((rev) => [rev.version, rev]));

  return (
    <div className={s.surface}>
      <div className={s.timeline}>
        {history.map((rev) => {
          const previous = byVersion.get(rev.version - 1);
          const changes = previous ? diffFormatRevisions(previous, rev) : null;
          return (
            <article key={rev.version} className={s.revisionCard}>
              <div className={s.revisionHeader}>
                <div className={s.revisionTitle}>
                  <span className={s.versionBadge}>v{rev.version}</span>
                  <span>{rev.name}</span>
                </div>
                <span className={s.revisionDate}>
                  {rev.count !== undefined
                    ? `${rev.count.toLocaleString()} cards`
                    : ""}
                  {rev.count !== undefined && rev.createdAt ? " · " : ""}
                  {rev.createdAt ? formatDate(rev.createdAt) : ""}
                </span>
              </div>
              <ul className={s.diffList}>
                {changes ? (
                  changes.map((change, idx) => (
                    <li
                      key={idx}
                      className={s.diffItem}
                      data-kind={change.kind}
                    >
                      <span className={s.diffMarker} aria-hidden="true">
                        {change.kind === "added"
                          ? "+"
                          : change.kind === "removed"
                            ? "−"
                            : "•"}
                      </span>
                      <span>{change.text}</span>
                    </li>
                  ))
                ) : (
                  <li className={s.diffItem} data-kind="changed">
                    <span className={s.diffMarker} aria-hidden="true">
                      •
                    </span>
                    <span>
                      Initial version
                      {rev.rules
                        ? ` · ${rev.rules.sets.length ? `${rev.rules.sets.length} ${rev.rules.sets.length === 1 ? "set" : "sets"}` : "All sets"}`
                        : ""}
                    </span>
                  </li>
                )}
              </ul>
            </article>
          );
        })}
      </div>
    </div>
  );
}

export function PublicFormatPage() {
  const { code = "" } = useParams();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const rawTab = params.get("tab");
  const tab: Tab =
    rawTab === "history" || rawTab === "api" ? rawTab : "overview";
  const lookup = usePublicFormat(code, Boolean(code));
  const format = lookup.format;
  const [fallbackTitle] = useState(() => formatPageTitle("Format"));

  useEffect(() => {
    document.title = format
      ? formatPageTitle(format.name)
      : fallbackTitle;
    syncDocumentMeta(`/formats/${encodeURIComponent(code)}`, {
      isPublicOverride: true,
      description: format
        ? `${format.name} – custom Magic: The Gathering format on Spellwake with ${format.count.toLocaleString()} legal cards.`
        : "Browse custom Magic: The Gathering formats on Spellwake.",
    });
  }, [format, fallbackTitle, code]);

  const setTab = (next: string) => {
    const updated = new URLSearchParams(params);
    if (next === "overview") updated.delete("tab");
    else updated.set("tab", next);
    setParams(updated, { replace: true });
  };

  const centerSlot = format ? resolveFanSlots(format.rules)[1] : null;
  const cardListHref = format ? formatCardListUrl(format.rules) : null;

  return (
    <div className={s.root}>
      {centerSlot && (
        <div className={s.backdrop} aria-hidden="true">
          <SlotArt slot={centerSlot} className={s.backdropImg} />
        </div>
      )}
      <HeaderFrame>
        <div className={s.desktopTabs}>
          <DestinationNav
            label="Format sections"
            items={TABS.map(({ value, label }) => ({
              id: value,
              label,
              path:
                value === "overview"
                  ? `/formats/${encodeURIComponent(code)}`
                  : `/formats/${encodeURIComponent(code)}?tab=${value}`,
            }))}
            currentId={tab}
          />
        </div>
        <div className={s.mobileTabs}>
          <SelectMenu
            label="Format section"
            variant="toolbar"
            options={[...TABS]}
            value={tab}
            onValueChange={setTab}
          />
        </div>
        {cardListHref && (
          <a
            className={s.cardListLink}
            href={cardListHref}
            target="_blank"
            rel="noopener noreferrer"
            aria-label="Card List on Scryfall (opens in a new tab)"
          >
            Card List <ArrowUpRightFromSquare size="0.85em" aria-hidden="true" />
          </a>
        )}
      </HeaderFrame>
      <div className={s.scroll}>
        {lookup.isPending ? (
          <div className={s.centerState}>
            <EmblemLoader label="Loading format" />
          </div>
        ) : lookup.notFound || !format ? (
          <div className={s.centerState}>
            <EmptyState
              title="Format not found"
              action={
                <ActionButton
                  onClick={() => void navigate("/open-play/formats")}
                >
                  Open Formats
                </ActionButton>
              }
            />
          </div>
        ) : (
          <div className={s.shell}>
            <section className={s.hero}>
              <div className={s.heroFan}>
                <FormatFan rules={format.rules} />
              </div>
              <div className={s.heroInfo}>
                <h1 className={s.title}>{format.name}</h1>
                <div className={s.meta}>
                  {format.rules.baseName && <span>{format.rules.baseName}</span>}
                  {format.rules.baseName && <span className={s.dot}>·</span>}
                  <span>{format.count.toLocaleString()} cards</span>
                  <span className={s.dot}>·</span>
                  <span>
                    {format.rules.sets.length
                      ? `${format.rules.sets.length} ${format.rules.sets.length === 1 ? "set" : "sets"}`
                      : "All sets"}
                  </span>
                  <span className={s.dot}>·</span>
                  <span>v{format.version}</span>
                </div>
                <div className={s.heroActions}>
                  <div className={s.codeBox}>
                    <CopyField label="Format code" value={format.code} />
                  </div>
                  <ActionButton
                    emphasis="primary"
                    treatment="compact-form"
                    onClick={() =>
                      void navigate(
                        `/open-play/formats?link=${encodeURIComponent(format.code)}`,
                      )
                    }
                  >
                    Open in Spellwake
                  </ActionButton>
                </div>
              </div>
            </section>

            {tab === "overview" && <OverviewSection format={format} />}
            {tab === "history" && <HistorySection format={format} />}
            {tab === "api" && (
              <div className={s.surface}>
                <FormatApiPanel code={format.code} />
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
