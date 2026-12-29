import { CopyField } from "../../components/CopyField";
import { useEffect, useState } from "react";
import { z } from "zod";
import { useQueryClient } from "@tanstack/react-query";
import {
  ConfirmationDialog,
  ActionButton,
  ActionMenu,
  TabBar,
  Dialog,
  SettingSwitch,
  TextField,
  toast,
} from "@spellwake/ui";
import {
  EllipsisVertical,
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
import { useSetShowcaseArt } from "../packs/pack-assets";
import { useAllSets } from "../../market/connected-supply";
import { FormatSelector } from "../../components/FormatSelector";
import { type SelectOption } from "@spellwake/ui";
import { SetBadge } from "../../components/SetBadge";
import * as s from "./pools.css";
export { useOutsidePool } from "./pool-data";

function Browse({ pool }: { pool: Pool }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [offset, setOffset] = useState(0);
  const result = usePoolQuery(
    { action: "browse", id: pool.id, query, offset },
    z.object({ names: z.array(z.string()) }),
    open,
  );
  const names = result.data?.names ?? [];
  return (
    <>
      <ActionButton treatment="compact-form" onClick={() => setOpen(true)}>
        {pool.count.toLocaleString()} cards
      </ActionButton>
      {open && (
        <Dialog
          open
          title={pool.name}

          onClose={() => setOpen(false)}
          actions={
            <div className={s.row}>
              <ActionButton
                disabled={!offset}
                onClick={() => setOffset(offset - 50)}
              >
                Previous
              </ActionButton>
              {names.length > 0 && (
                <span>
                  {offset + 1}–{offset + Math.min(names.length, 50)}
                </span>
              )}
              <ActionButton
                disabled={names.length <= 50}
                onClick={() => setOffset(offset + 50)}
              >
                Next
              </ActionButton>
            </div>
          }
        >
          <div className={s.stack}>
            <TextField
              type="search"
              label="Filter cards"
              hideLabel
              placeholder="Search cards"
              value={query}
              onValueChange={(v) => {
                setQuery(v);
                setOffset(0);
              }}
            />
            <div className={s.results} key={offset + query}>
              {result.isError
                ? "Couldn’t load cards."
                : result.isPending
                  ? "Loading cards…"
                  : names.length === 0
                    ? "No matching cards."
                    : names.slice(0, 50).map((name) => (
                        <div className={s.line} key={name}>
                          {name}
                        </div>
                      ))}
            </div>
          </div>
        </Dialog>
      )}
    </>
  );
}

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
function SetArt({ code, className }: { code: string; className: string }) {
  const catalog = useAllSets();
  const keyArt = catalog.data?.pages
    .find((page) => page.items.some((set) => set.code?.toUpperCase() === code))
    ?.items.find((set) => set.code?.toUpperCase() === code)?.keyArtUrl;
  const [failed, setFailed] = useState("");
  const primary = keyArt && keyArt !== failed ? keyArt : null;
  const showcase = useSetShowcaseArt(
    code,
    !!code && !primary && !catalog.isPending && !catalog.hasNextPage,
  );
  const url = primary ?? showcase.artUrl;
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
function Portrait({
  rules,
  count,
  children,
}: {
  rules: Rules;
  count: number | undefined;
  children: React.ReactNode;
}) {
  const codes = rules.sets.length ? rules.sets.slice(-3) : [""];

  return (
    <section className={s.portrait}>
      <SetArt code={codes.at(-1) ?? ""} className={s.sky} />
      <div className={s.fan} aria-hidden="true">
        {codes.map((code, i) => {
          const n = i - (codes.length - 1) / 2;
          return (
            <div
              key={code}
              className={s.card}
              style={{
                zIndex: 3 - Math.ceil(Math.abs(n)),
                transform: `translate(${n * 62}%,${Math.abs(n) * 9}%) rotate(${n * 14}deg)`,
              }}
            >
              <SetArt code={code} className={s.crop} />
              <div className={s.seal}>
                {code ? (
                  <SetBadge setCode={code} />
                ) : (
                  <img alt="" src={import.meta.env.BASE_URL + "logo.svg"} />
                )}
              </div>
              {n === 0 && <span className={s.cardCode}>{code || "✦"}</span>}
            </div>
          );
        })}
      </div>
      <div className={s.caption}>
        {children}
        <div className={s.count} aria-live="polite">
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
        </div>
      </div>
    </section>
  );
}
function Summary({ pool }: { pool: Pool }) {
  const { rules: r } = pool;
  const sets = useSets();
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
            <span className={s.hint}>{key}</span>
            {typeof value === "string" ? (
              value
            ) : long ? (
              <details>
                <summary className={s.expand}>
                  {value.length} {key === "Sets" ? "sets" : "cards"}
                </summary>
                <div className={s.longList}>
                  {value.map((v) => (
                    <div key={v}>{v}</div>
                  ))}
                </div>
              </details>
            ) : (
              value.join(", ")
            )}
          </div>
        );
      })}
    </div>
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

function useOpenFormat(
  { formats, baseId, value, onChange }: FormatProps,
  enabled = true,
) {
  const library = useSavedFormats(enabled);
  const pools = library.data?.pools ?? [];
  const saved = pools.find((p) => p.id === value);
  const linked = usePoolQuery(
    { action: "read", id: value },
    poolSchema,
    enabled && !!value && !saved,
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
    return true;
  };
  return {
    saved,
    choose,
    selector: (compact: boolean) => (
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
    ),
  };
}

export function OpenFormatSelector(props: FormatProps) {
  return useOpenFormat(props).selector(false);
}

export function useDeckFormatControl(props: FormatProps, enabled: boolean) {
  const { formats, baseId, onChange } = props;
  const {
    saved,
    selector,
    choose: selectFormat,
  } = useOpenFormat(props, enabled);
  const cache = useQueryClient();
  const api = usePoolApi();
  const [dialog, setDialog] = useState<
    "create" | "edit" | "import" | "remove" | null
  >(null);
  const [remembering, setRemembering] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [code, setCode] = useState("");
  const [lookup, setLookup] = useState("");
  const imported = usePoolQuery(
    { action: "read", id: lookup },
    poolSchema,
    !!lookup,
  );
  const choose = (pool: Pool) => {
    if (selectFormat(pool)) setDialog(null);
  };
  return {
    field: (
      <div className={s.selector}>
        {selector(true)}
        <ActionMenu
          label="Format actions"
          trigger={
            <button
              type="button"
              className={s.icon}
              aria-label="Format actions"
              title="Format actions"
            >
              <EllipsisVertical size={17} />
            </button>
          }
          commands={[
            ...(saved?.owned ? [{ id: "edit", label: "Edit format" }] : []),
            { id: "create", label: "Create format" },
            { id: "import", label: "Use a format code" },
            ...(saved ? [{ id: "remove", label: "Remove format" }] : []),
          ]}
          onCommand={(id) => {
            setCode("");
            setLookup("");
            if (
              id === "create" ||
              id === "edit" ||
              id === "import" ||
              id === "remove"
            )
              setDialog(id);
          }}
        />
      </div>
    ),
    dialogs: dialog && (
      <>
        {(dialog === "create" || dialog === "edit") && (
          <Editor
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
        {dialog === "remove" && saved && (
          <ConfirmationDialog
            open
            appearance="lobby"
            tone="danger"
            title="Remove format?"
            description={`Remove ${saved.name} from your formats? Existing events keep their rules.`}
            cancelLabel="Cancel"
            confirmLabel="Remove"
            pending={removing}
            onCancel={() => setDialog(null)}
            onConfirm={async () => {
              if (removing) return;
              setRemoving(true);
              try {
                await api.call(
                  { action: "archive", id: saved.id },
                  z.object({}),
                );
                void cache.invalidateQueries({
                  queryKey: ["card-pools", api.key, { action: "list" }],
                });
                onChange(baseId, null);
                setDialog(null);
              } catch {
                toast.error("Couldn’t remove format.");
              } finally {
                setRemoving(false);
              }
            }}
          />
        )}
        {dialog === "import" && (
          <Dialog
            open
            title="Use a format code"
            busy={remembering}
            onClose={() => setDialog(null)}
            actions={
              <ActionButton
                emphasis="primary"
                treatment="form"
                disabled={!code.trim()}
                pending={remembering || imported.isFetching}
                onClick={async () => {
                  const pool = imported.data;
                  if (!pool) {
                    setLookup(code.trim());
                    void (lookup && imported.refetch());
                    return;
                  }
                  setRemembering(true);
                  try {
                    await api.call(
                      { action: "remember", id: pool.id },
                      z.object({}),
                    );
                    await cache.invalidateQueries({
                      queryKey: ["card-pools", api.key, { action: "list" }],
                    });
                    choose(pool);
                  } catch (e) {
                    toast.error(
                      e instanceof Error ? e.message : "Couldn’t save format.",
                    );
                  } finally {
                    setRemembering(false);
                  }
                }}
              >
                {imported.data ? "Use format" : "Preview"}
              </ActionButton>
            }
          >
            <div className={s.stack}>
              <TextField
                label="Format code"
                value={code}
                placeholder="Paste a shared code"
                disabled={remembering}
                onValueChange={(v) => {
                  setCode(v);
                  setLookup("");
                }}
              />
              {lookup && imported.isError && (
                <span role="alert">
                  {imported.error?.message ?? "Couldn’t load format."}
                </span>
              )}
              {lookup && imported.data && (
                <>
                  <div className={s.row}>
                    <strong className={s.grow}>{imported.data.name}</strong>
                    <Browse pool={imported.data} />
                  </div>
                  <Summary pool={imported.data} />
                </>
              )}
            </div>
          </Dialog>
        )}
      </>
    ),
  };
}

function Editor({
  formats,
  initial,
  close,
  saved,
}: {
  formats: readonly Choice[];

  initial: Partial<Pool>;
  close: () => void;
  saved: (pool: Pool) => void;
}) {
  const api = usePoolApi();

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
  const [error, setError] = useState("");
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
  useEffect(() => setError(""), [key, name]);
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
  const save = async () => {
    setBusy(true);
    setError("");
    try {
      saved(
        await api.call(
          { action: "save", rules, name, replaceId: initial.id },
          poolSchema,
        ),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : "Couldn’t save format.");
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      title={initial.id ? "Edit format" : "New format"}
      headerEnd={initial.code && <FormatCode code={initial.code} />}
      size="wide"
      className={s.dialog}
      busy={busy}
      onClose={close}
      actions={
        <div className={s.footer}>
          <ActionButton
            treatment="compact-form"
            disabled={busy}
            onClick={close}
          >
            Cancel
          </ActionButton>
          {names.length > 0 && tab !== "cards" && (
            <ActionButton onClick={() => setTab("cards")}>
              Finish exceptions
            </ActionButton>
          )}
          {(error || preview.error) && (
            <span role="alert" className={s.error}>
              {error || preview.error?.message}
            </span>
          )}
          <ActionButton
            treatment="form"
            emphasis="primary"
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
      }
    >
      <div className={s.split}>
        <Portrait
          rules={rules}
          count={ready === key ? preview.data?.count : undefined}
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
        <div className={s.settings}>
          <div className={s.field}>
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
                count: draft.sets.length || undefined,
              },
              { value: "rules", label: "Rules" },
              {
                value: "cards",
                label: "Exceptions",
                count: rules.allow.length + rules.bans.length || undefined,
              },
            ]}
          />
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
              <div className={s.pair}>
                {(["from", "until"] as const).map((k) => (
                  <label className={s.field} key={k}>
                    {k === "from" ? "From" : "Through"}
                    <input
                      type="date"
                      className={s.input}
                      value={draft[k]}
                      onChange={(e) =>
                        setDraft({ ...draft, [k]: e.target.value })
                      }
                    />
                  </label>
                ))}
              </div>
              <div className={s.field}>
                Rarity
                <div className={s.row}>
                  {["common", "uncommon", "rare", "mythic"].map((r) => (
                    <button
                      className={s.rarity}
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
                        setDraft({ ...draft, [k]: k === "basicLands" ? v : !v })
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
                value={names.length > 1 ? names.length + " pasted cards" : card}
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
              <div className={s.pair}>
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
      </div>
    </Dialog>
  );
}
