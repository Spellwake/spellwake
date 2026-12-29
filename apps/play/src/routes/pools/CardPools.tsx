import { useEffect, useState } from "react";
import { z } from "zod";
import { useQueryClient } from "@tanstack/react-query";
import {
  ActionButton,
  TabBar,
  Dialog,
  SettingSwitch,
  TextField,
  toast,
} from "@spellwake/ui";
import {
  Copy,
  Layers,
  Plus,
  Check,
  Globe,
  X,
  Pencil,
  Trash2,
} from "@spellwake/ui/icons";
import {
  type Rules,
  empty,
  poolSchema,
  usePoolApi,
  usePoolQuery,
  type Pool,
} from "./pool-data";
import { SetBadge } from "../../components/SetBadge";
import * as s from "./pools.css";
export { useEligibleDecks, useOutsidePool } from "./pool-data";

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
        Browse cards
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
              placeholder="Search this pool"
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

const paintings = [
  "windswept-castle",
  "twilight-in-the-wilderness",
  "rocky-mountains-landers-peak",
  "water-lily-pond",
  "mount-vesuvius-at-midnight",
  "under-the-wave-off-kanagawa",
  "landscape-with-castle-and-shepherds",
];
function art(code: string) {
  const hash = Array.from(code).reduce((n, c) => n * 31 + c.charCodeAt(0), 0);
  return `url("${import.meta.env.BASE_URL}playmats/${paintings[hash % paintings.length]}.webp")`;
}
function useSets() {
  return usePoolQuery(
    { action: "sets" },
    z.object({ sets: z.array(z.string()) }),
    true,
  );
}
const codeOf = (option: string) => option.split(" · ")[0] ?? option;
const nameOf = (option: string) =>
  option.split(" · ").slice(1).join(" · ") || option;
function Portrait({
  rules,
  name,
  count,
  children,
}: {
  rules: Rules;
  name: string;
  count: number | undefined;
  children?: React.ReactNode;
}) {
  const codes = rules.sets.length ? rules.sets.slice(-3) : [""];
  const background = art(codes.at(-1) ?? "");
  return (
    <section className={s.portrait}>
      <div className={s.sky} style={{ backgroundImage: background }} />
      <div className={s.fan} aria-hidden="true">
        {codes.map((code, i) => {
          const n = i - (codes.length - 1) / 2;
          return (
            <div
              key={code}
              className={s.card}
              style={{
                backgroundImage: art(code),
                zIndex: 3 - Math.ceil(Math.abs(n)),
                transform: `translate(${n * 62}%,${Math.abs(n) * 9}%) rotate(${n * 14}deg)`,
              }}
            >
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
        {children || <h3 className={s.name}>{name}</h3>}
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
  const entries = [
    [
      "Released",
      [r.from || "Any", r.until || "Today"].join(" – "),
      !!(r.from || r.until),
    ],
    ["Rarity", r.rarities.join(", "), !!r.rarities.length],
    [
      "Excluded",
      [r.noUB && "Universes Beyond", r.noCommander && "Commander sets"]
        .filter(Boolean)
        .join(", "),
      r.noUB || r.noCommander,
    ],
    ["Added", r.allow.join(", "), !!r.allow.length],
    ["Banned", r.bans.join(", "), !!r.bans.length],
  ] as const;
  return (
    <div className={s.details}>
      <div className={s.row}>
        {r.sets.length ? (
          r.sets.map((c) => (
            <div key={c} className={s.setLabel}>
              <SetBadge setCode={c} />
              {nameOf(sets.data?.sets.find((o) => codeOf(o) === c) ?? c)}
            </div>
          ))
        ) : (
          <div className={s.setLabel}>
            <Globe size={18} />
            All sets
          </div>
        )}
      </div>
      {entries.map(
        ([k, v, visible]) =>
          visible && (
            <div className={s.fact} key={k}>
              <span className={s.hint}>{k}</span>
              <span>{v}</span>
            </div>
          ),
      )}
    </div>
  );
}
function Share({ pool }: { pool: Pool }) {
  return (
    <ActionButton
      treatment="compact-form"
      icon={<Copy size={14} />}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(pool.id);
          toast.success("Pool code copied.");
        } catch {
          window.prompt("Copy pool code", pool.id);
        }
      }}
    >
      Copy code
    </ActionButton>
  );
}
export function PoolDetails({ id }: { id: string }) {
  const [open, setOpen] = useState(false);
  const { data, isError } = usePoolQuery(
    { action: "read", id },
    poolSchema,
    true,
  );
  return (
    <>
      <ActionButton
        treatment="compact-form"
        icon={<Layers size={14} />}
        onClick={() => setOpen(true)}
      >
        <span className={s.inline}>{data?.name ?? "Custom pool"}</span>
      </ActionButton>
      {open && (
        <Dialog
          open
          title="Event card pool"
          size="wide"
          className={s.dialog}
          onClose={() => setOpen(false)}
          actions={
            data && (
              <>
                <Share pool={data} />
                <Browse pool={data} />
              </>
            )
          }
        >
          {data ? (
            <div className={s.split}>
              <Portrait {...data} />
              <Summary pool={data} />
            </div>
          ) : isError ? (
            "Couldn’t load pool."
          ) : (
            "Loading…"
          )}
        </Dialog>
      )}
    </>
  );
}
type Selection = {
  value: string | null;
  onChange: (id: string | null) => void;
  compact?: boolean;
};
export function PoolPicker({ value, onChange, compact }: Selection) {
  const [open, setOpen] = useState(false);
  const pool = usePoolQuery({ action: "read", id: value }, poolSchema, !!value);
  return (
    <>
      <div className={compact ? s.row : s.host}>
        {!compact && <span className={s.hint}>Card pool</span>}
        <ActionButton
          treatment="compact-form"
          icon={<Layers size={15} />}
          onClick={() => setOpen(true)}
          aria-label="Card pools"
        >
          <span className={s.inline}>
            {value
              ? (pool.data?.name ?? "Custom pool")
              : compact
                ? "Card pools"
                : "Format default"}
          </span>
        </ActionButton>
      </div>
      {open && (
        <Library
          value={value}
          close={() => setOpen(false)}
          onChange={(id) => {
            onChange(id);
            setOpen(false);
          }}
        />
      )}
    </>
  );
}
function Library({
  value,
  onChange,
  close,
}: Selection & { close: () => void }) {
  const api = usePoolApi();
  const cache = useQueryClient();
  const library = usePoolQuery(
    { action: "list" },
    z.object({ pools: z.array(poolSchema) }),
    true,
  );
  const [code, setCode] = useState("");
  const [choice, setSelected] = useState(value);
  const [lookup, setLookup] = useState(false);
  const selected = choice ?? library.data?.pools[0]?.id ?? null;
  const [edit, setEdit] = useState<Partial<Pool> | null>(null);
  const shared = usePoolQuery(
    { action: "read", id: selected },
    poolSchema,
    !!selected,
  );
  const refresh = () =>
    cache.invalidateQueries({
      queryKey: ["card-pools", api.key, { action: "list" }],
    });
  const active =
    shared.data ?? library.data?.pools.find((p) => p.id === selected);
  if (edit)
    return (
      <Editor
        initial={edit}
        close={() => setEdit(null)}
        saved={(pool) => {
          void refresh();
          onChange(pool.id);
        }}
      />
    );
  if (!selected && !lookup && !value) {
    return (
      <Dialog open onClose={close} title="Card pools">
        {library.isPending ? (
          "Loading…"
        ) : (
          <div className={s.stack}>
            {library.isError && (
              <span role="alert">Couldn’t load saved pools.</span>
            )}
            <ActionButton
              treatment="form"
              emphasis="primary"
              icon={<Plus size={15} />}
              onClick={() => setEdit({})}
            >
              New pool
            </ActionButton>
            <ActionButton treatment="form" onClick={() => setLookup(true)}>
              Enter code
            </ActionButton>
          </div>
        )}
      </Dialog>
    );
  }
  return (
    <Dialog
      open
      onClose={close}
      title="Card pools"
      size="wide"
      className={s.dialog}
      actions={
        <div className={s.footer}>
          <ActionButton
            treatment="compact-form"
            onClick={() => setLookup(!lookup)}
          >
            {lookup ? "My pools" : "Enter code"}
          </ActionButton>
          <div className={s.row}>
            {value && (
              <ActionButton
                treatment="compact-form"
                onClick={() => onChange(null)}
              >
                Clear
              </ActionButton>
            )}
            <ActionButton
              treatment="form"
              emphasis="primary"
              disabled={!active}
              onClick={() => active && onChange(active.id)}
            >
              Use pool
            </ActionButton>
          </div>
        </div>
      }
    >
      <div className={s.split}>
        {active ? (
          <div className={s.inspector}>
            <Portrait {...active} />
            <Summary pool={active} />
            <div className={s.row}>
              <Browse key={active.id} pool={active} />
              <Share pool={active} />
            </div>
          </div>
        ) : (
          <Portrait rules={empty} name="Shared pool" count={undefined} />
        )}
        <div className={s.stack}>
          {lookup ? (
            <>
              <TextField
                label="Pool code"
                placeholder="Paste code"
                value={code}
                onValueChange={setCode}
              />
              <ActionButton
                disabled={!code.trim()}
                onClick={() => setSelected(code.trim())}
              >
                Look up
              </ActionButton>
            </>
          ) : (
            <>
              <ActionButton
                treatment="form"
                icon={<Plus size={15} />}
                onClick={() => setEdit({})}
              >
                New pool
              </ActionButton>
              {library.isError && (
                <span role="alert">Couldn’t load pools.</span>
              )}
              <div className={s.shelf}>
                {library.data?.pools.map((p) => (
                  <button
                    key={p.id}
                    className={s.item}
                    aria-pressed={selected === p.id}
                    onClick={() => setSelected(p.id)}
                  >
                    <span
                      className={s.thumb}
                      style={{
                        backgroundImage: art(p.rules.sets.at(-1) ?? ""),
                      }}
                    />
                    <span className={s.grow}>
                      {p.name}
                      <small className={s.sub}>
                        {p.count.toLocaleString()} cards
                      </small>
                    </span>
                    {selected === p.id && <Check size={15} />}
                  </button>
                ))}
              </div>
            </>
          )}
          {shared.isError && (
            <span role="alert" className={s.error}>
              Invalid pool code
            </span>
          )}
          {active && (
            <div className={s.row}>
              <ActionButton
                treatment="compact-form"
                icon={<Pencil size={14} />}
                onClick={() =>
                  setEdit({
                    ...active,
                    name: (active.name + " copy").slice(0, 60),
                  })
                }
              >
                Edit a copy
              </ActionButton>
              {library.data?.pools.some((p) => p.id === selected) && (
                <ActionButton
                  treatment="compact-form"
                  icon={<Trash2 size={14} />}
                  onClick={async () => {
                    try {
                      await api.call(
                        { action: "archive", id: selected },
                        z.object({}),
                      );
                      setSelected(null);
                      await refresh();
                    } catch {
                      toast.error("Couldn’t archive pool.");
                    }
                  }}
                >
                  Archive
                </ActionButton>
              )}
            </div>
          )}
        </div>
      </div>
    </Dialog>
  );
}
function Editor({
  initial,
  close,
  saved,
}: {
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
  const rules = draft;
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
      saved(await api.call({ action: "save", rules, name }, poolSchema));
    } catch (e) {
      setError(e instanceof Error ? e.message : "Couldn’t save pool.");
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      title={initial.id ? "Edit a copy" : "New card pool"}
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
            Back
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
            Save and use
          </ActionButton>
        </div>
      }
    >
      <div className={s.split}>
        <Portrait
          name={name}
          rules={rules}
          count={ready === key ? preview.data?.count : undefined}
        >
          <label className={s.editName}>
            <input
              aria-label="Pool name"
              maxLength={60}
              placeholder="Name your pool"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            <Pencil size={15} />
          </label>
        </Portrait>
        <div className={s.settings}>
          <TabBar
            label="Pool settings"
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
              {(["noUB", "noCommander"] as const).map((k) => {
                const label =
                  k === "noUB" ? "Universes Beyond" : "Commander sets";
                return (
                  <div className={s.line} key={k}>
                    {label}
                    <SettingSwitch
                      label={label}
                      checked={!draft[k]}
                      onCheckedChange={(v) => setDraft({ ...draft, [k]: !v })}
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
