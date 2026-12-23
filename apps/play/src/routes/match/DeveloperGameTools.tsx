import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ActionButton, SelectMenu, TextField, toast } from "@spellwake/ui";
import {
  developerChangeSchema,
  type DeveloperChange,
} from "@spellwake/application-contracts";
import type { ReadyMatch } from "../../match/match-sources";
import { manaSymbols } from "../../match/seat-counters";
import * as s from "./developer-game-tools.css";

const counters = [
  { value: "poison", label: "Poison" },
  { value: "experience", label: "Experience" },
  { value: "energy", label: "Energy" },
] as const;
const mana = Object.values(manaSymbols);
const emptyPool = mana.map(() => "0");

export default function DeveloperGameTools({ source }: { source: ReadyMatch }) {
  const { snapshot, developerCards } = source;
  const player = snapshot.players.find(
    (p) => p.seatId === snapshot.viewerSeatId,
  );
  const [query, setQuery] = useState("");
  const [term, setTerm] = useState("");
  const [pool, setPool] = useState(emptyPool);
  const [life, setLife] = useState("");
  const [counter, setCounter] = useState("poison");
  const [quantity, setQuantity] = useState("1");
  const [drawing, setDrawing] = useState(false);
  const key = ["developer-cards", source.developerScope];
  const pendingDraw = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => pendingDraw.current?.abort(), []);

  useEffect(() => {
    const timer = setTimeout(() => setTerm(query.trim()), 200);
    return () => clearTimeout(timer);
  }, [query]);

  const search = useQuery({
    queryKey: [...key, term],
    queryFn: ({ signal }) => developerCards?.(term, false, signal) ?? null,
    enabled: !!developerCards && !!term,
    gcTime: 0,
    retry: false,
  });
  if (!player || player.eliminated || !developerCards)
    return null;

  const priority =
    snapshot.turn?.prioritySeatIds.includes(snapshot.viewerSeatId) &&
    !snapshot.decisions.length &&
    !source.chooseOpening;
  const disabled = !priority || drawing || source.commandPending;
  const amount = Number(quantity);
  const selected =
    counter === "poison"
      ? player.poison
      : (player.counters.find((entry) => entry.name === counter)?.count ?? "0");
  const addMana = developerChangeSchema.safeParse({
    kind: "add-mana",
    amounts: pool.map((value) => String(Number(value))),
  });

  function submit(change: DeveloperChange) {
    if (disabled) return;
    void source.sendAction({ kind: "developer", change }, () => {
      switch (change.kind) {
        case "give-card":
          toast.success(`${change.name} added to hand.`);
          setQuery("");
          break;
        case "add-mana":
          toast.success(
            `Added ${change.amounts.reduce((a, b) => a + Number(b), 0)} mana.`,
          );
          setPool(emptyPool);
          break;
        case "set-life":
          setLife("");
          toast.success(`Life set to ${change.total}.`);
          break;
        case "add-counters":
          toast.success(
            `Added ${change.amount} ${change.counter} ${change.amount === "1" ? "counter" : "counters"}.`,
          );
      }
    });
  }

  async function randomCard() {
    if (disabled) return;
    const controller = new AbortController();
    pendingDraw.current = controller;
    setDrawing(true);
    try {
      const card = (await developerCards?.("", true, controller.signal))?.[0];
      if (controller.signal.aborted) return;
      if (!card) {
        toast.error("No supported card found. Try again.");
        return;
      }
      submit({ kind: "give-card", ...card });
    } catch {
      if (!controller.signal.aborted) toast.error("Couldn’t load a random card.");
    } finally {
      pendingDraw.current = null;
      if (!controller.signal.aborted) setDrawing(false);
    }
  }

  return (
    <div className={s.tools}>
      <div className={s.heading}>
        <span>Give card</span>
        <ActionButton
          treatment="compact-form"
          disabled={disabled}
          pending={drawing}
          onClick={() => void randomCard()}
        >
          Random card
        </ActionButton>
      </div>
      <TextField
        type="search"
        label="Card name"
        hideLabel
        treatment="compact-form"
        placeholder="Search cards"
        maxLength={150}
        value={query}
        onValueChange={setQuery}
      />
      {query.trim() && (
        <div className={s.results} aria-live="polite">
          {term !== query.trim() || search.isPending ? (
            <span>Searching…</span>
          ) : !search.data ? (
            <span>Couldn’t load cards.</span>
          ) : !search.data.length ? (
            <span>No supported cards found.</span>
          ) : (
            search.data.map((card) => (
              <button
                key={card.printingId}
                type="button"
                className={s.result}
                disabled={disabled}
                aria-label={`Give ${card.name}`}
                onClick={() => submit({ kind: "give-card", ...card })}
              >
                <span>{card.name}</span>
                <span>Give</span>
              </button>
            ))
          )}
        </div>
      )}
      <div className={s.heading}>
        <span>Mana pool</span>
        <ActionButton
          treatment="compact-form"
          disabled={disabled || !addMana.success}
          onClick={() => {
            if (addMana.success) submit(addMana.data);
          }}
        >
          Add mana
        </ActionButton>
      </div>
      <div className={s.pool}>
        {mana.map(({ symbol, label }, index) => (
          <label className={s.mana} key={symbol}>
            <img
              alt=""
              width={22}
              height={22}
              src={`/mana-symbols/${symbol}.svg`}
            />
            <input
              className={s.number}
              type="number"
              aria-label={label}
              inputMode="numeric"
              value={pool[index]}
              min={0}
              max={999}
              onFocus={(event) => event.target.select()}
              onChange={({ target }) =>
                setPool(pool.map((n, i) => (i === index ? target.value : n)))
              }
            />
          </label>
        ))}
      </div>
      <div className={s.row}>
        <span>
          Life <span className={s.count}>{player.life}</span>
        </span>
        <input
          className={s.number}
          aria-label="Life total"
          type="number"
          placeholder={String(player.life)}
          min={-999}
          max={999}
          value={life}
          onChange={(event) => setLife(event.target.value)}
        />
        <ActionButton
          aria-label="Set life"
          treatment="compact-form"
          disabled={
            disabled ||
            !life ||
            !Number.isInteger(Number(life)) ||
            Math.abs(Number(life)) > 999
          }
          onClick={() =>
            submit({ kind: "set-life", total: String(Number(life)) })
          }
        >
          Set
        </ActionButton>
      </div>
      <div className={s.row}>
        <SelectMenu
          label="Player counter"
          value={counter}
          onValueChange={setCounter}
          options={counters.map((option) =>
            option.value === counter
              ? { ...option, label: `${option.label} · ${selected}` }
              : option,
          )}
        />
        <input
          className={s.number}
          aria-label="Counter quantity"
          type="number"
          inputMode="numeric"
          min={1}
          max={999}
          value={quantity}
          onChange={(event) => setQuantity(event.target.value)}
        />
        <ActionButton
          treatment="compact-form"
          disabled={
            disabled || !Number.isInteger(amount) || amount < 1 || amount > 999
          }
          onClick={() => {
            const kind = counters.find((option) => option.value === counter);
            if (kind)
              submit({
                kind: "add-counters",
                counter: kind.value,
                amount: String(amount),
              });
          }}
        >
          Add
        </ActionButton>
      </div>
      {!priority && (
        <span className={s.note}>Available when you have priority.</span>
      )}
    </div>
  );
}
