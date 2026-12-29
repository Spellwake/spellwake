import { useEffect, useState } from "react";
import { z } from "zod";
import { useQueryClient } from "@tanstack/react-query";
import {
  ActionButton,
  Checkbox,
  Dialog,
  MultiSelect,
  TextField,
  toast,
} from "@spellwake/ui";
import { Copy, Layers, Plus } from "@spellwake/ui/icons";
import {
  describe,
  empty,
  poolSchema,
  usePoolApi,
  usePoolQuery,
  type Pool,
} from "./pool-data";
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
          subtitle="Cards in this pool before format restrictions"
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

function Summary({ pool }: { pool: Pool }) {
  return (
    <div className={s.summary}>
      <div className={s.title}>
        {pool.name} · {pool.count.toLocaleString()} cards
      </div>
      <div>{describe(pool.rules)}</div>
      <div className={s.hint}>
        Format rules still apply. Any printing of an eligible card works.
      </div>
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
          title="Event card pool"
          open
          onClose={() => setOpen(false)}
          actions={
            data && (
              <div className={s.row}>
                <Browse pool={data} />
                <Share pool={data} />
              </div>
            )
          }
        >
          <div className={s.stack}>
            {data ? (
              <>
                <Summary pool={data} />
                <div className={s.hint}>
                  Copy this code and enter it under Card pools in the deck
                  builder to check your deck.
                </div>
              </>
            ) : isError ? (
              "Couldn’t load this pool."
            ) : (
              "Loading…"
            )}
          </div>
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
      <div className={compact ? s.row : s.line}>
        {!compact && (
          <div>
            <div className={s.title}>Card pool</div>
            <div className={s.hint}>
              {value
                ? (pool.data?.name ?? "Custom pool")
                : "All cards legal in this format"}
            </div>
          </div>
        )}
        <ActionButton
          treatment="compact-form"
          icon={<Layers size={14} />}
          onClick={() => setOpen(true)}
          aria-label="Card pools"
        >
          <span className={s.inline}>
            {compact
              ? (pool.data?.name ?? "Card pools")
              : value
                ? "Change pool"
                : "Choose pool"}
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
  const [selected, setSelected] = useState(value);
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
  return (
    <Dialog
      open
      onClose={close}
      title="Card pools"
      subtitle="Open Play"
      size="wide"
      actions={
        <div className={s.row}>
          <ActionButton treatment="form" onClick={() => onChange(null)}>
            Use format only
          </ActionButton>
          <ActionButton
            treatment="form"
            emphasis="primary"
            disabled={!active}
            onClick={() => active && onChange(active.id)}
          >
            Use pool
          </ActionButton>
        </div>
      }
    >
      <div className={s.stack}>
        <div className={s.row}>
          <TextField
            label="Pool code"
            hideLabel
            placeholder="Paste a shared pool code"
            value={code}
            onValueChange={setCode}
          />
          <ActionButton
            treatment="compact-form"
            disabled={!code.trim()}
            onClick={() => setSelected(code.trim())}
          >
            Look up
          </ActionButton>
        </div>
        {selected && (
          <>
            {active ? (
              <>
                <Summary pool={active} />
                <div className={s.row}>
                  <Browse key={active.id} pool={active} />
                  <Share pool={active} />
                  <ActionButton
                    treatment="compact-form"
                    onClick={() =>
                      setEdit({ ...active, name: active.name + " copy" })
                    }
                  >
                    Edit a copy
                  </ActionButton>
                  {library.data?.pools.some((p) => p.id === selected) && (
                    <ActionButton
                      treatment="compact-form"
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
              </>
            ) : shared.isError ? (
              <span role="alert" className={s.error}>
                Check your pool code and try again.
              </span>
            ) : (
              "Loading…"
            )}
          </>
        )}
        <div className={s.line}>
          <span className={s.title}>My pools</span>
          <ActionButton
            treatment="compact-form"
            icon={<Plus size={14} />}
            onClick={() => setEdit({})}
          >
            New pool
          </ActionButton>
        </div>
        {library.isError && <span role="alert">Couldn’t load your pools.</span>}
        {library.data?.pools.length === 0 && (
          <div className={s.hint}>
            Create a pool for your playgroup or enter a code from a host.
          </div>
        )}
        {library.data?.pools.map((p) => (
          <ActionButton
            key={p.id}
            treatment="form"
            emphasis={p.id === selected ? "primary" : "neutral"}
            onClick={() => setSelected(p.id)}
          >
            <span className={s.inline}>{p.name}</span> ·{" "}
            {p.count.toLocaleString()} cards
          </ActionButton>
        ))}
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
  const catalog = usePoolQuery(
    { action: "sets" },
    z.object({ sets: z.array(z.string()) }),
    true,
  );
  const options = catalog.data?.sets ?? [];
  const codeOf = (option: string) => option.split(" · ")[0] ?? option;
  const [allow, setAllow] = useState(draft.allow.join("\n"));
  const [bans, setBans] = useState(draft.bans.join("\n"));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const rules = {
    ...draft,
    allow: allow
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean),
    bans: bans
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean),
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
      title="Create card pool"
      size="wide"
      subtitle="Open Play"
      busy={busy}
      onClose={close}
      actions={
        <div className={s.row}>
          <ActionButton treatment="form" onClick={close} disabled={busy}>
            Back
          </ActionButton>
          <ActionButton
            treatment="form"
            emphasis="primary"
            pending={busy}
            disabled={!name.trim() || !preview.data?.count || key !== ready}
            onClick={save}
          >
            Save and use
          </ActionButton>
        </div>
      }
    >
      <div className={s.stack}>
        <TextField
          label="Pool name"
          value={name}
          maxLength={60}
          placeholder="Kitchen Table Magic"
          onValueChange={setName}
        />
        <div className={s.field}>
          Sets
          <MultiSelect
            label="Sets"
            options={options}
            placeholder={
              catalog.isPending
                ? "Loading sets…"
                : draft.sets.length
                  ? "Add a set"
                  : "All sets · Search by name or code"
            }
            values={draft.sets.map(
              (code) => options.find((o) => codeOf(o) === code) ?? code,
            )}
            onValuesChange={(sets) =>
              setDraft({ ...draft, sets: sets.map(codeOf) })
            }
          />
          {catalog.isError && (
            <span role="alert">
              Couldn’t load sets.{" "}
              <button onClick={() => void catalog.refetch()}>Retry</button>
            </span>
          )}
        </div>
        <div className={s.pair}>
          {(["from", "until"] as const).map((k) => (
            <label className={s.field} key={k}>
              {k === "from" ? "Released from" : "Released through"}
              <input
                type="date"
                className={s.input}
                value={draft[k]}
                onChange={(e) => setDraft({ ...draft, [k]: e.target.value })}
              />
            </label>
          ))}
        </div>
        <div className={s.row}>
          {["common", "uncommon", "rare", "mythic"].map((r) => (
            <Checkbox
              key={r}
              label={r[0]?.toUpperCase() + r.slice(1)}
              checked={draft.rarities.includes(r)}
              onCheckedChange={(checked) =>
                setDraft({
                  ...draft,
                  rarities: checked
                    ? [...draft.rarities, r]
                    : draft.rarities.filter((v) => v !== r),
                })
              }
            />
          ))}
        </div>
        <div className={s.hint}>
          Leave all rarities unchecked to include every rarity.
        </div>
        <div className={s.row}>
          <Checkbox
            label="Exclude Universes Beyond"
            checked={draft.noUB}
            onCheckedChange={(noUB) => setDraft({ ...draft, noUB })}
          />
          <Checkbox
            label="Exclude Commander sets"
            checked={draft.noCommander}
            onCheckedChange={(noCommander) =>
              setDraft({ ...draft, noCommander })
            }
          />
        </div>
        <div className={s.pair}>
          {[
            { label: "Additional cards", v: allow, set: setAllow },
            { label: "Banned cards", v: bans, set: setBans },
          ].map(({ label, v, set }) => (
            <label key={label} className={s.field}>
              {label}
              <textarea
                className={s.input}
                rows={2}
                placeholder="One card name per line"
                value={v}
                onChange={(e) => set(e.target.value)}
              />
            </label>
          ))}
        </div>
        <div className={s.summary} aria-live="polite">
          {preview.error || error ? (
            <div className={s.error}>{error || preview.error?.message}</div>
          ) : (
            <div className={s.title}>
              {key !== ready || !preview.data
                ? "Counting cards…"
                : preview.data.count.toLocaleString() + " cards"}
            </div>
          )}
          <div className={s.hint}>
            Saved pools stay fixed. Format rules and bans still apply.
          </div>
        </div>
      </div>
    </Dialog>
  );
}
