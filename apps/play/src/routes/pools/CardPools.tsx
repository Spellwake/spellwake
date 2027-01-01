import { useSearchParams } from "react-router-dom";
import { ObjectShelfLayout, ShelfTile } from "../../components/stage";
import {
  HostTableOverlay,
  type HostTableOverlayTarget,
} from "../events/HostTableOverlay";
import { StageEmpty } from "../../components/StageEmpty";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { useDeckFormats } from "../../data/deck-commands";
import { filterFormatsByScope } from "../../data/formats";
import { CopyField } from "../../components/CopyField";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { useQueryClient } from "@tanstack/react-query";
import {
  ConfirmationDialog,
  ActionButton,
  EmptyState,
  SelectMenu,
  SplitStageDialog,
  TabBar,
  Dialog,
  SettingSwitch,
  TextField,
  toast,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpRightFromSquare,
  ChevronDown,
  Plus,
  Check,
  Globe,
  X,
  Pencil,
} from "@spellwake/ui/icons";
import {
  type Rules,
  empty,
  poolSchema,
  usePoolApi,
  useSavedFormats,
  formatOptions,
  usePoolQuery,
  type Pool,
} from "./pool-data";
import { type FanSlot, resolveFanSlots } from "./fan-slots";
import {
  diffFormatRevisions,
  formatCardListUrl,
  publicFormatPageUrl,
} from "./format-links";
import { FormatApiDialog } from "./FormatApiPanel";
import { usePublicFormat } from "./public-format-data";
import {
  resolveFormatShowcaseCard,
  resolveFormatShowcaseSet,
  useSetShowcaseArt,
} from "../packs/pack-assets";
import { useAllSets } from "../../market/connected-supply";
import { FormatSelector } from "../../components/FormatSelector";
import { type SelectOption } from "@spellwake/ui";
import { SetBadge } from "../../components/SetBadge";
import * as stage from "../../components/stage-dialog.css";
import * as dialogs from "./format-dialogs.css";
import * as s from "./pools.css";
export { useOutsidePool } from "./pool-data";

function useSets() {
  const catalog = useAllSets();
  const sets =
    catalog.data?.pages.flatMap((page) =>
      page.items.flatMap((set) =>
        set.code ? [set.code.toUpperCase() + " · " + set.name] : [],
      ),
    ) ?? [];
  return { ...catalog, data: { sets } };
}
function useSlotArtUrl(slot: FanSlot): string | null {
  const catalog = useAllSets();
  const setCode =
    slot.kind === "set"
      ? slot.code
      : resolveFormatShowcaseSet(slot.baseName) ?? "";
  const formatPrimary =
    slot.kind === "format"
      ? resolveFormatShowcaseCard(slot.baseName).artUrl
      : null;
  const catalogKeyArt =
    slot.kind === "set"
      ? (catalog.data?.pages
          .find((page) =>
            page.items.some((set) => set.code?.toUpperCase() === slot.code),
          )
          ?.items.find((set) => set.code?.toUpperCase() === slot.code)
          ?.keyArtUrl ?? null)
      : null;
  const primary =
    slot.artIndex === 0
      ? (slot.kind === "format" ? formatPrimary : catalogKeyArt)
      : null;
  const needsShowcase =
    !!setCode &&
    (slot.artIndex > 0 ||
      (!primary &&
        (slot.kind === "format" ||
          (!catalog.isFetching && !catalog.hasNextPage))));
  const showcase = useSetShowcaseArt(setCode, needsShowcase);
  const centerArt =
    slot.kind === "format"
      ? (formatPrimary ?? showcase.artUrls[0] ?? showcase.artUrl)
      : (catalogKeyArt ?? showcase.artUrls[0] ?? showcase.artUrl);
  const distinctExtras = showcase.artUrls.filter((u) => u && u !== centerArt);
  return slot.artIndex === 0
    ? (primary ?? showcase.artUrls[0] ?? showcase.artUrl)
    : (distinctExtras[slot.artIndex - 1] ?? null);
}

export function SlotArt({ slot, className }: { slot: FanSlot; className: string }) {
  const [failed, setFailed] = useState("");
  const url = useSlotArtUrl(slot);
  return url && url !== failed ? (
    <img
      className={className}
      alt=""
      src={url}
      onError={() => setFailed(url)}
    />
  ) : null;
}
const codeOf = (option: string) => option.split(" · ")[0] ?? option;
const nameOf = (option: string) =>
  option.split(" · ").slice(1).join(" · ") || option;
export function FormatFan({ rules }: { rules: Rules }) {
  const slots = resolveFanSlots(rules);
  return (
    <span className={s.fan} aria-hidden="true">
      {slots.map((slot) => (
        <span
          key={slot.position}
          className={s.card}
          data-slot={slot.position}
          data-muted={slot.muted ? "true" : undefined}
        >
          <SlotArt slot={slot} className={s.crop} />
          {slot.showSeal && (
            <span className={s.seal}>
              {slot.kind === "set" ? (
                <SetBadge setCode={slot.code} />
              ) : (
                <img alt="" src={import.meta.env.BASE_URL + "logo.svg"} />
              )}
            </span>
          )}
        </span>
      ))}
    </span>
  );
}

function Portrait({
  tile = false,
  rules,
  count,
  links,
  children,
}: {
  tile?: boolean;
  rules: Rules;
  count: number | undefined;
  links?: React.ReactNode;
  children: React.ReactNode;
}) {
  const centerSlot = resolveFanSlots(rules)[1];

  return (
    <span className={tile ? s.tileArt : s.portrait}>
      {!tile && <SlotArt slot={centerSlot} className={s.sky} />}
      <FormatFan rules={rules} />
      {!tile && (
        <span className={s.caption}>
          {children}
          <span className={s.count} aria-live="polite">
            {count !== undefined && (
              <>
                {count.toLocaleString()} cards <span>·</span>{" "}
              </>
            )}
            {rules.sets.length
              ? rules.sets.length +
                " " +
                (rules.sets.length === 1 ? "set" : "sets")
              : "All sets"}
          </span>
          {links && <span className={s.portraitLinks}>{links}</span>}
        </span>
      )}
    </span>
  );
}

function FormatLinksRow({
  rules,
  code,
  onOpenApi,
}: {
  rules: Rules;
  code?: string | undefined;
  onOpenApi?: (() => void) | undefined;
}) {
  const cardListHref = formatCardListUrl(rules);
  const pageHref = code
    ? publicFormatPageUrl(
        code,
        typeof window !== "undefined"
          ? new URL(import.meta.env.BASE_URL, window.location.origin).href
          : undefined,
      )
    : null;
  return (
    <>
      <a
        className={s.portraitLink}
        href={cardListHref}
        target="_blank"
        rel="noopener noreferrer"
        aria-label="Card List on Scryfall (opens in a new tab)"
      >
        Card List <ArrowUpRightFromSquare size="0.8em" aria-hidden="true" />
      </a>
      {pageHref && (
        <a
          className={s.portraitLink}
          href={pageHref}
          target="_blank"
          rel="noopener noreferrer"
          aria-label="Public format page (opens in a new tab)"
        >
          Page <ArrowUpRightFromSquare size="0.8em" aria-hidden="true" />
        </a>
      )}
      {code && onOpenApi && (
        <button type="button" className={s.portraitLink} onClick={onOpenApi}>
          Public API
        </button>
      )}
    </>
  );
}

function AnimatedDisclosure({
  label,
  children,
}: {
  label: React.ReactNode;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const animate = useAllowsControlMotion();
  const rootRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const timer = window.setTimeout(() => {
      rootRef.current?.scrollIntoView({
        block: "nearest",
        behavior: animate ? "smooth" : "auto",
      });
    }, 180);
    return () => window.clearTimeout(timer);
  }, [open, animate]);
  return (
    <div ref={rootRef} className={s.disclosure}>
      <button
        type="button"
        className={s.disclosureTrigger}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <span>{label}</span>
        <ChevronDown
          size={14}
          className={s.disclosureChevron}
          data-open={open ? "true" : undefined}
          aria-hidden="true"
        />
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            key="body"
            initial={animate ? { height: 0, opacity: 0 } : false}
            animate={{ height: "auto", opacity: 1 }}
            exit={animate ? { height: 0, opacity: 0 } : { opacity: 0 }}
            transition={
              animate
                ? { duration: 0.2, ease: [0.22, 0.8, 0.24, 1] }
                : { duration: 0 }
            }
            className={s.disclosureBody}
          >
            {children}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

const HISTORY_DATE = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});

function shortDate(iso: string): string {
  const ts = Date.parse(iso);
  return Number.isFinite(ts) ? HISTORY_DATE.format(ts) : iso;
}

function Summary({ pool }: { pool: Pool }) {
  const { rules: r } = pool;
  const sets = useSets();
  const publicLookup = usePublicFormat(pool.code, Boolean(pool.code));
  const history = publicLookup.format?.history ?? [];
  const byVersion = new Map(history.map((rev) => [rev.version, rev]));
  const names = new Map(sets.data?.sets.map((o) => [codeOf(o), nameOf(o)]));
  const rows = [
    ["Base format", r.baseName],
    [
      "Sets",
      r.sets.length
        ? r.sets.map((code) => names.get(code) ?? code)
        : "All sets",
    ],
    [
      "Released",
      r.from || r.until
        ? [r.from || "Any", r.until || "Today"].join(" – ")
        : null,
    ],
    ["Rarity", r.rarities.join(", ")],
    ["Basic lands", r.basicLands ? "Always included" : "Follow set rules"],
    [
      "Excluded",
      [r.noUB && "Universes Beyond", r.noCommander && "Commander sets"]
        .filter(Boolean)
        .join(", "),
    ],
    ["Added", r.allow],
    ["Banned", r.bans],
  ] as const;
  return (
    <div className={s.details}>
      {rows.map(([key, value]) => {
        if (!value?.length) return null;
        const long =
          typeof value !== "string" &&
          (value.length > 3 || value.join(", ").length > 75);
        return (
          <div className={s.fact} key={key}>
            <span className={s.label}>{key}</span>
            {typeof value === "string" ? (
              value
            ) : long ? (
              <AnimatedDisclosure
                label={`${value.length} ${key === "Sets" ? "sets" : "cards"}`}
              >
                <div className={s.longList}>
                  {value.map((v) => (
                    <div key={v}>{v}</div>
                  ))}
                </div>
              </AnimatedDisclosure>
            ) : (
              value.join(", ")
            )}
          </div>
        );
      })}
      {history.length > 0 && (
        <div className={s.fact}>
          <span className={s.label}>History</span>
          {history.length === 1 ? (
            <span>
              v{history[0]!.version}
              {history[0]!.createdAt
                ? ` · ${shortDate(history[0]!.createdAt)}`
                : ""}
            </span>
          ) : (
            <AnimatedDisclosure
              label={
                <>
                  <span className={s.historyPill}>v{history[0]!.version}</span>
                  <span>{history.length} versions</span>
                </>
              }
            >
              <div className={s.historyList}>
                {history.map((rev) => {
                  const prev = byVersion.get(rev.version - 1);
                  const changes = prev ? diffFormatRevisions(prev, rev) : null;
                  return (
                    <div key={rev.version} className={s.historyEntry}>
                      <div className={s.historyHead}>
                        <span className={s.historyVersion}>v{rev.version}</span>
                        <span>
                          {rev.createdAt ? shortDate(rev.createdAt) : ""}
                        </span>
                      </div>
                      <div className={s.historyNote}>
                        {changes
                          ? changes.map((c) => c.text).join(" · ")
                          : "Initial version"}
                      </div>
                    </div>
                  );
                })}
              </div>
            </AnimatedDisclosure>
          )}
        </div>
      )}
    </div>
  );
}

function FormatDetailsDialog({
  pool,
  onClose,
  onUnlink,
  onOpenApi,
}: {
  pool: Pool;
  onClose: () => void;
  onUnlink: () => void;
  onOpenApi: () => void;
}) {
  const centerSlot = resolveFanSlots(pool.rules)[1];
  const backdropArtUrl = useSlotArtUrl(centerSlot);
  return (
    <SplitStageDialog
      open
      title={pool.name}
      backdropArtUrl={backdropArtUrl}
      className={s.detailsSplitDialog}
      onClose={onClose}
      showcase={
        <div className={s.stageShowcase}>
          <FormatFan rules={pool.rules} />
          <div className={s.stageCaption}>
            <span className={s.detailName}>{pool.name}</span>
            <span className={s.count}>
              {pool.count.toLocaleString()} cards <span>·</span>{" "}
              {pool.rules.sets.length
                ? `${pool.rules.sets.length} ${pool.rules.sets.length === 1 ? "set" : "sets"}`
                : "All sets"}
            </span>
            <span className={s.portraitLinks}>
              <FormatLinksRow
                rules={pool.rules}
                code={pool.code}
                onOpenApi={onOpenApi}
              />
            </span>
          </div>
        </div>
      }
    >
      <div className={s.stagePane}>
        <div className={s.stageHeader}>
          <h2 className={s.stageTitle}>Format details</h2>
          <FormatCode code={pool.code} />
        </div>
        <div className={s.stageBody}>
          <Summary pool={pool} />
        </div>
        <div className={s.stageFooter}>
          <ActionButton treatment="compact-form" onClick={onUnlink}>
            Unlink format
          </ActionButton>
        </div>
      </div>
    </SplitStageDialog>
  );
}
function FormatCode({ code }: { code: string }) {
  return (
    <div className={s.formatCode}>
      <CopyField label="Format code" value={code} />
    </div>
  );
}
type Choice = { id: string; name: string };
type FormatProps = {
  formats: readonly Choice[];
  baseId: string;
  value: string | null;
  onChange: (base: string, pool: Pool | null) => void;
};

export function OpenFormatSelector({
  formats,
  baseId,
  value,
  onChange,
  compact = false,
}: FormatProps & { compact?: boolean }) {
  const library = useSavedFormats(true);
  const pools = library.data?.pools ?? [];
  const saved = pools.find((p) => p.id === value);
  const linked = usePoolQuery(
    { action: "read", id: value },
    poolSchema,
    !!value && !saved,
  );
  const selected = saved ?? linked.data;
  const options: SelectOption[] = formatOptions(
    selected && !saved ? [selected, ...pools] : pools,
    formats,
  );
  const choose = (pool: Pool) => {
    const base = pool.rules.baseFormatId ?? baseId;
    if (!formats.some((f) => f.id === base)) {
      toast.error("Base format unavailable.");
      return;
    }
    onChange(base, pool);
  };
  return (
    <FormatSelector
      scope="constructed"
      formats={formats}
      value={value ?? baseId}
      {...(compact ? { size: "compact" as const } : {})}
      customOptions={options}
      onValueChange={(id) => {
        const pool =
          pools.find((p) => p.id === id) ??
          (selected?.id === id ? selected : null);
        if (pool) choose(pool);
        else onChange(id, null);
      }}
    />
  );
}

function LinkIcon() {
  return (
    <svg
      aria-hidden="true"
      width="1em"
      height="1em"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.5"
      strokeLinecap="round"
    >
      <path d="M9 15l6-6M10 7l3-3a5 5 0 0 1 7 7l-3 3M14 17l-3 3a5 5 0 0 1-7-7l3-3" />
    </svg>
  );
}

export function FormatsPage() {
  const base = useDeckFormats();
  const {
    hasNextPage,
    isFetchingNextPage,
    fetchNextPage,
    isFetchNextPageError,
  } = base;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError)
      void fetchNextPage();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage, isFetchNextPageError]);
  const formats = filterFormatsByScope(
    base.data?.pages.flatMap((p) => p.items) ?? [],
    "constructed",
  );
  const baseId = (formats.find((f) => f.name === "Commander") ?? formats[0])
    ?.id;
  const library = useSavedFormats(true);
  const [active, setActive] = useState<string>();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("all");
  const scroll = useRef<HTMLDivElement>(null);
  const [searchParams, setSearchParams] = useSearchParams();
  const saved = library.data?.pools.find((p) => p.code === active);
  const visible = (library.data?.pools ?? [])
    .filter(
      (p) =>
        (filter === "all" || !!p.owned === (filter === "mine")) &&
        [p.name, p.rules.baseName, p.code].some((str) =>
          str?.toLowerCase().includes(query.trim().toLowerCase()),
        ),
    )
    .sort((a, b) => a.name.localeCompare(b.name));
  const cache = useQueryClient();
  const api = usePoolApi();
  const [dialog, setDialog] = useState<
    "create" | "edit" | "link" | "view" | null
  >(null);
  const [apiPool, setApiPool] = useState<Pool | null>(null);
  const [confirming, setConfirming] = useState(false);
  useEffect(() => {
    if (!saved && (dialog === "view" || dialog === "edit")) {
      setConfirming(false);
      setDialog(null);
    }
  }, [saved, dialog]);
  const [linking, setLinking] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [code, setCode] = useState("");
  const [linkError, setLinkError] = useState("");
  const linkParam = searchParams.get("link");
  useEffect(() => {
    if (!linkParam) return;
    setCode(linkParam.trim().toUpperCase());
    setLinkError("");
    setDialog("link");
    const next = new URLSearchParams(searchParams);
    next.delete("link");
    setSearchParams(next, { replace: true });
  }, [linkParam, searchParams, setSearchParams]);
  async function linkFormat() {
    const value = code.trim().toUpperCase();
    if (linking || !value) return;
    setLinking(true);
    setLinkError("");
    try {
      if (!/^[A-F0-9]{8}-[A-F0-9]{4}$/.test(value)) {
        setLinkError("Check the format code.");
        return;
      }
      const pool = await api.call({ action: "read", id: value }, poolSchema);
      const existing = library.data?.pools.some((p) => p.code === pool.code);
      if (!pool.owned)
        await api.call({ action: "remember", id: pool.id }, z.object({}));
      await library.refetch();
      choose(pool);
      if (!existing && !pool.owned)
        toast.success(`${pool.name} linked.`, {
          id: "format-linked",
          duration: 1800,
        });
    } catch (e) {
      setLinkError(e instanceof Error ? e.message : "Couldn’t link format.");
    } finally {
      setLinking(false);
    }
  }
  const [hosting, setHosting] = useState<HostTableOverlayTarget | null>(null);
  const choose = (pool: Pool) => {
    setQuery("");
    setFilter("all");
    setActive(pool.code);
    setDialog(null);
  };
  const failed = library.isError || base.isError;
  return (
    <ObjectShelfLayout
      mode="open"
      label="Formats"
      searchLabel="Search formats"
      searchPlaceholder="Search formats…"
      searchValue={query}
      onSearchChange={setQuery}
      filterControl={
        <SelectMenu
          label="Ownership"
          variant="toolbar"
          value={filter}
          options={[
            { value: "all", label: "All formats" },
            { value: "mine", label: "Created by me" },
            { value: "shared", label: "Linked formats" },
          ]}
          onValueChange={setFilter}
        />
      }
      importLabel="Link format"
      importIcon={<LinkIcon />}
      importDisabled={!library.data}
      onImportClick={() => {
        setCode("");
        setLinkError("");
        setDialog("link");
      }}
      createLabel="Create format"
      createDisabled={!baseId}
      onCreateClick={() => {
        setActive(undefined);
        setDialog("create");
      }}
      scrollRef={scroll}
      listLabel="My formats"
      hasItems={visible.length > 0}
      items={visible.map((p, index) => (
        <ShelfTile
          key={p.id}
          index={index}
          title={p.name}
          titleEnd={
            !p.owned && (
              <span
                className={s.linkedIcon}
                role="img"
                aria-label="Linked format"
                title="Linked format"
              >
                <LinkIcon />
              </span>
            )
          }
          subtitle={[p.rules.baseName, p.count.toLocaleString() + " cards"]
            .filter(Boolean)
            .join(" · ")}
          actionLabel="Host"
          actionAriaLabel={"Host " + p.name}
          onAction={() =>
            setHosting({
              mode: "open",
              initialFormat: p.rules.baseName ?? null,
              initialPoolId: p.id,
            })
          }
          box={
            <button
              type="button"
              className={s.tileButton}
              aria-label={(p.owned ? "Edit " : "View ") + p.name}
              onClick={() => {
                toast.dismiss("format-linked");
                setActive(p.code);
                setDialog(p.owned ? "edit" : "view");
              }}
            >
              <Portrait tile rules={p.rules} count={p.count}>
                {null}
              </Portrait>
            </button>
          }
        />
      ))}
      empty={
        <StageEmpty>
          {failed ? (
            <EmptyState
              title="Couldn’t load formats"
              action={
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    void library.refetch();
                    void base.refetch();
                  }}
                >
                  Retry
                </ActionButton>
              }
            />
          ) : library.isPending ? (
            <EmblemLoader label="Loading formats" />
          ) : (
            <EmptyState
              title={
                query || filter !== "all"
                  ? "No matching formats"
                  : "No formats yet"
              }
              action={
                query || filter !== "all" ? (
                  <ActionButton
                    treatment="compact-form"
                    onClick={() => {
                      setQuery("");
                      setFilter("all");
                    }}
                  >
                    Clear filters
                  </ActionButton>
                ) : (
                  <ActionButton
                    treatment="compact-form"
                    disabled={!baseId}
                    onClick={() => {
                      setActive(undefined);
                      setDialog("create");
                    }}
                  >
                    Create format
                  </ActionButton>
                )
              }
            />
          )}
        </StageEmpty>
      }
    >
      {dialog === "view" && saved && (
        <FormatDetailsDialog
          pool={saved}
          onClose={() => setDialog(null)}
          onUnlink={() => setConfirming(true)}
          onOpenApi={() => setApiPool(saved)}
        />
      )}
      {(dialog === "create" || (dialog === "edit" && saved?.owned)) && (
        <Editor
          remove={dialog === "edit" ? () => setConfirming(true) : undefined}
          openApi={
            dialog === "edit" && saved ? () => setApiPool(saved) : undefined
          }
          formats={formats}
          initial={
            dialog === "edit" && saved
              ? saved
              : { rules: { ...empty, baseFormatId: baseId } }
          }
          close={() => setDialog(null)}
          saved={(p) => {
            void cache.invalidateQueries({
              queryKey: ["card-pools", api.key, { action: "list" }],
            });
            choose(p);
          }}
        />
      )}
      <HostTableOverlay target={hosting} onClose={() => setHosting(null)} />
      <FormatApiDialog
        open={Boolean(apiPool)}
        pool={apiPool}
        onClose={() => setApiPool(null)}
      />
      {confirming && saved && (
        <ConfirmationDialog
          open
          appearance="lobby"
          tone="danger"
          title={saved.owned ? "Remove format?" : "Unlink format?"}
          description={
            saved.owned
              ? `Remove ${saved.name} for everyone? Existing decks and events keep their rules.`
              : `Unlink ${saved.name} from your account? Your decks and events keep their rules.`
          }
          cancelLabel="Cancel"
          confirmLabel={saved.owned ? "Remove" : "Unlink"}
          pending={removing}
          onCancel={() => setConfirming(false)}
          onConfirm={async () => {
            if (removing) return;
            setRemoving(true);
            try {
              await api.call({ action: "archive", id: saved.id }, z.object({}));
              void cache.invalidateQueries({
                queryKey: ["card-pools", api.key, { action: "list" }],
              });

              setConfirming(false);
              setDialog(null);
            } catch {
              toast.error(
                saved.owned
                  ? "Couldn’t remove format."
                  : "Couldn’t unlink format.",
              );
            } finally {
              setRemoving(false);
            }
          }}
        />
      )}
      {dialog === "link" && (
        <Dialog
          open
          title="Link format"
          size="compact"
          className={dialogs.link}
          busy={linking}
          onClose={() => setDialog(null)}
          actions={
            <ActionButton
              treatment="form"
              emphasis="primary"
              className={dialogs.linkAction}
              pending={linking}
              disabled={!code.trim()}
              onClick={linkFormat}
            >
              Link format
            </ActionButton>
          }
        >
          <TextField
            label="Format code"
            hideLabel
            placeholder="Format code"
            value={code}
            autoFocus
            autoComplete="off"
            spellCheck={false}
            disabled={linking}
            error={linkError}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void linkFormat();
              }
            }}
            onValueChange={(v) => {
              setCode(v);
              setLinkError("");
            }}
          />
        </Dialog>
      )}
    </ObjectShelfLayout>
  );
}

function Editor({
  remove,
  openApi,
  formats,
  initial,
  close,
  saved,
}: {
  formats: readonly Choice[];

  remove: (() => void) | undefined;
  openApi: (() => void) | undefined;
  initial: Partial<Pool>;
  close: () => void;
  saved: (pool: Pool) => void;
}) {
  const api = usePoolApi();

  // A background refresh must never rebase an unsaved draft onto a newer revision.
  const [replaceId] = useState(initial.id);
  const [name, setName] = useState(initial.name ?? "");
  const [draft, setDraft] = useState(initial.rules ?? empty);
  const catalog = useSets();
  const [tab, setTab] = useState<"sets" | "rules" | "cards">("sets");
  const [query, setQuery] = useState("");
  const options = catalog.data?.sets ?? [];
  const matches = options.filter((o) =>
    o.toLowerCase().includes(query.trim().toLowerCase()),
  );
  const chosen = new Set(draft.sets);
  const visible = [
    ...matches.filter((o) => chosen.has(codeOf(o))),
    ...matches.filter((o) => !chosen.has(codeOf(o))),
  ];
  const [card, setCard] = useState("");
  const [busy, setBusy] = useState(false);
  const rules = {
    ...draft,
    baseName: formats.find((f) => f.id === draft.baseFormatId)?.name ?? "",
  };
  const names = card
    .split("\n")
    .map((n) => n.trim())
    .filter(Boolean);
  const assign = (target: "allow" | "bans") => {
    const additions = new Map(names.map((n) => [n.toLowerCase(), n]));
    const remove = (list: string[]) =>
      list.filter((n) => !additions.has(n.toLowerCase()));
    const next = {
      ...draft,
      allow: remove(draft.allow),
      bans: remove(draft.bans),
    };
    next[target].push(...additions.values());
    setDraft(next);
    setCard("");
  };
  const key = JSON.stringify(rules);
  const [ready, setReady] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setReady(key), 400);
    return () => clearTimeout(timer);
  }, [key]);
  const preview = usePoolQuery(
    { action: "preview", rules },
    z.object({ count: z.number() }),
    key === ready,
  );
  useEffect(() => {
    if (preview.error) {
      toast.error(preview.error.message, { id: "format-preview-error" });
    }
  }, [preview.error]);
  const save = async () => {
    setBusy(true);
    try {
      saved(
        await api.call({ action: "save", rules, name, replaceId }, poolSchema),
      );
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Couldn’t save format.");
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      chrome="bare"
      title={initial.id ? "Edit format" : "New format"}
      size="wide"
      className={dialogs.editor}
      busy={busy}
      onClose={close}
    >
      <div className={dialogs.split}>
        <div className={dialogs.showcase}>
          <Portrait
            rules={rules}
            count={ready === key ? preview.data?.count : undefined}
            links={
              <FormatLinksRow
                rules={rules}
                code={initial.code}
                onOpenApi={openApi}
              />
            }
          >
            <label className={s.editName}>
              <input
                aria-label="Format name"
                maxLength={60}
                placeholder="Name your format"
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
              <Pencil size={15} />
            </label>
          </Portrait>
        </div>
        <div className={dialogs.controls}>
          <div className={dialogs.head}>
            {/* The dialog already carries this name for assistive technology. */}
            <div className={dialogs.title} aria-hidden="true">
              {initial.id ? "Edit format" : "New format"}
            </div>
            {initial.code && <FormatCode code={initial.code} />}
          </div>
          <div className={dialogs.field}>
            Base format
            <FormatSelector
              formats={formats}
              scope="constructed"
              value={draft.baseFormatId ?? ""}
              onValueChange={(baseFormatId) =>
                setDraft({ ...draft, baseFormatId })
              }
            />
          </div>
          <TabBar
            label="Format settings"
            value={tab}
            onValueChange={setTab}
            tabs={[
              {
                value: "sets",
                label: "Sets",
              },
              { value: "rules", label: "Rules" },
              {
                value: "cards",
                label: "Exceptions",
                count: rules.allow.length + rules.bans.length || undefined,
              },
            ]}
          />
          <div className={dialogs.panel}>
            {tab === "sets" && (
              <>
                <TextField
                  type="search"
                  label="Search sets"
                  hideLabel
                  placeholder="Search sets"
                  value={query}
                  onValueChange={setQuery}
                />
                <div className={s.list} key={query}>
                  {!query && (
                    <button
                      className={s.item}
                      aria-pressed={!chosen.size}
                      onClick={() => setDraft({ ...draft, sets: [] })}
                    >
                      <Globe size={19} />
                      <span className={s.grow}>All sets</span>
                      {!chosen.size && <Check size={15} />}
                    </button>
                  )}
                  {catalog.isError ? (
                    <ActionButton onClick={() => void catalog.refetch()}>
                      Retry
                    </ActionButton>
                  ) : catalog.isPending ? (
                    "Loading…"
                  ) : !matches.length ? (
                    "No sets found"
                  ) : (
                    visible.map((o) => {
                      const code = codeOf(o);
                      const checked = chosen.has(code);
                      return (
                        <button
                          className={s.item}
                          key={code}
                          aria-pressed={checked}
                          onClick={() =>
                            setDraft({
                              ...draft,
                              sets: checked
                                ? draft.sets.filter((v) => v !== code)
                                : [...draft.sets, code],
                            })
                          }
                        >
                          <SetBadge setCode={code} />
                          <span className={s.grow}>{nameOf(o)}</span>
                          <small className={s.hint}>{code}</small>
                          {checked ? <Check size={15} /> : <Plus size={15} />}
                        </button>
                      );
                    })
                  )}
                </div>
              </>
            )}
            {tab === "rules" && (
              <>
                <div className={dialogs.pair}>
                  {(["from", "until"] as const).map((k) => (
                    <label className={dialogs.field} key={k}>
                      {k === "from" ? "From" : "Through"}
                      <input
                        type="date"
                        className={dialogs.dateInput}
                        value={draft[k]}
                        onChange={(e) =>
                          setDraft({ ...draft, [k]: e.target.value })
                        }
                      />
                    </label>
                  ))}
                </div>
                <div className={dialogs.field}>
                  {draft.rarities.length ? "Rarity" : "All rarities"}
                  <div className={dialogs.rarities}>
                    {["common", "uncommon", "rare", "mythic"].map((r) => (
                      <button
                        className={dialogs.rarity}
                        key={r}
                        aria-pressed={draft.rarities.includes(r)}
                        onClick={() =>
                          setDraft({
                            ...draft,
                            rarities: draft.rarities.includes(r)
                              ? draft.rarities.filter((v) => v !== r)
                              : [...draft.rarities, r],
                          })
                        }
                      >
                        {r}
                      </button>
                    ))}
                  </div>
                </div>
                {(["basicLands", "noUB"] as const).map((k) => {
                  const label =
                    k === "noUB"
                      ? "Universes Beyond"
                      : "Always include basic lands";
                  return (
                    <div className={s.line} key={k}>
                      {label}
                      <SettingSwitch
                        label={label}
                        checked={
                          k === "basicLands" ? !!draft.basicLands : !draft.noUB
                        }
                        onCheckedChange={(v) =>
                          setDraft({
                            ...draft,
                            [k]: k === "basicLands" ? v : !v,
                          })
                        }
                      />
                    </div>
                  );
                })}
              </>
            )}
            {tab === "cards" && (
              <>
                <TextField
                  label="Card name"
                  hideLabel
                  placeholder={names.length > 1 ? "" : "Card name"}
                  value={
                    names.length > 1 ? names.length + " pasted cards" : card
                  }
                  onValueChange={setCard}
                  onPaste={(e) => {
                    const value = e.clipboardData.getData("text");
                    if (value.includes("\n")) {
                      e.preventDefault();
                      setCard(value);
                    }
                  }}
                  type="search"
                />
                <div className={dialogs.pair}>
                  {(["allow", "bans"] as const).map((k) => (
                    <ActionButton
                      key={k}
                      treatment="compact-form"
                      disabled={!names.length}
                      onClick={() => assign(k)}
                    >
                      {k === "allow" ? "Include" : "Ban"}
                    </ActionButton>
                  ))}
                </div>
                <div className={s.exceptions}>
                  {(["allow", "bans"] as const).map((k) =>
                    draft[k].map((n, i) => (
                      <div className={s.line} key={k + i}>
                        <span className={s.grow}>{n}</span>
                        <span className={k === "allow" ? s.hint : s.error}>
                          {k === "allow" ? "Included" : "Banned"}
                        </span>
                        <ActionButton
                          treatment="compact-form"
                          aria-label={"Remove " + n}
                          icon={<X size={13} />}
                          onClick={() =>
                            setDraft({
                              ...draft,
                              [k]: draft[k].filter((_, idx) => i !== idx),
                            })
                          }
                        />
                      </div>
                    )),
                  )}
                </div>
              </>
            )}
          </div>
          <div className={`${stage.actions} ${dialogs.actions}`}>
            <ActionButton
              treatment="form"
              disabled={busy}
              onClick={remove ?? close}
            >
              {remove ? "Remove format" : "Cancel"}
            </ActionButton>
            {names.length > 0 && tab !== "cards" && (
              <ActionButton treatment="form" onClick={() => setTab("cards")}>
                Finish exceptions
              </ActionButton>
            )}
            {!preview.error &&
              !names.length &&
              (!name.trim() || preview.data?.count === 0) && (
                <span className={dialogs.status}>
                  {!name.trim()
                    ? "Enter a format name"
                    : "No cards match these rules"}
                </span>
              )}
            <ActionButton
              treatment="form"
              emphasis="primary"
              className={dialogs.save}
              pending={busy}
              disabled={
                !!names.length ||
                !name.trim() ||
                !preview.data?.count ||
                key !== ready
              }
              onClick={save}
            >
              Save format
            </ActionButton>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
