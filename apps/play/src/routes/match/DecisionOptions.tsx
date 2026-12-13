import { useEffect, useState } from "react";
import { ActionButton, TextField } from "@spellwake/ui";
import type { PlayerChoicePage, PlayerDecision } from "@spellwake/application-contracts";
import type { ReadyMatch } from "../../match/match-sources";
import { Card, type Domain, type Shared } from "./DecisionCard";
import * as s from "./match.css";
import * as p from "./prompt-choice.css";

const titles: Partial<Record<PlayerDecision["kind"], string>> = {
  "planeswalker-type": "Choose a planeswalker type",
  "attack-direction": "Choose an attack direction",
  "zone-replacement": "Choose a destination",
  "copy-targets": "Choose targets for the copy",
  "damage-order": "Choose damage order",
  "damage-source": "Choose a damage source",
  "mana-color": "Choose a mana color",
  "creature-type": "Choose a creature type",
  "optional-effect": "Use this effect?",
  modes: "Choose a mode",
  "card-name": "Choose a card name",
};

type Props = Omit<Shared, "subject"> & {
  decision: PlayerDecision;
  domain: Domain<"options">;
  search: ReadyMatch["searchChoices"];
};

export function DecisionOptions({ decision, domain, search, pending, onChoose }: Props) {
  const [text, setText] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<{
    key: string;
    page: PlayerChoicePage | null;
  }>();
  const filter = text.trim();
  const cursor = history.at(-1) ?? null;
  const { decision: id, basis, kind } = decision;
  const query = domain.query;
  const key = JSON.stringify([basis, id, query, filter, cursor, attempt]);
  const page = result?.key === key ? result.page : undefined;
  useEffect(() => {
    if (!query) return;
    const controller = new AbortController();
    const { signal } = controller;
    const load = async () => {
      const request = { basis, decision: id, query, cursor, limit: "8" };
      try {
        const response = await search?.(request, filter, signal);
        if (!signal.aborted) setResult({ key, page: response ?? null });
      } catch {
        if (!signal.aborted) setResult({ key, page: null });
      }
    };
    const timer = window.setTimeout(() => void load(), filter ? 180 : 0);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [query, basis, cursor, id, search, filter, key]);

  const local = domain.options.filter(o => o.label.toLowerCase().includes(filter.toLowerCase()));
  const options = cursor ? [] : [...local];
  for (const option of page?.options ?? []) {
    if (!options.some(o => o.handle === option.handle)) options.push(option);
  }
  const next = page?.nextCursor;
  return (
    <Card title={titles[kind] ?? "Choose one"} label="Decision" subject={decision.subjectLabel}>
      {(query || domain.options.length > 12) && (
        <TextField
          label={kind === "card-name" ? "Search card names" : "Search choices"}
          hideLabel
          placeholder={kind === "card-name" ? "Search card names" : "Search choices"}
          type="search"
          treatment="compact-form"
          value={text}
          maxLength={256}
          disabled={pending}
          onValueChange={value => {
            setText(value);
            setHistory([]);
          }}
        />
      )}
      {options.length > 0 && (
        <div className={s.decisionRow}>
          {options.map(opt => (
            <ActionButton
              key={opt.handle}
              disabled={pending}
              onClick={() => onChoose({ kind: "option", option: opt.handle })}
            >
              {opt.label}
            </ActionButton>
          ))}
        </div>
      )}
      {query && page === null ? (
        <div className={s.decisionRow} role="alert">
          <span>Couldn’t load choices.</span>
          <ActionButton disabled={pending} onClick={() => setAttempt(n => n + 1)}>Retry</ActionButton>
        </div>
      ) : query && !page ? (
        <p role="status" className={p.promptHint}>Searching…</p>
      ) : !options.length ? (
        <p role="status" className={p.promptHint}>No matches</p>
      ) : null}
      {(cursor || next) && (
        <div className={s.decisionRow}>
          <ActionButton disabled={pending || !cursor} onClick={() => setHistory(history.slice(0, -1))}>
            Previous
          </ActionButton>
          <ActionButton disabled={pending || !next} onClick={() => next && setHistory([...history, next])}>
            Next
          </ActionButton>
        </div>
      )}
    </Card>
  );
}
